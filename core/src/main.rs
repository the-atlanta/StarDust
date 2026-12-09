//! stardust-core - локальный gRPC-демон ядра Stardust.
//!
//! Клиенты (SwiftUI, WinUI, GTK/Zig, Qt, Go TUI, Python CLI) - тонкие оболочки:
//! вся логика (авторизация, модпак, запуск Minecraft, обновления) живёт здесь.

mod wire;
mod wire2;

use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    init_tracing();
    wire::run().await
}

fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
}
