//! Загрузка серверного конфига stardust-server.properties (формат java.util.Properties
//! сабсет: k=v строки, `#`/`;` комментарии). Приоритет как у стороны A:
//! sysprop > env > файл > дефолт (sysprop в JVM недоступен из rcj — забирает шим,
//! здесь: env > файл > дефолт; sysprop-эквивалент передаёт шим через env при старте).

use std::fs;
use std::path::Path;

pub const DEFAULT_AUTH_URL: &str = "https://auth.zeragorn.xyz";
pub const DEFAULT_REFRESH_SECONDS: u32 = 5;

#[derive(Clone)]
pub struct Config {
    pub auth_url: String,
    pub refresh_seconds: u32,
    pub debug: bool,
    pub server_token: String,
}

impl Config {
    pub fn load(config_dir: &str) -> Result<Config, String> {
        let file = Path::new(config_dir).join("stardust-server.properties");
        let mut props: Vec<(String, String)> = Vec::new();
        if file.exists() {
            let body = fs::read_to_string(&file)
                .map_err(|e| format!("read {}: {e}", file.display()))?;
            parse_properties(&body, &mut props);
        } else {
            // Создать дефолтный файл, как делает сторона A.
            let default_body = format!(
                "#Stardust server config\nstardust.auth-url={DEFAULT_AUTH_URL}\nstardust.refresh-interval-seconds={DEFAULT_REFRESH_SECONDS}\nstardust.debug=false\nstardust.server-token=\n"
            );
            let _ = fs::create_dir_all(config_dir);
            let _ = fs::write(&file, default_body);
        }

        let auth_url = first_non_blank(&[
            std::env::var("STARDUST_AUTH_URL").ok(),
            get_kv(&props, "stardust.auth-url"),
        ])
        .unwrap_or_else(|| DEFAULT_AUTH_URL.to_string());

        let refresh_raw = first_non_blank(&[
            std::env::var("STARDUST_REFRESH_INTERVAL_SECONDS").ok(),
            get_kv(&props, "stardust.refresh-interval-seconds"),
        ]);
        let refresh_seconds = refresh_raw
            .as_deref()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .map(|v| v.max(3))
            .unwrap_or(DEFAULT_REFRESH_SECONDS);

        let debug = first_non_blank(&[
            std::env::var("STARDUST_DEBUG").ok(),
            get_kv(&props, "stardust.debug"),
        ])
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(false);

        let server_token = first_non_blank(&[
            std::env::var("STARDUST_SERVER_TOKEN").ok(),
            get_kv(&props, "stardust.server-token"),
        ])
        .unwrap_or_default();

        // auth-url без хвостового слэша (как в конструкторе StardustHttpProvider).
        let auth_url = auth_url.trim_end_matches('/').to_string();
        Ok(Config {
            auth_url,
            refresh_seconds,
            debug,
            server_token: server_token.trim().to_string(),
        })
    }
}

fn parse_properties(body: &str, out: &mut Vec<(String, String)>) {
    for raw in body.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') || line.starts_with(';')
        {
            continue;
        }
        if let Some(eq) = line.find('=') {
            let k = line[..eq].trim();
            let v = line[eq + 1..].trim();
            if !k.is_empty() {
                set_kv(out, k, v);
            }
        }
    }
}

fn set_kv(map: &mut Vec<(String, String)>, key: &str, value: &str) {
    for pair in map.iter_mut() {
        if pair.0 == key {
            pair.1 = value.to_string();
            return;
        }
    }
    map.push((key.to_string(), value.to_string()));
}

fn get_kv(map: &[(String, String)], key: &str) -> Option<String> {
    map.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
}

fn first_non_blank(values: &[Option<String>]) -> Option<String> {
    for v in values {
        if let Some(s) = v {
            if !s.trim().is_empty() {
                return Some(s.trim().to_string());
            }
        }
    }
    None
}
