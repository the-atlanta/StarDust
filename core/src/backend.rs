//! Единственный HTTP-клиент ядра к серверам (И-12): redirect/DNS/allowlist
//! политика поверх порта `HttpClient` (один hop без редиректов).
//!
//! Порядок проверок на каждом hop: резолв хоста → запрет private-адресов
//! после резолва → валидация URL (scheme/host allowlist) → запрос.
//! Private-проверка до scheme-политики — чтобы редирект на
//! `http://169.254.169.254` диагностировался как `net.private_address`.

use std::net::IpAddr;
use std::sync::Arc;

use async_trait::async_trait;

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::http::{collect_limited, HttpClient, HttpRequest, HttpResponse};

#[derive(Debug, Clone)]
pub struct AllowlistPolicy {
    pub allowed_hosts: Vec<String>,
    pub allow_private_dev: bool,
}

fn invalid_url() -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, "net.invalid_url", false)
}

fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(ip) => ip.is_loopback(),
        Err(_) => false,
    }
}

impl AllowlistPolicy {
    pub fn with_extra_hosts(&self, hosts: &[String]) -> Self {
        let mut allowed_hosts = self.allowed_hosts.clone();
        allowed_hosts.extend(hosts.iter().cloned());
        Self {
            allowed_hosts,
            allow_private_dev: self.allow_private_dev,
        }
    }

    pub fn validate_url(&self, url: &str) -> Result<url::Url> {
        let parsed = url::Url::parse(url).map_err(|_| invalid_url())?;
        let host = parsed.host_str().ok_or_else(invalid_url)?.to_string();
        let loopback = is_loopback_host(&host);
        match parsed.scheme() {
            "https" => {}
            "http" if self.allow_private_dev && loopback => return Ok(parsed),
            _ => return Err(invalid_url()),
        }
        let host_lower = host.to_lowercase();
        let allowed = self.allowed_hosts.iter().any(|entry| {
            let entry = entry.to_lowercase();
            host_lower == entry || host_lower.ends_with(&format!(".{entry}"))
        });
        if !allowed {
            return Err(DomainError::new(
                ErrorKind::InvalidInput,
                "net.host_not_allowed",
                false,
            ));
        }
        Ok(parsed)
    }
}

#[async_trait]
pub trait DnsResolver: Send + Sync {
    async fn resolve(&self, host: &str) -> Result<Vec<IpAddr>>;
}

#[derive(Debug, Default)]
pub struct SystemDnsResolver;

#[async_trait]
impl DnsResolver for SystemDnsResolver {
    async fn resolve(&self, host: &str) -> Result<Vec<IpAddr>> {
        let addrs = tokio::net::lookup_host((host, 0))
            .await
            .map_err(|_| DomainError::new(ErrorKind::NetworkTransient, "net.dns_failed", true))?;
        Ok(addrs.map(|addr| addr.ip()).collect())
    }
}

fn ip_is_private(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            // CGNAT 100.64.0.0/10 не всегда покрывается is_private по версиям.
            let cgnat = a == 100 && (64..=127).contains(&b);
            cgnat
                || v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_unspecified()
                || v4.is_broadcast()
        }
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            let unique_local = (first & 0xfe00) == 0xfc00;
            let link_local = (first & 0xffc0) == 0xfe80;
            unique_local || link_local || v6.is_loopback() || v6.is_multicast() || v6.is_unspecified()
        }
    }
}

pub async fn check_resolved_not_private(
    ips: &[IpAddr],
    allow_private_dev: bool,
) -> Result<()> {
    if allow_private_dev {
        return Ok(());
    }
    if ips.iter().any(ip_is_private) {
        return Err(DomainError::new(
            ErrorKind::NetworkPermanent,
            "net.private_address",
            false,
        ));
    }
    Ok(())
}

/// Классификация HTTP-статуса в доменную ошибку (общая для Backend и AuthApi).
pub fn classify_http_status(status: u16, headers: &[(String, String)]) -> DomainError {
    match status {
        401 => DomainError::new(ErrorKind::Unauthorized, "http.status_401", false),
        403 => DomainError::new(ErrorKind::PermissionDenied, "http.status_403", false),
        404 => DomainError::new(ErrorKind::NotFound, "http.status_404", false),
        429 => {
            let retry_after = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
                .map(|(_, value)| value.trim().to_string());
            let mut err = DomainError::new(ErrorKind::RateLimited, "http.status_429", true);
            if let Some(value) = retry_after {
                err.debug_ref = Some(value);
            }
            err
        }
        500..=599 => DomainError::new(ErrorKind::NetworkTransient, "http.status_5xx", true),
        400 | 422 => DomainError::new(ErrorKind::InvalidInput, "http.status_400", false),
        400..=499 => DomainError::new(ErrorKind::NetworkPermanent, "http.status_4xx", false),
        _ => DomainError::new(ErrorKind::NetworkPermanent, "http.status_unexpected", false),
    }
}

pub struct BackendClient {
    transport: Arc<dyn HttpClient>,
    policy: AllowlistPolicy,
    resolver: Arc<dyn DnsResolver>,
}

impl BackendClient {
    pub fn new(
        transport: Arc<dyn HttpClient>,
        policy: AllowlistPolicy,
        resolver: Arc<dyn DnsResolver>,
    ) -> Self {
        Self {
            transport,
            policy,
            resolver,
        }
    }

    pub fn policy(&self) -> &AllowlistPolicy {
        &self.policy
    }

    /// Клон с расширенным allowlist (Task 3b: `manifest.cdn_hosts`
    /// добавляются на каждую загрузку, базовая политика не мутируется).
    pub fn with_extra_hosts(&self, hosts: &[String]) -> Arc<Self> {
        Arc::new(Self::new(
            self.transport.clone(),
            self.policy.with_extra_hosts(hosts),
            self.resolver.clone(),
        ))
    }

    /// До 5 редиректов; на каждом hop — DNS-резолв, запрет private после
    /// резолва и валидация URL. 301/302/303 переводят запрос в GET без тела;
    /// тела стримятся одноразово, поэтому 307/308 после body-запроса тело
    /// не повторяют (метод сохраняется, тело пусто).
    pub async fn execute(&self, mut req: HttpRequest) -> Result<HttpResponse> {
        let mut redirects_done = 0usize;
        loop {
            let parsed = url::Url::parse(&req.url).map_err(|_| invalid_url())?;
            let host = parsed.host_str().ok_or_else(invalid_url)?.to_string();
            let ips = self.resolver.resolve(&host).await?;
            check_resolved_not_private(&ips, self.policy.allow_private_dev).await?;
            self.policy.validate_url(&req.url)?;

            let prev_method = req.method.clone();
            let prev_headers = req.headers.clone();
            let resp = self.transport.execute_once(req).await?;

            let is_redirect = matches!(resp.status, 301 | 302 | 303 | 307 | 308);
            if !is_redirect {
                return Ok(resp);
            }
            let location = resp
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value.clone());
            let Some(location) = location else {
                return Ok(resp);
            };
            if redirects_done >= 5 {
                return Err(DomainError::new(
                    ErrorKind::NetworkPermanent,
                    "net.too_many_redirects",
                    false,
                ));
            }
            redirects_done += 1;

            let new_url = parsed.join(&location).map_err(|_| {
                DomainError::new(ErrorKind::NetworkPermanent, "net.bad_redirect", false)
            })?;
            // При смене хоста чувствительные заголовки не утекают на чужой hop.
            let host_changed = new_url.host_str() != parsed.host_str();
            let headers = if host_changed {
                prev_headers
                    .into_iter()
                    .filter(|(name, _)| {
                        !name.eq_ignore_ascii_case("authorization")
                            && !name.eq_ignore_ascii_case("cookie")
                    })
                    .collect()
            } else {
                prev_headers
            };
            let method = if matches!(resp.status, 301 | 302 | 303) {
                "GET".to_string()
            } else {
                prev_method
            };
            req = HttpRequest {
                method,
                url: new_url.to_string(),
                headers,
                body: None,
            };
        }
    }

    pub async fn execute_json<T: serde::de::DeserializeOwned>(
        &self,
        req: HttpRequest,
        max_bytes: u64,
    ) -> Result<T> {
        let resp = self.execute(req).await?;
        let status = resp.status;
        let headers = resp.headers.clone();
        let bytes = collect_limited(resp, max_bytes).await?;
        if !(200..300).contains(&status) {
            return Err(classify_http_status(status, &headers));
        }
        serde_json::from_slice(&bytes).map_err(|_| {
            DomainError::new(ErrorKind::IntegrityMismatch, "http.bad_json", false)
        })
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::fake::{FakeDnsResolver, FakeHttpClient};
    use crate::ports::http::collect_limited;
    use std::net::IpAddr;

    fn expect_err<T>(result: Result<T>) -> DomainError {
        match result {
            Ok(_) => panic!("ожидалась ошибка, а не успешный ответ"),
            Err(err) => err,
        }
    }

    fn get(url: &str) -> HttpRequest {
        HttpRequest {
            method: "GET".to_string(),
            url: url.to_string(),
            headers: vec![],
            body: None,
        }
    }

    fn setup(dev: bool) -> (FakeHttpClient, BackendClient) {
        let fake = FakeHttpClient::new();
        let resolver = FakeDnsResolver::new();
        resolver.add("allowed.example", vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
        let backend = BackendClient::new(
            Arc::new(fake.clone()),
            AllowlistPolicy {
                allowed_hosts: vec!["allowed.example".to_string()],
                allow_private_dev: dev,
            },
            Arc::new(resolver),
        );
        (fake, backend)
    }

    #[tokio::test]
    async fn redirect_to_private_ip_is_blocked_at_hop() {
        let (fake, backend) = setup(false);
        fake.add_route(
            "GET",
            "https://allowed.example/start",
            302,
            vec![(
                "location".to_string(),
                "http://169.254.169.254/x".to_string(),
            )],
            vec![],
        );
        let err = expect_err(
            backend.execute(get("https://allowed.example/start")).await,
        );
        assert_eq!(err.kind, ErrorKind::NetworkPermanent);
        assert_eq!(err.code, "net.private_address");
        assert_eq!(
            fake.requests().len(),
            1,
            "второй запрос (на private IP) не должен уйти"
        );
    }

    #[tokio::test]
    async fn redirect_to_loopback_blocked_unless_dev_override() {
        // Без dev-override: loopback-редирект заблокирован на DNS-проверке.
        let (fake, backend) = setup(false);
        fake.add_route(
            "GET",
            "https://allowed.example/start",
            302,
            vec![(
                "location".to_string(),
                "https://127.0.0.1:8080/x".to_string(),
            )],
            vec![],
        );
        let err = expect_err(
            backend.execute(get("https://allowed.example/start")).await,
        );
        assert_eq!(err.code, "net.private_address");
        assert_eq!(fake.requests().len(), 1);

        // С dev-override: тот же редирект доходит до 200.
        let (fake, backend) = setup(true);
        fake.add_route(
            "GET",
            "https://allowed.example/start",
            302,
            vec![(
                "location".to_string(),
                "http://127.0.0.1:8080/x".to_string(),
            )],
            vec![],
        );
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/x",
            200,
            vec![],
            vec![b"ok".to_vec()],
        );
        let resp = backend
            .execute(get("https://allowed.example/start"))
            .await
            .unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(fake.requests().len(), 2);
    }

    #[tokio::test]
    async fn redirect_chain_over_5_hops_is_permanent_error() {
        let (fake, backend) = setup(false);
        fake.add_route(
            "GET",
            "https://allowed.example/loop",
            302,
            vec![(
                "location".to_string(),
                "https://allowed.example/loop".to_string(),
            )],
            vec![],
        );
        let err = expect_err(
            backend.execute(get("https://allowed.example/loop")).await,
        );
        assert_eq!(err.kind, ErrorKind::NetworkPermanent);
        assert_eq!(err.code, "net.too_many_redirects");
        assert_eq!(fake.requests().len(), 6, "начальный запрос + 5 редиректов");
    }

    #[tokio::test]
    async fn http_url_rejected_outside_dev() {
        let (_fake, backend) = setup(false);
        let err = expect_err(backend.execute(get("http://allowed.example/x")).await);
        assert_eq!(err.kind, ErrorKind::InvalidInput);
        assert_eq!(err.code, "net.invalid_url");
    }

    #[tokio::test]
    async fn body_over_limit_aborts_stream() {
        let (fake, backend) = setup(false);
        let chunks: Vec<Vec<u8>> = (0..10).map(|_| vec![b'x'; 100]).collect();
        fake.add_route("GET", "https://allowed.example/big", 200, vec![], chunks);
        let resp = backend
            .execute(get("https://allowed.example/big"))
            .await
            .unwrap();
        let err = collect_limited(resp, 250).await.unwrap_err();
        assert_eq!(err.code, "http.body_too_large");
        assert_eq!(fake.chunks_read(), 3, "чтение должно остановиться на 3-м чанке");
    }
}
