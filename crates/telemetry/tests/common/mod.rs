#![allow(dead_code)]
//! Mock HTTP server helper for integration tests: accepts requests on a
//! loopback port, captures request line / headers / body, replies 200.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct CapturedRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl CapturedRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

pub struct MockServer {
    pub port: u16,
    rx: Receiver<CapturedRequest>,
    /// Every fully-read request, recorded BEFORE the server responds.
    /// Lets flush-ordering assertions be deterministic: a client-side
    /// flush can only return after this server's response, which is
    /// written after the record is pushed here.
    received_state: Arc<Mutex<Vec<CapturedRequest>>>,
}

impl MockServer {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        Self::from_listener(listener)
    }

    /// Bind a specific port, retrying briefly (used after a previous
    /// listener on the same port has been shut down).
    pub fn start_on(port: u16) -> Self {
        let mut last_err = None;
        for _ in 0..100 {
            match TcpListener::bind(("127.0.0.1", port)) {
                Ok(listener) => return Self::from_listener(listener),
                Err(err) => {
                    last_err = Some(err);
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
        panic!("bind mock server on port {port}: {last_err:?}");
    }

    fn from_listener(listener: TcpListener) -> Self {
        let port = listener.local_addr().expect("local addr").port();
        let (tx, rx) = channel();
        let received_state = Arc::new(Mutex::new(Vec::new()));
        let thread_state = received_state.clone();
        std::thread::spawn(move || {
            for _ in 0..64 {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if handle_connection(stream, &tx, &thread_state).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            rx,
            received_state,
        }
    }

    /// Snapshot of every request fully read so far (recorded before the
    /// corresponding response was written). Immediate, never waits.
    pub fn received(&self) -> Vec<CapturedRequest> {
        self.received_state.lock().unwrap().clone()
    }

    pub fn wait_for(&self, timeout: Duration) -> CapturedRequest {
        match self.rx.recv_timeout(timeout) {
            Ok(req) => req,
            Err(RecvTimeoutError::Timeout) => panic!("mock server got no request in {timeout:?}"),
            Err(RecvTimeoutError::Disconnected) => panic!("mock server channel disconnected"),
        }
    }

    /// Non-panicking receive: returns `None` if nothing arrives in time.
    pub fn poll_for(&self, timeout: Duration) -> Option<CapturedRequest> {
        self.rx.recv_timeout(timeout).ok()
    }

    /// Receive requests (discarding non-matching) until one's body
    /// contains `needle`, within the overall timeout budget.
    pub fn wait_for_body_contains(&self, needle: &str, timeout: Duration) -> CapturedRequest {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .unwrap_or(Duration::ZERO);
            assert!(
                !remaining.is_zero(),
                "mock server got no request containing {needle:?} in {timeout:?}"
            );
            match self.rx.recv_timeout(remaining) {
                Ok(req) if req.body.contains(needle) => return req,
                Ok(_) => continue,
                Err(_) => panic!("mock server got no request containing {needle:?} in {timeout:?}"),
            }
        }
    }
}

fn handle_connection(
    mut stream: TcpStream,
    tx: &std::sync::mpsc::Sender<CapturedRequest>,
    received_state: &Arc<Mutex<Vec<CapturedRequest>>>,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let header_end = loop {
        if let Some(pos) = find(&buf, b"\r\n\r\n") {
            break pos;
        }
        let n = stream.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or_default().to_string();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let mut body: Vec<u8> = buf[header_end + 4..].to_vec();
    let header_get = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
    };
    if let Some(te) = header_get("transfer-encoding") {
        if te.to_ascii_lowercase().contains("chunked") {
            body = read_chunked(&mut stream, body)?;
        }
    } else if let Some(len) = header_get("content-length").and_then(|v| v.parse::<usize>().ok()) {
        while body.len() < len {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        body.truncate(len);
    }
    let captured = CapturedRequest {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    };
    // Record BEFORE responding: any client flush that returns only after
    // this response is guaranteed to observe the request already present
    // in `received_state` (push happens-before write happens-before the
    // client's flush return) — no polling needed to prove ordering.
    received_state.lock().unwrap().push(captured.clone());
    let _ = tx.send(captured);
    stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")?;
    stream.flush()?;
    Ok(())
}

fn read_chunked(stream: &mut TcpStream, mut buf: Vec<u8>) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let size_end = match find(&buf, b"\r\n") {
            Some(pos) => pos,
            None => {
                let n = stream.read(&mut chunk)?;
                if n == 0 {
                    return Ok(out);
                }
                buf.extend_from_slice(&chunk[..n]);
                continue;
            }
        };
        let size_str = String::from_utf8_lossy(&buf[..size_end]).into_owned();
        let size = usize::from_str_radix(size_str.trim(), 16).unwrap_or(0);
        buf.drain(..size_end + 2);
        if size == 0 {
            return Ok(out);
        }
        while buf.len() < size + 2 {
            let n = stream.read(&mut chunk)?;
            if n == 0 {
                return Ok(out);
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        out.extend_from_slice(&buf[..size]);
        buf.drain(..size + 2);
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
