# Linux-клиент GTK (Zig)

- Платформа: Linux. Порядок: 3.
- Роль: нативный GUI-лаунчер в духе libadwaita.
- Подключение: Rust-обёртка с C ABI, которая говорит по gRPC с ядром
  (Zig не тянет gRPC напрямую - обёртка на tonic + cbindgen).
- Стек: Zig, zig-gobject (gtk4, libadwaita), Blueprint UI; мост - Rust.

Сейчас: заглушка. Планируемая структура: `app/` (Zig), `bridge/` (Rust, C ABI).
