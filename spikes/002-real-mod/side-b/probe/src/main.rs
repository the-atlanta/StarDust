//! Микро-проба rcj: работают ли std::net (HTTP POST), std::thread, Mutex.
//! Запускается как standalone binary под cargo jvm run до интеграции в мод.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::Instant;

static COUNTER: Mutex<u64> = Mutex::new(0);

fn http_post(host: &str, port: u16, path: &str, body: &str) -> Result<u16, String> {
    let started = Instant::now();
    let mut stream = TcpStream::connect((host, port)).map_err(|e| format!("connect: {e}"))?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
        .map_err(|e| format!("set_read_timeout: {e}"))?;
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    let mut resp = String::new();
    stream
        .read_to_string(&mut resp)
        .map_err(|e| format!("read: {e}"))?;
    let status = resp
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    println!("http_post done in {:?}, status={}", started.elapsed(), status);
    Ok(status)
}

fn main() {
    // 1. Mutex
    {
        let mut g = COUNTER.lock().unwrap();
        *g += 41;
    }
    println!("mutex counter = {}", *COUNTER.lock().unwrap());

    // 2. Thread spawn + join
    let h = std::thread::spawn(|| {
        let mut g = COUNTER.lock().unwrap();
        *g += 1;
        *g
    });
    let v = h.join().expect("thread join");
    println!("thread returned = {v}");

    // 3. HTTP POST к локальному mock (порт из аргумента)
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(18099);
    match http_post("127.0.0.1", port, "/api/server/telemetry", "{\"players\":[\"Steve\"],\"tps\":20.0,\"mspt\":1.5}") {
        Ok(code) => println!("HTTP_OK status={code}"),
        Err(e) => println!("HTTP_FAIL {e}"),
    }
    println!("PROBE_DONE");
}
