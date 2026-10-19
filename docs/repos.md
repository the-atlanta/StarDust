# StarDust — раскладка по репозиториям (the-fera)

✅ уходим от монорепо (решение Ники 18.10). Каждый репо — свой релизный цикл,
свои CI-гейты. Точка синхронизации версий — `stardust-proto`.

## 1. `StarDust` — лаунчер (Rust + Chroix)

Workspace-крейты:

| Крейт | Назначение | Примечание |
|---|---|---|
| `stardust-graph` | генератор типстейт-машины из KDL: типы, runtime-enum, SVG-граф, проверки (достижимость/тупики/детерминизм) | build-time, proc-macro/codegen |
| `stardust-machine` | рантайм машины + intent-first журнал + replay | ядро корректности |
| `stardust-actors` | каркас акторов поверх tokio current_thread | mailbox, supervisor |
| `stardust-core` | Auth/Sync/Java/Game/Update-акторы, логика синка/запуска | без UI |
| `stardust-ui` | Chroix UI: экраны, пребейкнутый атлас, ввод | display list + layout |
| `stardust-watcher` | микро-бинарь `--await` (waitpid→exec), musl static | ≤1.5 МБ RSS, CI-гейт |
| `stardust-updater` | отдельный процесс апдейта: staging→verify→swap→rollback | ed25519/minisign |
| `stardust-keychain-helper` | стабильный микро-бинарь для macOS Keychain | релизится редко |
| `stardustctl` | IPC CLI: status/screenshot/kill-game | отладка и тесты |

Граница наружу: `stardust-proto` (gRPC-клиент), legacy HTTP-клиент v1 за
трейтом до миграции бэкенда.

## 2. `stardust-server` — бэкенд (Rust, gRPC-first)

| Крейт | Назначение |
|---|---|
| `server` | gRPC-сервисы `stardust.v1.*`: аккаунты, сессии, сборки, новости, телеметрия, краш-репорты, админка; server-streaming событий |
| `store` | PostgreSQL (sqlx), миграции, CAS-статистика |
| `yggdrasil-facade` | HTTP-фасад Yggdrasil (authenticate/refresh/validate/join/hasJoined/textures) — игра говорит только HTTP |
| `admin-proxy` | микро HTTP→gRPC прокси для admin-web |
| `tg-bot` | Telegram 2FA/нотификации/документы |
| `files` | CAS-файлохранилище `/files/<sha1>` + Range (поведение совместимо с текущим) |

Граница наружу: `stardust-proto` (server-side codegen). Совместимость v1
(HTTP/JSON) поддерживается прокси-слоем на время перехода.

## 3. `stardust-proto` — контракт (protobuf)

- `.proto` схемы, пакеты `stardust.v1.*`, append-only поля.
- CI: `buf breaking` против последнего тега — ломающие изменения запрещены
  без новой версии пакета.
- Codegen: Rust (tonic) для клиента и сервера; теги релизов = версии контракта.
- Сюда же: версионированный конверт watcher'а (abi_version) и JSON-контракт
  legacy v1 (из `docs/backend-contract.md`) как тест-фикстуры.

## 4. `stardust-mod` — мод (Kotlin + Rust через rcj)

| Часть | Язык | Почему |
|---|---|---|
| Точки входа, миксины, горячие пути (тик, рендер-хуки) | Kotlin | нулевая цена интеропа с NeoForge |
| Клей: телеметрия, конфиги, HTTP | Rust (rcj) | спайк 002: паритет |
| `tools/relocate` | ASM-релокатор rcj-рантайма | из спайка 002 |

Граница наружу: телеметрия/краш в `stardust-server`. Протокол мода — мелкий
HTTP (статус-кво) или gRPC — открытый вопрос, решается при дизайне proto.

## Зависимости и порядок

```
stardust-proto ──► StarDust (клиент)
               └─► stardust-server
stardust-server ◄── stardust-mod (телеметрия)
```

Порядок старта: proto (схемы v1) → server и лаунчер параллельно → мод последним
(его контракты самые маленькие).

## CI-гейты (все репо)

- RSS/CPU/wakeups бюджеты (лаунчер), latency/память (сервер), MSPT (мод).
- `buf breaking` (proto). Линт-запреты: `Instant::now`/`thread_rng` вне seam,
  `lock().unwrap()` вообще.
