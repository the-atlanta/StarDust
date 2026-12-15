# TODO

## CI/CD (GitHub Actions) — временно приостановлен

15.12.2026 все воркфлоу в `.github/workflows/` временно отключены от
автоматических запусков на период, пока всё переписываем:

- `core-fast.yml` — выключены `push`/`pull_request`, остался ручной запуск
- `proto.yml` — выключены `push`/`pull_request`, для ручного запуска добавлен
  `workflow_dispatch` (раньше его не было)
- `platforms-e2e.yml` — выключен `push`, остался ручной запуск
- `core-nightly.yml` — выключен ночной `schedule` (cron `0 3 * * *`),
  остался ручной запуск

Оригинальные триггеры в файлах закомментированы на местах, джобы не тронуты —
вернуть всё обратно одним проходом.

- [ ] Когда перепишем всё заново: перезапустить работу CI/CD — раскомментировать
  `push`/`pull_request`/`schedule` в `core-fast.yml`, `proto.yml`,
  `platforms-e2e.yml`, `core-nightly.yml`, прогнать воркфлоу вручную
  (`workflow_dispatch`) и убедиться, что зелёные на новом коде.
- [ ] При перезапуске также пересмотреть сами джобы (версии экшенов,
  `buf breaking` против master, ночной fuzz/mutants/proptest): часть могла
  устареть к моменту переписывания, не воскрешать вслепую.

## Синхронизация с `old_source`

Сабмодуль `old_source` (`https://github.com/Zeragorn-ru/stardust`) обновлён
15.12.2026 до актуального `origin/master`:

- было: `c7937c06caa7b7848dc97f506bc949f6dee0538e` (06.12.2026)
- стало: `0401e097590f3e45c20afdd6eb2b880c08dc4096` (13.12.2026, `feat: rank players by completed super challenges`)
- fast-forward на 11 коммитов, 40 файлов, +2726/-627; локальная ветка `master`
  сабмодуля тоже доехала до `origin/master` (чистая, без отставания)
- пин в `README.md` (раздел `old_source`) обновлён на новый коммит

Посмотреть диапазон целиком:

```sh
git -C old_source log --oneline c7937c06..0401e097
git -C old_source diff --stat c7937c06..0401e097
git -C old_source diff c7937c06..0401e097 -- <path>
```

Новые коммиты:

| коммит | дата | что |
|---|---|---|
| `2d000c2a` | 07.12 | feat: индивидуальный запрет сторонних файлов вместо глобального тумблера |
| `cb6552d8` | 08.12 | feat: tool calling для AI-проверки сторонних файлов с фоллбэком на JSON (#12) |
| `c713a18d` | 08.12 | fix: unify external file policy without weakening offline restrictions |
| `de07c57b` | 08.12 | fix: improve launcher network resilience and capture GC logs |
| `dbd8d752` | 08.12 | fix: simplify injector cache condition |
| `aefed51d` | 11.12 | feat: add item customization commands to Stardust mod |
| `fa3a7726` | 11.12 | fix: reset inherited item text formatting |
| `bbf30498` | 11.12 | perf: index BACAP advancement dependencies on Fabric |
| `af1d03d8` | 13.12 | feat: add three public Minecraft leaderboards |
| `8c5f0fbb` | 13.12 | feat: rank players by completed advancements |
| `0401e097` | 13.12 | feat: rank players by completed super challenges |

Заодно подтянулись теги `v1.0.49`, `v1.0.50`, `mod-v0.5.10`…`mod-v0.5.12`.

### 1. Политика сторонних файлов: глобальный `purge` → per-player

Самое важное и частично ломающее протокол.

- [ ] В upstream из `crates/protocol/src/lib.rs` убран `purge_external` у
  `ExternalModPolicy` (остались только allowlist + block_rules). Индивидуальный
  запрет теперь per-player: таблица `external_purge_players`
  (`crates/store/migrations/0036_external_purge_players.sql`), admin-эндпоинты
  list/add/remove в `crates/admin-server` и `GET /api/external-policy` на
  auth-server, который отдаёт `purge_external` конкретному игроку по токену
  (`crates/auth-server/src/main.rs`, `c713a18d` дополнительно унифицирует
  политику без послабления офлайн-ограничений).
- [ ] В этом репозитории наш `ExternalModPolicy::{AuditOnly, Block, Purge}` живёт
  в `core/src/modpack/manifest/types.rs` + executor (`core/src/modpack/executor/exec_a.rs`,
  ветка `Purge`), а legacy-парсер `core/src/modpack/manifest/legacy.rs` всё ещё
  читает `purgeExternal` из манифеста и маппит его в `Purge`. Решить, как это
  соотносится с upstream: скорее всего `Purge` становится не полем манифеста,
  а per-player флагом извне (эндпоинт по токену), и legacy-чтение из манифеста
  надо убрать/пересмотреть.
- [ ] Проверить `proto/` (источник истины у нас): нужен ли per-player
  `external-policy` в gRPC-контракте ядра и где лаунчеры (`clients/gpui`,
  `clients/windows-winui`, `clients/macos-swiftui`, linux-клиенты) будут его
  получать — тема upstream-фикса `de07c57b` про живучесть сети.
- [ ] Admin UI: upstream переписал `admin-web/src/views/ExternalModsView.tsx`
  под per-player список (+ `api.ts`/`types.ts`). Наш `admin-web/` — пока
  Astro-заглушка, переносить поведение при реализации админки.

### 2. Crash-AI: tool calling + дедупликация сабмитов

- [ ] `cb6552d8`: AI-проверка сторонних файлов (`crates/crash-ai/src/lib.rs`)
  переведена на tool calling — модель forced-вызывается инструментом
  `EXTERNAL_VERDICT_TOOL` (`tools` + `tool_choice`), при любой ошибке
  (провайдер без tools / битый JSON в аргументах) — фолбэк на обычный
  JSON-режим (`response_format`), парсинг сначала `tool_calls`, потом `content`.
  У нас `crash-ai/` — Python-проект без логики (`crash-ai/README.md`), при
  реализации повторить именно эту схему в Python, не старую JSON-only.
- [ ] `de07c57b` + миграция `0037_crash_submission_id.sql`: в `server_logs`
  добавлен `crash_submission_id` и уникальный индекс
  `(account_uuid, crash_submission_id)` — дедупликация повторных сабмитов
  крашей. Переносить вместе с телеметрией/стораджем, когда он появится
  в `server/` (сейчас там стаб без миграций).

### 3. Лаунчер: сеть, GC-логи, кэш инжектора

- [ ] `de07c57b`: устойчивость лаунчера к сетевым проблемам и захват GC-логов
  (`launcher/src-tauri/src/{backend,commands,minecraft}.rs`, правки
  auth/admin-server и store). Сопоставить с нашими `core/src/downloader`,
  `core/src/minecraft`, `core/src/gc`, `installer/src/updater.rs` — не тащить
  Tauri-специфику один в один.
- [ ] `dbd8d752`: упрощённое условие кэша инжектора в admin-server
  (`crates/admin-server/src/main.rs`, пара строк + sha256-проверка
  authlib-injector в `de07c57b`). У нас инжектор — `minecraft/auth-injector`
  и `yggdrasil/`, проверить аналогичное место.

### 4. Мод: кастомизация предметов и перф BACAP

- [ ] `aefed51d` + `fa3a7726`: команды кастомизации предметов в Stardust-моде
  (`stardust-mod/.../StardustItemCustomization.java`, тесты
  `ItemCustomizationTest`), фикс сброса унаследованного форматирования текста.
- [ ] `bbf30498`: индексация зависимостей BACAP-достижений на Fabric
  (`StardustBacapDependencies.java`, миксины `ServerPlayerAdvancementMixin`,
  `PlayerAdvancementsMixin`, accessor'ы, `BacapDependenciesTest`).
- [ ] Куда переносить: наш мод — `minecraft/mod-kotlin` (пока только README).
  Принять решение, портируются ли эти Java-фичи в Kotlin-мод или откладываются,
  и отразить в `minecraft/README.md` / `docs/SPEC.md`.

### 5. Публичные лидерборды Minecraft: live-статы по SFTP

- [ ] Миграции upstream (у нас хранилища/миграций в `server/` ещё нет):
  `0038_live_leaderboards.sql` — `accounts.mob_kills`, `experience_level`,
  `time_since_death_seconds`; `0039_completed_advancements.sql` —
  `completed_advancements`; `0040_completed_super_challenges.sql` —
  `completed_super_challenges`.
- [ ] Новые файлы upstream: `crates/admin-server/src/minecraft_xp.rs`
  (уровень опыта из статистики игрока по SFTP) и
  `minecraft_advancements.rs` (подсчёт завершённых достижений / сверхвызовов
  BACAP, категория `tier:"super_challenge"`). Лидерборды считаются live при
  отдаче публичного ответа, не только из колонок.
- [ ] Нюанс: борд `completed_advancements` (`8c5f0fbb`) в следующем же коммите
  (`0401e097`) заменён на `completed_super_challenges` — на HEAD колонка
  `completed_advancements` в коде больше не используется (осталась только
  миграция). Не переносить вслепую оба борда; финальный публичный набор:
  `playtime`, `deaths`, `blocksMined`, `distance` (старые) + `mobKills`,
  `experienceLevel`, `timeSinceDeath`, `completedSuperChallenges`.
- [ ] У нас: `proto/stardust/core/v1/core.proto` — в `Leaderboards` только
  4 старых поля; `core/src/stats/mod.rs` ходит в
  `{base}/admin/public/leaderboards`, маппинг в
  `core/src/services/stats.rs::GetLeaderboards`. Расширить proto + stats при
  синхронизации, проверить потребителей (`clients/gpui` поллит
  `get_leaderboards`).
- [ ] Сайт: upstream добавил табы этих бордов в `website/index.html`
  (`af1d03d8`…`0401e097`). Наш `web/` — Astro-заглушка, учесть при реализации.

### 6. После переноса

- [ ] `cargo check --workspace` (и тесты затронутых крейтов/модулей).
- [ ] Обновить `docs/OLD_SOURCE_REVIEW.md`, если выводы по новым фичам там
  устарели (в частности про `purge_external` и лидерборды).
- [x] Закоммитить: сабмодуль `old_source` (пин `0401e097`), этот `TODO.md`
  и пин коммита в `README.md` — одним селективным коммитом, не смешивая
  с прочими незакоммиченными правками рабочего дерева.

## Отдельно: битый сабмодуль `macos/launcher`

Не относится к обновлению выше, но всплыло при проверке:

- `macos/launcher` записан в индексе как gitlink (`66c524f`), но в
  `.gitmodules` его нет и remote у него нет — `git submodule status` падает
  с `fatal: no submodule mapping found in .gitmodules for path 'macos/launcher'`.
- Внутри есть незакоммиченное: staged `Assets.xcassets/Image.imageset/*`
  и изменённый `launcher/ContentView.swift`.
- [ ] Решить: добавить запись в `.gitmodules` с настоящим URL (если это
  отдельный репозиторий) или вынуть из сабмодулей в обычные файлы. Пока не
  трогать — сначала разобраться с локальными правками внутри.
