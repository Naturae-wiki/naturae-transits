//! A tiny HTTP/1.1 responder on `127.0.0.1` for client tests.
//!
//! It serves fixed responses keyed by the request's path and query, answers
//! 404 to anything else, serves each connection on its own thread, closes
//! every connection after one response and records each request line it
//! saw (`"GET /path?query"`), and for tests that need more, each request's
//! headers and body. A route may hold a sequence of replies: the n-th request
//! gets the n-th reply and the last one repeats. The text `{base}` in a reply
//! body is replaced by the stub's own address (`http://127.0.0.1:<port>/`).

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// One canned response.
#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Send `Content-Length` (otherwise the body ends when the connection closes).
    pub length: bool,
    /// Send the body this many bytes at a time, pausing this long between.
    pub drip: Option<(usize, std::time::Duration)>,
}

impl Reply {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
            length: true,
            drip: None,
        }
    }

    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self::new(200, body)
    }

    pub fn redirect(location: &str) -> Self {
        let mut reply = Self::new(302, Vec::new());
        reply.headers.push(("Location".into(), location.into()));
        reply
    }

    pub fn without_length(mut self) -> Self {
        self.length = false;
        self
    }

    pub fn dripping(mut self, bytes: usize, pause: std::time::Duration) -> Self {
        self.drip = Some((bytes, pause));
        self
    }
}

/// One request as the stub saw it. Header names are lower-cased.
#[derive(Clone, Debug)]
pub struct Seen {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Seen {
    /// The first header called `name` (any case).
    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.as_str())
    }
}

type Routes = HashMap<String, Vec<Reply>>;
type Counts = Mutex<HashMap<String, usize>>;

/// A running stub; its thread lives until the test process ends.
pub struct Stub {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Stub {
    /// Starts serving `routes` (path and query → reply) on a free port.
    pub fn start(routes: HashMap<String, Reply>) -> Self {
        Self::start_sequences(routes.into_iter().map(|(k, v)| (k, vec![v])).collect())
    }

    /// Like [`Stub::start`], with a sequence of replies per route.
    pub fn start_sequences(routes: Routes) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = listener.local_addr().expect("stub address").port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let routes = Arc::new(routes);
        let counts: Arc<Counts> = Arc::new(Mutex::new(HashMap::new()));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (routes, log) = (Arc::clone(&routes), Arc::clone(&log));
                let counts = Arc::clone(&counts);
                std::thread::spawn(move || serve(stream, port, &routes, &counts, &log));
            }
        });
        Self { port, seen }
    }

    /// `http://127.0.0.1:<port>/`.
    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// The request lines seen so far, in order.
    pub fn seen(&self) -> Vec<String> {
        self.requests()
            .iter()
            .map(|r| format!("{} {}", r.method, r.target))
            .collect()
    }

    /// The requests seen so far, in order, with headers and bodies.
    pub fn requests(&self) -> Vec<Seen> {
        self.seen.lock().expect("stub log").clone()
    }
}

fn serve(stream: TcpStream, port: u16, routes: &Routes, counts: &Counts, seen: &Mutex<Vec<Seen>>) {
    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) if line == "\r\n" || line == "\n" => break,
            Ok(_) => {
                if let Some((name, value)) = line.split_once(':') {
                    headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
                }
            }
        }
    }
    let length = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .and_then(|(_, v)| v.parse::<u64>().ok())
        .unwrap_or(0)
        .min(64 << 20);
    let mut body = Vec::new();
    let _ = reader.by_ref().take(length).read_to_end(&mut body);
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    seen.lock().expect("stub log").push(Seen {
        method,
        target: target.clone(),
        headers,
        body,
    });
    let not_found = Reply::new(404, b"not found".to_vec());
    let reply = match routes.get(&target) {
        Some(list) if !list.is_empty() => {
            let mut counts = counts.lock().expect("stub counts");
            let n = counts.entry(target).or_insert(0);
            let reply = &list[(*n).min(list.len() - 1)];
            *n += 1;
            reply
        }
        _ => &not_found,
    };
    let own = format!("http://127.0.0.1:{port}/");
    let substituted;
    let reply = match std::str::from_utf8(&reply.body) {
        Ok(text) if text.contains("{base}") => {
            substituted = Reply {
                body: text.replace("{base}", &own).into_bytes(),
                ..reply.clone()
            };
            &substituted
        }
        _ => reply,
    };
    let mut head = format!("HTTP/1.1 {} Stub\r\nConnection: close\r\n", reply.status);
    if reply.length {
        head.push_str(&format!("Content-Length: {}\r\n", reply.body.len()));
    }
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let mut out = &stream;
    // The client may hang up early (size caps); that is not the stub's error.
    let _ = out.write_all(head.as_bytes());
    match reply.drip {
        None => {
            let _ = out.write_all(&reply.body);
        }
        Some((size, pause)) => {
            for piece in reply.body.chunks(size.max(1)) {
                if out.write_all(piece).and_then(|()| out.flush()).is_err() {
                    break;
                }
                std::thread::sleep(pause);
            }
        }
    }
    let _ = out.flush();
}
