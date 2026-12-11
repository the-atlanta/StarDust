# StarDust

Перезапуск платформы Stardust: **одно ядро** (Rust, gRPC-демон) и **тонкие нативные клиенты**.
Спецификация перезапуска - [docs/SPEC.md](docs/SPEC.md); исходный план - «Stardust план клиентов и ядра.xlsx»;
разбор предыдущей версии - [docs/OLD_SOURCE_REVIEW.md](docs/OLD_SOURCE_REVIEW.md).

```
proto/      контракт gRPC (источник истины для всех клиентов)
core/       ядро - Rust gRPC-демон (вся логика, состояние, секреты)
server/     серверная часть (Rust, gRPC + хранилище; сюда же admin API)
telegram/   Telegram-сервис (Rust)
crash-ai/   AI-разбор крашей (Python)
admin-web/  админка (Astro)
clients/    SwiftUI (macOS), WinUI (Windows), Zig GTK и Qt (Linux), Go TUI, Python CLI
yggdrasil/  Yggdrasil-сервис (Elixir) для authlib-injector
minecraft/  Kotlin-мод над Fabric API, логика мода (Rust → JVM), auth injector (Scala)
web/        публичный сайт (Astro)
deploy/     Docker Compose, nginx, окружения
docs/       спецификация и документация
```

Быстрая проверка Rust-базы:

```sh
cargo check --workspace
```

## old_source

Указатель на исходники предыдущей версии StarDust.

- Репозиторий: https://github.com/Zeragorn-ru/stardust
- Текущий origin-коммит: https://github.com/Zeragorn-ru/stardust/commit/c7937c06caa7b7848dc97f506bc949f6dee0538e
- Дата снимка: 2026-12-07
- История этого репозитория до перезапуска: ветка `archived-7-12-2026/master`
- Исходники старого проекта подключены сабмодулем в `old_source/`.
