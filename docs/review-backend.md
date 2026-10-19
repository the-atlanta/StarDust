# Ревью бэкенд-плана StarDust (gRPC-миграция)

Ревью SPEC v0.3 (§2.2, §2.26, §2.27) и `docs/repos.md` относительно
замороженного контракта (`docs/backend-contract.md`), исходников
`stardust-ref` и R5. Фокус: покрытие эндпоинтов, честная граница
gRPC/HTTP, стриминг вместо polling, Yggdrasil-фасад, миграция, TG-бот.

**Проверено против исходников:** роуты auth-server (`stardust-ref/crates/
auth-server/src/main.rs:171-228`, 41 роут), роуты admin-server
(`admin-server/src/main.rs:314-456`), SFTP/deploy-статусы
(`admin-server/src/main.rs:87-94, 2039-2079`), polling-циклы админки
(`admin-web/src/ui/buildActions.tsx:172-194, 319-355`), polling лаунчера
(`LoginScreen.tsx:270`, `AccountSection.tsx:109`, `App.tsx:132`),
движок БД (`crates/store/Cargo.toml` — sqlx/PostgreSQL).

---

## 1. Таблица находок

| № | Серьёзность | Что | Предлагаемая правка |
|---|---|---|---|
| 1 | **КРИТИЧНАЯ** | **Матрица совместимости переходного периода не определена.** §2.2 говорит «клиент по замороженному контракту → потом gRPC», §2.26 — «HTTP умирает», repos.md — «совместимость v1 прокси-слоем на время перехода». Три документа описывают три разные фазы, но нигде не сказано, **какие из 4 комбинаций {старый лаунчер Ромы, наш клиент} × {старый сервер, наш сервер} должны работать и кто обслуживает старый лаунчер после смены сервера**. Это блокирует дизайн proto (нужен ли вообще v1-совместимый слой в новом сервере). | Зафиксировать матрицу (см. §5): наш сервер обязан обслуживать HTTP/JSON v1 в точности по `backend-contract.md` до sunset старого лаунчера — не «прокси-слоем на время», а **первоклассным фасадом** наравне с yggdrasil-facade, с датой sunset и телеметрией остаточных v1-клиентов. Правка в §2.26: добавить явную фразу про v1-фасад и критерий выключения (напр. «<1% сессий на v1 в течение 2 недель»). |
| 2 | **КРИТИЧНАЯ** | **Миграция данных PostgreSQL Ромы не спланирована.** repos.md говорит «`store`: PostgreSQL (sqlx), **миграции**» — но это миграции схемы нового сервера. Ни SPEC, ни repos.md не отвечают: новый сервер стартует на той же БД (совместимая схема) или рядом (ETL)? В старой БД живут: аккаунты (argon2-хэши паролей!), сессии, скины/плащи, CAS-файлы, сборки, новости, гайды, монеты, статистика, TG-привязки, таблица миграций sqlx (`_sqlx_migrations`). Если схема несовместима — нужен одноразовый ETL с окном даунтайма, и его нет в плане. | Добавить в план этап «данные»: (а) новый `store` стартует с `CREATE` всех своих таблиц **под новыми именами/схемой** (`stardust2.*`) в той же PostgreSQL — старая БД не трогается; (б) ETL-скрипт `legacy-import` (аккаунты+хэши+скины переносятся как есть — argon2-хэши и PNG не зависят от схемы; сборки пересобираются в новый CAS); (в) репетиция ETL на копии прода до переключения; (г) запись в repos.md §2: «миграции = sqlx-миграции новой схемы + одноразовый legacy-import». |
| 3 | **ВЫСОКАЯ** | **Загрузка файлов сборки (CAS-upload) в gRPC-скоупе §2.26 не упомянута вообще, и gRPC для неё хуже HTTP.** Сейчас админка заливает jar'ы сборки по HTTP (тело до 16 МБ на запрос, файлы сборки — сотни МБ суммарно). В proto это ляжет как client-streaming `bytes chunks` — потеряешь: resume (обрыв на 90% = заново), Range, параллельные чанки, проксируемость nginx'ом без gRPC-смекалки. | Правка §2.26, явная строка: **загрузка файлов сборки — HTTP** (`PUT /files/<sha1>` в крейте `files`, идемпотентно по sha1, resume через повторный PUT с offset-заголовком или tus). gRPC — только метаданные (`CreateBuild`, `AddBuildFile(sha1, path, …)` после того как файл уже в CAS). Референс-паттерн: Git LFS. |
| 4 | **ВЫСОКАЯ** | **HTTP-граница в плане фрагментирована и неполна.** §2.26 фиксирует Yggdrasil; repos.md добавляет `files` (Range). Но нигде не названы: (а) **скины/плащи/текстуры** — `GET /api/skin/:uuid`, `/api/cape/:uuid`, `/textures/:hash` — бинарные PNG, отдаются **публично без авторизации**, кешируются `max-age=31536000`, дергаются вебом и игрой; (б) `/authlib-injector.jar` — бинарь с кешем. Тащить их в gRPC = потерять CDN-кешируемость и получить +33% на base64 в unary или нестандартный стриминг для двух килобайт. | Правка §2.26: дописать границу полностью — «HTTP навсегда: (1) Yggdrasil-фасад целиком, включая `/textures/:hash` и `GET /` meta; (2) `/files/*` раздача + Range; (3) скины/плащи на скачивание (`GET` бинарь); (4) authlib-injector meta+jar; (5) загрузка CAS (находка 3); (6) legacy v1-фасад (находка 1). gRPC — всё остальное, включая **метаданные** скинов (модель/источник — в unary, картинка — по URL)». |
| 5 | **ВЫСОКАЯ** | **`AuthResponse.token` — Bearer в метаданных gRPC; смена транспорта ломает модель ошибок и rate-limit, если не спроектировать явно.** Контракт держится на HTTP-статусах (401/403 = сессия протухла → оффлайн-логика лаунчера; 429 = rate-limit; `{"error":"..."}` текстами, которые показываются пользователю дословно — на русском). В gRPC это `UNAUTHENTICATED`/`RESOURCE_EXHAUSTED` + details. Молчаливая замена убьёт оффлайн-деградацию (§4.1 аудита) и тексты ошибок. | В stardust-proto зафиксировать: (а) interceptor auth → `SessionToken` из `authorization: Bearer` (тот же формат токена, чтобы v1-фасад и gRPC работали с одним store); (б) единый `ErrorDetail` в `google.rpc.Status.details` с машинным `code` (enum) + `message` (тот же русский текст, что v1) — клиент маппит код в типстейт оффлайна; (в) rate-limit 5/60с на IP переносится в gRPC-интерсептор на auth-методах (иначе дыра: HTTP лимит был, gRPC — нет). |
| 6 | **ВЫСОКАЯ** | **Админские эндпоинты (≈45 роутов) не попали в скоуп дизайна proto.** §2.26 перечисляет «админка» одним словом, repos.md — `admin-proxy`. Но админка — это больше половины поверхности сервера: builds CRUD + upload + sync-to-panel, accounts (ban/role/password/badges/coins), news/guides CRUD, seasons+archive, releases/channels (GitHub-интеграция), settings (SFTP/GitHub/TG-секреты), backup, server logs/telemetry, deploy-mod. Если proto-дизайнер начнёт с лаунчерной части, админка родится «как получится» — а в ней живут секреты (SETTING_SFTP_PASSWORD и пр.) и 5 server-stream статусов (находка 8). | В repos.md §3: proto-фазы — `stardust.v1.auth/skin/stats/content` (лаунчер) и `stardust.v1.admin.*` (админка) проектируются **вместе**, т.к. делят store и CAS. Отдельный сервис `AdminService` с mTLS/admin-токеном в метаданных, НЕ через тот же Bearer пользователя (сейчас admin-auth — отдельный `require_admin`; сохранить разделение). |
| 7 | **СРЕДНЯЯ** | **Yggdrasil-фасад: список в контракте полон (проверено по роутам 171-228), но SPEC §2.26 называет подмножество усечённо и теряет три вещи:** (а) `GET /` meta — лаунчер делает prefetch и суёт в JVM (`-Dauthlibinjector.yggdrasil.prefetched`), без него authlib-injector не стартует; (б) `POST /api/profiles/minecraft` — batch-резолв имён, его дёргает серверный мод/игра; (в) `GET /api/server/customization` и `POST /api/server/telemetry` — уже не Yggdrasil, но **тоже HTTP навсегда** (их дёргает Minecraft-мод на сервере Ромы, который не будет говорить gRPC из JVM... хотя — см. находку: мод наш, Kotlin+Rust, решение открытое в repos.md §4). | Правка §2.26: список фасада — «authenticate, refresh, validate, invalidate, join, hasJoined, profile/:uuid, profiles-by-name, textures/:hash, GET / meta, certificates (feature-flagged)». И отдельно решить (раздел 8 SPEC): мод на сервере — HTTP `/api/server/*` или gRPC? Рекомендация: оставить HTTP (мод дёргает раз в N минут, gRPC-клиент в JVM = +2 МБ зависимостей ради двух GET'ов); repos.md §4 закрыть словом «HTTP». |
| 8 | **СРЕДНЯЯ** | **Server-streaming покрывает не все polling-циклы, и два из них вообще не про лаунчер.** Аудит насчитывает: (а) 2FA approve — поллер 2с (`LoginScreen.tsx:270`) → server-stream `WatchChallenge(challenge)` ✅; (б) привязка TG — поллер 3с (`AccountSection.tsx:109`) → тот же `WatchChallenge` ✅; (в) `game_running` — поллер 1.5с, но это **локальный** фронт↔Tauri, сети нет — умирает сам в акторной модели, сервер не при делах; (г) stats-poller 15 мин → заменяется push по событию `hasJoined` (единственная точка обновления `lastJoinedAt`) + `record_session`; (д) **SFTP-деплой сборки на панель** — `sync-to-panel/status`, поллер 1с из админки (`buildActions.tsx:175`) → server-stream `WatchSyncToPanel(build_id)`; (е) `deploy-mod/status`, `seasons/archive-status`, `releases/promote-status`, `set-latest-status` — ещё 4 поллера админки → server-stream или long-unary `WaitTask(task_id)`; (ж) автоапдейт 30 мин — это GitHub Releases, вне нашего сервера, остаётся polling по TTL (это нормально). | В proto: единый паттерн «задача» — `Task{id, state, phase, progress{current,total,counters}, error?}` + `WatchTask(id) → stream Task` для всех фоновых операций админки (5 штук) вместо 5 разных status-сообщений. Для 2FA — `WatchChallenge` с таймаутом = TTL челленджа (5 мин), терминальные статусы `approved/denied/expired` как oneof. Правка §2.26: «умирает polling: 2FA (2с), TG-link (3с), админские задачи (1с)». |
| 9 | **СРЕДНЯЯ** | **Стриминг вместо polling создаёт три новых обязательства, которых в плане нет:** (а) server-stream не переживает рестарт сервера — админка сейчас ловит это как `state=idle` («сервер перезапущен?» — `buildActions.tsx:326`); надо явный `reconnect + rewatch`, а статусы задач — **persist в store**, не в `Mutex<SyncStatus>` в памяти, как сейчас (`main.rs:87-94` — рестарт теряет статус, админка это уже обрабатывает костылём); (б) stream-лимиты: 200 клиентов с `WatchChallenge` = 200 открытых HTTP/2-потоков — дёшево, но нужен max_concurrent_streams и таймаут на стрим (иначе мёртвые клиенты висят); (в) nginx/ingress перед сервером должен пропускать h2c/gRPC и не резать long-lived stream'ы по idle-таймауту (60с дефолт убьёт 5-минутный 2FA-стрим!). | (а) Задачи админки — таблица `tasks` в PostgreSQL, стрим = подписка на NOTIFY или поллинг store внутри сервера; (б) в SPEC §3 (бюджеты сервера): max streams/conn, stream TTL = TTL сущности +grace; (в) деплой-примечание: `proxy_read_timeout` ≥ 10 мин для gRPC-роутов или server-side keepalive pings каждые 30с (tonic `http2_keep_alive_interval`). |
| 10 | **СРЕДНЯЯ** | **TG-бот и 2FA-flow: gRPC меняет топологию, а не только транспорт.** Сейчас tg-bot (long polling к Telegram API) и auth-server ходят в **общий PostgreSQL** напрямую (`crates/store/telegram.rs`): бот пишет `answer_challenge`, auth-server читает. В новой раскладке repos.md делает `tg-bot` отдельным крейтом/сервисом — но не говорит, остаётся ли shared-БД (тогда `tg-bot` — это второй сервис с прямым доступом к store, нарушение «один бэкенд») или бот становится gRPC-клиентом `stardust.v1` (`AnswerChallenge` RPC). Второе чище, но тогда в proto нужен service-to-service метод с отдельным токеном — и это надо спроектировать (сейчас нет). Также: сообщения «не разрешённый мод» админам с кнопкой бана (`CALLBACK_BAN_HOUR`) — это **admin-действие из TG-бота**, т.е. боту нужны и admin-RPC. | repos.md §2, `tg-bot`: «бот — gRPC-клиент сервера, прямого доступа к PostgreSQL нет» + в proto: `stardust.v1.internal.BotService { AnswerChallenge, SendChallenge, BanAccount, NotifyExternalMods }` с server-to-server токеном (аналог нынешнего `server_telemetry`). Плюс: 2FA-flow на стриме — бот жмёт кнопку → `AnswerChallenge` → store обновляет → **сервер пушит в `WatchChallenge` стрим клиента**. Это единственный честный способ заменить polling: событие должно доходить до стрима через механизм внутри сервера (LISTEN/NOTIFY по challenge_id — PostgreSQL это даёт из коробки). |
| 11 | **СРЕДНЯЯ** | **Простые публичные GET'ы (новости, гайды, лидерборды, сезоны, манифест) — спорный кандидат на gRPC.** Они без авторизации, кешируемы CDN'ом, читаются вебом (сайт сервера, admin-web public-части). gRPC из браузера = grpc-web (третий протокол!) или прокси. Лаунчеру — без разницы, ему unary удобнее. | Честная граница: **для лаунчера — gRPC** (`ContentService.GetManifest/GetNews/…`), **публичные HTTP-GET'ы сохранить** read-only для веба/CDN поверх того же сервиса (как Yggdrasil-фасад — фасад, не дубль логики). Манифест особый: он сейчас кешируется лаунчером с fallback (`cached-manifest.json`); gRPC-версия должна отдавать `etag`/версию сборки, чтобы синк мог спросить «не изменилось?» дёшево — сейчас это GET с полным телом. Правка §2.26: публичный read-фасад назван явно. |
| 12 | **НИЗКАЯ** | **`buf breaking` — хорошо, но недостаточно.** Append-only поля в proto защищают схему, но не семантику: `LoginResult` сейчас — tagged enum с русскими текстами; в proto это oneof. Дисциплина «не менять смысл поля» буфом не проверяется. | repos.md §3: кроме `buf breaking` — compat-тесты: golden-файлы JSON v1 ↔ proto-эквиваленты (repos.md уже обещает JSON-контракт как тест-фикстуры — расширить: каждый v1-ответ из `backend-contract.md` имеет proto-парный fixture, CI сверяет round-trip). |
| 13 | **НИЗКАЯ** | **Краш-репорты (тело до ~900 КБ × 4 поля логов) — на границе удобства gRPC.** Unary с bytes-полями норм (не base64! — в отличие от нынешнего JSON, который раздувает логи на 33%), но дефолтный лимит сообщения tonic 4 МБ близок. | В proto: `ReportCrash` с bytes-полями (не string), лимит сообщения сервера поднять явно (16 МБ как сейчас), клиент режет хвосты до лимита ДО отправки (как сейчас ≤900 КБ/поле). Не находка-блокер, просто не забыть в proto-дизайне. |
| 14 | **НИЗКАЯ** | **Лимиты тела и rate-limits v1 надо перенести в gRPC явно**, иначе новый сервер регрессирует по защите: `MAX_BODY_BYTES=8МБ` (auth), 16 МБ (admin), 5/60с auth, 30/60с server-customization. tonic-дефолты ≠ эти числа. | В repos.md §2 `server`: таблица лимитов (message size, rate per method group) — копией из `backend-contract.md` §0; CI-тест «429/RESOURCE_EXHAUSTED на 6-м логине за минуту». |

---

## 2. Таблица маппинга: эндпоинт → RPC

Пакеты: `stardust.v1.auth` (AuthService), `stardust.v1.account` (AccountService),
`stardust.v1.skin` (SkinService), `stardust.v1.stats` (StatsService),
`stardust.v1.content` (ContentService), `stardust.v1.admin` (AdminService),
`stardust.v1.internal` (BotService/ServerService). HTTP = остаётся HTTP-фасадом.

### Auth-server, пользовательские (лаунчер)

| HTTP v1 | gRPC / судьба | Комментарий |
|---|---|---|
| `POST /api/register` | `auth.Register` | текст ошибок валидации — в ErrorDetail |
| `POST /api/login` | `auth.Login` | oneof: `ok` / `two_factor_required{challenge, hint, button_approval}` |
| `POST /api/login/2fa` | `auth.SubmitChallengeCode` | общий для трёх flow (purpose в challenge) |
| `POST /api/login/2fa/status` | **`auth.WatchChallenge` (server-stream)** | polling 2с умирает; терминалы oneof |
| `POST /api/login/passwordless` | `auth.LoginPasswordless` | возвращает challenge |
| `POST /api/login/passwordless/status` | `auth.WatchChallenge` (тот же) | |
| `POST /api/password/reset` | `auth.ResetPasswordStart` | `button_approval=false` |
| `POST /api/password/reset/status` | `auth.WatchChallenge` (peek-семантика) | approved без сессии — `approved.auth` пуст |
| `POST /api/password/reset/confirm` | `auth.ResetPasswordConfirm` | IP-совпадение — из peer-метаданных gRPC |
| `GET /api/session` | `auth.GetSession` | `UNAUTHENTICATED` ↔ 401-матрица оффлайна |
| `POST /api/logout` | `auth.Logout` | идемпотентно |
| `GET /api/account` | `account.Get` | |
| `POST /api/account/username` | `account.ChangeUsername` | |
| `POST /api/account/password` | `account.ChangePassword` | |
| `POST /api/account/delete` | `account.Delete` | |
| `POST /api/account/telegram/start` | `account.TelegramLinkStart` | |
| `POST /api/account/telegram/unlink` | `account.TelegramUnlink` | |
| (поллер привязки TG в фронте) | **`account.WatchTelegramLink` (server-stream)** или `auth.WatchChallenge` | поллер 3с (`AccountSection.tsx:109`) умирает |
| `GET /api/profile/:uuid` | `account.GetProfile(uuid)` | публичный |
| `GET /api/me/customization` | `account.GetCustomization` | ⚠️ proto единообразен — v1-расхождение регистров умирает само |
| `PUT /api/me/active` | `account.SetActive` | |
| `GET /api/skin/:uuid` | **HTTP** (бинарь, публичный, кеш) | метаданные модели — в `skin.GetInfo` |
| `GET /api/cape/:uuid` | **HTTP** | |
| `POST /api/skin/import` | `skin.Import` | |
| `POST /api/skin/upload` | `skin.Upload` | png как `bytes`, не base64 (−33%) |
| `GET /api/stats` | `stats.Get` | |
| `POST /api/stats/session` | `stats.RecordSession` | idempotency-key в сообщении (лечит F-16) |
| `GET /api/coins` | `stats.GetCoins` или отдельный `coins.Get` | |
| `POST /api/report-crash` | `stats.ReportCrash` | bytes-поля, лимит 16 МБ |
| `POST /api/news/seen` | `content.MarkNewsSeen` | |
| `POST /api/report-external-mods` | `stats.ReportExternalMods` | всегда OK — семантику сохранить |

### Auth-server, серверные (мод на игровом сервере, dedicated)

| HTTP v1 | gRPC / судьба | Комментарий |
|---|---|---|
| `POST /api/server/report-crash` | `internal.ServerService.ReportCrash` | токен `server_telemetry` → metadata |
| `GET /api/server/customization` | **HTTP** (рекомендация) или `internal.ServerService.GetCustomization` | мод говорит HTTP сегодня; решение — в раздел 8 SPEC (находка 7) |
| `POST /api/server/telemetry` | **HTTP** (рекомендация) или `internal.ServerService.Heartbeat` | — |

### Yggdrasil-сабсет — ВЕСЬ остаётся HTTP (yggdrasil-facade)

`GET /` (meta, prefetch!), `POST /authserver/authenticate`, `…/refresh`,
`…/validate`, `…/invalidate`, `POST /sessionserver/session/minecraft/join`,
`GET …/hasJoined`, `GET …/profile/:uuid`, `POST /api/profiles/minecraft`,
`POST /minecraftservices/player/certificates` (feature-flag), `GET /textures/:hash`.
Проверено по роутам — контракт полон, находок по составу нет (есть по формулировке §2.26 — находка 7).

### Admin-server, публичные (лаунчер)

| HTTP v1 | gRPC / судьба | Комментарий |
|---|---|---|
| `GET /manifest` | `content.GetManifest` | добавить версию/etag сборки для дешёвого «не изменилось?»; публичный HTTP-GET оставить фасадом для веба |
| `GET /news` | `content.GetNewsHighlight` | HTTP-фасад read-only для веба/CDN |
| `GET /news/all` | `content.ListNews` | — |
| `GET /public/guides` | `content.ListGuides` | — |
| `GET /public/guides/:slug` | `content.GetGuide` | — |
| `GET /public/leaderboards` | `content.GetLeaderboards` | — |
| `GET /public/seasons` | `content.ListSeasons` | — |
| `GET /public/seasons/:id/leaderboards` | `content.GetSeasonLeaderboards` | — |
| `GET /authlib-injector/latest.json` | **HTTP** | лаунчер качает jar; meta кешируется |
| `GET /authlib-injector.jar` | **HTTP** | бинарь + кеш |
| `GET /files/<sha1>` | **HTTP + Range** | CAS-раздача; см. находку 3 (загрузка — тоже HTTP) |

### Admin-server, админские (admin-web через HTTP→gRPC прокси) — НЕ покрыты планом явно (находка 6)

Все → `stardust.v1.admin.AdminService` (~45 методов, по группам):
`Login/Me/Logout`; `Get/UpdateSettings` (SFTP/GitHub/TG-секреты — **write-only**,
сервер не отдаёт обратно, как сейчас); `List/Create/Update/Delete News|Guides`;
`List/Create/Get/Clone/Activate Build`, `GetBuildFolderArchive`,
**`UploadBuildFile` → HTTP в `files`** (находка 3), `BuildCheck`, `DepsCheck`;
`SyncToPanel(build_id)` → возвращает `task_id` + **`WatchTask` (server-stream)**;
`SyncStats`, `RunBackup` + `WatchTask`; `GetServerTelemetry`, `ListServerLogs`,
`GetServerLog`; `ResetFingerprint`; `List/Get Accounts`, `Ban/Unban`,
`SetRole`, `SetPassword`, `GetAccountStats`, `GrantCoins`, `SetBadges`,
`SetGradients`, `SetActive`; `List/Create Badges|Gradients`;
`DeployMod` + `WatchTask`; `ListSeasons`, `ArchiveSeason` + `WatchTask`;
`ListReleases`, `ListLauncherChannels`, `ListBuildRuns`, `PromoteRelease` +
`WatchTask`, `SetLatest` + `WatchTask`. Health → gRPC health-check protocol.

---

## 3. Граница «gRPC для X, HTTP для Y» (итоговая рекомендация)

**HTTP навсегда (6 категорий):**
1. **Yggdrasil-фасад целиком** (+`/textures/:hash`, `GET /` meta) — территория authlib-injector, не наша.
2. **`/files/*` раздача + Range/resume** — CDN, nginx, докачка. У Ромы 206 работает (SPEC §2.22), терять это ради чистоты протокола — вред.
3. **CAS-загрузка сборок админом** — resume и параллельность важнее unary-эстетики (Git LFS-паттерн: gRPC для метаданных, HTTP для байтов).
4. **Скины/плащи на скачивание** — публичные, кешируемые, бинарные.
5. **`/authlib-injector.jar` + latest.json** — бинарь с кешем.
6. **Legacy v1 HTTP/JSON-фасад** — пока жив хоть один старый лаунчер (находка 1).

**gRPC (всё остальное):** auth/2FA/аккаунт/скины-метаданные/статистика/монеты/
краши/контент-API для лаунчера/админка целиком/сервис-сервис (бот, телеметрия
— если решим gRPC для мода).

**Server-streaming вместо polling:** `WatchChallenge` (2FA, passwordless,
reset — 3 flow одним методом), `WatchTelegramLink`, `WatchTask` (5 админских
фоновых задач), stats-push по событию. **Не трогаем:** `game_running`
(локальный, умрёт сам в акторной модели), автоапдейт (GitHub, чужой сервер),
пинг сервера (MC-протокол, не наш).

---

## 4. Матрица совместимости переходного периода (к находке 1)

| Клиент ↓ / Сервер → | Старый бэкенд Ромы | Новый stardust-server |
|---|---|---|
| **Старый лаунчер Ромы (Tauri)** | ✅ статус-кво | ✅ **обязан** работать через legacy v1-фасад до sunset (иначе флот игроков отваливается в момент переключения сервера) |
| **Наш клиент, фаза 1 (HTTP)** | ✅ по замороженному контракту (§2.2) | ✅ через тот же v1-фасад (dogfood нового сервера до gRPC-миграции клиента!) |
| **Наш клиент, фаза 2 (gRPC)** | — (не требуется) | ✅ нативно |

Ключевая выгода этой матрицы: новый сервер выкатывается и обкатывается
**до** миграции клиента на gRPC — риски разнесены по времени. Sunset
v1-фасада — по телеметрии остаточных клиентов.

**Игра (authlib-injector) и серверный мод** — вне матрицы: HTTP в обе фазы.

---

## 5. Что взять в SPEC одной строкой

> §2.26 дополняется: «HTTP навсегда: Yggdrasil-фасад, /files (раздача+загрузка
> CAS с Range), скины/плащи GET, authlib-injector, публичный read-фасад контента,
> legacy v1-фасад до sunset. Данные: новая схема в той же PostgreSQL +
> одноразовый legacy-import с репетицией. Стриминг: WatchChallenge,
> WatchTelegramLink, WatchTask (задачи персистентны в store). TG-бот —
> gRPC-клиент internal-сервиса, shared-БД умирает».

---
*Ревью подготовлено по состоянию на 19.10.2026; источники: SPEC v0.3,
backend-contract.md, repos.md, r5-formal.md, stardust-ref (auth-server
main.rs:171-228, admin-server main.rs:87-94/314-456/2039-2316,
admin-web buildActions.tsx:160-355, launcher LoginScreen.tsx:270,
AccountSection.tsx:109, crates/store/Cargo.toml).*
