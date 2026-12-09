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

mod client;
mod reqwest_client;

pub use client::BackendClient;
pub use reqwest_client::ReqwestHttpClient;

#[cfg(test)]
mod tests;
