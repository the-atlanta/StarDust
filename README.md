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
- Текущий origin-коммит: https://github.com/Zeragorn-ru/stardust/commit/0401e097590f3e45c20afdd6eb2b880c08dc4096
- Дата снимка: 2026-12-15 (коммит от 2026-12-13; что пересмотреть при синхронизации — `TODO.md`)
- История этого репозитория до перезапуска: ветка `archived-7-12-2026/master`
- Исходники старого проекта подключены сабмодулем в `old_source/`.

## Telemetry

Двойная телеметрия (логи и ошибки): **HyperDX** (OTLP) и **Rustrak** (Sentry-протокол) — Rust (`crates/telemetry`), Swift (`clients/macos-swiftui/Sources/StardustMac/Telemetry/`) и C# (`clients/windows-winui/StardustClient/Telemetry*.cs`).
Базовый набор env-имён одинаковый во всех трёх стеках; исключения перечислены ниже (`STARDUST_SENTRY_ENVIRONMENT` читает только C#, `STARDUST_TELEMETRY_LEVEL=off` понимает только C#, в C# нет compiled-tier для длительностей и интервала перепроверки). Приоритет значений: runtime-env > compiled > default (невалидное runtime-значение не перекрывает валидное compiled).

```sh
STARDUST_TELEMETRY_BACKEND=auto
STARDUST_HYPERDX_ENDPOINT=https://telemetry.example.com/v1/logs
STARDUST_HYPERDX_API_KEY=your-ingestion-key
STARDUST_RUSTRAK_DSN=<your-rustrak-dsn>
STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS=15000
STARDUST_TELEMETRY_RECHECK_INTERVAL_S=300
STARDUST_TELEMETRY_LEVEL=warn
```

- `STARDUST_TELEMETRY_BACKEND` — `auto` (default) | `hyperdx` | `rustrak` | `off`. В `auto` каждый цикл фоновых проб выполняются **обе** пробы последовательно (сначала HyperDX, затем Rustrak): предпочтение HyperDX — условное (выбор по результатам обеих проб: жив HyperDX → он, иначе жив Rustrak → он, иначе no-op), а не «Rustrak пробуют только при мёртвом HyperDX». Точная строка-предупреждение `telemetry: backend -> noop (hyperdx and rustrak unavailable, queueing events)` пишется только по итогам самой первой пробы, если она выбрала no-op (сюда смотреть при обоих мёртвых эндпоинтах на старте); более поздние переходы в no-op и остальные переключения логируются общей строкой `telemetry: backend -> ...` (для no-op — `telemetry: backend -> noop`). Пока активен no-op (в том числе до завершения первой пробы), события не отправляются, а копятся в ограниченной очереди (cap 256, drop-oldest); после выбора бэкенда или switch-back на HyperDX очередь дренируется выбранному бэкенду. Пробы повторяются по `STARDUST_TELEMETRY_RECHECK_INTERVAL_S`, при возвращении HyperDX происходит switch-back на него; каждое переключение пишется в локальный лог.
- `STARDUST_HYPERDX_ENDPOINT` — OTLP-endpoint HyperDX (пример публичного endpoint без ключей: `https://telemetry.qsx.ltd/v1/logs`), `STARDUST_HYPERDX_API_KEY` — ingestion key. Для пробы HyperDX нужны оба значения.
- `STARDUST_RUSTRAK_DSN`, legacy-alias `STARDUST_SENTRY_DSN`: приоритет DSN (runtime-primary > runtime-alias > compiled-primary > compiled-alias) — то есть runtime `STARDUST_RUSTRAK_DSN` > runtime `STARDUST_SENTRY_DSN` > compiled `STARDUST_RUSTRAK_DSN` > compiled `STARDUST_SENTRY_DSN`. В C# compiled-tier оба имени сворачиваются в один ключ метаданных `SentryDsn` (упаковка передаёт один MSBuild-проп: primary, иначе alias) — для compiled-значения это исход-эквивалентно, различие primary/alias на этом tier не сохраняется.
- `STARDUST_TELEMETRY_HEALTHCHECK_TIMEOUT_MS` — таймаут пробы, default `15000`. `STARDUST_TELEMETRY_RECHECK_INTERVAL_S` — интервал фоновой перепроверки в `auto`, default `300` (в Swift/C# эффективно ограничен диапазоном 1..86400 c; в Rust интервал **не clamp-ится** — `sleep` использует значение как есть).
- `STARDUST_TELEMETRY_LEVEL` — минимальный уровень логирования, проксируемый в телеметрию: `trace|debug|info|warn|warning|error`, плюс `off` только в C#/WinUI. В Rust и Swift `off` — невалидное значение уровня: разбор не удаётся, поэтому применяется compiled-значение, а если его нет — default (так запечённый при упаковке `debug` «воскресает» вместо выключения). Универсальная остановка телеметрии везде — только `STARDUST_TELEMETRY_BACKEND=off`. Default: `debug` в debug-сборках и `warn` в release; ОБТ-сборка Windows ставит `debug`, если вызывающий не задал свой уровень.
- `STARDUST_SENTRY_ENVIRONMENT` читается **только** в C#/WinUI (runtime-значение выигрывает; ключ compiled-tier `SentryEnvironment` есть в коде, но ни csproj, ни `package-windows.ps1` его не подключают — в поставляемой упаковке это фактически runtime-only переменная; без неё там — `dev` в DEBUG при уровне по умолчанию, иначе `obt` при уровне `debug` и `production` в остальных случаях). Операторское значение `STARDUST_SENTRY_ENVIRONMENT` в Rust и Swift **игнорируется**: Rust ставит окружение Sentry только по типу сборки (`dev` при `debug_assertions`, иначе `production`), поэтому release-бинарники Rust тегируют ОБТ-события как `production`, а не `obt`, — даже при запечённом уровне `debug`. Swift переменную тоже не читает и выводит окружение из порога: `obt`, если сопоставленный Sentry-уровень порога — `debug` (то есть порог `trace` или `debug`), иначе `production`.
- Rust: cargo-features `hyperdx`/`rustrak` у `stardust-telemetry`, default — оба; потребители крейта их не отключают. ОБТ-упаковка Windows (`installer/package-windows.ps1`) запекает значения из env вызывающего: в Rust-сборку — через `option_env!` при компиляции cargo, в WinUI-сборку — MSBuild-пропами (`SentryDsn`, `SentryLevel`, `TelemetryHyperDxEndpoint`, `TelemetryHyperDxApiKey`, `TelemetryBackend`, каждый только при непустом env); уровень по умолчанию для ОБТ — `debug`. Если вызывающий не задал ни полной пары HyperDX (endpoint + ключ), ни DSN Rustrak, телеметрия в пакете фактически не включается (пробы обоих бэкендов ложны; как раньше) — запекается только выставленный скриптом уровень `debug`. В Swift compiled-tier — те же ключи из `Info.plist` приложения; в C# таймауты/интервал в compiled-tier не запекаются (только runtime).
- Приватность: у Rustrak `sendDefaultPii`/`send_default_pii` выключен (`false`) во всех трёх стеках. Ключи и DSN в Debug/ToString/логах не печатаются — только `<set>`/`<unset>`. Ключи и DSN передаются только через env/build-env и никогда не коммитятся в репозиторий.
