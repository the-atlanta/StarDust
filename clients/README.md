# clients/ - тонкие клиенты ядра

Все клиенты - только UI: они подключаются к локальному gRPC-демону (`core/`)
по контракту из `proto/`. Бизнес-логика в клиентах не дублируется.

| Каталог | Платформа | Язык | Тулкит | Подключение ядра | Порядок |
| --- | --- | --- | --- | --- | --- |
| `cli-python/` | Везде | Python | CLI | gRPC-клиент | 1 |
| `macos-swiftui/` | macOS | Swift | SwiftUI | gRPC-клиент | 2 |
| `windows-winui/` | Windows | C# | WinUI 3 | gRPC-клиент | 2 |
| `linux-gtk/` | Linux | Zig | GTK 4 + libadwaita (Blueprint) | Rust-обёртка (C ABI) → gRPC | 3 |
| `linux-qt/` | Linux | C++ | Qt 6 + QML | gRPC-клиент | 4 |
| `tui-go/` | Везде | Go | Bubble Tea | gRPC-клиент | 5 |
| `gpui/` | Везде | Rust | GPUI | gRPC-клиент | fallback |
| `googlebook/` | Googlebook / Chromebook | Kotlin | Jetpack Compose (Material 3 Expressive) | gRPC-клиент | отложено |

Порядок - из плана: сначала ядро + Python CLI (быстрее всего проверить контракт),
потом нативные macOS/Windows, затем Linux-клиенты и TUI.
