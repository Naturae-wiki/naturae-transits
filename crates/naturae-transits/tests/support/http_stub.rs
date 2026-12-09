//! A tiny HTTP/1.1 responder on `127.0.0.1` for client tests.
//!
//! It serves fixed responses keyed by the request's path and query, answers
//! 404 to anything else, serves each connection on its own thread, closes
//! every connection after one response and records each request line it
//! saw (`"GET /path?query"`).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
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

/// A running stub; its thread lives until the test process ends.
pub struct Stub {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Stub {
    /// Starts serving `routes` (path and query → reply) on a free port.
    pub fn start(routes: HashMap<String, Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = listener.local_addr().expect("stub address").port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let routes = Arc::new(routes);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (routes, log) = (Arc::clone(&routes), Arc::clone(&log));
                std::thread::spawn(move || serve(stream, &routes, &log));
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
        self.seen.lock().expect("stub log").clone()
    }
}

fn serve(stream: TcpStream, routes: &HashMap<String, Reply>, seen: &Mutex<Vec<String>>) {
    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() {
        return;
    }
    // Skip the headers; requests in these tests carry no body.
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) if line == "\r\n" || line == "\n" => break,
            Ok(_) => {}
        }
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    seen.lock()
        .expect("stub log")
        .push(format!("{method} {target}"));
    let not_found = Reply::new(404, b"not found".to_vec());
    let reply = routes.get(target).unwrap_or(&not_found);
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
