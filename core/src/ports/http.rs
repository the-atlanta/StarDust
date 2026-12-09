//! Порт HTTP: один hop без редиректов. Redirect/DNS/allowlist-политика
//! живёт в `backend.rs` (Task 2, инвариант И-12) поверх этого порта.

use std::pin::Pin;

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::Stream;

use crate::error::{DomainError, ErrorKind, Result};

pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes>> + Send>>;

pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<ByteStream>,
}

pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: ByteStream,
}

#[async_trait]
pub trait HttpClient: Send + Sync {
    async fn execute_once(&self, req: HttpRequest) -> Result<HttpResponse>;
}

/// Читает тело с потолком: как только накоплено больше `max_bytes` —
/// ошибка `http.body_too_large`, дальше поток не тянется.
pub async fn collect_limited(resp: HttpResponse, max_bytes: u64) -> Result<Vec<u8>> {
    use futures_util::StreamExt;
    let max = max_bytes as usize;
    let mut out: Vec<u8> = Vec::new();
    let mut body = resp.body;
    while let Some(chunk) = body.next().await {
        let chunk = chunk?;
        if out.len() + chunk.len() > max {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "http.body_too_large",
                false,
            ));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}
