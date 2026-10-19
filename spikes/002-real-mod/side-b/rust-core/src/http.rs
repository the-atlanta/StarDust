//! Минимальный HTTP/1.1 POST по http:// (mock локальный, TLS не нужен).
//! Таймауты как у стороны A: 10 секунд.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub fn post_json(url: &str, bearer_token: &str, body: &str, timeout: Duration) -> Result<u16, String> {
    let (host, port, path) = parse_http_url(url)?;
    let addr = format!("{host}:{port}");
    let mut stream = TcpStream::connect(&addr).map_err(|e| format!("connect {addr}: {e}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| format!("set_read_timeout: {e}"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| format!("set_write_timeout: {e}"))?;

    let mut req = String::with_capacity(body.len() + 256);
    req.push_str("POST ");
    req.push_str(&path);
    req.push_str(" HTTP/1.1\r\nHost: ");
    req.push_str(&addr);
    req.push_str("\r\nContent-Type: application/json\r\nContent-Length: ");
    req.push_str(&body.len().to_string());
    if !bearer_token.is_empty() {
        req.push_str("\r\nAuthorization: Bearer ");
        req.push_str(bearer_token);
    }
    req.push_str("\r\nConnection: close\r\n\r\n");
    req.push_str(body);

    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write: {e}"))?;

    let mut resp = Vec::new();
    stream
        .read_to_end(&mut resp)
        .map_err(|e| format!("read: {e}"))?;
    let head = String::from_utf8_lossy(&resp);
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    Ok(status)
}

/// "http://host[:port]/path" → (host, port, path). Только http://.
fn parse_http_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("unsupported scheme (только http://): {url}"))?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rfind(':') {
        Some(i) => {
            let p: u16 = authority[i + 1..]
                .parse()
                .map_err(|_| format!("bad port in {url}"))?;
            (&authority[..i], p)
        }
        None => (authority, 80),
    };
    Ok((host.to_string(), port, path.to_string()))
}
