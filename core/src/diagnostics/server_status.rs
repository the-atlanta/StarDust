//! Серверный статус для `DiagnosticsSnapshot.server_status`: в Legacy
//! — публичный `GET {server}/public/server-status` Admin API
//! (old_source `public_server_status`: online/onlineCount/players/
//! tps/mspt/lastUpdateSecs) через общий `BackendClient`; `ping_ms` —
//! round-trip этого запроса, замеренный ядром (`Instant` вокруг
//! execute). Каждое поле парсится независимо: битая/отсутствующая
//! часть не убивает остальные; недоступность — `unavailable_reason`,
//! а не ошибка RPC (клиент честно показывает прочерк).

use std::time::Instant;

use serde::Deserialize;

use crate::backend::BackendClient;
use crate::ports::http::HttpRequest;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerStatusInfo {
    pub ping_ms: Option<i64>,
    pub online: Option<bool>,
    pub players_online: Option<i32>,
    pub players_max: Option<i32>,
    pub tps: Option<f64>,
    pub mspt: Option<f64>,
    pub last_update_secs: Option<i64>,
    pub player_names: Vec<String>,
    pub unavailable_reason: String,
}

#[derive(Debug, Deserialize)]
struct LegacyStatusDto {
    #[serde(default)]
    online: Option<bool>,
    #[serde(default, rename = "onlineCount")]
    online_count: Option<i32>,
    // Живой сервер поле пока не отдаёт (ServerStatusDto без max) —
    // парсим толерантно: появится в ответе, подхватится само.
    #[serde(default, rename = "maxPlayers")]
    max_players: Option<i32>,
    #[serde(default)]
    players: Option<Vec<String>>,
    #[serde(default)]
    tps: Option<f64>,
    #[serde(default)]
    mspt: Option<f64>,
    #[serde(default, rename = "lastUpdateSecs")]
    last_update_secs: Option<i64>,
}

impl From<LegacyStatusDto> for ServerStatusInfo {
    fn from(dto: LegacyStatusDto) -> Self {
        Self {
            ping_ms: None,
            online: dto.online,
            players_online: dto.online_count,
            players_max: dto.max_players,
            tps: dto.tps,
            mspt: dto.mspt,
            last_update_secs: dto.last_update_secs,
            player_names: dto.players.unwrap_or_default(),
            unavailable_reason: String::new(),
        }
    }
}

/// Замер статуса. `legacy=false` (New API): эндпоинта пока нет —
/// честный `unsupported_mode` без сети. Ошибка сети/403: поля пусты,
/// `ping_ms` отсутствует, причина — `server_status.unavailable`.
pub async fn fetch_server_status(
    backend: &BackendClient,
    server_base_url: &str,
    legacy: bool,
) -> ServerStatusInfo {
    if !legacy {
        return ServerStatusInfo {
            unavailable_reason: "server_status.unsupported_mode".to_string(),
            ..Default::default()
        };
    }
    let url = format!("{}/public/server-status", server_base_url.trim_end_matches('/'));
    fetch_status_url(backend, url).await
}

/// Тот же JSON по полному адресу (публичный сайт отдаёт его под `/admin`).
pub async fn fetch_status_url(backend: &BackendClient, url: String) -> ServerStatusInfo {
    let started = Instant::now();
    let parsed = backend
        .execute_json::<LegacyStatusDto>(
            HttpRequest {
                method: "GET".to_string(),
                url,
                headers: vec![("accept".to_string(), "application/json".to_string())],
                body: None,
            },
            64 * 1024,
        )
        .await;
    match parsed {
        Ok(dto) => {
            let mut info = ServerStatusInfo::from(dto);
            info.ping_ms = Some(started.elapsed().as_millis() as i64);
            info
        }
        Err(_) => ServerStatusInfo {
            unavailable_reason: "server_status.unavailable".to_string(),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::ports::fake::{FakeDnsResolver, FakeHttpClient};
    use std::net::IpAddr;
    use std::sync::Arc;

    fn test_backend(fake: FakeHttpClient) -> Arc<BackendClient> {
        let resolver = FakeDnsResolver::new();
        resolver.add("127.0.0.1", vec!["127.0.0.1".parse::<IpAddr>().unwrap()]);
        Arc::new(BackendClient::new(
            Arc::new(fake),
            AllowlistPolicy {
                allowed_hosts: vec!["127.0.0.1".to_string()],
                allow_private_dev: true,
            },
            Arc::new(resolver),
        ))
    }

    #[tokio::test]
    async fn legacy_status_parses_fields_and_measures_ping() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/public/server-status",
            200,
            vec![("content-type".to_string(), "application/json".to_string())],
            vec![br#"{"online":true,"onlineCount":7,"players":["alice","bob"],"tps":19.9,"mspt":12.5,"lastUpdateSecs":4}"#.to_vec()],
        );
        let backend = test_backend(fake);
        let info = fetch_server_status(&backend, "http://127.0.0.1:8080", true).await;
        assert!(info.ping_ms.is_some_and(|ms| ms >= 0), "ping замерен: {info:?}");
        assert_eq!(info.online, Some(true));
        assert_eq!(info.players_online, Some(7));
        assert_eq!(info.player_names, vec!["alice".to_string(), "bob".to_string()]);
        assert_eq!(info.tps, Some(19.9));
        assert_eq!(info.last_update_secs, Some(4));
        assert_eq!(info.players_max, None, "живой сервер maxPlayers не шлёт — честный None");
        assert!(info.unavailable_reason.is_empty());
    }

    #[tokio::test]
    async fn max_players_parsed_when_server_sends_it() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/public/server-status",
            200,
            vec![("content-type".to_string(), "application/json".to_string())],
            vec![br#"{"online":true,"onlineCount":7,"maxPlayers":20,"players":[],"tps":20.0,"mspt":1.0,"lastUpdateSecs":1}"#.to_vec()],
        );
        let backend = test_backend(fake);
        let info = fetch_server_status(&backend, "http://127.0.0.1:8080", true).await;
        assert_eq!(info.players_max, Some(20));
        assert_eq!(info.players_online, Some(7));
    }

    #[tokio::test]
    async fn missing_fields_stay_absent_not_errors() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/public/server-status",
            200,
            vec![],
            vec![br#"{"online":false,"onlineCount":0,"players":[],"tps":0.0,"mspt":0.0,"lastUpdateSecs":null}"#.to_vec()],
        );
        let backend = test_backend(fake);
        let info = fetch_server_status(&backend, "http://127.0.0.1:8080", true).await;
        assert_eq!(info.online, Some(false));
        assert_eq!(info.last_update_secs, None);
        assert!(info.player_names.is_empty());
        assert!(info.unavailable_reason.is_empty());
    }

    #[tokio::test]
    async fn unavailable_upstream_reports_reason_without_ping() {
        let fake = FakeHttpClient::new();
        fake.add_route(
            "GET",
            "http://127.0.0.1:8080/public/server-status",
            403,
            vec![],
            vec![b"forbidden".to_vec()],
        );
        let backend = test_backend(fake);
        let info = fetch_server_status(&backend, "http://127.0.0.1:8080", true).await;
        assert_eq!(info.ping_ms, None);
        assert_eq!(info.online, None);
        assert_eq!(info.unavailable_reason, "server_status.unavailable");
    }

    #[tokio::test]
    async fn new_mode_is_honest_unsupported_without_network() {
        let fake = FakeHttpClient::new();
        let backend = test_backend(fake.clone());
        let info = fetch_server_status(&backend, "http://127.0.0.1:8080", false).await;
        assert_eq!(info.unavailable_reason, "server_status.unsupported_mode");
        assert!(fake.requests().is_empty());
    }
}
