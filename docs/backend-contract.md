# Backend-контракт StarDust — референс для нового лаунчера

> Источник истины: `stardust-ref` (замороженный бэкенд). Все ссылки `file:line`
> указывают в `/home/nika/stardust-ref`. Это **референс**, по которому пишется
> новый клиент; бэкенд менять нельзя — клиент обязан говорить с ним «как есть».
>
> Пространства путей:
> - `crates/protocol/src/lib.rs` — общие DTO (потребители: оба сервера и лаунчер).
> - `crates/auth-server/src/main.rs` — auth-сервер, дефолт `127.0.0.1:8080`.
> - `crates/admin-server/src/main.rs` — admin-сервер, дефолт `127.0.0.1:8081`.
> - `launcher/src-tauri/src/backend.rs` — HTTP-клиент лаунчера (auth + admin + manifest).
> - `launcher/src-tauri/src/minecraft.rs` — запуск игры (javaagent, prefetch meta, join).

---

## 0. Базовые адреса и пространства

| Назначение | Значение | Источник |
|---|---|---|
| Auth base URL (прод) | `https://auth.zeragorn.xyz` | `backend.rs:20` |
| Admin base URL (прод) | `https://admin.zeragorn.xyz` | `backend.rs:24` |
| Переопределение auth | env `LAUNCHER_AUTH_URL` | `backend.rs:30` |
| Переопределение admin | env `LAUNCHER_ADMIN_URL` | `backend.rs:42` |
| Files base URL (прод) | `https://admin.zeragorn.xyz/files` | `deploy/.env.example:31` |
| GitHub Releases API | `https://api.github.com/repos/Zeragorn-ru/stardust/releases` | `update.rs:17` |

Авторизация пользователя — `Authorization: Bearer <token>` (сессионный токен из `AuthResponse.token`).
Сервер-сервер (telemetрия, server-crash) — отдельный токен из настроек (`server_telemetry`), сравнение `constant_time_eq` (`main.rs:1553-1567`).

Версионирования API **нет**: ни префиксов `/v1`, ни capability-handshake. Договор
клиент↔сервер — только форматом JSON и полем `loader.kind` в манифесте
(`vanilla/fabric/quilt/forge/neoforge`, `lib.rs:194-202`).

**Rate-limit:** 5 запросов / 60 с на IP на чувствительных auth-эндпоинтах
(`AUTH_RATE_MAX=5`, `AUTH_RATE_WINDOW_SECS=60`, `main.rs:312-313`). При превышении — `429 {"error":"…"}`.

**Лимит тела запроса:** auth-server `8 МБ` (`MAX_BODY_BYTES`, `main.rs:317`), admin-server общий `16 МБ` (`MAX_JSON_BODY_BYTES`, `main.rs:462-468`).

---

## 1. crates/protocol — все DTO

Все DTO живут в `crates/protocol/src/lib.rs`. Ниже — точные serde-поля
(имена в JSON), типы, Option, дефолты, rename/tag.

### 1.1 Новости и контент

**`NewsSummary`** — `lib.rs:9`, `#[serde(rename_all = "camelCase")]`
```json
{ "id": 0, "title": "", "excerpt": "", "authorName": "", "pinned": false, "createdAt": "", "updatedAt": "" }
```

**`NewsPost`** — `lib.rs:22`, camelCase. Те же поля, но `markdown` вместо `excerpt`.

**`NewsHighlight`** — `lib.rs:35`, camelCase
```json
{ "featured": NewsSummary|null, "latestUpdatedAt": "ISO"|null }
```
`featured` — закреплённая или последняя новость; `Option` → может отсутствовать/null.

**`Guide`** — `lib.rs:43`, camelCase
```json
{ "id":0, "slug":"", "title":"", "excerpt":"", "category":"", "markdown":"",
  "authorName":"", "published":false, "createdAt":"", "updatedAt":"" }
```

**`CoinTransaction`** — `lib.rs:58`, camelCase: `{id, amount, reason, createdAt}`.

**`CoinAccount`** — `lib.rs:67`, camelCase: `{balance, history: CoinTransaction[]}`.

**`LeaderboardEntry`** — `lib.rs:75`, camelCase: `{rank, username, value}`.

**`Leaderboards`** — `lib.rs:84`, camelCase: `{playtime:[], deaths:[], blocksMined:[], distance:[]}`.

### 1.2 Формат Manifest (сборка модпака)

**`Manifest`** — `lib.rs:208`. Поля верхнего уровня:
| JSON-поле | Rust-тип | serde | Примечание |
|---|---|---|---|
| `name` | `String` | `#[serde(default)]` | имя сборки для UI; при отсутствии — `""` |
| `version` | `String` | — | обязательное |
| `loader` | `LoaderInfo` | — | обязательное |
| `files` | `Vec<FileEntry>` | — | обязательное |
| `externalModPolicy` | `Option<ExternalModPolicy>` | `default`, rename, `skip_serializing_if = Option::is_none` | подставляется сервером в `manifest()` (admin `main.rs:5529`) |
| `modProfiles` | `Vec<ModProfile>` | `default`, rename, `skip_serializing_if = Vec::is_empty` | мета-описания пресетов |

**`LoaderInfo`** — `lib.rs:185`
```json
{ "minecraft": "1.21.1", "kind": LoaderKind, "version": "..." }
```

**`LoaderKind`** — `lib.rs:194`, `#[serde(rename_all = "lowercase")]`:
`"vanilla" | "fabric" | "quilt" | "forge" | "neoforge"`.

**`Side`** — `lib.rs:92`, `rename_all = "lowercase"`: `"client" | "server" | "both"`.
`on_client()` истинно для `client|both` (`lib.rs:105`), `on_server()` для `server|both` (`lib.rs:110`).

**`FileKind`** — `lib.rs:116`, lowercase: `"mod" | "config" | "resource" | "other"`.

**`FileEntry`** — `lib.rs:126` (без `rename_all`; имена полей задаются явно):
| JSON-поле | Rust-тип | serde | Дефолт/примечание |
|---|---|---|---|
| `path` | `String` | — | относительный путь от `.minecraft`, напр. `mods/sodium.jar` |
| `url` | `String` | — | абсолютный URL скачивания; строится как `files_base_url + "/" + storage_key` (`build.rs:600`) |
| `sha1` | `String` | — | hex |
| `size` | `u64` | — | байты |
| `side` | `Side` | — | |
| `kind` | `FileKind` | — | |
| `overwrite` | `bool` | `#[serde(default = "default_true")]` | по умолчанию `true`; для конфигов — `false` |
| `optional` | `bool` | `#[serde(default)]` | по умолчанию `false` |
| `enabledByDefault` | `bool` | `default = default_true`, rename | по умолчанию `true` |
| `modId` | `Option<String>` | `default`, rename, `skip_serializing_if = Option::is_none` | только для `optional` |
| `displayName` | `Option<String>` | `default`, rename, `skip_serializing_if = Option::is_none` | |
| `description` | `Option<String>` | `default`, `skip_serializing_if = Option::is_none` | |
| `conflictsWith` | `Vec<String>` | `default`, rename, `skip_serializing_if = Vec::is_empty` | modId конфликтующих |
| `profiles` | `Vec<String>` | `default`, rename, `skip_serializing_if = Vec::is_empty` | ключи из `modProfiles`; пусто = общий мод |

> **Замечание по `conflictsWith`:** в БД не хранится; в `BuildFileRow::to_entry`
> всегда пустой `Vec::new()` (`build.rs:611-613`). Конфликты сейчас задаются
> либо вручную в JSON манифеста, либо статически в лаунчере (`modpack::KNOWN_CONFLICTS`).

**`ModProfile`** — `lib.rs:232`, camelCase: `{key, name, description?}`.

**`ExternalModPolicy`** — `lib.rs:245`, camelCase: `{allowlist:[], blockRules:[]}`.

**`ExternalModAllowlistEntry`** — `lib.rs:255`, camelCase: `{id, modId, jarName, sha256, createdAt}`.

**`ExternalModBlockRule`** — `lib.rs:266`, camelCase: `{id, sha256?, nameSubstring?, createdAt}`.

### 1.3 Аккаунт / авторизация

**`PlayerProfile`** — `lib.rs:294`, camelCase:
```json
{ "id": "uuid-no-dashes", "name": "Steve",
  "activeBadge": Badge|null, "activeGradient": Gradient|null,
  "ban": BanInfo|null, "newsSeenAt": "ISO"|null }
```
- `id` — UUID **без дефисов** (формат Mojang), генерируется сервером (`lib.rs:296`).
- `activeBadge`, `activeGradient`, `ban`, `newsSeenAt` — `Option`, `skip_serializing_if = Option::is_none` (в JSON отсутствуют при `None`).

**`BanInfo`** — `lib.rs:316`, camelCase: `{bannedUntil?: "ISO"|null, reason?: string|null}`; оба `Option`, при `None` опускаются. `bannedUntil = None` — бан навсегда.

**`Badge`** — `lib.rs:327`, camelCase: `{id:i32, emoji, label, description (default ""), color}`.

**`Gradient`** — `lib.rs:339`, camelCase: `{id:i32, label, description (default ""), colorStart, colorEnd}`.

**`PlayerCustomization`** — `lib.rs:351`, camelCase:
```json
{ "availableBadges": Badge[], "availableGradients": Gradient[],
  "activeBadgeId": i32|null, "activeGradientId": i32|null,
  "ownedBadgeIds"?: i32[]|null, "ownedGradientIds"?: i32[]|null }
```
`activeBadgeId`/`activeGradientId` — обязательные поля, могут быть `null` (не `skip_serializing_if`). `ownedBadgeIds`/`ownedGradientIds` — `Option`, опускаются при `None` (auth-server `me_customization` всегда шлёт `None`, `main.rs:1762-1763`).

**`ServerPlayerCustomization`** — `lib.rs:365`, **snake_case** (для Java-мода, НЕ camelCase):
```json
{ "badge":?, "badge_label":?, "badge_description":?, "badge_color":?, "name_color":?,
  "gradient_label":?, "gradient_description":?, "gradient_start":?, "gradient_end":? }
```
Все поля `Option<String>`.

**`Credentials`** — `lib.rs:378`, без rename: `{username, password}`.

**`AuthResponse`** — `lib.rs:388`, без rename: `{profile: PlayerProfile, token: String}`.
`token` — временный токен сессии, хранится в памяти, используется как Bearer.

**`LoginResult`** — `lib.rs:403`, `#[serde(tag = "status", rename_all = "snake_case")]`, `large_enum_variant`:
```json
{ "status": "ok", "profile": {...}, "token": "..." }
{ "status": "two_factor_required", "challenge": "...", "hint"?: "...", "buttonApproval": bool }
```
- Вариант `Ok(AuthResponse)` вливается в объект (untagged-поля AuthResponse).
- `two_factor_required`: `hint` — `Option`, опускается при `None`; `buttonApproval` — `#[serde(rename, default)]`, обязателен на выводе.

**`TwoFactorRequest`** — `lib.rs:421`, без rename: `{challenge, code}`.

**`ChallengeStatusRequest`** — `lib.rs:429`, без rename: `{challenge}`.

**`ChallengeStatus`** — `lib.rs:440`, `tag = "status"`, snake_case:
```json
{ "status": "pending" }
{ "status": "approved", "auth"?: AuthResponse|null }
{ "status": "denied" }
{ "status": "expired" }
```
- `approved.auth` — `Option`, опускается при `None`. При входе — `Some`, при сбросе пароля — `None` (нужен отдельный вызов `reset/confirm`).

**`PasswordlessLoginRequest`** — `lib.rs:456`, без rename: `{username}`.

**`PasswordResetRequest`** — `lib.rs:558`, без rename: `{username}`.

**`PasswordResetConfirm`** — `lib.rs:563`: `{challenge, code, newPassword}` (`newPassword` — rename).

**`TelegramLinkResponse`** — `lib.rs:572`:
```json
{ "code": "...", "botUsername"?: "...", "deepLink"?: "..." }
```
`botUsername`/`deepLink` — `Option`, опускаются при `None`.

**`SessionResponse`** — `lib.rs:589`, без rename: `{profile: PlayerProfile}`.

**`AccountInfo`** — `lib.rs:595`:
```json
{ "profile": PlayerProfile, "telegramLinked": bool, "isAdmin": bool, "ban"?: BanInfo|null }
```
`telegramLinked` и `isAdmin` — переименованы явно; `ban` опускается при `None`.

**`ChangeUsernameRequest`** — `lib.rs:610`: `{newUsername}`.

**`ChangePasswordRequest`** — `lib.rs:617`: `{currentPassword, newPassword}`.

**`DeleteAccountRequest`** — `lib.rs:626`, без rename: `{password}`.

**`SkinModel`** — `lib.rs:632`, `rename_all = "lowercase"`, `Default = Classic`: `"classic" | "slim"`.

**`SkinImportRequest`** — `lib.rs:644`:
```json
{ "uuid": "...", "source": "...", "keepSynced": false }
```
`keepSynced` — `#[serde(default)]` → `false`. `uuid` — наш аккаунт; `source` — ник Mojang или UUID.

**`SkinUploadRequest`** — `lib.rs:659`:
```json
{ "uuid": "...", "pngBase64": "...", "model": "classic" }
```
`pngBase64` — rename; `model` — `#[serde(default)]` → `classic`. PNG в base64 без префикса `data:`.

**`PlayerStats`** — `lib.rs:672`:
```json
{ "playtimeSeconds": 0, "lastJoinedAt": "ISO"|null }
```
Оба поля переименованы; `lastJoinedAt` опускается при `None`.

**`RecordSessionRequest`** — `lib.rs:683`: `{durationSeconds: i64, launchedAt: "ISO"}`.

---

## 2. HTTP-эндпоинты auth-server (дёргает лаунчер)

База: `base_url()`. Формат ошибки — всегда `{"error": "..."}` (`main.rs:268-282`).
Единая мапа StoreError → статус: `NameTaken→409`, `NotFound→404`, `BadPassword→401`,
`TooMany→429`, `Backend→500` (`main.rs:284-305`).

### 2.1 Регистрация / вход / сессия

**`POST /api/register`** — `main.rs:356`
- Тело: `Credentials {username, password}`
- 200 → `AuthResponse {profile, token}`
- 400 `{error:"Имя игрока: от 3 до 16 символов"|"Имя игрока: только латинские буквы, цифры и _"|"Пароль: минимум 6 символов"|"Пароль слишком длинный"}`
- 409 `{error:"Это имя уже занято"}`
- 429 rate-limit
- Правила ника: 3–16 символов, `[A-Za-z0-9_]` (`validate_username`, `main.rs:336`). Пароль 6..=512 байт.

**`POST /api/login`** — `main.rs:396`
- Тело: `Credentials`
- 200 → `LoginResult` (`ok` ИЛИ `two_factor_required`)
- 401 `{error:"Неверный логин или пароль"}` (единый ответ на NotFound/BadPassword, без enumeration)
- 429 rate-limit
- Если Telegram привязан → `two_factor_required{challenge, hint:"Подтвердите вход в Telegram или введите код", buttonApproval:true}`. Иначе — `ok` сразу.

**`GET /api/session`** — `main.rs:647`
- Заголовок: `Authorization: Bearer <token>`
- 200 → `SessionResponse {profile}`
- 401 `{error:"Нужна авторизация"|"Нужен Bearer-токен"|"Пустой токен"|"Сессия недействительна"|"Аккаунт сессии не найден"}`
- Лаунчер различает: `401/403` → сессия протухла (очистить локальную); сеть/5xx → можно оффлайн (`backend.rs:510-557`, `SessionError`).

**`POST /api/logout`** — `main.rs:641`
- Bearer. 204 No Content. Идемпотентно.

### 2.2 Аккаунт (Bearer)

**`GET /api/account`** — `main.rs:726` → 200 `AccountInfo`. 401 при невалидной сессии.

**`POST /api/account/username`** — `main.rs:742`, тело `{newUsername}` → 200 `PlayerProfile`. 400 невалидный ник, 401/409.

**`POST /api/account/password`** — `main.rs:755`, тело `{currentPassword, newPassword}` → 204. 400 короткий пароль, 401 неверный текущий.

**`POST /api/account/delete`** — `main.rs:775`, тело `{password}` → 204. 401 неверный пароль.

**`POST /api/account/telegram/start`** — `main.rs:793` → 200 `TelegramLinkResponse {code, botUsername?, deepLink?}`. Код — для `/start <code>` боту.

**`POST /api/account/telegram/unlink`** — `main.rs:819` → 204. Отключает 2FA.

**`GET /api/profile/:uuid`** — `main.rs:667` → 200 `PlayerProfile`, 404 `{error:"Аккаунт не найден"}`. Публичный (без токена).

### 2.3 Кастомизация (Bearer)

**`GET /api/me/customization`** — `main.rs:1747` → 200 `PlayerCustomization`.

**`PUT /api/me/active`** — `main.rs:1773`, тело `{"badge_id": i32|null, "gradient_id": i32|null}` → 204.
> ⚠️ **Расхождение:** серверный `ActiveInput` (`main.rs:1767-1771`) — snake_case поля
> `badge_id`/`gradient_id` БЕЗ `rename_all`. Лаунчер шлёт snake_case
> (`commands.rs:3310: json!({"badge_id":…,"gradient_id":…})`) — тут совпадает.
> Но фронтенд/React и потребители, читающие `PlayerCustomization`, работают в camelCase.
> Это единственный «смешанный» эндпоинт: тело запроса snake_case, ответ `me/customization` camelCase.

### 2.4 Скины (часть публична)

**`GET /api/skin/:uuid`** — `main.rs:937`. Публичный (лаунчер использует для аватарок других игроков, `commands.rs:3325`).
- 200 → бинарный PNG, заголовки: `Content-Type: image/png`, `Cache-Control: no-cache`, `X-Skin-Model: classic|slim`, опционально `X-Skin-Source: <uuid>` (если скин синхронизируется с лицензией).
- 404 `{error:"Аккаунт не найден"|"Скин не задан"}`.
- Лаунчер читает `x-skin-model` (дефолт `classic`) и `x-skin-source` (`backend.rs:433-445`).

**`GET /api/cape/:uuid`** — `main.rs:974`. Публичный. 200 PNG / 404. Без `X-Skin-Model`.

**`POST /api/skin/import`** — `main.rs:828`. Bearer + `authorize_owner` (uuid в теле должен совпадать с сессией, `main.rs:916`).
- Тело: `SkinImportRequest {uuid, source, keepSynced}`
- 200 → `PlayerProfile`; 502 `{error:"<MojangError>"}` (NotFound/NoSkin/Network), 400/403/404.
- Сервер резолвит ник→UUID, тянет текстуру с sessionserver.mojang.com, хранит у себя. `keepSynced=true` → фоновое обновление раз в 6 ч (`SKIN_REFRESH_INTERVAL`, `main.rs:75`).

**`POST /api/skin/upload`** — `main.rs:857`. Bearer + authorize_owner.
- Тело: `SkinUploadRequest {uuid, pngBase64, model}`
- 200 → `PlayerProfile`; 400 `{error:"Не удалось декодировать PNG"|"Файл не является PNG"}` (проверяется сигнатура PNG). Ручная загрузка отменяет синхронизацию с Mojang и не задаёт плащ.

### 2.5 Статистика (Bearer)

**`GET /api/stats`** — `main.rs:1411` → 200 `PlayerStats {playtimeSeconds, lastJoinedAt?}`.
`lastJoinedAt` обновляется ТОЛЬКО при успешном Yggdrasil `hasJoined` (`main.rs:1344`), не при логине/синке.

**`POST /api/stats/session`** — `main.rs:1430`, тело `RecordSessionRequest`.
- 200 OK; 400 `{error:"Недопустимая длительность сессии"}` если `durationSeconds<=0` или `>24ч`.
- **Важно:** пишет только журнал-событие, НЕ прибавляет playtime (источник playtime — SFTP-абсолют, `main.rs:1423-1429`). Отправлять для телеметрии, не для подсчёта времени.

### 2.6 Монеты (Bearer)

**`GET /api/coins`** — `main.rs:1458` → 200 `CoinAccount {balance, history}` (history ≤ 50).

### 2.7 Краш-репорты и сторонние моды (Bearer)

**`POST /api/report-crash`** — `main.rs:1489`. Rate-limited.
- Тело (`ReportCrashRequest`, `main.rs:1479-1487`, snake_case, все кроме `log` опциональны):
  `{exitCode?: i32|null, log: string, crashReport?: string|null, debugLog?: string|null, launcherLog?: string|null, modReport?: string|null}`
  > Поля в Rust snake_case без `rename_all`, но JSON-имена те же строки (`exit_code`→`exit_code`? — нет: serde без rename даёт `exit_code`, `crash_report`…). Лаунчер шлёт `backend.rs:794-801` тоже snake_case — совпадает.
- 200 OK; 401/429.

**`POST /api/server/report-crash`** — `main.rs:1548`. **Не лаунчер** (для dedicated-сервера, токен `server_telemetry`). Тело camelCase `{server, thread, errorClass, message, stackTrace}`. 401 при неверном токене.

**`POST /api/report-external-mods`** — `main.rs:1617`. Bearer.
- Тело: `{"mods": ExternalModEntry[]}`; `ExternalModEntry` camelCase `{jarName, modId?, name?, version?, sha256}` (`main.rs:1607-1615`).
- 200 OK всегда (даже при неразрешённых — они уходят админам в Telegram с кнопкой бана). Пустой `mods` → сразу 200.
- Лаунчер шлёт `backend.rs:134-159` (camelCase — совпадает).

### 2.8 Новости (Bearer)

**`POST /api/news/seen`** — `main.rs:1792`, тело `{seenAt: "ISO"}` (camelCase `NewsSeenInput`, `main.rs:1786-1790`) → 200 `PlayerProfile`. 400 пустой `seenAt`.
Лаунчер шлёт `backend.rs:832` `{"seenAt": …}` — совпадает.

---

## 3. Telegram-2FA flow (полный цикл)

Три сценария используют один механизм challenge (`store/telegram.rs`).

**Константы** (`telegram.rs:48-53`): `CODE_2FA_TTL = 5 мин`, `CHALLENGE_COOLDOWN = 30 с` (per-account, по активным pending).
**Типы challenge** (`telegram.rs:56-60`): `login_2fa`, `passwordless`, `password_reset`.

### 3.1 Вход по паролю с 2FA

1. `POST /api/login` → `two_factor_required{challenge, hint, buttonApproval:true}`.
   Сервер создал 24-символьный `challenge` + 6-значный `code`, отправил в Telegram сообщение с кнопками «✅ Это я»/«🚫 Это не я» и кодом (`telegram.rs:363-372`).
2. Клиент либо:
   - **(а) вводит код** → `POST /api/login/2fa` `{challenge, code}` → 200 `AuthResponse`.
     401 `{error:"Неверный код"}` / `{error:"Код истёк, войдите заново"}`.
   - **(б) polling кнопки** → `POST /api/login/2fa/status` `{challenge}` в цикле → `ChallengeStatus`:
     `pending` → продолжать; `approved{auth: Some(AuthResponse)}` → сессия; `denied`/`expired` → заново.
     Purpose строго `login_2fa` (`main.rs:462-469`).

### 3.2 Вход без пароля (passwordless)

1. `POST /api/login/passwordless` `{username}` → `two_factor_required{challenge, hint:"Подтвердите вход в Telegram", buttonApproval:true}`.
   Rate-limited. При отсутствии аккаунта/Telegram — единый 401 `{error:"Вход без пароля недоступен для этого аккаунта"}` (без enumeration, `main.rs:494-499`).
2. Polling: `POST /api/login/passwordless/status` `{challenge}` → `ChallengeStatus` (purpose `passwordless`, `main.rs:473-480`).

### 3.3 Сброс пароля

1. `POST /api/password/reset` `{username}` → `two_factor_required{challenge, hint:"Введите код подтверждения из Telegram", buttonApproval:false}`.
   **Без кнопки** — только код (сообщение Telegram без inline-кнопок, `telegram.rs:354-362`). Единый 401 при недоступности.
2. Polling: `POST /api/password/reset/status` `{challenge}` → `ChallengeStatus`. При подтверждении — `approved{auth: None}` (сессии НЕТ, `main.rs:559-573`). Использует `peek_challenge` — запись НЕ удаляется (нужна для confirm).
3. Подтверждение: `POST /api/password/reset/confirm` `{challenge, code, newPassword}` → 204 No Content.
   - Проверяет, что challenge подтверждён, code совпадает и **IP совпадает** (`verify_reset_challenge`, `telegram.rs:658`).
   - 400 `{error:"Неверный код подтверждения"|"Пароль: минимум 6 символов"}`; 401 `{error:"Запрос не подтверждён, не совпадает IP или истёк, начните заново"}`.
   - Побочный эффект: все активные сессии аккаунта аннулируются (`set_password`, `main.rs:608-609`).

### 3.4 Привязка Telegram (из аккаунта)

`POST /api/account/telegram/start` (Bearer) → `{code, botUsername?, deepLink?}`. Пользователь шлёт боту `/start <code>`. Отвязка — `POST /api/account/telegram/unlink` → 204.

---

## 4. Yggdrasil-сабсет (authlib-injector)

База = auth base URL. Игра получает его через `-javaagent:authlib-injector.jar=<auth_url>` (`minecraft.rs:271`).
Формат ошибки Yggdrasil: `{ "error": "<имя>", "errorMessage": "<текст>" }` (`main.rs:999-1005`).

**`GET /`** — `main.rs:1045`. Метаданные API:
```json
{ "meta": { "serverName":"Launcher Auth", "implementationName":"launcher-auth-server",
            "implementationVersion":"<ver>", "feature.non_email_login":true,
            "feature.enable_profile_key": false },
  "skinDomains": ["host", ".host"],
  "signaturePublickey": "<PEM>" }
```
Лаунчер prefetch-ит это и передаёт в JVM как `-Dauthlibinjector.yggdrasil.prefetched=<base64 JSON>` и `-Dauthlibinjector.profileKey=enabled|disabled` (`minecraft.rs:272-281`, `prefetch_yggdrasil_meta:2040`).

**`POST /authserver/authenticate`** — `main.rs:1077`. Тело camelCase `{username, password, clientToken?}`.
- 200 → `{accessToken, clientToken, availableProfiles:[{id,name}], selectedProfile:{id,name}}`
- 403 `ForbiddenOperationException` при неверных креденшелах **или если включена 2FA** (`"Account requires two-factor authentication. Sign in via the launcher."`) — Ygg-клиент не умеет 2FA.
- 429 при rate-limit.

**`POST /authserver/refresh`** — `main.rs:1150`. Тело `{accessToken, clientToken?}`.
- 200 → `{accessToken (новый), clientToken, selectedProfile:{id,name}}`. Старый токен гасится после создания нового.
- 403 `Invalid token.`

**`POST /authserver/validate`** — `main.rs:1197`. Тело `{accessToken}`. 204 если жив, иначе 403 `Invalid token.`

**`POST /authserver/invalidate`** — `main.rs:1215`. Тело `{accessToken}`. Всегда 204.

**`POST /sessionserver/session/minecraft/join`** — `main.rs:1253`. Тело camelCase `{accessToken, selectedProfile, serverId}`.
- 204 при успехе (записывает join в store).
- 403 `Invalid token.` при невалидном токене или несовпадении selectedProfile↔token.

**`GET /sessionserver/session/minecraft/hasJoined`** — `main.rs:1300`. Query: `username`, `serverId`, опционально `ip`.
- 200 → полный профиль `account_profile_json(with_textures=true, signed=true)`.
- 204 (пусто) при промахе: join не найден / токен невалиден / ник не совпал / **аккаунт забанен**.
- При успехе обновляет `lastJoinedAt` (`mark_server_joined`, `main.rs:1344`) — единственное место, где это разрешено.

**`GET /sessionserver/session/minecraft/profile/:uuid`** — `main.rs:1363`. Query `unsigned?: bool` (по умолчанию `true` → без подписи).
- 200 → профиль с `properties` (texture property). Подпись включается при `unsigned=false`.
- 204 (пусто) если аккаунт не найден.

**`POST /api/profiles/minecraft`** — `main.rs:1377`. Тело: JSON-массив имён (макс 10, обрезается).
- 200 → `[{id, name}]` для найденных (лёгкие профили без properties).

**`POST /minecraftservices/player/certificates`** — `main.rs:1231`. Bearer. Выключен по умолчанию (`AUTH_ENABLE_PROFILE_KEY`); при выключенном — 404 `{error:"Поддержка ключей профиля отключена"}`. Формат ответа — `yggdrasil::profile_key_response` (`yggdrasil.rs:167`): `{keyPair{privateKey,publicKey}, publicKeySignature, publicKeySignatureV2, expiresAt, refreshedAfter}`.

**`GET /textures/:hash`** — `main.rs:1394`. Отдаёт PNG по SHA-256. Суффикс `.png` срезается. 200 PNG (`Cache-Control: public, max-age=31536000`) / 404 пусто.

**Формат textures-property** (`yggdrasil.rs:226-259`, `profile_json:266`): значение — base64 JSON
`{timestamp, profileId, profileName, textures:{SKIN?:{url,metadata?{model:"slim"}}, CAPE?:{url}}}`,
подпись — SHA1withRSA(PKCS#1 v1.5) в base64, проверяется `signaturePublickey` из метаданных. URL текстур: `<public_url>/textures/<sha256>`.

**`GET /api/server/customization`** — `main.rs:1813`. **Не лаунчер** (для серверного мода), публичный, rate-limit 30/60с. Query `players=Notch,Steve` (≤100). 200 → `{name: ServerPlayerCustomization(snake_case)}`.

**`POST /api/server/telemetry`** — `main.rs:1871`. **Не лаунчер** (heartbeat dedicated-сервера, токен из настроек). 204 / 401.

---

## 5. HTTP-эндпоинты admin-server (публичные, дёргает лаунчер)

База: `admin_base_url()`. Эти эндпоинты **без авторизации**. Формат ошибки — тот же `{"error":"…"}` (`main.rs:537-546`).

**`GET /manifest`** — `main.rs:5521` → 200 `protocol::Manifest`.
- Формируется из активной сборки: только файлы `side ∈ {client, both}`, не `disabled` (`build.rs:564-593`).
- `externalModPolicy` подставляется всегда (`Some`, `main.rs:5529`).
- 404 `{error:"Нет активной сборки"}` — лаунчер трактует как «игра без модпака», удаляет кеш (`backend.rs:96-100`).
- Лаунчер кеширует в `cached-manifest.json` и при сетевой ошибке/не-2xx/не-404 отдаёт кеш (`backend.rs:85-132`).

**`GET /news`** — `main.rs:5188` → 200 `NewsHighlight {featured?, latestUpdatedAt?}`. Для главного экрана.

**`GET /news/all`** — `main.rs:5194` → 200 `NewsPost[]` (полная лента).

**`GET /public/guides`** — `main.rs:5032` → 200 `Guide[]` (только `published`).

**`GET /public/guides/:slug`** — `main.rs:5039` → 200 `Guide` / 404.

**`GET /public/leaderboards`** — `main.rs:4984` → 200 `Leaderboards` (по 10 записей на доску).

**`GET /public/seasons`** — `main.rs:3822` → 200 `PublicSeasonDto[]`: `[{id:i32, name, endedAt?}]` (camelCase `ended_at`→`endedAt`).

**`GET /public/seasons/:id/leaderboards`** — `main.rs:3839` → 200 `Leaderboards` / 404 `{error:"Сезон не найден"}`.

**`GET /authlib-injector/latest.json`** — `main.rs:5855` → 200 `InjectorMetadata`:
```json
{ "version": "...", "sha256"?: "...", "downloadUrl": "/authlib-injector.jar" }
```
`sha256` опционален (`default`), `downloadUrl` сервер выставляет в `/authlib-injector.jar` (`main.rs:5861`). Лаунчер парсит только `{version, sha256}` (`minecraft.rs:1821`), `downloadUrl` игнорирует — качает с `{admin}/authlib-injector.jar` напрямую (`minecraft.rs:1980`).
- 502 `{error}` при недоступности апстрима.
- Лаунчер различает статусы: 404 = legacy admin (стартует с `version:"legacy"`), 5xx/сеть = transient (fallback на кеш), прочие 4xx = fatal (`minecraft.rs:1936-1954`, `classify_authlib_metadata_status`).

**`GET /authlib-injector.jar`** — `main.rs:5869` → 200 бинарный JAR (`Content-Type: application/java-archive`, `Cache-Control: public, max-age=3600`). Кешируется в памяти admin-server с инвалидацией по version/sha256. 502 если апстрим недоступен и кеша нет.

**`GET /files/<storage_key>`** — статическая раздача (`files_service`, `main.rs:2174`). **Guard:** первый сегмент пути обязан быть ровно 40-символьным lowercase-hex (SHA-1), иначе 404 `файл не найден` — так known_hosts.json в том же каталоге не утекает (`main.rs:457-461`, `2181-2186`). Лежит под `ServeDir` → поддерживает `Range`/206 (лаунчер использует для resume закачек, SPEC §2.22 подтверждает 206 на проде).
- URL файлов в манифесте — абсолютные (`files_base_url + "/" + sha1`), по умолчанию `https://admin.zeragorn.xyz/files/<sha1>`.

> Лаунчер **не дёргает** админские эндпоинты `/api/*` admin-server (builds, accounts, releases, channels) — они для веб-админки с admin-токеном (`require_admin`).

---

## 6. Каналы событий лаунчера (Tauri emit → frontend)

Это **внутренние** события лаунчера (Rust-бэк → React-фронт через `app.emit`), не сетевой контракт. Новый клиент без Tauri волен устроить иначе, но набор данных полезен как фич-лист. Ровно 5 каналов:

| Канал | Payload | Когда | Источник |
|---|---|---|---|
| `launcher://progress` | `ProgressPayload` | прогресс подготовки/запуска игры (кнопка «Играть») | `progress.rs:82`, emit `:296` |
| `launcher://java-progress` | `ProgressPayload` | фоновая загрузка Java из настроек (не блокирует Play) | `progress.rs:84`, `:137-139` |
| `launcher://data-directory-progress` | `DataDirectoryProgress` | копирование/миграция каталога данных | `commands.rs:1915` |
| `launcher://update-progress` | `UpdateProgress` | фазы самообновления | `update.rs:53` |
| `stats-updated` | `PlayerStats` | обновление статистики (после игры) | `commands.rs:1351,1358` |

**`ProgressPayload`** — `progress.rs:88-97`, camelCase:
```json
{ "phase": "checking|downloading|…|error", "label": "…", "fraction": 0.0-1.0|null,
  "downloadedBytes": n|null, "totalBytes": n|null, "speedBytesPerSec": n|null, "etaSeconds": n|null }
```
`fraction` — общий прогресс 0..1 по взвешенным этапам (Java 10, Version 1, Client 10, VanillaLibs 16, Assets 22, NeoForgeInstall 14, NeoForgeLibs 12, Natives 2, Modpack 11, Launch 2 = 100, `progress.rs:50-63`). Фаза `error` шлётся через `Progress::error` (`progress.rs:276-289`).

**`DataDirectoryProgress`** — `commands.rs:193-203`, camelCase:
```json
{ "phase":"", "label":"", "fraction": n|null, "copiedBytes": n, "totalBytes": n, "copiedFiles": n, "totalFiles": n }
```
Троттлится до 100 мс (`commands.rs:1830-1834`).

**`UpdateProgress`** — `update.rs:31-49`, camelCase:
```json
{ "phase": "downloading_bootstrap|downloading_installer|verifying_sha256|launching|error",
  "label":"", "fraction": n|null, "downloadedBytes": n|null, "totalBytes": n|null,
  "speedBytesPerSec": n|null, "etaSeconds": n|null }
```

**`stats-updated`** — payload `PlayerStats` (`{playtimeSeconds, lastJoinedAt?}`). Фронт слушает `api.ts:138`.

Слушатели фронта: `api.ts:97` (progress), `:111` (java-progress), `:125` (data-directory-progress), `:138` (stats-updated), `:744` (update-progress).

---

## 7. Версии и капабилити

- **Версионирования API нет.** Пути не несут `/vN`, сервер не отдаёт `Api-Version`, клиент не шлёт capability-заголовков. Совместимость держится на аддитивности JSON (serde `default` + `skip_serializing_if`).
- **Договор по лоадеру:** `Manifest.loader.kind` ∈ `vanilla/fabric/quilt/forge/neoforge` — единственный «капабилити»-сигнал, по нему лаунчер выбирает ветку рантайма (NeoForge vs Fabric, коммит `d7cb658`).
- **Капабилити authlib:** флаги в метаданных `GET /` — `feature.non_email_login`, `feature.enable_profile_key` (`main.rs:1056-1057`); лаунчер маппит `enable_profile_key` в `-Dauthlibinjector.profileKey=enabled|disabled`.
- **Legacy-детект:** лаунчер по HTTP-статусу `/authlib-injector/latest.json` отличает старый admin-server (404) от нового (`minecraft.rs:1936+`).
- **Самообновление лаунчера** — отдельно от этого контракта, через GitHub Releases (`update.rs`): `launcher-stable`/`launcher-beta` alias-релизы, `latest.json` в формате Tauri updater. Клиент договаривается с GitHub, не с auth/admin.

---

## 8. Найденные расхождения (лаунчер ↔ protocol/сервер)

1. **`PUT /api/me/active` — смешанный регистр полей.** Серверный `ActiveInput` — snake_case
   (`badge_id`, `gradient_id`, `main.rs:1767-1771`), лаунчер шлёт snake_case
   (`commands.rs:3310`). Это согласовано, **но** ответ соседнего `GET /api/me/customization`
   — camelCase (`availableBadges`, `activeBadgeId`, `lib.rs:351`). Единственный эндпоинт,
   где тело запроса и ответ в разных регистрах. Новый клиент должен шлёт snake_case,
   читать camelCase.

2. **`conflictsWith` в манифесте всегда пуст из admin-server.** `BuildFileRow::to_entry`
   хардкодит `conflicts_with: Vec::new()` (`build.rs:611-613`), т.к. поле не хранится в БД.
   Реальные конфликты (Distant Horizons ↔ Voxy) лаунчер знает статически
   (`modpack::KNOWN_CONFLICTS`). Новый клиент не может полагаться на серверный
   `conflictsWith` — он придёт пустым, даже если протокол его допускает.

3. **`/authlib-injector/latest.json` — лаунчер читает меньше, чем отдаёт сервер.**
   Сервер отдаёт `{version, sha256?, downloadUrl}` (`main.rs:120-126`, `5855-5862`),
   лаунчер парсит только `{version, sha256}` (`minecraft.rs:1821-1825`) и игнорирует
   `downloadUrl` (качает жёстко с `{admin}/authlib-injector.jar`, `minecraft.rs:1980`).
   Не конфликт, но `downloadUrl` — мёртвое поле для текущего клиента.

4. **Расхождений по обязательным DTO-полям auth-эндпоинтов не найдено.** Логин, 2FA,
   passwordless, reset, register, session, skins, stats, coins, crash, external-mods,
   news/seen — лаунчер (`backend.rs`, `commands.rs`) шлёт и читает ровно те поля, что
   объявлены в `crates/protocol` и принимает сервер. Единые `{"error":…}`-обёртки
   совпадают на обоих серверах.

---

## 9. Сводка

- **DTO в protocol:** 30 типов (включая enum'ы Side/FileKind/LoaderKind/SkinModel и вариативные LoginResult/ChallengeStatus).
- **Эндпоинты auth-server, дёргаемые лаунчером:** 24 пользовательских (`/api/*`) + Yggdrasil-сабсет (authenticate/refresh/validate/invalidate/join/hasJoined/profile/profiles-by-name/textures/meta/certificates) = 12, итого **36**; из них 2 серверных не для лаунчера (`/api/server/*`).
- **Эндпоинты admin-server, дёргаемые лаунчером:** 9 публичных (`/manifest`, `/news`, `/news/all`, `/public/guides`, `/public/guides/:slug`, `/public/leaderboards`, `/public/seasons`, `/public/seasons/:id/leaderboards`, `/authlib-injector/latest.json`, `/authlib-injector.jar`) + статическая раздача `/files/*`.
- **Каналы событий:** 5.
- **Расхождения:** 3 задокументированных (регистр полей me/active; пустой conflictsWith с сервера; мёртвое downloadUrl), критичных несоответствий по обязательным полям не найдено.
