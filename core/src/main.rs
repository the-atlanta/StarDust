//! stardust-core - локальный gRPC-демон ядра Stardust.
//!
//! Клиенты (SwiftUI, WinUI, GTK/Zig, Qt, Go TUI, Python CLI) - тонкие оболочки:
//! вся логика (авторизация, модпак, запуск Minecraft, обновления) живёт здесь.

mod wire;
mod wire2;
mod wire_launch;

use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    init_tracing();
    stardust_core::tray::enable();
    wire::run().await
}

fn init_tracing() {
    use tracing_subscriber::prelude::*;
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,stardust_core=trace"));
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(stardust_core::logs::HubForwardLayer::global())
        .try_init();
}
