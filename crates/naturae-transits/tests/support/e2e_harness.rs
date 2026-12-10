//! The pieces of the end-to-end harness (`tests/e2e.rs`): the site as a real
//! process, a relay in front of it that can hold connections back, a fake
//! bucket, the program as a child process, SQL through `psql`, and stars made
//! for the tests.
//!
//! Everything listens on `127.0.0.1` except the site, which binds every
//! interface as it does in production. Nothing here reaches another host.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use transit_protocol::{PROTOCOL_HEADER, PROTOCOL_VERSION, sector_prefix, sha256_hex};
use uuid::Uuid;

/// Longest one run of the program may take. The engine needs a few seconds
/// per star; the rest is room for a loaded machine.
pub const RUN_TIMEOUT: Duration = Duration::from_secs(900);
/// Longest wait for one line or one state of a running program.
pub const STEP_TIMEOUT: Duration = Duration::from_secs(600);
/// Longest wait for the site to answer after a start.
const SITE_START_TIMEOUT: Duration = Duration::from_secs(300);

// ---------------------------------------------------------------------------
// Where things are

/// What `tools/e2e/run.sh` hands to the tests.
pub struct Env {
    /// The site's server binary (`naturae`).
    pub site_bin: PathBuf,
    /// The site checkout, for its assets and its content fixture (read only).
    pub site_dir: PathBuf,
    /// The throwaway database of this run.
    pub database_url: String,
    /// The program built without the `e2e` feature, as volunteers get it.
    pub plain_bin: PathBuf,
    /// Everything the run writes goes under here.
    pub tmp: PathBuf,
    /// Optional real light curves, `<dir>/<tic>/<file>.fits`.
    pub data_dir: Option<PathBuf>,
    /// Optional wiki for the site to serve instead of its own small test
    /// fixture: a folder laid out as the content repository (`content/`,
    /// `figures/`, `katex-macros.json`). The demo passes
    /// `tools/e2e/wiki-demo`.
    pub content_dir: Option<PathBuf>,
}

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| {
        panic!("{name} is not set: run the end-to-end tests through tools/e2e/run.sh")
    })
}

pub fn env() -> &'static Env {
    static ENV: OnceLock<Env> = OnceLock::new();
    ENV.get_or_init(|| {
        let tmp = PathBuf::from(required("E2E_TMP"));
        std::fs::create_dir_all(tmp.join("pids")).expect("creating the run's folder");
        Env {
            site_bin: PathBuf::from(required("E2E_SITE_BIN")),
            site_dir: PathBuf::from(required("E2E_SITE_DIR")),
            database_url: required("E2E_DATABASE_URL"),
            plain_bin: PathBuf::from(required("E2E_PLAIN_BIN")),
            tmp,
            data_dir: std::env::var("E2E_DATA_DIR")
                .ok()
                .filter(|d| !d.is_empty())
                .map(PathBuf::from),
            content_dir: std::env::var("E2E_CONTENT_DIR")
                .ok()
                .filter(|d| !d.is_empty())
                .map(PathBuf::from),
        }
    })
}

/// The demo wiki of this repository (`tools/e2e/wiki-demo`): real pages of
/// the wiki, copied with their credit.
pub fn demo_wiki() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/e2e/wiki-demo")
}

/// One scenario at a time: they share the database.
fn serial() -> MutexGuard<'static, ()> {
    static SERIAL: Mutex<()> = Mutex::new(());
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn note(text: &str) {
    eprintln!("[e2e] {text}");
}

// ---------------------------------------------------------------------------
// Random values (no crate: the tests are Unix only)

pub fn random_bytes(n: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; n];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .expect("reading /dev/urandom");
    bytes
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn new_uuid() -> Uuid {
    let mut bytes: [u8; 16] = random_bytes(16).try_into().expect("16 bytes");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

/// 32 random bytes as 43 base64url characters, the form of the site's secrets.
pub fn new_secret() -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let bytes = random_bytes(32);
    let mut out = String::with_capacity(43);
    for chunk in bytes.chunks(3) {
        let n = match chunk {
            [a, b, c] => (u32::from(*a) << 16) | (u32::from(*b) << 8) | u32::from(*c),
            [a, b] => (u32::from(*a) << 16) | (u32::from(*b) << 8),
            [a] => u32::from(*a) << 16,
            _ => unreachable!(),
        };
        for i in 0..=chunk.len() {
            out.push(char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize]));
        }
    }
    out
}

/// A compute token of the form the site issues.
pub fn new_token() -> String {
    format!("{}{}", transit_protocol::TOKEN_PREFIX, new_secret())
}

// ---------------------------------------------------------------------------
// SQL, through psql

/// Whether the site has applied every migration of its checkout. The site
/// answers requests before it has finished migrating, so a scenario that
/// touched the tables at once could find none, and by ending kill the site
/// in the middle of the work.
fn migrated() -> bool {
    let wanted = std::fs::read_dir(env().site_dir.join("migrations"))
        .map(|dir| {
            dir.filter_map(Result::ok)
                .filter(|e| e.path().extension().is_some_and(|x| x == "sql"))
                .count()
        })
        .unwrap_or(0);
    let output = Command::new("psql")
        .args(["-X", "-q", "-A", "-t", "-d"])
        .arg(&env().database_url)
        .args(["-c", "select count(*) from _sqlx_migrations where success"])
        .stdin(Stdio::null())
        .output()
        .expect("running psql");
    // No table yet: the site has not started migrating.
    output.status.success()
        && wanted > 0
        && String::from_utf8_lossy(&output.stdout).trim().parse() == Ok(wanted)
}

/// Runs `query` on the run's database; the rows, each a list of fields
/// (`<null>` for NULL).
pub fn sql(query: &str) -> Vec<Vec<String>> {
    let output = Command::new("psql")
        .args(["-X", "-q", "-A", "-t", "-F", "\t", "-P", "null=<null>"])
        .args(["-v", "ON_ERROR_STOP=1", "-d"])
        .arg(&env().database_url)
        .args(["-c", query])
        .stdin(Stdio::null())
        .output()
        .expect("running psql");
    assert!(
        output.status.success(),
        "psql failed on {query:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| l.split('\t').map(str::to_string).collect())
        .collect()
}

/// The single value `query` returns.
pub fn sql_one(query: &str) -> String {
    let rows = sql(query);
    assert_eq!(rows.len(), 1, "{query:?} returned {rows:?}");
    assert_eq!(rows[0].len(), 1, "{query:?} returned {rows:?}");
    rows[0][0].clone()
}

pub fn sql_count(query: &str) -> u64 {
    sql_one(query).parse().expect("a count")
}

// ---------------------------------------------------------------------------
// Child processes

/// Records a child of the run so that `run.sh` can kill it if the tests die.
fn register(child: &Child) {
    let _ = std::fs::write(env().tmp.join("pids").join(child.id().to_string()), b"");
}

fn unregister(pid: u32) {
    let _ = std::fs::remove_file(env().tmp.join("pids").join(pid.to_string()));
}

fn signal(child: &Child, signal: libc::c_int) {
    if let Ok(pid) = libc::pid_t::try_from(child.id()) {
        // SAFETY: the pid is our own child's, not yet reaped.
        unsafe {
            libc::kill(pid, signal);
        }
    }
}

/// What a finished run printed and how it ended.
#[derive(Debug)]
pub struct Finished {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Finished {
    /// Both streams, for a failure message.
    pub fn text(&self) -> String {
        format!(
            "exit {:?}\n--- stdout\n{}--- stderr\n{}",
            self.code, self.stdout, self.stderr
        )
    }

    pub fn expect_code(self, code: i32) -> Self {
        assert_eq!(self.code, Some(code), "{}", self.text());
        self
    }

    pub fn expect_stderr(self, needle: &str) -> Self {
        assert!(
            self.stderr.contains(needle),
            "no {needle:?}: {}",
            self.text()
        );
        self
    }

    pub fn expect_stdout(self, needle: &str) -> Self {
        assert!(
            self.stdout.contains(needle),
            "no {needle:?}: {}",
            self.text()
        );
        self
    }

    pub fn refuse_stderr(self, needle: &str) -> Self {
        assert!(
            !self.stderr.contains(needle),
            "unexpected {needle:?}: {}",
            self.text()
        );
        self
    }
}

type Lines = Arc<Mutex<Vec<String>>>;

fn collect(stream: impl Read + Send + 'static, into: Lines) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { break };
            into.lock().unwrap_or_else(|e| e.into_inner()).push(line);
        }
    })
}

/// The program (or any command) running as a child, its output collected
/// line by line. Killed when dropped.
pub struct Running {
    child: Option<Child>,
    what: String,
    stdout: Lines,
    stderr: Lines,
    readers: Vec<std::thread::JoinHandle<()>>,
}

impl Running {
    pub fn spawn(mut command: Command) -> Self {
        let what = format!("{command:?}");
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("starting {what}: {e}"));
        register(&child);
        let (stdout, stderr): (Lines, Lines) = Default::default();
        let readers = vec![
            collect(child.stdout.take().expect("stdout"), Arc::clone(&stdout)),
            collect(child.stderr.take().expect("stderr"), Arc::clone(&stderr)),
        ];
        Self {
            child: Some(child),
            what,
            stdout,
            stderr,
            readers,
        }
    }

    fn joined(lines: &Lines) -> String {
        let lines = lines.lock().unwrap_or_else(|e| e.into_inner());
        lines.iter().map(|l| format!("{l}\n")).collect()
    }

    pub fn stderr(&self) -> String {
        Self::joined(&self.stderr)
    }

    pub fn stdout(&self) -> String {
        Self::joined(&self.stdout)
    }

    fn exited(&mut self) -> Option<Option<i32>> {
        let child = self.child.as_mut()?;
        child
            .try_wait()
            .expect("waiting for a child")
            .map(|status| status.code())
    }

    /// Whether it has ended, without waiting.
    pub fn ended(&mut self) -> bool {
        self.exited().is_some()
    }

    /// Waits until a line of either stream contains `needle`; that line.
    /// Panics if the program ends or the time runs out first.
    pub fn wait_line(&mut self, needle: &str) -> String {
        let end = Instant::now() + STEP_TIMEOUT;
        loop {
            for lines in [&self.stderr, &self.stdout] {
                let lines = lines.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(line) = lines.iter().find(|l| l.contains(needle)) {
                    return line.clone();
                }
            }
            if let Some(code) = self.exited() {
                // Its last lines may still be on their way.
                std::thread::sleep(Duration::from_millis(200));
                let text = format!("{}{}", self.stdout(), self.stderr());
                if let Some(line) = text.lines().find(|l| l.contains(needle)) {
                    return line.to_string();
                }
                panic!(
                    "{} ended ({code:?}) before printing {needle:?}:\n{text}",
                    self.what
                );
            }
            assert!(
                Instant::now() < end,
                "{} did not print {needle:?} in time:\n{}{}",
                self.what,
                self.stdout(),
                self.stderr()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Waits until `ready` says so (polled every 20 ms).
    pub fn wait_until(&mut self, what: &str, ready: impl Fn() -> bool) {
        let end = Instant::now() + STEP_TIMEOUT;
        while !ready() {
            if let Some(code) = self.exited() {
                panic!(
                    "{} ended ({code:?}) before {what}:\n{}{}",
                    self.what,
                    self.stdout(),
                    self.stderr()
                );
            }
            assert!(
                Instant::now() < end,
                "{}: {what} did not happen in time:\n{}{}",
                self.what,
                self.stdout(),
                self.stderr()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn reap(&mut self) -> Option<i32> {
        let mut child = self.child.take().expect("a child");
        let status = child.wait().expect("waiting for a child");
        unregister(child.id());
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
        status.code()
    }

    /// SIGKILL, as a crash or a power cut would end it. What it printed.
    pub fn kill(mut self) -> Finished {
        if let Some(child) = &self.child {
            signal(child, libc::SIGKILL);
        }
        let code = self.reap();
        Finished {
            code,
            stdout: self.stdout(),
            stderr: self.stderr(),
        }
    }

    /// Ctrl-C (SIGINT), as a volunteer stops it, then waits for it to end.
    pub fn interrupt(self) -> Finished {
        if let Some(child) = &self.child {
            signal(child, libc::SIGINT);
        }
        self.finish()
    }

    /// Waits for the program to end by itself.
    pub fn finish(mut self) -> Finished {
        let end = Instant::now() + RUN_TIMEOUT;
        while self.exited().is_none() {
            if Instant::now() >= end {
                let what = self.what.clone();
                let done = self.kill();
                panic!("{what} did not end in time:\n{}", done.text());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let code = self.reap();
        Finished {
            code,
            stdout: self.stdout(),
            stderr: self.stderr(),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(child) = &self.child {
            signal(child, libc::SIGKILL);
            self.reap();
        }
    }
}

/// Runs `command` to its end.
pub fn run(command: Command) -> Finished {
    Running::spawn(command).finish()
}

// ---------------------------------------------------------------------------
// Plain HTTP for the tests' own requests

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .into()
    })
}

/// An answer to one of the tests' own requests.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub body: String,
}

impl Answer {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {} {}", self.status, self.body))
    }

    pub fn expect(self, status: u16) -> Self {
        assert_eq!(self.status, status, "{}", self.body);
        self
    }

    /// The `error` code of an error body.
    pub fn error(&self) -> String {
        self.json()["error"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

/// What one of the tests' own requests carries.
#[derive(Default, Clone, Copy)]
pub struct Call<'a> {
    pub bearer: Option<&'a str>,
    /// The value of the protocol header; `None` sends none.
    pub protocol: Option<&'a str>,
    pub body: Option<&'a str>,
}

impl<'a> Call<'a> {
    /// A request of the compute protocol with `token`.
    pub fn compute(token: &'a str) -> Self {
        Self {
            bearer: Some(token),
            protocol: Some(PROTOCOL_NOW),
            body: None,
        }
    }

    pub fn with_body(mut self, body: &'a str) -> Self {
        self.body = Some(body);
        self
    }
}

/// The protocol version this program speaks, as the header carries it.
pub const PROTOCOL_NOW: &str = match PROTOCOL_VERSION {
    1 => "1",
    _ => panic!("write the new protocol version here"),
};

pub fn http(method: &str, url: &str, call: Call<'_>) -> Answer {
    let decorate = |mut headers: Vec<(&'static str, String)>| {
        if let Some(p) = call.protocol {
            headers.push((PROTOCOL_HEADER, p.to_string()));
        }
        if let Some(b) = call.bearer {
            headers.push(("Authorization", format!("Bearer {b}")));
        }
        headers
    };
    let headers = decorate(Vec::new());
    let outcome = match (method, call.body) {
        ("POST", body) => {
            let mut request = agent().post(url).content_type("application/json");
            for (name, value) in &headers {
                request = request.header(*name, value);
            }
            request.send(body.unwrap_or("").as_bytes())
        }
        ("GET", None) => {
            let mut request = agent().get(url);
            for (name, value) in &headers {
                request = request.header(*name, value);
            }
            request.call()
        }
        ("DELETE", None) => {
            let mut request = agent().delete(url);
            for (name, value) in &headers {
                request = request.header(*name, value);
            }
            request.call()
        }
        other => panic!("unsupported request {other:?}"),
    };
    let mut response = outcome.unwrap_or_else(|e| panic!("{method} {url}: {e}"));
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .read_to_string()
        .unwrap_or_else(|e| panic!("{method} {url}: reading the answer: {e}"));
    Answer { status, body }
}

/// A plain GET as a reader named `user_agent` (the site tells readers of
/// a page apart by address and `User-Agent`).
pub fn get_as(url: &str, user_agent: &str) -> Answer {
    let mut response = agent()
        .get(url)
        .header("User-Agent", user_agent)
        .call()
        .unwrap_or_else(|e| panic!("GET {url}: {e}"));
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .read_to_string()
        .unwrap_or_else(|e| panic!("GET {url}: reading the answer: {e}"));
    Answer { status, body }
}

// ---------------------------------------------------------------------------
// The relay in front of the site

#[derive(Default)]
struct Gate {
    closed: bool,
    /// Raised to make the connections held back give up.
    dropped: u64,
    /// The answers to this many claims are lost: the claim reaches the site,
    /// and the connection is cut when the answer comes back.
    lose_claim_answers: u32,
}

/// The start of a claim, as the program sends it.
const CLAIM_REQUEST: &[u8] = b"POST /api/v1/compute/tasks/claim ";

/// A TCP relay on `127.0.0.1` between the program and the site. The program
/// is given the relay's address, so the site can be stopped and started on
/// another port behind it, and the tests can hold the program's connections
/// back at a chosen moment (then let them through, or drop them).
pub struct Relay {
    port: u16,
    upstream: Arc<AtomicU16>,
    gate: Arc<(Mutex<Gate>, Condvar)>,
    live: Arc<Mutex<Vec<TcpStream>>>,
}

impl Relay {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binding the relay");
        let port = listener.local_addr().expect("relay address").port();
        let upstream = Arc::new(AtomicU16::new(0));
        let gate: Arc<(Mutex<Gate>, Condvar)> = Arc::default();
        let live: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
        let relay = Self {
            port,
            upstream: Arc::clone(&upstream),
            gate: Arc::clone(&gate),
            live: Arc::clone(&live),
        };
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (upstream, gate, live) =
                    (Arc::clone(&upstream), Arc::clone(&gate), Arc::clone(&live));
                std::thread::spawn(move || Self::serve(stream, &upstream, &gate, &live));
            }
        });
        relay
    }

    fn serve(
        client: TcpStream,
        upstream: &AtomicU16,
        gate: &(Mutex<Gate>, Condvar),
        live: &Mutex<Vec<TcpStream>>,
    ) {
        {
            let (lock, wake) = gate;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            let seen = state.dropped;
            while state.closed {
                state = wake.wait(state).unwrap_or_else(|e| e.into_inner());
                if state.dropped != seen {
                    return;
                }
            }
        }
        // The site may be starting: try for a while.
        let end = Instant::now() + Duration::from_secs(60);
        let server = loop {
            let port = upstream.load(Ordering::SeqCst);
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(server) if port != 0 => break server,
                _ if Instant::now() >= end => return,
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        let (Ok(client_twin), Ok(server_twin)) = (client.try_clone(), server.try_clone()) else {
            return;
        };
        if let (Ok(a), Ok(b)) = (client.try_clone(), server.try_clone()) {
            let mut live = live.lock().unwrap_or_else(|e| e.into_inner());
            live.push(a);
            live.push(b);
        }
        // A claim whose answer is to be lost marks the connection; the next
        // bytes from the site (its answer: HTTP/1.1 has one request at a
        // time on a connection) cut it instead of reaching the program.
        let lose = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mark = Arc::clone(&lose);
        let up = std::thread::scope(|scope| {
            let up = scope.spawn(|| {
                let mut buf = [0u8; 16 * 1024];
                loop {
                    let n = match (&client_twin).read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    if buf[..n].starts_with(CLAIM_REQUEST) {
                        let (lock, _) = gate;
                        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
                        if state.lose_claim_answers > 0 {
                            state.lose_claim_answers -= 1;
                            mark.store(true, Ordering::SeqCst);
                        }
                    }
                    if (&server_twin).write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
                let _ = server_twin.shutdown(Shutdown::Write);
            });
            let mut buf = [0u8; 16 * 1024];
            loop {
                let n = match (&server).read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                if lose.load(Ordering::SeqCst) {
                    break;
                }
                if (&client).write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            let _ = client.shutdown(Shutdown::Both);
            let _ = server.shutdown(Shutdown::Both);
            up.join()
        });
        let _ = up;
    }

    /// `http://127.0.0.1:<port>/`, the address the program is given.
    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// Sends new connections to the site on `port`.
    pub fn point_at(&self, port: u16) {
        self.upstream.store(port, Ordering::SeqCst);
    }

    /// From now on new connections wait, and the open ones are cut (as when
    /// a server goes away): nothing reaches the site until [`Relay::open`].
    pub fn close(&self) {
        let (lock, _) = &*self.gate;
        lock.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
        let mut live = self.live.lock().unwrap_or_else(|e| e.into_inner());
        for stream in live.drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    /// Lets the waiting connections through, and the new ones.
    pub fn open(&self) {
        let (lock, wake) = &*self.gate;
        lock.lock().unwrap_or_else(|e| e.into_inner()).closed = false;
        wake.notify_all();
    }

    /// The answers to the next `n` claims are lost on the way back: each
    /// claim reaches the site, which hands out a star, and the program sees
    /// its connection cut instead of the answer.
    pub fn lose_claim_answers(&self, n: u32) {
        let (lock, _) = &*self.gate;
        lock.lock()
            .unwrap_or_else(|e| e.into_inner())
            .lose_claim_answers = n;
    }

    /// Drops the connections that were waiting: their requests never reach
    /// the site.
    pub fn drop_waiting(&self) {
        let (lock, wake) = &*self.gate;
        lock.lock().unwrap_or_else(|e| e.into_inner()).dropped += 1;
        wake.notify_all();
    }
}

// ---------------------------------------------------------------------------
// The fake bucket

#[derive(Clone)]
enum Object {
    File(Arc<Vec<u8>>),
    Redirect(String),
}

/// A stand-in for the public TESS bucket on `127.0.0.1`: `/?list-type=2&
/// prefix=<prefix>` lists the keys under a prefix as S3 does, `/<key>` serves
/// the object. Every request line is recorded.
pub struct Bucket {
    port: u16,
    objects: Arc<Mutex<HashMap<String, Object>>>,
    seen: Arc<Mutex<Vec<String>>>,
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl Bucket {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("binding the bucket");
        let port = listener.local_addr().expect("bucket address").port();
        let objects: Arc<Mutex<HashMap<String, Object>>> = Arc::default();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let bucket = Self {
            port,
            objects: Arc::clone(&objects),
            seen: Arc::clone(&seen),
        };
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (objects, seen) = (Arc::clone(&objects), Arc::clone(&seen));
                std::thread::spawn(move || Self::serve(stream, &objects, &seen));
            }
        });
        bucket
    }

    fn serve(
        stream: TcpStream,
        objects: &Mutex<HashMap<String, Object>>,
        seen: &Mutex<Vec<String>>,
    ) {
        let mut reader = BufReader::new(&stream);
        let mut request = String::new();
        if reader.read_line(&mut request).is_err() {
            return;
        }
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) if line == "\r\n" || line == "\n" => break,
                Ok(_) => {}
            }
        }
        let mut parts = request.split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let target = parts.next().unwrap_or("").to_string();
        seen.lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("{method} {target}"));
        let (status, extra, body): (u16, String, Vec<u8>) = if method != "GET" {
            (405, String::new(), Vec::new())
        } else if let Some(query) = target.strip_prefix("/?") {
            let prefix = query
                .split('&')
                .find_map(|pair| pair.strip_prefix("prefix="))
                .map(percent_decode)
                .unwrap_or_default();
            let objects = objects.lock().unwrap_or_else(|e| e.into_inner());
            let mut keys: Vec<&String> =
                objects.keys().filter(|k| k.starts_with(&prefix)).collect();
            keys.sort();
            let contents: String = keys
                .iter()
                .map(|k| format!("<Contents><Key>{k}</Key><Size>1</Size></Contents>"))
                .collect();
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ListBucketResult>\
                 <Name>stpubdata</Name><Prefix>{prefix}</Prefix>\
                 <IsTruncated>false</IsTruncated>{contents}</ListBucketResult>"
            );
            (200, String::new(), xml.into_bytes())
        } else {
            let key = target.trim_start_matches('/');
            let object = objects
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(key)
                .cloned();
            match object {
                Some(Object::File(bytes)) => (200, String::new(), bytes.to_vec()),
                Some(Object::Redirect(to)) => (302, format!("Location: {to}\r\n"), Vec::new()),
                None => (404, String::new(), b"not found".to_vec()),
            }
        };
        let head = format!(
            "HTTP/1.1 {status} Bucket\r\nConnection: close\r\nContent-Length: {}\r\n{extra}\r\n",
            body.len()
        );
        let mut out = &stream;
        let _ = out.write_all(head.as_bytes());
        let _ = out.write_all(&body);
        let _ = out.flush();
    }

    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// Puts `star`'s light curve in the bucket.
    pub fn put(&self, star: &Star) {
        self.put_bytes(&star.key, Arc::clone(&star.bytes));
    }

    pub fn put_bytes(&self, key: &str, bytes: Arc<Vec<u8>>) {
        self.objects
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.to_string(), Object::File(bytes));
    }

    /// Makes `key` answer with a redirect to `location`.
    pub fn redirect(&self, key: &str, location: &str) {
        self.objects
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.to_string(), Object::Redirect(location.to_string()));
    }

    /// The request lines seen so far.
    pub fn seen(&self) -> Vec<String> {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// How often `key` itself was asked for.
    pub fn fetches(&self, key: &str) -> usize {
        let line = format!("GET /{key}");
        self.seen().iter().filter(|l| **l == line).count()
    }
}

// ---------------------------------------------------------------------------
// Stars

/// One star in one sector, with its light-curve file and the bucket key it
/// is served under.
#[derive(Clone)]
pub struct Star {
    pub tic: u64,
    pub sector: u16,
    pub key: String,
    pub bytes: Arc<Vec<u8>>,
}

impl Star {
    fn new(tic: u64, sector: u16, name: &str, bytes: Vec<u8>) -> Self {
        let key = format!(
            "{}{name}",
            sector_prefix(tic, sector).expect("a TIC the bucket can hold")
        );
        assert!(
            transit_protocol::valid_light_curve_key(&key, tic, sector),
            "{key}"
        );
        Self {
            tic,
            sector,
            key,
            bytes: Arc::new(bytes),
        }
    }

    /// The SHA-256 of the file.
    pub fn sha256(&self) -> String {
        sha256_hex(&self.bytes)
    }
}

/// pi Mensae in sector 1, the engine's own fixture: a real light curve with
/// the transits of a known planet, so its report holds signals.
pub fn pi_men() -> Star {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../transit-core/tests/fixtures/pimen_s0001_lc.fits"
    );
    let bytes = std::fs::read(path).expect("the pi Men fixture");
    Star::new(
        261136679,
        1,
        "tess2018206045859-s0001-0000000261136679-0120-s_lc.fits",
        bytes,
    )
}

fn card(text: &str) -> Vec<u8> {
    let mut card = text.as_bytes().to_vec();
    assert!(card.len() <= 80);
    card.resize(80, b' ');
    card
}

fn pad(mut bytes: Vec<u8>, fill: u8) -> Vec<u8> {
    while !bytes.len().is_multiple_of(2880) {
        bytes.push(fill);
    }
    bytes
}

fn header(cards: &[String]) -> Vec<u8> {
    let mut out: Vec<u8> = cards.iter().flat_map(|c| card(c)).collect();
    out.extend(card("END"));
    pad(out, b' ')
}

/// A star with nothing to find: 27 days of 2-minute points of flat flux
/// with Gaussian noise (the engine's own `synth::flat_curve`), written as a
/// minimal FITS light curve with the four columns the engine reads. `seed`
/// makes stars differ.
pub fn quiet_star(tic: u64, sector: u16, seed: u64) -> Star {
    let curve = transit_core::synth::flat_curve(1500.0, 27.0, 2.0, 5e-4, seed);
    let rows = curve.time.len();
    let mut data = Vec::with_capacity(rows * 20);
    for i in 0..rows {
        data.extend_from_slice(&curve.time[i].to_be_bytes());
        data.extend_from_slice(&((curve.flux[i] * 10_000.0) as f32).to_be_bytes());
        data.extend_from_slice(&((curve.flux_err[i] * 10_000.0) as f32).to_be_bytes());
        data.extend_from_slice(&0i32.to_be_bytes());
    }
    let mut bytes = header(&[
        "SIMPLE  =                    T".into(),
        "BITPIX  =                    8".into(),
        "NAXIS   =                    0".into(),
        "EXTEND  =                    T".into(),
        format!("TICID   = {tic:>20}"),
        format!("SECTOR  = {sector:>20}"),
    ]);
    let columns = [
        ("TIME", "D"),
        ("PDCSAP_FLUX", "E"),
        ("PDCSAP_FLUX_ERR", "E"),
        ("QUALITY", "J"),
    ];
    let mut cards = vec![
        "XTENSION= 'BINTABLE'".to_string(),
        "BITPIX  =                    8".into(),
        "NAXIS   =                    2".into(),
        format!("NAXIS1  = {:>20}", 20),
        format!("NAXIS2  = {rows:>20}"),
        "PCOUNT  =                    0".into(),
        "GCOUNT  =                    1".into(),
        format!("TFIELDS = {:>20}", columns.len()),
    ];
    for (i, (name, form)) in columns.iter().enumerate() {
        cards.push(format!("{:<8}= '{name}'", format!("TTYPE{}", i + 1)));
        cards.push(format!("{:<8}= '1{form}'", format!("TFORM{}", i + 1)));
    }
    bytes.extend(header(&cards));
    bytes.extend(pad(data, 0));
    Star::new(
        tic,
        sector,
        &format!("tess2020001000000-s{sector:04}-{tic:016}-0999-s_lc.fits"),
        bytes,
    )
}

/// A real light curve from the optional data folder (`E2E_DATA_DIR`), if
/// the folder has the star in that sector.
pub fn real_star(tic: u64, sector: u16) -> Option<Star> {
    let dir = env().data_dir.as_ref()?.join(tic.to_string());
    let wanted = format!("-s{sector:04}-{tic:016}-");
    let name = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n.contains(&wanted) && n.ends_with("-s_lc.fits"))?;
    let bytes = std::fs::read(env().data_dir.as_ref()?.join(tic.to_string()).join(&name)).ok()?;
    Some(Star::new(tic, sector, &name, bytes))
}

/// Up to `limit` real light curves from the optional data folder
/// (`E2E_DATA_DIR`): the first file of each star folder, in the order of
/// the folder names. Empty without the folder.
pub fn real_stars(limit: usize) -> Vec<Star> {
    let Some(dir) = env().data_dir.as_ref() else {
        return Vec::new();
    };
    let mut tics: Vec<u64> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().to_str()?.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    tics.sort_unstable();
    let mut stars = Vec::new();
    for tic in tics {
        if stars.len() >= limit {
            break;
        }
        let mut names: Vec<String> = std::fs::read_dir(dir.join(tic.to_string()))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.ends_with("-s_lc.fits"))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        // `tess<date>-s<sector>-<tic>-<n>-s_lc.fits`
        let sector = names
            .first()
            .and_then(|n| n.split('-').nth(1)?.strip_prefix('s')?.parse::<u16>().ok());
        if let Some(sector) = sector {
            stars.extend(real_star(tic, sector));
        }
    }
    stars
}

// ---------------------------------------------------------------------------
// The site

/// How the site is started.
#[derive(Clone)]
pub struct SiteSettings {
    /// `NATURAE_COMPUTE=on`, or the variable left out.
    pub compute: bool,
    /// `NATURAE_COMPUTE_VERIFIERS`.
    pub verifiers: Vec<Uuid>,
    /// `NATURAE_COMPUTE_ACCOUNTS`, when the test is closed.
    pub allowed: Option<Vec<Uuid>>,
}

/// The site's server as a child process, with its own log file.
pub struct Site {
    child: Option<Child>,
    pub port: u16,
    log: PathBuf,
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .expect("a free port")
        .port()
}

fn tail(path: &Path, lines: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

impl Site {
    /// Starts the server and waits until it answers (and, with compute on,
    /// until its database is migrated).
    fn start(dir: &Path, public: &str, token_key: &str, settings: &SiteSettings) -> Self {
        static STARTS: AtomicU64 = AtomicU64::new(0);
        let e = env();
        let port = free_port();
        let log = dir.join(format!(
            "site-{}.log",
            STARTS.fetch_add(1, Ordering::Relaxed)
        ));
        let out = std::fs::File::create(&log).expect("creating the site's log");
        let err = out.try_clone().expect("the site's log");
        let list = |ids: &[Uuid]| {
            ids.iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
                .join(",")
        };
        let mut command = Command::new(&e.site_bin);
        command
            .arg("serve")
            .current_dir(dir)
            .env_clear()
            .env("PATH", std::env::var("PATH").unwrap_or_default())
            .env("HOME", dir.join("home"))
            .env("RUST_LOG", "info")
            .env("PORT", port.to_string())
            .env("NATURAE_PUBLIC_URL", public.trim_end_matches('/'))
            .env("NATURAE_DATABASE_URL", &e.database_url)
            .env("NATURAE_TOKEN_KEY", token_key)
            // Sign-in is never used: the pair only has to be complete.
            .env("NATURAE_OAUTH_CLIENT_ID", "e2e-not-a-client")
            .env("NATURAE_OAUTH_CLIENT_SECRET", "e2e-not-a-secret")
            // Dev mode: the content folder as it is, no git, no GitHub, no arXiv.
            .env("NATURAE_CONTENT_REPO", "")
            .env("NATURAE_CONTENT_DIR", dir.join("content"))
            .env("NATURAE_PAPERS_DIR", dir.join("papers"))
            .env("NATURAE_ARXIV_URL", "")
            .env("NATURAE_ASSETS_DIR", e.site_dir.join("assets"))
            .stdin(Stdio::null())
            .stdout(out)
            .stderr(err);
        if settings.compute {
            command
                .env("NATURAE_COMPUTE", "on")
                .env("NATURAE_COMPUTE_VERIFIERS", list(&settings.verifiers));
            if let Some(allowed) = &settings.allowed {
                command.env("NATURAE_COMPUTE_ACCOUNTS", list(allowed));
            }
        }
        let child = command.spawn().expect("starting the site");
        register(&child);
        let mut site = Self {
            child: Some(child),
            port,
            log,
        };
        site.wait_ready(settings.compute);
        site
    }

    fn wait_ready(&mut self, compute: bool) {
        let end = Instant::now() + SITE_START_TIMEOUT;
        let base = format!("http://127.0.0.1:{}", self.port);
        let status = |path: &str| {
            agent()
                .get(&format!("{base}{path}"))
                .call()
                .ok()
                .map(|r| r.status().as_u16())
        };
        // The compute routes are there when a request without its protocol
        // header is told to upgrade. The public counts are not asked: the
        // site keeps them for a minute, and the scenario wants its own.
        let mounted = || status("/api/v1/compute/me") == Some(426);
        loop {
            let exited = self
                .child
                .as_mut()
                .and_then(|c| c.try_wait().expect("waiting for the site"));
            if let Some(status) = exited {
                panic!(
                    "the site ended at start ({status}):\n{}",
                    tail(&self.log, 60)
                );
            }
            if status("/healthz") == Some(200) && (!compute || mounted()) && migrated() {
                return;
            }
            assert!(
                Instant::now() < end,
                "the site did not answer in time:\n{}",
                tail(&self.log, 60)
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// SIGTERM, as a deploy stops it; SIGKILL if it does not go.
    fn stop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        signal(&child, libc::SIGTERM);
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
                _ => {
                    signal(&child, libc::SIGKILL);
                    let _ = child.wait();
                    break;
                }
            }
        }
        unregister(child.id());
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.stop();
        if std::thread::panicking() {
            eprintln!(
                "[e2e] the site's last lines ({}):\n{}",
                self.log.display(),
                tail(&self.log, 40)
            );
        }
    }
}

// ---------------------------------------------------------------------------
// One scenario's world

/// A linked computer: its token in a file of its own and its own state
/// directory.
pub struct Computer {
    pub id: Uuid,
    pub account: Uuid,
    pub token: String,
    pub token_file: PathBuf,
    pub state_dir: PathBuf,
    pub verifier: bool,
}

impl Computer {
    /// The parsed `state.json`, if there is one.
    pub fn state(&self) -> Option<serde_json::Value> {
        let text = std::fs::read_to_string(self.state_dir.join("state.json")).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// The stage of the only held assignment, if exactly one is held.
    pub fn stage(&self) -> Option<String> {
        let state = self.state()?;
        let entries = state["entries"].as_array()?;
        match entries.as_slice() {
            [entry] => entry["stage"].as_str().map(str::to_string),
            _ => None,
        }
    }

    /// The id of the only held assignment.
    pub fn held(&self) -> Option<String> {
        let state = self.state()?;
        let entries = state["entries"].as_array()?;
        match entries.as_slice() {
            [entry] => entry["task"]["id"].as_str().map(str::to_string),
            _ => None,
        }
    }

    /// Names in `results/`.
    pub fn results(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.state_dir.join("results"))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

/// Writes `token` as the token file of a connection (`volunteer` or
/// `verifier` on the first line), private as the program requires.
pub fn write_token_file(path: &Path, verifier: bool, token: &str) {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .expect("creating a token file");
    let slot = if verifier { "verifier" } else { "volunteer" };
    writeln!(file, "{slot}\n{token}").expect("writing a token file");
}

/// Everything one scenario runs against: a clean database, a site with
/// compute on behind a relay, a bucket, and one account on the verifier
/// list. Scenarios run one at a time.
pub struct World {
    pub dir: PathBuf,
    pub bucket: Bucket,
    pub relay: Relay,
    site: Option<Site>,
    token_key: String,
    settings: SiteSettings,
    pub verifier_account: Uuid,
    next_computer: std::cell::Cell<u32>,
    _serial: MutexGuard<'static, ()>,
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("creating a folder");
    for entry in std::fs::read_dir(from).expect("reading the content fixture") {
        let path = entry.expect("a folder entry").path();
        let target = to.join(path.file_name().expect("a name"));
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            std::fs::copy(&path, &target).expect("copying the content fixture");
        }
    }
}

impl World {
    /// A world for the scenario `name`, open to every account.
    pub fn start(name: &str) -> Self {
        Self::start_with(name, |_| None)
    }

    /// The same; `allowed` may close the test to a list of accounts (it is
    /// given the verifier account).
    pub fn start_with(name: &str, allowed: impl Fn(Uuid) -> Option<Vec<Uuid>>) -> Self {
        Self::start_on(name, env().content_dir.as_deref(), allowed)
    }

    /// The same, with the wiki the site serves: `content`, or the site's
    /// own small test fixture.
    pub fn start_on(
        name: &str,
        content: Option<&Path>,
        allowed: impl Fn(Uuid) -> Option<Vec<Uuid>>,
    ) -> Self {
        let serial = serial();
        note(&format!("scenario {name}"));
        let e = env();
        let dir = e.tmp.join(name);
        assert!(!dir.exists(), "{} is left from another run", dir.display());
        for sub in ["home", "papers"] {
            std::fs::create_dir_all(dir.join(sub)).expect("creating the scenario's folder");
        }
        // The wiki the site serves: the folder asked for, or the site's own
        // small content fixture. Copied, so the source is only read.
        let fixture = e.site_dir.join("tests/fixtures/good");
        copy_tree(content.unwrap_or(&fixture), &dir.join("content"));
        let verifier_account = new_uuid();
        let settings = SiteSettings {
            compute: true,
            verifiers: vec![verifier_account],
            allowed: allowed(verifier_account),
        };
        let relay = Relay::start();
        // A key of this scenario only, never a real one.
        let token_key = hex(&random_bytes(32));
        let site = Site::start(&dir, &relay.base(), &token_key, &settings);
        relay.point_at(site.port);
        // The site has migrated the database by now: start from nothing.
        sql(
            "truncate compute_candidates, compute_assignments, compute_tasks, \
             compute_campaigns, compute_links, compute_devices, accounts cascade",
        );
        let world = Self {
            dir,
            bucket: Bucket::start(),
            relay,
            site: Some(site),
            token_key,
            settings,
            verifier_account,
            next_computer: std::cell::Cell::new(0),
            _serial: serial,
        };
        world.insert_account(verifier_account);
        world
    }

    /// The address the program is given for the site (the relay's).
    pub fn server(&self) -> String {
        self.relay.base()
    }

    /// `path` on the site, through the relay.
    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.relay.base(), path.trim_start_matches('/'))
    }

    /// The port the site itself listens on (behind the relay).
    pub fn site_port(&self) -> u16 {
        self.site.as_ref().expect("a running site").port
    }

    /// Stops the site and starts it again with compute on or off, on a new
    /// port behind the same relay. Its memory (rate counters, cached counts)
    /// is gone, its database is not.
    pub fn restart_site(&mut self, compute: bool) {
        note(&format!(
            "restarting the site with compute {}",
            if compute { "on" } else { "off" }
        ));
        drop(self.site.take());
        self.settings.compute = compute;
        let site = Site::start(
            &self.dir,
            &self.relay.base(),
            &self.token_key,
            &self.settings,
        );
        self.relay.point_at(site.port);
        self.site = Some(site);
    }

    fn insert_account(&self, id: Uuid) {
        sql(&format!(
            "insert into accounts (id, created_at, last_seen_at) values ('{id}', now(), now())"
        ));
    }

    /// A new reader account, made by SQL (sign-in needs a provider).
    pub fn account(&self) -> Uuid {
        let id = new_uuid();
        self.insert_account(id);
        id
    }

    /// Paths for a computer that is not linked yet.
    pub fn computer_paths(&self) -> (PathBuf, PathBuf) {
        let n = self.next_computer.get();
        self.next_computer.set(n + 1);
        (
            self.dir.join(format!("token-{n}")),
            self.dir.join(format!("state-{n}")),
        )
    }

    /// A computer of `account` linked by SQL, as the site's own tests do:
    /// only the SHA-256 of its token is stored.
    pub fn computer(&self, account: Uuid, verifier: bool) -> Computer {
        let (token_file, state_dir) = self.computer_paths();
        let (id, token) = (new_uuid(), new_token());
        sql(&format!(
            "insert into compute_devices (id, account_id, token_hash, label, scope, platform, \
             client, engine, created_at, last_used_at) values ('{id}', '{account}', \
             decode('{}', 'hex'), 'e2e computer', '{}', 'e2e', 'e2e', '{}', now(), now())",
            sha256_hex(token.as_bytes()),
            if verifier { "verifier" } else { "volunteer" },
            transit_core::ALGORITHM
        ));
        write_token_file(&token_file, verifier, &token);
        Computer {
            id,
            account,
            token,
            token_file,
            state_dir,
            verifier,
        }
    }

    /// A volunteer computer on a new account.
    pub fn volunteer(&self) -> Computer {
        self.computer(self.account(), false)
    }

    /// A verifier computer of the listed verifier account.
    pub fn verifier(&self) -> Computer {
        self.computer(self.verifier_account, true)
    }

    /// The program built for the harness, pointed at this world's site and
    /// bucket, with a home of its own and no proxy.
    pub fn program(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_naturae-transits"));
        for name in [
            "ALL_PROXY",
            "all_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
            "NO_PROXY",
            "no_proxy",
            "NATURAE_SERVER",
            "NATURAE_BUCKET",
            "HOSTNAME",
        ] {
            command.env_remove(name);
        }
        command
            .env("HOME", self.dir.join("home"))
            .arg("--server")
            .arg(self.server())
            .arg("--bucket")
            .arg(self.bucket.base())
            // While computing is off, `work` asks again after a second or
            // two, not after minutes.
            .arg("--pause-seconds")
            .arg("1");
        command
    }

    /// `work` for `computer`, with `extra` arguments.
    pub fn work(&self, computer: &Computer, extra: &[&str]) -> Command {
        let mut command = self.program();
        command
            .arg("work")
            .arg("--token-file")
            .arg(&computer.token_file)
            .arg("--state-dir")
            .arg(&computer.state_dir)
            .args(extra);
        if computer.verifier {
            command.arg("--verifier");
        }
        command
    }

    /// The arguments that point the desktop app (built with its `e2e`
    /// feature) at this world as `computer`: the site, the bucket, the
    /// token file and the state folder. The app needs all four in that
    /// build, so it never falls back to the real site, keychain or folder.
    pub fn app_args(&self, computer: &Computer) -> Vec<String> {
        let path = |p: &Path| p.to_str().expect("a UTF-8 path").to_string();
        vec![
            "--server".into(),
            self.server(),
            "--bucket".into(),
            self.bucket.base(),
            "--token-file".into(),
            path(&computer.token_file),
            "--state-dir".into(),
            path(&computer.state_dir),
        ]
    }

    /// `command` (`status`, `unlink`) for `computer`'s connection.
    pub fn connection(&self, command: &str, computer: &Computer) -> Command {
        let mut program = self.program();
        program
            .arg(command)
            .arg("--token-file")
            .arg(&computer.token_file);
        if computer.verifier {
            program.arg("--verifier");
        }
        program
    }

    /// Builds a campaign of `stars` with the program (`campaign build`, from
    /// a star list) and uploads it with `verifier`'s token (`campaign
    /// upload`).
    pub fn upload_campaign(
        &self,
        verifier: &Computer,
        name: &str,
        stars: &[&Star],
        copies: u8,
        verify_permille: u16,
    ) {
        let title = format!("End-to-end {name}");
        self.upload_campaign_titled(verifier, name, &title, stars, copies, verify_permille);
    }

    /// The same, with the campaign's title chosen.
    pub fn upload_campaign_titled(
        &self,
        verifier: &Computer,
        name: &str,
        title: &str,
        stars: &[&Star],
        copies: u8,
        verify_permille: u16,
    ) {
        let list = self.dir.join(format!("{name}.csv"));
        let file = self.dir.join(format!("{name}.json"));
        let mut csv = String::from("tic,sector\n");
        for star in stars {
            csv.push_str(&format!("{},{}\n", star.tic, star.sector));
        }
        std::fs::write(&list, csv).expect("writing a star list");
        let mut build = self.program();
        build
            .args(["campaign", "build", "--name", name, "--title", title])
            .arg("--targets")
            .arg(&list)
            .arg("--copies")
            .arg(copies.to_string())
            .arg("--verify-permille")
            .arg(verify_permille.to_string())
            .arg("--out")
            .arg(&file);
        run(build).expect_code(0);
        self.upload_file(verifier, &file)
            .expect_code(0)
            .expect_stdout(&format!("Uploaded campaign {name}: {} tasks", stars.len()));
    }

    /// `campaign upload <file>` with `verifier`'s token.
    pub fn upload_file(&self, verifier: &Computer, file: &Path) -> Finished {
        let mut upload = self.program();
        upload
            .args(["campaign", "upload"])
            .arg(file)
            .arg("--token-file")
            .arg(&verifier.token_file);
        run(upload)
    }
}

// ---------------------------------------------------------------------------
// What the database says

/// One task as the site holds it.
#[derive(Debug, PartialEq)]
pub struct TaskRow {
    pub state: String,
    pub needed: u32,
    pub agreed: Option<String>,
    pub signals: Option<u32>,
    pub verified: bool,
}

pub fn task_row(campaign: &str, tic: u64) -> TaskRow {
    let rows = sql(&format!(
        "select t.state, t.needed, t.agreed_sha256, t.signals, t.verified \
         from compute_tasks t join compute_campaigns c on c.id = t.campaign_id \
         where c.name = '{campaign}' and t.tic = {tic}"
    ));
    assert_eq!(rows.len(), 1, "task {tic} of {campaign}: {rows:?}");
    let field = |i: usize| Some(rows[0][i].clone()).filter(|v| v != "<null>");
    TaskRow {
        state: rows[0][0].clone(),
        needed: rows[0][1].parse().expect("needed"),
        agreed: field(2),
        signals: field(3).map(|s| s.parse().expect("signals")),
        verified: rows[0][4] == "t",
    }
}

/// One copy as the site holds it.
#[derive(Debug, Clone)]
pub struct Copy {
    pub id: String,
    pub role: String,
    pub account: Option<String>,
    pub device: Option<String>,
    pub submitted: bool,
    pub released: bool,
    pub release_reason: Option<String>,
    pub digest: Option<String>,
    pub outcome: Option<String>,
    pub wall_seconds: Option<f64>,
}

/// The copies of a task, oldest claim first.
pub fn copies(campaign: &str, tic: u64) -> Vec<Copy> {
    sql(&format!(
        "select a.id, a.role, a.account_id, a.device_id, a.submitted_at is not null, \
                a.released_at is not null, a.release_reason, a.report_sha256, a.outcome, \
                a.wall_seconds \
         from compute_assignments a join compute_tasks t on t.id = a.task_id \
         join compute_campaigns c on c.id = t.campaign_id \
         where c.name = '{campaign}' and t.tic = {tic} order by a.claimed_at, a.id"
    ))
    .into_iter()
    .map(|row| {
        let field = |i: usize| Some(row[i].clone()).filter(|v| v != "<null>");
        Copy {
            id: row[0].clone(),
            role: row[1].clone(),
            account: field(2),
            device: field(3),
            submitted: row[4] == "t",
            released: row[5] == "t",
            release_reason: field(6),
            digest: field(7),
            outcome: field(8),
            wall_seconds: field(9).map(|w| w.parse().expect("wall seconds")),
        }
    })
    .collect()
}

/// Signals kept for review, every campaign.
pub fn candidates() -> u64 {
    sql_count("select count(*) from compute_candidates")
}
