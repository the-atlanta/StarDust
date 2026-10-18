# Досье лаунчера Stardust (для переписывания на нативном Rust UI)

Источник: `/home/nika/stardust-ref` (клон Zeragorn-ru/stardust), свежий чистый срез.
Всё ниже проверено чтением кода, а не по README.

## 0. Объёмы кода

| Слой | Файлы | LOC | Примечание |
|---|---|---|---|
| Фронт (React+TS) | `launcher/src` 35 файлов | 12 770 | из них `styles.css` — 4 423, TS/TSX — 8 347 |
| Rust-бэк (Tauri) | `launcher/src-tauri/src` 14 файлов | 12 929 | из них тесты — 1 295; рабочего кода 11 634 |
| Общий протокол | `crates/protocol/src/lib.rs` | 691 | DTO + формат Manifest, разделяется с серверами |

Крупнейшие Rust-модули: `commands.rs` 3 407 (все 58 команд + оркестрация), `minecraft.rs` 3 130 (запуск), `update.rs` 1 661 (два апдейтера), `java.rs` 1 553, `modpack.rs` 1 120, `backend.rs` 846 (HTTP-клиент).

Крупнейшие TSX: `SettingsScreen.tsx` 1 260, `MainScreen.tsx` 668, `ModsSection.tsx` 634, `LoginScreen.tsx` 528.

---

## 1. Полный список фич лаунчера

### 1.1 Авторизация и сессия

- **Регистрация** по нику+паролю (мин. 3 / мин. 6 символов — дубль валидации на клиенте и сервере).
- **Логин по паролю** → `LoginResult`: либо сразу сессия, либо `TwoFactorRequired { challenge, hint, buttonApproval }`.
- **2FA Telegram двумя способами**: ввод кода из Telegram (`login_2fa`) ИЛИ кнопочное подтверждение «Это я / Это не я» с опросом `login_2fa_status` каждые 2 с из фронта.
- **Passwordless-вход**: только ник → кнопка в Telegram, опрос `passwordless_status`.
- **Сброс пароля**: ник → кнопка/код в Telegram (`password_reset_status`), при approve сессия НЕ выдаётся — фронт показывает форму нового пароля → `password_reset_confirm(challenge, code, newPassword)`.
- **Привязка/отвязка Telegram** в настройках аккаунта: `telegram_link_start` выдаёт код + deep-link `https://t.me/<bot>?start=<code>`; `telegram_unlink` отключает 2FA.
- **Хранение сессии**: `session.json` (публичный профиль) + `session-token.json` (Bearer-токен, права 0600, с `profile_id` владельца). **Системный keyring выпилен намертво** — на macOS Keychain для неподписанного приложения спрашивал доступ при каждом запуске и ломал автологин (даже чтение/удаление старой записи триггерило диалог; мёртвые записи в связках пользователей просто игнорируются, TTL сессии 30 дней).
- **Автологин** (`current_profile`): runtime → `session.json` → `GET /api/session`. По 401/403 сессия чистится; по сетевой/5xx ошибке — **работаем оффлайн с кешированным профилем** (см. 1.10).
- **Logout** запрещён, пока запущена игра (под `launch_lock`), токен инвалидируется на сервере best-effort.
- **Смена ника / пароля / самоудаление аккаунта** (с паролем); после смены ника обновляется и дисковая сессия.

### 1.2 Онбординг

- Показывается, если `!localStorage["launcher.onboarded"]` ИЛИ `selection_required` (папка данных не выбрана и дефолтная пуста).
- Содержимое: выбор папки данных (нативный диалог `rfd`, кнопка «рекомендуемая»), выбор режима «Красиво/Экономно» (анимации on/off, мгновенный превью через `data-motion`).
- Завершение = `relocate_data_directory` + флаг `onboarded` в localStorage.

### 1.3 Экраны/страницы фронта (полный перечень)

Топ-уровневые view (App.tsx, `View`): **onboarding, login, main, news, settings** — с анимированными переходами (slide вверх/вниз/вбок, 380 мс, гейт по `animationsEnabled`).

- `OnboardingScreen` — папка данных + анимации.
- `LoginScreen` — режимы login/register; подсостояния: 2FA-код, ожидание кнопки (login2fa|passwordless), сброс пароля (challenge → новый пароль), валидация, показ/скрытие пароля (`PasswordInput`).
- `MainScreen` — шапка (аватар+ник с кастомизацией, кнопки Настройки/Выйти), hero с 3D-скином (или FaceAvatar), баннер бана, новостной баннер с unread-точкой, статистика (playtime, last join), карточка сервера (онлайн/пинг/игроки, кнопка «Открыть карту», модалка «Игроки онлайн» с аватарками из скинов), кнопка «Играть» с многострочным прогрессом (процент, байты/скорость/ETA, indeterminate), блок «Запуск не завершился → Открыть логи», `CustomizeModal`.
- `NewsScreen` — лента новостей (markdown от сервера), ленивая загрузка при открытии, retry при ошибке.
- `SettingsScreen` — секции: **game** (память JVM ползунок с min/max от `get_memory_limits`, конкурентность загрузок 1–16, провайдер Java: auto/temurin/corretto/microsoft/zulu/system/custom + список найденных установок + deep-поиск + скачивание vendor'ов с отдельным прогресс-каналом), **interface** (анимации, 3D-модель on/off), **account** (`AccountSection`: TG-привязка, смена ника/пароля, удаление аккаунта), **mods** (`ModsSection`: профили-пресеты, поиск, тумблеры, конфликты, locked-статусы), **admin** (`AdminSettingsSection`, только `isAdmin`: skipBuildCheck, бета-канал), **logs** (пути к логам, `LogViewerModal` с вкладками launcher.log/latest.log/debug.log/crash-reports, открытие папок), **about** (версия, режим portable/installed, папка данных + перенос с прогрессом, ручная проверка обновления, сброс настроек).
- Модалки: `UpdateModal` (changelog, прогресс установки, dismiss с запоминанием версии), `CustomizeModal` (вкладки «Скин»/`Ник`), `SkinModal` (вкладки «Файл»/`С лицензии», валидация 64×64/64×32, лимит 256 КБ, выбор модели classic/slim), `NickCustomizer` (бейджи/градиенты с превью ника), `LogViewerModal`, `ConfirmDialog`, модалка игроков онлайн.
- Инфра-компоненты: `TitleBar` (кастомная, Windows/Linux), `Aurora` (анимированный фон-«орбы»), `FaceAvatar` (Canvas 2D: база [8,8,8,8] + шляпа [40,8,8,8]), `SkinViewer3D`, `MinecraftNickname`+`McEmoji`+`minecraftText.ts` (рендер ника с бейджем/градиентом/эмодзи), `ErrorBoundary`, `useDelayedUnmount` (exit-анимации).

### 1.4 Синхронизация сборки (modpack.rs)

- **Манифест**: `GET {admin}/manifest` → `cached-manifest.json`; 404 = «нет активной сборки» (не ошибка, чистит кеш); при сетевой ошибке — кеш. Формат: `{ name, version, loader: { minecraft, kind (vanilla/fabric/quilt/forge/neoforge), version }, files: [FileEntry], externalModPolicy?, modProfiles? }`.
- **FileEntry**: `{ path, url, sha1 (hex), size, side (client/server/both), kind (mod/config/resource/other), overwrite (default true), optional, enabledByDefault, modId?, displayName?, description?, conflictsWith: [], profiles: [] }`. URL файлов ведут на `{admin}/files/...` (content-addressed).
- **Сверка по SHA-1 + size**, файлы существующие и совпавшие не качаются. Порядок в `sync()`: 1) актуален под нужным именем → чистим дубль; 2) обязательный конфиг с `overwrite=false`, поставленный нами ранее → правки игрока не трогаем; 3) содержимое лежит под другим именем → `rename` без перекачки; 4) иначе — в параллельную очередь загрузок (`buffer_unordered(concurrency)`, 1–16), каждая с verify после скачивания.
- **Optional-моды и `.dis`**: выключенный мод — это `file.jar.dis` (MC грузит только `.jar`). Переключение = rename ± `.dis` без сети, выбор в `mod-choices.json` (ключ — `modId`, фоллбэк — путь). Дефолт — `enabledByDefault` + платформенный список `PLATFORM_DEFAULT_DISABLED` (сейчас пуст на всех ОС).
- **Профили модов** (пресеты «Производительность»/«Качество»): взаимоисключающие, ключ в `selected-profile.json`, фоллбэк — первый профиль манифеста. Гейт: мод с тегами `profiles` доступен, только если выбранный профиль в его тегах; иначе принудительно выключен и залочен. Гейт действует и на обязательные моды с тегами. `select_mod_profile` применяет rename'ы и возвращает число сменивших состояние.
- **Конфликты**: `conflictsWith` из манифеста + статические `KNOWN_CONFLICTS = [(distanthorizons, voxy)]` (UI-индикация; жёсткого взаимоисключения при переключении нет — только подсветка).
- **managed-files.json** в game-dir: реестр поставленных лаунчером файлов (путь+суффикс `.dis` → SHA-1 на момент установки). При обновлении сборки удаляются только файлы, которых нет в манифесте **и** чей текущий SHA-1 совпадает с записанным (правки игрока переживают обновление).
- **Внешние моды**: перед запуском `remove_blocked_external_mods` удаляет чужие JAR по `externalModPolicy.blockRules` (sha256 или подстрока имени/modId/displayName; читается из `META-INF/neoforge.mods.toml`/`mods.toml`/`fabric.mod.json`). После запуска отчёт о до-32 unmanaged jar'ах (имя, modId, версия, sha256) уходит на `/api/report-external-mods`.
- Все пути из манифеста проходят `sanitize_rel_path` (отказ от `..`/абсолютных/префиксов).
- Админский `skipBuildCheck` — пропуск синка и проверок, но **права проверяются сервером при каждом запуске** (`account_info.is_admin`).

### 1.5 Запуск игры (minecraft.rs)

Порядок в `launch()`:
1. **Античит-скан**: Windows ToolHelp32 / Linux `/proc/*/comm`, список `BANNED_PROCESSES` (Extreme-Injector.exe, xenos.exe, vea.exe, koid.exe).
2. **Java 21**: `resolve_java` по провайдеру: `Auto` → managed-кеш → системная → докачка Temurin; `Temurin/Corretto/Microsoft/Zulu` → managed-скачивание в `runtime/<vendor>/java-21` со staging-каталогом и маркером `.complete`; `System` → лучшая найденная ≥21; `Custom` → путь из настроек (валидация `java -version`, предпочтение `javaw.exe` на Windows). URL'ы: Adoptium API, corretto.aws, aka.ms, Azul API (динамический), Oracle (только custom). Архивы zip/tar.gz с проверкой магических байтов.
3. **Vanilla 1.21.1** (`LAUNCHER_MC_VERSION` для override): version manifest с piston-meta → version json → client jar → библиотеки (с OS-rules и native-классификаторами, дедуп, параллель) → assets (дедуп по hash — пустые `.mcmeta` давали гонку на одном tmp-файле).
4. **Ядро**: из `manifest.loader` — NeoForge (прогон штатного `neoforge-*-installer.jar --install-client <dir>`, до 3 попыток, маркер = профиль в `versions/` + patched client jar; нужен заглушечный `launcher_profiles.json`) или Fabric (статичный profile JSON с `meta.fabricmc.net`, проверка `inheritsFrom`, атомарная запись). Без манифеста — NeoForge, версия из maven-metadata или `LAUNCHER_NEOFORGE_VERSION`.
5. Библиотеки ядра + **natives** (старый формат `natives{}`+classifiers и новый 1.21-формат отдельными артефактами; отсечение x86 на x64 Windows и x64 на arm64 macOS — регрессии покрыты тестами).
6. **Синк сборки** (п.1.4), удаление заблокированных модов.
7. **Classpath**: сначала библиотеки лоадера, потом vanilla с дедупом по `group:artifact[:classifier]` (лоадер в приоритете), в конце client jar. Universal/patched jar'ы NeoForge в classpath НЕ входят — их грузит FML по `--fml.neoForgeVersion`.
8. **JVM-аргументы**: `-XstartOnFirstThread` и `-Dfml.earlyWindowControl=false` на macOS; `-Xms min(512,mem)M -Xmx mem M`; `-XX:+UseZGC` (+`ZGenerational` для managed-провайдеров; G1 и DisableExplicitGC запрещены из-за Distant Horizons); vanilla ruled jvm-аргументы; модульные jvm-аргументы ядра с подстановкой `${library_directory}`/`${classpath_separator}`/`${version_name}`.
9. **Прокси в JVM**: `-Djava.net.useSystemProxies` / встроенные `http://assets.zeragorn.xyz:3128` или `socks5h://assets.zeragorn.xyz:1080`, всегда с nonProxyHosts для loopback (инжектор ходит на auth-server напрямую).
10. **authlib-injector**: StarDust-сборка с `{admin}/authlib-injector/latest.json` (version+sha256, маркер `stardust-profile-key-v2`, проверенный кеш при недоступности metadata; 404/410=legacy, 5xx=transient→кеш, прочее=fatal) и jar с `{admin}/authlib-injector.jar`. `-javaagent:...=<auth_url>`, префетч `GET {auth}/` → base64 в `-Dauthlibinjector.yggdrasil.prefetched`, `-Dauthlibinjector.profileKey=enabled|disabled` по `feature.enable_profile_key` из меты.
11. **Game-аргументы**: vanilla ruled game-аргументы с подстановкой `${auth_player_name}`/`${auth_uuid}`/`${auth_access_token}` (токен уезжает в JVM!), пустые quickPlay/resolution, `user_type=msa`; затем FML game-аргументы.
12. macOS-патчи конфигов Better Clouds / AsyncParticles перед стартом; `ensure_microphone_permission` на macOS.
13. Спавн с `cwd=game_dir`, на Windows `CREATE_NO_WINDOW`.

**Watchdog второй копии (game_guard.rs)**: двухуровневый — внутрипроцессный `AppState.game: Mutex<Option<Child>>` (try_wait = zombie reaping) + кросспроцессный `game.pid` в data-dir с проверкой «живости» PID (kill(0) / WaitForSingleObject). Плюс `game_session.json` (launched_at, pid, last_seen-heartbeat — продлевается каждым опросом `game_running` с фронта, 1.5 с): если лаунчер умер при живой игре, при рестарте длительность сессии считается до последнего heartbeat (а не до переоткрытия), кап для легаси — 24 ч. Плюс `tauri-plugin-single-instance` (второй лаунчер фокусирует первый). Плюс `launch_lock: tokio::Mutex` на весь цикл play_game/relocate/download_java.

### 1.6 Настройки

- **settings.json** (в data-dir): `memoryMb` (мин 6 ГиБ, макс 75% RAM, шаг 512; миграция старых значений при чтении), `downloadConcurrency` (1–16, дефолт = ядра CPU зажатые в 1..16), `show3dModel`, `proxyType` (system/builtin/builtinSocks/none; дефолт builtin, на macOS none), `javaProvider` + `javaCustomPath`, `skipBuildCheck` (админ), `autoUpdate`, `betaUpdates`. Миграции: `disableAllMods`→`skipBuildCheck`, отсутствующие поля.
- **Папка данных**: portable-маркер `portable.txt`/`.portable`/`.protable` рядом с exe → `data/` рядом с exe; иначе appdata (`com.stardust.launcher`, миграция со старого `com.project.launcher` rename'ом). Пользовательская папка — через `data-location.json`, лежащий ВНЕ данных (portable: рядом с exe; installed: app_cache_dir), иначе перенос не находился бы после рестарта. Перенос — staging-копия `.stardust-transfer-<pid>` + rename + удаление источника, с прогресс-событиями и запретами (не внутрь себя, только пустая цель, не во время игры).
- **UI-преференсы в localStorage** (вне settings.json): `launcher.animations`, `launcher.onboarded`, `launcher.news.seen`.
- Прокси применяется и к reqwest-клиенту лаунчера, и к JVM игры, и к апдейтеру (у апдейтера свой клиент — прокси задаётся явно в `signed_updater`).

### 1.7 Скины

- Хранятся на auth-сервере, привязаны к UUID аккаунта. `get_skin` тянет skin+cape параллельно, кеш на диск `skin-cache/<uuid>.json` (показывается мгновенно при старте, потом догружается с сервера).
- **3D-просмотр**: `@daidr/minecraft-skin-renderer` (zero-dep, WebGL2, выбран backend webgl), **патченный postinstall-скриптом** (`scripts/patch-skin-renderer.js` правит шейдеры node_modules, сохраняя альфу outer layer) + `skinNormalize.ts` (Canvas-нормализация: opaque-регионы внутреннего слоя, конвертация legacy 64×32→64×64). Режимы: hero (авто-вращение 18°/с, idle-пауза 900 мс) и interactive (вращение мышью, анимация «float», idle 3 с). Паузы: окно не в фокусе / `document.hidden` / игра запущена / prop `visible=false` (display:none + stopRenderLoop). pixelRatio ≤1 (hero) / ≤1.5 (interactive). Обработка webglcontextlost/restored. Фоллбэк — `FaceAvatar` (Canvas 2D) и тумблер `show3dModel`.
- **Загрузка**: файл PNG (≤256 КБ, проверка сигнатуры на клиенте и в Rust) или импорт с лицензии Mojang (ник/UUID, опция `keepSynced` — сервер периодически перечитывает источник).
- Скины чужих игроков по UUID (`get_player_skin`) — для аватарок списка онлайн, с модульным Map-кешем и дедупом in-flight промисов.

### 1.8 Самообновление

**Два независимых механизма** (оба живут в update.rs, фронт выбирает по build-time `VITE_LAUNCHER_UPDATE_CHANNEL` ∈ stable/tauri-test → signed; иначе legacy):

1. **Signed (основной)**: `tauri-plugin-updater`, endpoints `releases/download/launcher-stable/latest.json` / `launcher-beta/latest.json` (бета-канал из настроек), свой `version_comparator` = `is_newer` (semver-подобное + суффиксы `-fixN`/`-N`; буквенные pre-release игнорируются), pubkey в tauri.conf.json, `Cache-Control: no-cache` (инцидент с кешем GitHub CDN), прогресс через `launcher://update-progress`, после установки `restart_after_update` → `app.request_restart()`.
2. **Legacy**: опрос GitHub Releases API (все страницы, per_page=100), фильтр stable (бета — только при флаге), готовность релиза по ассетам; ассеты по ОС: Windows `*-setup.exe`/`.msi` + обязательный `bootstrap.exe` (+`.sha256`-сайдкары), macOS `.app.zip` (предпочтение universal/aarch64) или `.dmg`, Linux `.AppImage`. Скачивание в %TEMP% с Range-resume, 3 попытки, backoff, лимит 4 ГБ, прогресс с фазами (downloading_bootstrap 0–0.3 [только Win], downloading_installer 0.3–0.85, verifying_sha256, launching). Обязательная проверка SHA-256. Установка: Windows — `bootstrap.exe <installer> <dir> <exeName> <sha256>`; macOS — `update-macos.sh` (ищется в новом .app/Resources, рядом с exe, в текущем бандле, в /opt) или фоллбэк cp -R + `open`; Linux — `update-linux.sh` или ручной rename + respawn; в конце `app.exit(0)`. Очистка temp-артефактов старше 7 дней. Защита от параллельных установок `INSTALL_RUNNING: AtomicBool`.
- Фронт: авто-проверка при старте и каждые 30 мин (гейт `autoUpdate`, ручная из настроек мимо гейта), автоустановка только когда не играем/не качаем, dismiss запоминает версию.

### 1.9 Диагностика и телеметрия

- **Логи лаунчера**: `tracing` → daily-ротация в `<exe_dir>/logs/launcher.log[.YYYY-MM-DD]` (fallback в stdout в read-only песочницах), уровень `launcher=info` (debug в dev), `RUST_LOG`-override.
- **Логи игры**: архивация старого `latest.log` в `latest.previous-<ts>.log` при каждом запуске; чтение `latest.log`/`debug.log`/`crash-reports/`.
- **Просмотр**: `get_log_paths` + `read_log_tail` (хвост ≤500 КБ, ≤2000 строк, валидация пути в whitelist-корнях: data-dir + logs) + `open_log_folder`.
- **Crash-детекция после выхода игры**: exit code + эвристики latest.log (fatal/exception/crash/failed to start/mod loading error) + свежий (<60 с) файл из crash-reports + маркер мода `stardust-crash-marker.json` (сверка pid; статус normal/crash — авторитетен для отличия Alt+F4 от краша) + "Stopping!" в хвосте лога. Отчёт (exit_code, log ≤900 КБ, crash_report, debug_log, launcher_log, mod_report — каждый обрезан) → `POST /api/report-crash`. Быстрый смертельный выход (<15 с) показывает label с 8 последними строками лога.
- **Статистика**: `record_session` при выходе (duration, launched_at); при ошибке — очередь `pending-sessions.json` (атомарная tmp+rename, макс 5 попыток, токены не хранятся — берутся из session-token.json по profile_id владельца; легаси-записи с токеном отправляются один раз). Фоновый поллер `get_stats` каждые 15 мин → событие `stats-updated`, кеш `cached-stats.json`.
- **Сторонние моды** → `/api/report-external-mods` (см. 1.4).
- **Пинг сервера**: `ping_minecraft_server` — SRV `_minecraft._tcp.<host>`, 3 TCP-замера ванильного Server List Ping (ручной varint-протокол), медиана RTT; защита от SSRF (только публичные DNS-имена, никаких IP/localhost/.local). Хост зашит во фронте: `play.stardust-mc.xyz`, опрос каждые 60 с; карта — `map.stardust-mc.xyz`.
- **Аккаунт-статус** (бан) — опрос `account_info` каждые 60 с.

### 1.10 Оффлайн-режим

- Автологин при недоступном сервере: сессия НЕ чистится, работаем с кешированным профилем (различаем 401/403 vs сеть/5xx).
- Манифест — из `cached-manifest.json`; скин — из `skin-cache/`; статистика — из `cached-stats.json`; выборы модов сохраняются локально и применятся при следующем синке.
- Незапускаемое оффлайн: authlib-injector без проверенного кеша + недоступной metadata (fatal), `prefetch_yggdrasil_meta` (обязателен), первая установка Java/vanilla/ядра.

---

## 2. Tauri-команды (62) — будущий API-контракт

Зарегистрированы в `commands.rs::init` (+4 из update.rs). События: `launcher://progress`, `launcher://java-progress`, `launcher://update-progress`, `launcher://data-directory-progress`, `stats-updated`.

**Авторизация:**
1. `login(username, password)` → профиль ИЛИ требование 2FA (challenge/hint/buttonApproval).
2. `login_2fa(challenge, code)` → профиль; выдаёт сессию.
3. `login_2fa_status(challenge)` → опрос кнопки TG: pending/approved(profile)/denied/expired.
4. `passwordless_login(username)` → как login, но без пароля.
5. `passwordless_status(challenge)` → опрос кнопки passwordless.
6. `password_reset_start(username)` → challenge сброса пароля.
7. `password_reset_status(challenge)` → approved БЕЗ профиля (сессия не выдаётся).
8. `password_reset_confirm(challenge, code, new_password)` → установка пароля.
9. `register(username, password)` → профиль + сессия.
10. `logout()` → ошибка, если игра запущена; инвалидирует токен best-effort.
11. `current_profile()` → автологин: runtime→диск→сервер; оффлайн-фоллбэк.

**Настройки:**
12. `get_settings()` → Settings (с миграциями и нормализацией памяти).
13. `save_settings(settings)` → нормализует, пересоздаёт HTTP-клиент с прокси.
14. `get_memory_limits()` → {minMb=6144, maxMb=75% RAM, totalMb}.
15. `set_auto_update(enabled)`.
16. `set_beta_updates(enabled)` — pre-release канал.
17. `reset_settings()` → дефолты.

**Java:**
18. `list_java_installations()` → быстрый поиск (managed + JAVA_HOME/PATH/реестр ОС).
19. `list_java_installations_deep()` → глубокий обход типичных корней.
20. `list_java_download_vendors()` → 4 managed-вендора с подписями под платформу.
21. `download_java(vendor)` → скачивает в runtime/<vendor>/java-21 (staging, под launch_lock, отдельный прогресс-канал); меняет javaProvider.
22. `download_temurin_java()` → обёртка-ярлык над (21).

**Среда/папки:**
23. `app_info()` → режим portable/installed, exeDir, dataDir, версия.
24. `get_data_directory_info()` → текущий/дефолтный путь, selectionRequired.
25. `choose_data_directory()` → нативный диалог папки (rfd).
26. `relocate_data_directory(path)` → staging-перенос данных с прогрессом (под launch_lock).
27. `reset_data_directory()` → возврат в дефолтную папку.

**Скины:**
28. `get_skin()` → skin+cape с сервера, пишет кеш.
29. `load_skin_cache()` → мгновенный кеш с диска (битый кеш молча удаляется).
30. `set_skin(dataUrl, model)` → загрузка PNG на сервер (проверка сигнатуры).
31. `import_skin_from_license(source, keepSynced)` → импорт с лицензии Mojang.
32. `get_player_skin(uuid)` → публичный скин чужого игрока (для аватарок).

**Аккаунт:**
33. `account_info()` → профиль + telegramLinked + isAdmin + ban.
34. `telegram_link_start()` → код/deep-link привязки TG.
35. `telegram_unlink()` → отвязка (отключение 2FA).
36. `change_username(newUsername)` → обновлённый профиль (синк сессии).
37. `change_password(current, new)`.
38. `delete_account(password)` → удаление + локальный выход.
39. `mark_news_seen(seenAt)` → обновлённый профиль.

**Файлы/ссылки:**
40. `open_external(url)` → только http/https/tg схемы.
41. `open_path(path)` → только внутри data-dir/game-dir (canonical-проверка).
42. `open_java_path(path)` → только исполняемый java/java.exe (открывает его home).

**Логи:**
43. `get_log_paths()` → пути launcher/minecraft логов и crash-reports.
44. `read_log_tail(path, lines?)` → хвост ≤2000 строк/≤500 КБ, whitelist путей.
45. `open_log_folder(kind)` → launcherLogs|minecraftLogs|crashReports.

**Игра:**
46. `play_game()` → весь цикл подготовки + запуск (под launch_lock, guard 2-й копии, проверка isAdmin для skipBuildCheck, архив лога, spawn, запись PID/сессии, фон-ожидание выхода с crash-репортом и статистикой).
47. `game_running()` → жив ли процесс (+продлевает heartbeat сессии; фронт опрашивает каждые 1.5 с).

**Сборка:**
48. `list_optional_mods()` → моды с enabled/locked/conflicts/profiles (имена из манифеста или jar-метаданных).
49. `set_mod_enabled(modId, enabled)` → выбор в mod-choices.json + rename ±.dis; гейт по профилю.
50. `list_mod_profiles()` → пресеты с modCount и selected.
51. `select_mod_profile(profileKey)` → применяет пресет, возвращает число изменённых файлов.

**Статистика/новости:**
52. `get_stats()` → playtime/lastJoinedAt.
53. `get_news_highlight()` → закреп/последняя новость (публично).
54. `get_news()` → полная лента (лениво, публично).

**Обновления:**
55. `check_update()` → legacy GitHub Releases проверка.
56. `install_update()` → legacy установка (bootstrap/installer + SHA-256 + exit).
57. `signed_check_update()` → проверка через tauri-plugin-updater (канал stable/beta из настроек).
58. `signed_install_update()` → подписанная установка + request_restart.
59. `restart_after_update()` → перезапуск после signed-установки.

**Прочее:**
60. `ping_minecraft_server(host)` → SRV+3×TCP server-list-ping, медиана RTT; SSRF-фильтр хоста.
61. `get_customization()` → бейджи/градиенты (хендроллит HTTP мимо backend.rs!).
62. `set_active_customization(badgeId, gradientId)` → то же хендроллингом.

---

## 3. HTTP-контракт с бэкендом (менять нельзя)

Базы: `LAUNCHER_AUTH_URL` (дефолт `https://auth.zeragorn.xyz`), `LAUNCHER_ADMIN_URL` (дефолт `https://admin.zeragorn.xyz`), `LAUNCHER_UPDATE_URL`. Auth — `Authorization: Bearer <token>`. Ошибки — `{ "error": "..." }`. DTO — crate `protocol` (camelCase для фронтов, snake_case внутри `status`-тегов LoginResult/ChallengeStatus).

### auth-server (все эндпоинты существуют в crates/auth-server/src/main.rs)

| Метод/путь | Назначение |
|---|---|
| POST `/api/register` | регистрация → AuthResponse{profile, token} |
| POST `/api/login` | → LoginResult (ok | two_factor_required) |
| POST `/api/login/2fa` | код → AuthResponse |
| POST `/api/login/2fa/status` | опрос кнопки → ChallengeStatus |
| POST `/api/login/passwordless` | по нику → LoginResult |
| POST `/api/login/passwordless/status` | опрос кнопки |
| POST `/api/password/reset` | старт сброса → LoginResult |
| POST `/api/password/reset/status` | опрос; approved без auth |
| POST `/api/password/reset/confirm` | {challenge, code, newPassword} |
| POST `/api/logout` | инвалидация токена |
| GET `/api/session` | проверка токена → SessionResponse (401/403 = чистить) |
| GET `/api/account` | AccountInfo{profile, telegramLinked, isAdmin, ban} |
| POST `/api/account/username` | смена ника → PlayerProfile |
| POST `/api/account/password` | {currentPassword, newPassword} |
| POST `/api/account/delete` | {password} |
| POST `/api/account/telegram/start` | → {code, botUsername?, deepLink?} |
| POST `/api/account/telegram/unlink` | отвязка TG |
| GET `/api/me/customization` | PlayerCustomization (дергается хендроллом из commands.rs) |
| PUT `/api/me/active` | {badge_id, gradient_id} (snake_case!) |
| GET `/api/skin/:uuid` | публично; PNG body + заголовки `x-skin-model`, `x-skin-source`; 404 = нет скина |
| GET `/api/cape/:uuid` | публично; PNG; 404 = нет |
| POST `/api/skin/upload` | {uuid, pngBase64, model} |
| POST `/api/skin/import` | {uuid, source, keepSynced} |
| GET `/api/stats` | → PlayerStats{playtimeSeconds, lastJoinedAt} |
| POST `/api/stats/session` | {durationSeconds, launchedAt RFC3339}; сервер отвергает сессии старше суток |
| POST `/api/news/seen` | {seenAt} → PlayerProfile |
| POST `/api/report-crash` | {exit_code, log, crash_report?, debug_log?, launcher_log?, mod_report?} |
| POST `/api/report-external-mods` | {mods: [{jar_name, mod_id?, name?, version?, sha256}]} |
| GET `/` | Yggdrasil-мета для префетча инжектора (в т.ч. `meta.feature.enable_profile_key`) |

Игра (через authlib-injector, не через лаунчер напрямую): `/authserver/{authenticate,refresh,validate,invalidate}`, `/sessionserver/session/minecraft/{join,hasJoined}`, `/textures/:hash`, `/api/profiles/minecraft`, `/api/server/customization`, `/api/server/telemetry`.

### admin-server (публичные для лаунчера, без авторизации)

| Метод/путь | Назначение |
|---|---|
| GET `/manifest` | активная сборка (protocol::Manifest); 404 = нет сборки |
| GET `/news` | NewsHighlight{featured, latestUpdatedAt} |
| GET `/news/all` | Vec<NewsPost> (markdown) |
| GET `/authlib-injector/latest.json` | {version, sha256?, download_url?}; 404/410 = legacy admin |
| GET `/authlib-injector.jar` | сам jar StarDust-сборки инжектора |
| GET `/files/<sha1>` | content-addressed файлы сборки (URL приходят в манифесте) |

### Внешние сервисы

- `piston-meta.mojang.com` (version manifest), `resources.download.minecraft.net` (assets), `maven.neoforged.net` (NeoForge), `meta.fabricmc.net` (Fabric), `api.adoptium.net` / `corretto.aws` / `aka.ms` / `api.azul.com`+`cdn.azul.com` / `download.oracle.com` (Java), `api.github.com` + release-ассеты GitHub (обновления + authlib через admin-прокси), прокси `assets.zeragorn.xyz:3128` (HTTP) / `:1080` (SOCKS5).

---

## 4. Что потребляет память/ресурсы

**В webview (фронт):**
- Весь UI — React 18 SPA (12.8k LOC + 4.4k строк CSS). Нет роутера — 5 view переключаются условным рендером с exit/enter-анимациями (во время перехода смонтированы ДВА экрана).
- Тяжёлые: `SkinViewer3D` (WebGL2-контекст + текстуры; смягчено idle-паузами, видимостью, pixelRatio-капами, тумблером show3dModel → FaceAvatar на Canvas 2D); `Aurora` (анимированный фон, гейтится `data-motion`); `LogViewerModal` (до 2000 строк в DOM); emoji/nick-парсеры на каждый рендер ника.
- Постоянный фоновый опрос из JS: server status 60 с, account/ban 60 с, update check 30 мин, game_running 1.5 с (пока игра), 2FA-кнопка 2 с (в ожидании), stats по событию.
- Dev-фоллбэки api.ts на localStorage — UI «работает» в браузере без бэкенда.

**В Rust-процессе:**
- tokio-runtime + 2–3 reqwest-клиента (основной в AppState, отдельный в update.rs, свой у плагина апдейтера), pool 8 idle/host, таймауты 5/30 с.
- Загрузки `buffer_unordered(≤16)` со стримингом и SHA-1 на лету (буфер 64 КБ); во время синка — пиковая сеть+диск.
- `sysinfo` (OnceLock, только память), `hickory` DNS-резолвер (OnceLock), tracing non-blocking file appender.
- Дочерние процессы: `java -version` пробы, NeoForge installer, сам Minecraft (Child не убивается при закрытии лаунчера — осознанно).
- Глобальные Mutex'ы AppState (profile/token/http/game/settings) + статические CHOICES_LOCK, RESOLVER, INSTALL_RUNNING.

---

## 5. Архитектурные грехи и слабые места

1. **commands.rs — божественный модуль на 3.4k строк**: сессии, настройки, перенос папок, логи, скины, статистика, новости, сборка, MC-пинг — всё в одном файле; `AppState` — божественный объект из 7 `Mutex` с `.lock().unwrap()` повсюду (паника при poison).
2. **Нет машины состояний запуска.** Готовность игры размазана по трём местам: `playLockRef`+`busy` во фронте, `launch_lock`+`AppState.game` в Rust, `game.pid` на диске. Прогресс — stringly-typed фазы ("checking"/"downloading"/...), которые фронт сопоставляет через `includes([...])`; отдельный канал `launcher://java-progress` существует только потому, что глобальный канал один и конфликтует сам с собой (комментарий в коде это признаёт).
3. **Спагетти-связность фронт↔бэк**: команды вызываются по строковым именам из 807-строчной api.ts с dev-фоллбэками, маскирующими ошибки; `MainScreen` дёргает `invoke("ping_minecraft_server")` напрямую мимо обёртки; `get_customization`/`set_active_customization` в Rust хендроллят HTTP мимо backend.rs (дубль base URL, дубль обработки ошибок); типы трижды продублированы (protocol crate → serde-структуры команд → types.ts) — NickCustomizer уже содержит костыль нормализации snake_case/camelCase-расхождения.
4. **Два полных апдейтера + третий механизм (bootstrap.exe)** с дублированными событиями прогресса, плюс build-time флаг канала поверх runtime-флага бета. PLAN.md сам задокументировал это как проблему (дубль логики UpdateModal/SettingsScreen).
5. **13 файлов состояния на диске в разных местах**: settings.json, session.json, session-token.json, data-location.json, mod-choices.json, selected-profile.json, managed-files.json, game.pid, game_session.json, pending-sessions.json, cached-manifest.json, cached-stats.json, skin-cache/*.json + 3 ключа localStorage. Нет единой модели состояния; половина — миграционные слои (legacy session с токеном, LegacyPendingSession, disableAllMods-алиас, appdata-rename, `.protable`-опечатка).
6. **Опрос вместо событий** почти везде (1.5 с game_running — который ещё и пишет heartbeat-файл на каждый тик, 60 с ×2, 30 мин, 2 с 2FA) + фронт держит `document.querySelector('.modal-overlay...')` как источник истины об открытых модалках (DOM-as-state).
7. **Прочее**: токен сессии уезжает аргументом командной строки в JVM (виден в `ps`); захардкоженные хосты прокси/сервера в нескольких местах (commands.rs, minecraft.rs, update.rs, MainScreen.tsx); `latest_neoforge_21_1` парсит XML строковыми сплитами; single-instance + PID-file + in-process guard частично дублируют друг друга.

---

## 6. Переиспользуемый Rust-код (оценка по чтению каждого модуля)

Из 11 634 не-тестовых строк src-tauri (+1 295 тестов, которые тоже имеет смысл забрать):

| Модуль | Не-тест LOC | Переиспользуемо | Что мешает |
|---|---|---|---|
| backend.rs | 846 | ~100% (846) | Чистый reqwest+protocol, ни одной ссылки на Tauri. Готовая библиотека. |
| minecraft.rs | 2 602 | ~90% (~2 350) | Зависит от `Progress` (эмитит в AppHandle) и `paths::`; логика ensure_*/classpath/args/natives/античит/authlib чистая. Нужна абстракция прогресса (trait/callback). |
| modpack.rs | 985 | ~95% (~935) | То же: `Progress` + `backend::fetch_manifest`. Синк/gate/choices/managed-state чистые, с тестами. |
| java.rs | 1 309 | ~90% (~1 180) | `Progress` в download_java; discovery/валидация/распаковка чистые. |
| paths.rs | 214 | ~70% (~150) | portable-режим чист; installed зависит от `app.path().app_data_dir()/app_cache_dir()` — заменить на dirs-крейт/явные пути. |
| progress.rs | 309 | ~60% (~185) | Модель взвешенных этапов и payload — забрать, эмит заменить на подписчика. |
| game_guard.rs | 258 | ~100% (258) | PID-файл, process_alive (libc/windows-sys), cheat-скан — чистые. |
| sha256.rs | 156 | ~100% (156) | Утилита. |
| update.rs | 1 446 | ~35% (~500) | `is_newer`/normalize/fix-версии, модели GitHub Releases, pick_asset, sha256-сайдкары, download с resume — забрать. Всё установочное и signed-путь мертвецки привязаны к AppHandle/tauri-plugin-updater/app.exit — писать заново под новое окружение. |
| commands.rs | 3 261 | ~40% (~1 300) | Забрать: MC-пинг (varint-протокол, ~210 стр., чистый tokio), очередь pending-sessions (~160), session-token файл с 0600 (~150), модель Settings+нормализация памяти (~200), read_log_tail+валидация путей (~250), движок переноса папки данных (~250), мелочи. Командная обвязка — нет. |
| lib.rs, macos_*.rs, main.rs | 248 | ~0 | Tauri-bootstrap, плагины, нативная шапка macOS. |
| **Итого** | **11 634** | **~7 860 (≈68%)** | + тесты ~1 295 строк (большая часть привязана к переиспользуемой логике) |

Кроме того, `crates/protocol` (691 строка) — уже отдельная библиотека, берётся как есть.

**Рекомендация**: вынести backend/minecraft/modpack/java/paths/game_guard/sha256/progress-модель в crate `launcher-core` (зависимости: reqwest, tokio, serde, sha1, zip, tar, flate2, toml, futures-util, sysinfo, hickory-resolver, time, base64, tracing — без tauri), прогресс — через `trait ProgressSink` или канал; новый UI-движок подписывается на него. Поверх — тонкий слой адаптации вместо 62 Tauri-команд.

---

## 7. Критические инварианты, которые нельзя потерять при переписывании

- Контракт с auth/admin-серверами (раздел 3) и формат манифеста (protocol crate) — сервер не меняется.
- Семантика `.dis`, `mod-choices.json`, `selected-profile.json`, `managed-files.json` (защита правок игрока при удалении), профильный гейт, `overwrite=false`.
- authlib-injector: префетч меты, profileKey-флаг, маркер+sha256 кеша, запуск ТОЛЬКО с маршрутизацией на свой auth-server.
- Правила сборки classpath (приоритет лоадера, дедуп по group:artifact:classifier, client jar последним), модульные jvm-аргументы ядра, нативы с отсечением чужих архитектур, ZGC без DisableExplicitGC (Distant Horizons), macOS-флаги.
- Двухуровневый guard второй копии + heartbeat-сессия + восстановление с длительностью по last_seen.
- Хранение токена: файл 0600, НЕ keyring (macOS-инцидент задокументирован в коде).
- Оффлайн-семантика: 401/403 чистит сессию, сеть/5xx — нет.
- Crash-пайплайн: маркер мода с pid — авторитет нормального выхода; отчёты с обрезкой до 900 КБ.
- Миграции: settings (память ≥6 ГиБ, disableAllMods), session (legacy с токеном), appdata com.project.launcher → com.stardust.launcher.
