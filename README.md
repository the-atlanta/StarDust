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

## Telemetry

Двойная телеметрия (логи и ошибки): **HyperDX** (OTLP) и **Rustrak** (Sentry-протокол) — Rust (`crates/telemetry`), Swift (`clients/macos-swiftui/Sources/StardustMac/Telemetry/`) и C# (`clients/windows-winui/StardustClient/Telemetry*.cs`).
Имена env одинаковые во всех трёх стеках. Приоритет значений: runtime-env > compiled > default (невалидное runtime-значение не перекрывает валидное compiled).

```sh
STARDUST_TELEMETRY_BACKEND=auto
STARDUST_HYPERDX_ENDPOINT=https://telemetry.example.com/v1/logs
STARDUST_HYPERDX_API_KEY=your-ingestion-key
STARDUST_RUSTRAK_DSN=<your-rustrak-dsn>
STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS=2000
STARDUST_TELEMETRY_RECHECK_INTERVAL_S=300
STARDUST_TELEMETRY_LEVEL=warn
```

- `STARDUST_TELEMETRY_BACKEND` — `auto` (default) | `hyperdx` | `rustrak` | `off`. В `auto` фоновая проба сначала проверяет HyperDX, при его недоступности — Rustrak; оба недоступны — активен no-op и в локальный лог пишется предупреждение `telemetry: backend -> noop (hyperdx and rustrak unavailable, queueing events)` (туда же смотреть при обоих мёртвых эндпоинтах). Пробы повторяются по `STARDUST_TELEMETRY_RECHECK_INTERVAL_S`, при возвращении HyperDX происходит switch-back на него; каждое переключение пишется в локальный лог (`telemetry: backend -> ...`).
- `STARDUST_HYPERDX_ENDPOINT` — OTLP-endpoint HyperDX (пример публичного endpoint без ключей: `https://telemetry.qsx.ltd/v1/logs`), `STARDUST_HYPERDX_API_KEY` — ingestion key. Для пробы HyperDX нужны оба значения.
- `STARDUST_RUSTRAK_DSN`, legacy-alias `STARDUST_SENTRY_DSN`: приоритет DSN (runtime-primary > runtime-alias > compiled-primary > compiled-alias) — то есть runtime `STARDUST_RUSTRAK_DSN` > runtime `STARDUST_SENTRY_DSN` > compiled `STARDUST_RUSTRAK_DSN` > compiled `STARDUST_SENTRY_DSN`.
- `STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS` — таймаут пробы, default `2000`. `STARDUST_TELEMETRY_RECHECK_INTERVAL_S` — интервал фоновой перепроверки в `auto`, default `300` (в Swift/C# эффективно ограничен диапазоном 1..86400 c).
- `STARDUST_TELEMETRY_LEVEL` — минимальный уровень логирования, проксируемый в телеметрию: `trace|debug|info|warn|warning|error`, плюс `off` только в C#/WinUI (Rust и Swift `off` не разбирают и откатываются по цепочке runtime > compiled > default; чтобы выключить всё везде — `STARDUST_TELEMETRY_BACKEND=off`). Default: `debug` в debug-сборках и `warn` в release; ОБТ-сборка Windows ставит `debug`, если вызывающий не задал свой уровень.
- `STARDUST_SENTRY_ENVIRONMENT` читается **только** в C#/WinUI (runtime/compiled; без него — `dev` в DEBUG при уровне по умолчанию, иначе `obt` при уровне `debug` и `production` в остальных случаях). Rust и Swift эту переменную **не** читают: Rust ставит окружение Sentry по типу сборки (`dev`/`production`), Swift — `obt` при уровне `debug`, иначе `production`.
- Rust: cargo-features `hyperdx`/`rustrak` у `stardust-telemetry`, default — оба; потребители крейта их не отключают. ОБТ-упаковка Windows (`installer/package-windows.ps1`) запекает значения из env вызывающего: в Rust-сборку — через `option_env!` при компиляции cargo, в WinUI-сборку — MSBuild-пропами (`SentryDsn`, `SentryLevel`, `TelemetryHyperDxEndpoint`, `TelemetryHyperDxApiKey`, `TelemetryBackend`, каждый только при непустом env); уровень по умолчанию для ОБТ — `debug`. Без заданных в env эндпоинта/ключей/DSN телеметрия в пакете не включается (как раньше), кроме выставленного скриптом уровня. В Swift compiled-tier — те же ключи из `Info.plist` приложения; в C# таймауты/интервал в compiled-tier не запекаются (только runtime).
- Приватность: у Rustrak `sendDefaultPii`/`send_default_pii` выключен (`false`) во всех трёх стеках. Ключи и DSN в Debug/ToString/логах не печатаются — только `<set>`/`<unset>`. Ключи и DSN передаются только через env/build-env и никогда не коммитятся в репозиторий.
