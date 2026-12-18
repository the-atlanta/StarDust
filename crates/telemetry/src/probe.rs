//! Backend health probes and the Auto-mode probe/re-selection thread.

use std::sync::Arc;
#[cfg(any(feature = "hyperdx", feature = "rustrak"))]
use std::time::Duration;

use crate::manager::Inner;
use crate::queue::lock;
use crate::{next_backend, ActiveBackend, BackendKind, TelemetryConfig};

pub(crate) fn probe_hyperdx(config: &TelemetryConfig) -> bool {
    #[cfg(feature = "hyperdx")]
    {
        match (&config.hyperdx_endpoint, &config.hyperdx_api_key) {
            (Some(endpoint), Some(_)) => hyperdx_alive(endpoint, config.healthcheck_timeout),
            _ => false,
        }
    }
    #[cfg(not(feature = "hyperdx"))]
    {
        let _ = config;
        false
    }
}

pub(crate) fn probe_rustrak(config: &TelemetryConfig) -> bool {
    #[cfg(feature = "rustrak")]
    {
        match &config.rustrak_dsn {
            Some(dsn) => rustrak_alive(dsn, config.healthcheck_timeout),
            None => false,
        }
    }
    #[cfg(not(feature = "rustrak"))]
    {
        let _ = config;
        false
    }
}

/// HyperDX is alive if the base endpoint (without `/v1/logs`) answers any
/// HTTP response within the timeout; transport errors count as dead.
#[cfg(feature = "hyperdx")]
pub fn hyperdx_alive(endpoint: &str, timeout: Duration) -> bool {
    let base = hyperdx_base(endpoint);
    let agent = ureq::AgentBuilder::new().timeout(timeout).build();
    match agent.get(&base).call() {
        Ok(_) => true,
        Err(ureq::Error::Status(_, _)) => true,
        Err(_) => false,
    }
}

#[cfg(feature = "hyperdx")]
fn hyperdx_base(endpoint: &str) -> String {
    let trimmed = endpoint.trim().trim_end_matches('/');
    trimmed
        .strip_suffix("/v1/logs")
        .unwrap_or(trimmed)
        .to_string()
}

/// Rustrak is alive iff `GET {dsn-origin}/health` answers status 200.
#[cfg(feature = "rustrak")]
pub fn rustrak_alive(dsn: &str, timeout: Duration) -> bool {
    let Some(origin) = rustrak_origin(dsn) else {
        return false;
    };
    let agent = ureq::AgentBuilder::new().timeout(timeout).build();
    matches!(agent.get(&format!("{origin}/health")).call(), Ok(resp) if resp.status() == 200)
}

/// Parse `scheme://key@host[:port]/project` down to `scheme://host[:port]`.
#[cfg(feature = "rustrak")]
fn rustrak_origin(dsn: &str) -> Option<String> {
    let (scheme, rest) = dsn.trim().split_once("://")?;
    let host_port = rest.rsplit('@').next()?;
    let host_port = host_port.split('/').next()?;
    if host_port.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host_port}"))
}

fn backend_name(backend: ActiveBackend) -> &'static str {
    match backend {
        ActiveBackend::HyperDx => "hyperdx",
        ActiveBackend::Rustrak => "rustrak",
        ActiveBackend::Noop => "noop",
    }
}

/// Spawn the Auto-mode thread: probe now, select via [`next_backend`],
/// log switches through the sink (default stderr) and wake the
/// dispatcher; repeat every recheck
/// interval. The very first probe selecting Noop (initial Noop→Noop)
/// emits one warning line (backend names only, no secrets).
pub(crate) fn spawn_probe_thread(inner: Arc<Inner>) {
    let _ = std::thread::Builder::new()
        .name("telemetry-probe".to_string())
        .spawn(move || {
            let mut first_probe = true;
            loop {
                let config = &inner.config;
                let hyperdx_alive = probe_hyperdx(config);
                let rustrak_alive = probe_rustrak(config);
                let current = lock(&inner.state).current;
                let next = inner.effective(
                    next_backend(BackendKind::Auto, current, hyperdx_alive, rustrak_alive),
                    rustrak_alive,
                );
                let mut switched = false;
                {
                    let mut state = lock(&inner.state);
                    if first_probe && next == ActiveBackend::Noop {
                        crate::sink::log_line(
                            "telemetry: backend -> noop \
                             (hyperdx and rustrak unavailable, queueing events)",
                        );
                    }
                    if state.current != next {
                        crate::sink::log_line(&format!(
                            "telemetry: backend -> {}",
                            backend_name(next)
                        ));
                        state.current = next;
                        switched = true;
                    }
                }
                first_probe = false;
                if switched {
                    inner.cond.notify_all();
                }
                std::thread::sleep_until(std::time::Instant::now() + config.recheck_interval);
            }
        });
}

#[cfg(test)]
mod tests {
    #[cfg(any(feature = "hyperdx", feature = "rustrak"))]
    use super::*;

    #[cfg(feature = "rustrak")]
    #[test]
    fn rustrak_origin_parses_dsn() {
        assert_eq!(
            rustrak_origin("http://publickey@127.0.0.1:9000/1"),
            Some("http://127.0.0.1:9000".to_string())
        );
        assert_eq!(
            rustrak_origin("https://key@example.com/42"),
            Some("https://example.com".to_string())
        );
        assert_eq!(rustrak_origin("garbage"), None);
    }

    #[cfg(feature = "hyperdx")]
    #[test]
    fn hyperdx_base_strips_suffix() {
        assert_eq!(
            hyperdx_base("http://127.0.0.1:4318/v1/logs"),
            "http://127.0.0.1:4318"
        );
        assert_eq!(
            hyperdx_base("http://127.0.0.1:4318/v1/logs/"),
            "http://127.0.0.1:4318"
        );
        assert_eq!(
            hyperdx_base("http://127.0.0.1:4318"),
            "http://127.0.0.1:4318"
        );
    }
}
