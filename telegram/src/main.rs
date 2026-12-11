//! stardust-telegram - Telegram-сервис Stardust.
//!
//! Доставка outbox-сообщений и документов, long-poll входящих команд,
//! привязка аккаунта, 2FA/passwordless/reset-челленджи, уведомления админам.
//! Общается с миром через общую PostgreSQL, а не через HTTP других сервисов.

use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    tracing::info!("stardust-telegram запускается");

    // TODO: delivery loop, updates loop, callback-кнопки.

    Ok(())
}
