//! stardust-server - серверная часть Stardust.
//!
//! По плану: Rust-бэкенд, gRPC-сервер. Хранилище - выбрать (кандидат: PostgreSQL,
//! как в old_source). Yggdrasil-эндпоинты отдаёт отдельный Elixir-сервис
//! (yggdrasil/), но данными владеет этот бэкенд.

use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    tracing::info!("stardust-server запускается");

    // TODO: поднять gRPC/HTTP API, подключить хранилище, миграции и фоновые задачи.

    Ok(())
}
