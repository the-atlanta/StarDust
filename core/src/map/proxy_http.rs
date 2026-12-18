//! Минимальный HTTP/1.1 reverse-proxy поверх loopback-сокета:
//! `GET|HEAD /map/**` → апстрим из кэша `MapProxy` (только путь, без
//! хоста от клиента). Тело стримится chunked; hop-by-hop заголовки и
//! куки/авторизация клиента на апстрим не уходят.

use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{normalize_map_path, MapProxy};
use crate::ports::http::HttpRequest;

const MAX_HEAD_BYTES: usize = 16 * 1024;
const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(30);
const FORWARD_REQUEST_HEADERS: [&str; 5] = [
    "accept",
    "accept-language",
    "if-none-match",
    "if-modified-since",
    "user-agent",
];
const FORWARD_RESPONSE_HEADERS: [&str; 6] = [
    "content-type",
    "cache-control",
    "etag",
    "last-modified",
    "expires",
    "vary",
];

pub async fn serve(listener: tokio::net::TcpListener, proxy: Arc<MapProxy>) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let proxy = proxy.clone();
                tokio::spawn(async move {
                    let _ = handle(stream, proxy).await;
                });
            }
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}

struct RequestHead {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
}

async fn read_head(stream: &mut tokio::net::TcpStream) -> Option<RequestHead> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        if buf.iter().copied().map_windows(|w: &[u8; 4]| *w == *b"\r\n\r\n").any(|hit| hit) {
            break;
        }
        if buf.len() >= MAX_HEAD_BYTES {
            return None;
        }
        match tokio::time::timeout(HEAD_TIMEOUT, stream.read(&mut chunk)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return None,
            Ok(Ok(n)) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines = text.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    Some(RequestHead { method, target, headers })
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        _ => "Upstream",
    }
}

async fn respond_text(stream: &mut tokio::net::TcpStream, status: u16, body: &'static str) {
    let head = format!(
        "HTTP/1.1 {status} {}\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\ncache-control: no-store\r\nconnection: close\r\n\r\n",
        reason_phrase(status),
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body.as_bytes()).await;
    let _ = stream.flush().await;
}

async fn handle(mut stream: tokio::net::TcpStream, proxy: Arc<MapProxy>) {
    let Some(head) = read_head(&mut stream).await else {
        return;
    };
    let is_head = match head.method.as_str() {
        "GET" => false,
        "HEAD" => true,
        _ => {
            respond_text(&mut stream, 405, "method not allowed\n").await;
            return;
        }
    };
    let (path, query) = match head.target.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head.target.as_str(), None),
    };
    let remainder = if path == "/map" {
        ""
    } else if let Some(rest) = path.strip_prefix("/map/") {
        // strip_prefix съел "/map/" — восстанавливаем ведущий слэш.
        return handle_remainder(&mut stream, &proxy, &format!("/{rest}"), query, is_head, &head.headers).await;
    } else {
        respond_text(&mut stream, 404, "not found\n").await;
        return;
    };
    handle_remainder(&mut stream, &proxy, remainder, query, is_head, &head.headers).await;
}

async fn handle_remainder(
    stream: &mut tokio::net::TcpStream,
    proxy: &MapProxy,
    remainder: &str,
    query: Option<&str>,
    is_head: bool,
    client_headers: &[(String, String)],
) {
    let remainder = match normalize_map_path(remainder) {
        Ok(path) => path,
        Err(()) => {
            respond_text(stream, 400, "bad path\n").await;
            return;
        }
    };
    let Some(base) = proxy.upstream().await else {
        respond_text(stream, 502, "map disabled\n").await;
        return;
    };
    let mut url = format!("{base}{remainder}");
    if let Some(query) = query {
        url.push('?');
        url.push_str(query);
    }
    let host = match url::Url::parse(&base).ok().and_then(|u| u.host_str().map(str::to_string)) {
        Some(host) => host,
        None => {
            respond_text(stream, 502, "bad upstream\n").await;
            return;
        }
    };
    let backend = proxy.backend_for(&host);
    let req_headers: Vec<(String, String)> = client_headers
        .iter()
        .filter(|(name, _)| FORWARD_REQUEST_HEADERS.contains(&name.as_str()))
        .cloned()
        .collect();
    let request = HttpRequest {
        method: if is_head { "HEAD".to_string() } else { "GET".to_string() },
        url,
        headers: req_headers,
        body: None,
    };
    let mut response = match tokio::time::timeout(UPSTREAM_TIMEOUT, backend.execute(request)).await {
        Ok(Ok(response)) => response,
        _ => {
            respond_text(stream, 502, "bad gateway\n").await;
            return;
        }
    };
    let status = response.status;
    let mut head_out = format!("HTTP/1.1 {status} {}\r\n", reason_phrase(status));
    for (name, value) in &response.headers {
        let lower = name.to_ascii_lowercase();
        if FORWARD_RESPONSE_HEADERS.contains(&lower.as_str()) {
            head_out.push_str(&format!("{lower}: {value}\r\n"));
        } else if is_head && lower == "content-length" {
            head_out.push_str(&format!("content-length: {value}\r\n"));
        }
    }
    if is_head {
        head_out.push_str("connection: close\r\n\r\n");
        let _ = stream.write_all(head_out.as_bytes()).await;
        let _ = stream.flush().await;
        return;
    }
    head_out.push_str("transfer-encoding: chunked\r\nconnection: close\r\n\r\n");
    if stream.write_all(head_out.as_bytes()).await.is_err() {
        return;
    }
    while let Some(chunk) = response.body.next().await {
        let Ok(chunk) = chunk else { break };
        if chunk.is_empty() {
            continue;
        }
        let size_line = format!("{:x}\r\n", chunk.len());
        if stream.write_all(size_line.as_bytes()).await.is_err()
            || stream.write_all(&chunk).await.is_err()
            || stream.write_all(b"\r\n").await.is_err()
        {
            return;
        }
    }
    let _ = stream.write_all(b"0\r\n\r\n").await;
    let _ = stream.flush().await;
}
