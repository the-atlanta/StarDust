//! Локальный reverse-proxy веб-карты: клиент ходит только на
//! `http://127.0.0.1:<порт>/map/...`, ядро проксирует на апстрим из
//! настроек (`Settings.map_url`, дефолт — константа ниже; в legacy
//! Admin API поля карты нет — проверено по old_source: единственный
//! источник апстрима — конфиг ядра).
//!
//! Открытого прокси нет: клиент не передаёт URL/хост — только путь
//! относительно апстрима; `..`-сегменты (включая %-encoded) режутся.
//! Апстрим-хост клиенту не отдаётся (только локальный proxy_url).

mod proxy_http;

use std::sync::Arc;

use tokio::sync::RwLock;

use crate::backend::BackendClient;
use crate::settings::{Settings, SettingsActor};

#[cfg(test)]
mod tests;

pub const DEFAULT_MAP_URL: &str = "https://map.stardust-mc.xyz";
pub const MAP_NOT_CONFIGURED: &str = "map.upstream_not_configured";
pub const MAP_UPSTREAM_INVALID: &str = "map.upstream_invalid";
pub const MAP_PROXY_UNAVAILABLE: &str = "map.proxy_unavailable";

#[derive(Debug, Clone, PartialEq, Eq)]
enum UpstreamState {
    Unknown,
    Ready(String),
    Disabled(&'static str),
}

/// Эффективный апстрим из настроек: `None` в поле — дефолт ядра,
/// `Some("")` (или пробелы) — карта отключена, `Some(url)` — как есть
/// (trim + без хвостового `/`). Не http(s)/не парсится — инвалид.
pub fn effective_upstream(settings: &Settings) -> Result<String, &'static str> {
    let raw = match &settings.map_url {
        None => DEFAULT_MAP_URL.to_string(),
        Some(raw) => {
            let trimmed = raw.trim().trim_end_matches('/').to_string();
            if trimmed.is_empty() {
                return Err(MAP_NOT_CONFIGURED);
            }
            trimmed
        }
    };
    let parsed = url::Url::parse(&raw).map_err(|_| MAP_UPSTREAM_INVALID)?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(MAP_UPSTREAM_INVALID);
    }
    Ok(raw.trim_end_matches('/').to_string())
}

/// Нормализация остатка пути после `/map`: пусто → `/`. Валидация по
/// %-декодированному виду: сегмент `..` или обратный слеш — отказ
/// (выход за корень апстрима невозможен). Валидный путь возвращается
/// как есть (encoded), тело запроса не переписывается.
pub fn normalize_map_path(remainder: &str) -> Result<String, ()> {
    if remainder.is_empty() {
        return Ok("/".to_string());
    }
    if !remainder.starts_with('/') {
        return Err(());
    }
    let decoded = percent_decode(remainder)?;
    let decoded = String::from_utf8(decoded).map_err(|_| ())?;
    if decoded.contains('\\') || decoded.contains('\0') {
        return Err(());
    }
    for segment in decoded.split('/') {
        if segment == ".." {
            return Err(());
        }
    }
    Ok(remainder.to_string())
}

fn percent_decode(input: &str) -> Result<Vec<u8>, ()> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(());
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).map_err(|_| ())?;
            let value = u8::from_str_radix(hex, 16).map_err(|_| ())?;
            out.push(value);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(out)
}

pub struct MapEndpointFacts {
    pub enabled: bool,
    pub proxy_url: String,
    pub unavailable_reason: String,
}

pub struct MapProxy {
    backend: Arc<BackendClient>,
    settings: SettingsActor,
    state: RwLock<UpstreamState>,
    port: RwLock<Option<u16>>,
}

impl MapProxy {
    /// Поднимает loopback-слушатель на эфемерном порту в фоне; порт
    /// становится известен через `port()` (ожидание ограничено).
    pub fn new(backend: Arc<BackendClient>, settings: SettingsActor) -> Arc<Self> {
        let proxy = Arc::new(Self {
            backend,
            settings,
            state: RwLock::new(UpstreamState::Unknown),
            port: RwLock::new(None),
        });
        let worker = proxy.clone();
        tokio::spawn(async move {
            worker.refresh().await;
            match tokio::net::TcpListener::bind("127.0.0.1:0").await {
                Ok(listener) => {
                    let local = listener.local_addr().ok();
                    if let Some(addr) = local {
                        *worker.port.write().await = Some(addr.port());
                    }
                    proxy_http::serve(listener, worker).await;
                }
                Err(err) => {
                    tracing::warn!(error = %err, "map proxy bind failed");
                }
            }
        });
        proxy
    }

    /// Перечитывает настройки и обновляет кэш апстрима.
    pub async fn refresh(&self) {
        let next = match self.settings.get().await {
            Ok(settings) => match effective_upstream(&settings) {
                Ok(url) => UpstreamState::Ready(url),
                Err(reason) => UpstreamState::Disabled(reason),
            },
            Err(_) => UpstreamState::Disabled(MAP_NOT_CONFIGURED),
        };
        *self.state.write().await = next;
    }

    async fn upstream(&self) -> Option<String> {
        match &*self.state.read().await {
            UpstreamState::Ready(url) => Some(url.clone()),
            _ => None,
        }
    }

    fn backend_for(&self, host: &str) -> Arc<BackendClient> {
        self.backend.with_hosts_replaced(vec![host.to_string()])
    }

    async fn port(&self) -> Option<u16> {
        for _ in 0..200 {
            if let Some(port) = *self.port.read().await {
                return Some(port);
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        None
    }

    /// Факты для `MapService.GetMapEndpoint`: сначала refresh настроек.
    pub async fn endpoint(&self) -> MapEndpointFacts {
        self.refresh().await;
        let (state, disabled_reason) = {
            let guard = self.state.read().await;
            match &*guard {
                UpstreamState::Ready(_) => (true, ""),
                UpstreamState::Disabled(reason) => (false, *reason),
                UpstreamState::Unknown => (false, MAP_NOT_CONFIGURED),
            }
        };
        if !state {
            return MapEndpointFacts {
                enabled: false,
                proxy_url: String::new(),
                unavailable_reason: disabled_reason.to_string(),
            };
        }
        match self.port().await {
            Some(port) => MapEndpointFacts {
                enabled: true,
                proxy_url: format!("http://127.0.0.1:{port}/map/"),
                unavailable_reason: String::new(),
            },
            None => MapEndpointFacts {
                enabled: false,
                proxy_url: String::new(),
                unavailable_reason: MAP_PROXY_UNAVAILABLE.to_string(),
            },
        }
    }
}
