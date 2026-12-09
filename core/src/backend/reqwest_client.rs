use super::*;

/// Реальный транспорт: reqwest с `redirect::Policy::none` (редиректы ведёт
/// `BackendClient`), стрим тела через `bytes_stream`.
pub struct ReqwestHttpClient {
    client: reqwest::Client,
}

impl ReqwestHttpClient {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { client }
    }
}

impl Default for ReqwestHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl HttpClient for ReqwestHttpClient {
    async fn execute_once(&self, req: HttpRequest) -> Result<HttpResponse> {
        use futures_util::StreamExt as _;

        let method = reqwest::Method::from_bytes(req.method.as_bytes()).map_err(|_| {
            DomainError::new(ErrorKind::InvalidInput, "http.bad_method", false)
        })?;
        let url = url::Url::parse(&req.url)
            .map_err(|_| DomainError::new(ErrorKind::InvalidInput, "net.invalid_url", false))?;
        let mut builder = self.client.request(method, url);
        for (name, value) in &req.headers {
            let header_name = reqwest::header::HeaderName::from_bytes(name.as_bytes()).map_err(
                |_| DomainError::new(ErrorKind::InvalidInput, "http.bad_header", false),
            )?;
            let header_value = reqwest::header::HeaderValue::from_str(value).map_err(|_| {
                DomainError::new(ErrorKind::InvalidInput, "http.bad_header", false)
            })?;
            builder = builder.header(header_name, header_value);
        }
        if let Some(body) = req.body {
            builder = builder.body(reqwest::Body::wrap_stream(body));
        }
        let resp = builder.send().await.map_err(|err| {
            if err.is_timeout() {
                DomainError::new(ErrorKind::NetworkTransient, "http.timeout", true)
            } else if err.is_connect() {
                DomainError::new(ErrorKind::NetworkTransient, "http.connect_failed", true)
            } else {
                DomainError::new(ErrorKind::NetworkTransient, "http.transport_error", true)
            }
        })?;
        let status = resp.status().as_u16();
        let headers: Vec<(String, String)> = resp
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.to_string(),
                    value.to_str().unwrap_or("").to_string(),
                )
            })
            .collect();
        let body_stream = resp.bytes_stream().map(|item| {
            item.map_err(|_| DomainError::new(ErrorKind::NetworkTransient, "http.stream_error", true))
        });
        Ok(HttpResponse {
            status,
            headers,
            body: Box::pin(body_stream),
        })
    }
}
