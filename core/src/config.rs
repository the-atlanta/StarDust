//! Конфигурация демона: каталог данных и локальный адрес gRPC.

use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Config {
    /// Каталог данных приложения (macOS: ~/Library/Application Support/com.stardust.launcher).
    pub data_dir: PathBuf,
    /// Локальный адрес gRPC-сервера, к которому подключаются клиенты.
    pub grpc_addr: String,
    /// Базовый URL серверного API (`STARDUST_SERVER_URL`).
    pub server_url: String,
    /// Базовый URL auth-сервера (`STARDUST_AUTH_URL`): в legacy-
    /// деплое это отдельный хост (auth.zeragorn.xyz), не admin.
    pub auth_url: String,
    /// Режим серверного API (решение владельца №16): `legacy` (первым,
    /// существующий Admin/auth API) или `new` (новое API `server/`).
    pub server_api_legacy: bool,
}

impl Config {
    pub fn load() -> Result<Self, Box<dyn std::error::Error>> {
        let data_dir = std::env::var_os("STARDUST_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(default_data_dir);

        let grpc_addr =
            std::env::var("STARDUST_GRPC_ADDR").unwrap_or_else(|_| "127.0.0.1:47627".to_string());

        let server_url = std::env::var("STARDUST_SERVER_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:8080".to_string());
        let auth_url = std::env::var("STARDUST_AUTH_URL")
            .unwrap_or_else(|_| "https://auth.zeragorn.xyz".to_string());

        let parsed_mode: Result<bool, String> = try {
            match std::env::var("STARDUST_SERVER_API_MODE")
                .unwrap_or_else(|_| "legacy".to_string())
                .as_str()
            {
                "legacy" => true,
                "new" => false,
                other => do yeet format!(
                    "STARDUST_SERVER_API_MODE={other:?}: ожидается legacy или new"
                ),
            }
        };
        let server_api_legacy = parsed_mode?;

        std::fs::create_dir_all(&data_dir)?;

        Ok(Self {
            data_dir,
            grpc_addr,
            server_url,
            auth_url,
            server_api_legacy,
        })
    }
}

fn default_data_dir() -> PathBuf {
    directories::ProjectDirs::from("com", "stardust", "launcher")
        .map(|dirs| dirs.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("./stardust-data"))
}
