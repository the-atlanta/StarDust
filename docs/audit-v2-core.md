# Аудит v2: Rust-ядро старого лаунчера (`launcher/src-tauri/src`)

Дата: 2026-10-19. Объект: `/home/nika/stardust-ref/launcher/src-tauri/src`, 14 файлов,
12 929 строк (включая тесты). Метод: каждый файл прочитан целиком; подозрения
верифицированы чтением смежного кода (`crates/protocol`, `build.rs`) и живым
запросом к внешнему API (Fabric meta — см. F-01). Дополняет, а не заменяет
`docs/audit-stardust.md` (v1: фичи и контракты); здесь фокус на дефектах,
недописанном и поведениях-инвариантах для переписывания.

Нумерация находок: `F-xx` — дефекты с координатами, `G-xx` — пробелы/недописанное.

---

## 1. Инвентарь модулей

| Файл | Строк | Назначение | Ключевой экспорт |
|---|---|---|---|
| `main.rs` | 6 | Точка входа бинаря | `main` → `launcher_lib::run()` |
| `lib.rs` | 167 | Tauri-bootstrap: логирование (rolling daily + sandbox-fallback в stdout), плагины single-instance/updater, macOS-меню и titlebar | `run()` |
| `commands.rs` | 3407 | Божественный модуль: `AppState` (7 полей-мьютексов), все 62 Tauri-команды, настройки, сессия, очередь сессий, перенос data-dir, скины, логи, MC-ping, crash-пайплайн | `AppState`, `Settings`, `bootstrap`, `init`, `read_settings`, `create_http_client` |
| `minecraft.rs` | 3130 | Запуск игры: `launch()` — античит → Java → vanilla (version/client/libs/assets) → ядро (NeoForge installer / Fabric profile) → модпак → classpath/JVM-args → authlib → spawn. Плюс сетевой стек загрузок с resume/retry | `launch`, `LaunchOptions`, `download_to`, `download_to_counted` |
| `update.rs` | 1661 | Два апдейтера: legacy (GitHub Releases API, SHA-256-сайдкары, bootstrap.exe / update-скрипты / ручная замена) и signed (tauri-plugin-updater, каналы stable/beta, свой `version_comparator`) | `check_update`, `install_update`, `signed_check_update`, `signed_install_update` |
| `java.rs` | 1553 | Поиск Java (managed/системная/deep-scan), провайдеры, скачивание 4 вендоров со staging и маркером `.complete`, распаковка zip/tar.gz с защитой от traversal | `resolve_java`, `download_java`, `list_installations[_deep]`, `JavaProvider`, `JavaVendor` |
| `modpack.rs` | 1120 | Синк сборки: сверка SHA-1, `.dis`-семантика, профили модов, `managed-files.json`, CHOICES_LOCK | `sync`, `list_optional_mods`, `set_mod_enabled`, `select_mod_profile`, `mod_profile_summary` |
| `backend.rs` | 846 | Чистый HTTP-клиент auth/admin API (без Tauri), `SessionError` с различением 401/403 vs сеть/5xx | ~25 `pub async fn`, `fetch_manifest`, `SessionError` |
| `progress.rs` | 309 | Взвешенный трекер прогресса 10 этапов (сумма весов = 100), монотонный общий процент, скорость/ETA | `Progress`, `Stage`, `LAUNCH_PROGRESS_EVENT`, `JAVA_PROGRESS_EVENT` |
| `game_guard.rs` | 258 | Кросс-процессный guard игры: `game.pid`, `game_session.json` с heartbeat, `process_alive`, античит-скан (ToolHelp32 / `/proc`) | `is_running`, `record`, `clear`, `write/touch/read/clear_session`, `scan_for_cheats` |
| `paths.rs` | 214 | Режимы portable/installed, `data-location.json` вне данных, пути всех файлов состояния, strip `\\?\` | `data_dir`, `launch_mode`, `settings_file`, `session_file`, `session_token_file`, `mod_choices_file`, `selected_profile_file` |
| `sha256.rs` | 183 | Своя реализация SHA-256 (без зависимостей) + файловые хелперы, тесты на эталонах | `Sha256`, `compute_sha256_file` |
| `macos_titlebar.rs` | 22 | FFI-обёртка нативной шапки 38pt (Obj-C хелпер из `native/macos_titlebar.m`, build.rs) | `apply` |
| `macos_permissions.rs` | 53 | FFI к AVFoundation: TCC-диалог микрофона для Simple Voice Chat | `ensure_microphone_permission` |

Тесты: `modpack.rs` 135 строк (профильный гейт), `minecraft.rs` ~530 (authlib-кэш, правила, natives, args), `java.rs` ~240 (zip-slip, symlink-escape), `update.rs` ~215 (is_newer, sanitize), `commands.rs` ~145 (settings-миграции), `sha256.rs` 20.

---

## 2. Дефекты

### 2.1 Критичные баги

**F-01. Ветка Fabric Loader полностью сломана: профиль не парсится.**
`minecraft.rs:2501-2510`:
```rust
struct Library {
    #[serde(default)]
    name: Option<String>,
    downloads: LibraryDownloads,   // ← обязательное поле, без default
```
Fabric profile JSON с `meta.fabricmc.net/v2/versions/loader/<mc>/<loader>/profile/json`
(проверено живым запросом 2026-10-19) отдаёт библиотеки в maven-формате
`{"name": "org.ow2.asm:asm:9.8", "url": "https://maven.fabricmc.net/", "sha1": …, "size": …}`
— **без ключа `downloads`**. `load_modloader_profile` (minecraft.rs:1713-1721) делает
`serde_json::from_str::<ModLoaderProfile>` → ошибка `missing field "downloads"` → любой
запуск сборки с `loader.kind = "fabric"` падает с «Некорректный профиль ядра».
Фича из HEAD-коммита `d7cb658` не имеет ни одного теста на парсинг реального
Fabric-JSON. Более того, даже исправив десериализацию, дальше всё равно не работает:
`download_libraries` (minecraft.rs:834-881) и `build_modloader_classpath`
(minecraft.rs:1108-1142) опираются на `lib.downloads.artifact.{path,url,sha1,size}` —
для maven-формата нужно выводить путь из `name` (group→dirs) и склеивать URL с
`lib.url`. Реализация Fabric ограничивается записью профиля.

**F-02. `Progress::set_total_items` не эмитит событие — при пустой очереди этап «замирает».**
`progress.rs:209-216`:
```rust
pub fn set_total_items(&self, total: usize) {
    let mut inner = self.inner.lock().unwrap();
    inner.items_total = total;
    inner.items_done = 0;
    if total == 0 {
        inner.current_fraction = 1.0;
    }
}   // ← единственный мутатор без self.emit()
```
При повторном запуске (всё уже скачано) этапы Libraries/Assets/Modpack проходят с
`total=0`, `current_fraction` становится 1.0, но UI об этом не узнаёт — на экране
прогресс «висит» на весе этапа (16/22/11 из 100) до следующего `begin()`. Для
повторного запуска визуально это «скачки»: этап начался → мгновенно следующий.

**F-03. `progress.item_done` зовётся за файл, который не закачивался — процент модпака врёт при skip.**
`modpack.rs:432-437` (шаги 1–3 резолвинга): для актуальных/переименованных файлов
`progress.item_done(...)` вызывается сразу, ДО того как известен итоговый список
загрузок; при этом `set_total_items(total)` (modpack.rs:386) получает число ВСЕХ
клиентских файлов. Это само по себе честно (доля = обработано/всего), но в
комбинации с F-02 и `add_bytes`-накопителем (progress.rs:235-243), который
переиспользуется между этапами без сброса `total_bytes`, UI на этапе Modpack
показывает байты, накопленные этапом Assets (`inner.total_bytes = None`, но
`downloaded_bytes`/`speed` продолжают жить от прошлого этапа, если не было
`begin()` — а `begin` есть; см. F-24 о взаимодействии с фронтом).

**F-04. Раздача токена игре — через командную строку JVM.**
`minecraft.rs:1212`: `("${auth_access_token}", access_token.to_string())` →
подстановка в game-args → `--accessToken <токен>` в argv процесса Java
(minecraft.rs:288-291). Токен виден в `ps`, в `/proc/<pid>/cmdline`, в crash-логах
некоторых JVM. В audit v1 это отмечено; здесь фиксируем как дефект ядра:
SPEC §2.15 (stdin-bootstrap) закрывает именно эту дыру.

**F-05. Legacy-апдейтер на macOS/Linux: fallback-замена без проверки подписи запускает бинарь из temp.**
`update.rs:1357-1380` (macOS fallback без скрипта): `rename(install_dir → backup)` →
`cp -R new_app install_dir` → `open install_dir`. SHA-256 проверен (update.rs:1260-1281),
но между проверкой и `cp -R`/`open` — TOCTOU-окно на файл в общедоступном
`temp_dir()`; temp на macOS per-user, риск низкий, но bootstrap.exe на Windows
(update.rs:794-796) специально передаёт sha256 для перепроверки — на mac/linux
второй проверки нет вообще. Linux fallback (update.rs:1413-1421) аналогично: rename
на место exe и `Command::new(&current_exe).spawn()` без перепроверки.

**F-06. `install_update` пишет PID-файл внутрь заменяемого бандла/рядом с exe без гарантии удаления.**
`update.rs:1332-1342`: `.update-pid` пишется в `Contents/MacOS/` текущего бандла,
который через секунды заменяется скриптом; при fallback-ветке (без скрипта) файл
остаётся в старом `.old`-бэкапе и никогда не чистится. На Linux
(update.rs:1401-1402) `<exe>.update-pid` остаётся рядом с exe навсегда (свипер
temp его не покрывает — он не в temp).

### 2.2 Безопасность

**F-07. `sanitize_filename` в апдейтере избыточно-параноидален и при этом пропускает Windows-имена.**
`update.rs:516-529`: `name.contains("..")` отвергает легальные имена вида
`launcher-1.2..3.exe`; но главное — результат берётся из `Path::file_name()` ПОСЛЕ
проверки `contains(['/', '\\'])`, т.е. на Unix `\` в имени файла легален и попадает
в `temp_dir().join(name)`. Вреда нет (join не выходит за temp), но логика
«проверяем одно, используем другое» хрупкая.

**F-08. `open_external` фильтрует только префикс схемы.**
`commands.rs:2104-2110`: `url.starts_with("https://") || "http://" || "tg://"` —
без разбора URL. `https://evil@127.0.0.1/` пройдёт (впрочем, для `open::that`
это лишь открытие браузера — риск умеренный, но whitelist по хостам отсутствует).

**F-09. Античит — список из 4 имён exe, сравнение по `comm` без пути.**
`game_guard.rs:167-173`: `BANNED_PROCESSES = ["Extreme-Injector.exe", "xenos.exe",
"vea.exe", "koid.exe"]`. Linux-ветка (game_guard.rs:229-253) сравнивает
`/proc/*/comm` с именем без `.exe` — чит, переименованный в `vea2`, невидим;
игрок с легитимным процессом `vea` (например, своя утилита) получает отказ запуска
(false positive без обхода). На macOS сканера нет вовсе (cfg-заглушка,
game_guard.rs:255-258). Это «security theater»-уровень; в переписывании решить
сознательно: либо честная эвристика, либо удалить.

**F-10. Токен и пароль в памяти/логах.** Пароль живёт в `String` команд Tauri
(commands.rs:1086-1113) и клонируется в `Credentials` (backend.rs:243-246) —
не zeroize; приемлемо для десктопа, но в SPEC стоит newtype-секрет. URL с токеном
не логируется (`without_url()` в backend.rs:226 — хорошо), однако ошибки
`minecraft.rs:2180` (`format!("Сетевая ошибка при скачивании {label}: {e}")`)
логируют `e` с URL файлов — не секреты, но шум.

### 2.3 Гонки и блокировки

**F-11. Порядок мьютексов не зафиксирован; есть пары с разным порядком.**
AppState: `profile`, `token`, `http`, `game`, `settings`, `launch_lock`.
- `current_session` (commands.rs:1921-1936): profile → token.
- `clear_runtime_session` (commands.rs:686-689): token → profile.
- `play_game` (commands.rs:2537-2577): launch_lock(tokio) → game → profile → token.
- `logout` (commands.rs:1308-1314): launch_lock(tokio) → game → token(через clear_runtime) → profile.
- `relocate_data_directory` (commands.rs:1603-1604): launch_lock → game; затем http → settings (1618-1619).
- `save_settings` (commands.rs:1433-1436): http → settings.
Дедлока на практике нет только потому, что std::sync::Mutex здесь никогда не
держится через `.await` (проверено чтением всех 47 точек). Но инвариант
«не держать std-Mutex через await» нигде не выражен типом — один неосторожный
`.await` в будущем правке ловит дедлок. В новой архитектуре: вся группа —
один актор `Auth`, ноль мьютексов.

**F-12. `CHOICES_LOCK` (std::sync::Mutex) защищает read-modify-write выборов, но sync() его почти не держит.**
`modpack.rs:588` — глобальный статик. Держат: `select_mod_profile` (297),
`sync` — только на чтение снимка (375), `set_mod_enabled` — на запись (624).
`sync()` после снятия снимка работает минутами: параллельный `set_mod_enabled`
успеет переименовать файл, который sync потом перекачает/переименует обратно
(шаг 3, modpack.rs:453-463) — состояние сойдётся, но пользователь увидит
«тумблер сам перещёлкнулся». Комментарий (modpack.rs:373-374) это признаёт
как осознанный компромисс.

**F-13. `Progress` на `std::sync::Mutex` эмитит Tauri-событие под локом.**
`progress.rs:291-308`: `emit()` берёт `inner.lock().unwrap()` и внутри вызывает
`app.emit` (IPC в webview). Все мутаторы зовут `emit` после освобождения — кроме
того, что `emit` сам держит лок ради чтения; это безопасно, но `begin()`
(progress.rs:165-187) верно держит и отпускает. Реальной проблемой является
`item_done` из параллельных задач `buffer_unordered` — порядок событий во фронт
не гарантирован, фронт сортирует по fraction (монотонность важна — см. F-02).

**F-14. `game.pid` / `game_session.json` пишутся неатомарно.**
`game_guard.rs:117-119` (`record` — прямой `fs::write`), `write_session` (45-54),
`touch_session` (59-74) — все без tmp+rename. Крах посреди записи оставляет
обрезанный JSON; `read_session` тогда молча вернёт None (77-80) и сессия
потеряется (допустимо), а `game.pid` с обрывом → `is_running` вернёт false и
**разрешит второй запуск игры поверх живой** (game_guard.rs:97-114: мусорный
файл просто удаляется). Вероятность мала, но это ровно тот файл, который
существует ради защиты от двойного запуска.

**F-15. Гонка single-instance ↔ game.pid при рестарте после обновления.**
`update.rs:1440-1442`: `sleep(800ms); app.exit(0)`; запущенный до этого
`open`/installer поднимает новый лаунчер, пока старый ещё жив (комментарий
update.rs:1374-1376 это осознаёт для macOS). На Linux fallback
(update.rs:1421) новый процесс стартует ДО exit старого: `tauri-plugin-single-instance`
перехватит и **сфокусирует умирающий** экземпляр вместо запуска нового —
пользователь остаётся без лаунчера после обновления.

**F-16. `recover_pending_session` спавнит задачу, которая гонится с `drain_pending_sessions_spawn`.**
`commands.rs:869-917` и `commands.rs:706-711`: `persist_session` (вызывается из
login) спавнит drain; `current_profile` (автологин) спавнит recover, который в
конце сам зовёт `drain_pending_sessions` (915). Два drain-процесса могут читать
один `pending-sessions.json` одновременно: оба отправляют одни и те же сессии
(дубли статистики на сервере), потом оба перезаписывают файл. tmp+rename делает
запись атомарной, но не сериализует чтение. Сервер защищён лишь тем, что
`record_session` идемпотентен... не защищён: дубль = двойной playtime? Нет —
duration одинаков, но сервер прибавит дважды (эндпоинт аккумулирующий,
см. audit v1 §3). **Реальный баг: дублирование наигранного времени при
гонке автологина.**

### 2.4 Паники (unwrap/expect без обоснования)

Всего в не-тестовом коде ~70 `unwrap`/`expect`. Опасные:

**F-17. `commands.rs` — 36 `lock().unwrap()` на std::sync::Mutex.** Любая паника
под локом (например, OOM в `clone()` профиля) отравляет мьютекс, и КАЖДАЯ
следующая команда лаунчера паникует каскадно — лаунчер превращается в тыкву
до перезапуска. Точки: 438, 682-683, 687-688, 791, 1309, 1313, 1327-1331,
1342, 1366, 1377, 1413, 1435-1436, 1455, 1469, 1481, 1524, 1604, 1618-1619,
1646, 1659-1660, 1922-1933, 2000, 2544, 2564-2574, 2628, 2647, 3262, 3302.

**F-18. `progress.rs` — 8 `lock().unwrap()` (167, 192, 202, 211, 221, 236, 249, 292).**
Та же poison-проблема; плюс `Stage::index` (progress.rs:65-67) с `.unwrap()` на
`position` — безопасно по инварианту ORDER, но инвариант не выражен.

**F-19. `create_http_client` паникует на сборке клиента.**
`commands.rs:398`: `.build().expect("не удалось создать HTTP-клиент")` — при
битом системном TLS-окружении лаунчер падает на старте/смене настроек вместо
ошибки в UI. Аналогично lib.rs:97 (`expect("static header value is always valid")` —
это допустимо, константа) и update.rs:947,960,966 (`expect` на статических URL —
допустимо).

**F-20. `RESOLVER.get_or_init` с `expect` на DNS-билдере.**
`commands.rs:3075-3079`: `TokioResolver::builder_tokio().expect("DNS resolver
builder init failed")` — паника при проблемах системного резолв-конфига, хотя
команда могла бы вернуть `online: false`.

**F-21. `is_newer` паники на пустой версии.**
`update.rs:311-320`: `fix_suffix` делает `rsplit_once('-')`, а `parse` для
строки `""` даёт `parts=[0,0,0,fix]` — не паника, но `normalize` на пустом
теге вернёт `""` и сравнение превратится в шум. Мелочь; реальный `unwrap` в
тестах не считаем.

**F-22. `modpack.rs` — 3 `lock().unwrap()` на CHOICES_LOCK (297, 375, 624).**
Poison → все операции с модами паникуют.

### 2.5 Проглатывание ошибок (потеря диагностики)

**F-23. Целый слой `let _ =` на записях состояния.** `paths.rs:161`
(`create_dir_all` data_dir), `game_guard.rs:52,70,84,118,123` (сессия и pid),
`modpack.rs:209` (write_selected_profile — warn есть, ок), `modpack.rs:706`
(`remove_file` в cleanup_stale — молча), `modpack.rs:968` (миграция choices
записывается и игнорируется), `commands.rs:677` (remove_token_file),
`commands.rs:1350` (запись cached-stats). Часть осознанна (best-effort кэши),
но для файлов, от которых зависит восстановление (game_session), молчание =
потерянная статистика без следа в логе.

**F-24. `fetch_manifest` пишет кэш через `serde_json::to_vec(&manifest).unwrap_or_default()`**
(backend.rs:105-108): при ошибке сериализации (невозможной для этой структуры,
но всё же) на диск запишется **пустой файл**, который `read_cached_manifest`
(backend.rs:161-166) потом молча отбросит. Та же форма в `save_pending_session`
(commands.rs:980) и stats-кэше (commands.rs:1350).

**F-25. `remove_saved_session` — тройной fallback чтения сессии**
(commands.rs:667-679): читает session.json как DiskSession, иначе как
SavedSession, иначе read_saved_session; затем всё равно `remove_token_file`.
Логика верная, но без единого лога — при рассинхроне файлов (session.json есть,
token-файл от другого аккаунта) молча удаляется чужой токен. Диагностики нет.

**F-26. `scan_for_cheats` на Linux игнорирует все ошибки чтения /proc**
(game_guard.rs:230-251, `if let Ok(...)` по цепочке) — впрочем, осознанно
best-effort.

**F-27. `get_player_skin`/`get_skin` кэшируются на диск, но кэш НЕ инвалидируется по model/source.**
`commands.rs:1982-1988`: кэш пишется после каждого get_skin — ок; но
`load_skin_cache` (1996-2019) возвращает устаревший dataUrl после смены скина
с другого устройства до первого успешного get_skin. Осознанная staleness,
в новой системе сделать TTL/etag.

### 2.6 Ресурсы и уборка

**F-28. `sweep_orphaned_temp_files` удаляет чужие активные загрузки при двух процессах.**
`commands.rs:802-858`: чистит `*.download-*` по вхождению подстроки
`".download-"` и `java-21-*` архивы. Комментарий утверждает «текущий запуск
никогда не совпадает» по PID — верно для ОДНОГО pid-пространства; но
single-instance не спасает от portable-копии лаунчера, запущенной с другого
носителя на тот же data-dir (data-location.json может указывать на общую папку!).
Второй лаунчер при bootstrap снесёт temp-файлы активной загрузки первого.
Слой защиты от общего data-dir отсутствует полностью (нет lock-файла data-dir).

**F-29. `.stardust-transfer-<pid>` при крахе переноса блокирует все будущие переносы.**
`commands.rs:1729-1732`: если staging-каталог существует — жёсткая ошибка
«удалите папку вручную». Крах лаунчера посреди relocate = пользователь
навсегда заблокирован, пока не найдёт и не удалит скрытую папку руками.
Нет ни self-heal (staging наш, процесс мёртв — можно продолжить/откатить),
ни UI-помощи.

**F-30. NeoForge-installer spawns через `spawn_blocking` с полным буфером вывода.**
`minecraft.rs:1619-1671`: `command.output()` накапливает весь stdout+stderr
инсталлера в память (десятки МБ логов при ошибках — binpatch verbose), потом
ещё и `format!("{}\n{}", stdout, stderr)` дублирует. На слабых машинах — пик
RAM. Стриминг построчно в tracing был бы дешевле.

**F-31. Resume-хеш при retry перечитывает весь скачанный файл.**
`minecraft.rs:2238-2262`: при каждой попытке >1 с resume весь `.download-*`
перечитывается для SHA-1 (64 КБ буфером в spawn_blocking). Для client.jar
(~25 МБ) и Java (~190 МБ) при 5 попытках — до ~1 ГБ лишних чтений. Дёшево
на NVMe, заметно на HDD/флешке (portable-режим!).

**F-32. `read_file_tail` читает до 500 КБ и `read_to_end` после seek — ок,
но `read_log_tail` потом строит `Vec<String>` всех строк** (commands.rs:2414-2421):
2000 строк × длинные строки логов модов — многомегабайтный ответ в webview IPC.
Лимит 500 КБ спасает, но `lines: Vec<String>` с `to_string` каждой — лишние
аллокации; в новой системе — один String + offsets.

**F-33. Логи launcher'а пишутся рядом с exe; `logs/` не ротируется по размеру.**
`lib.rs:33-72`: daily-ротация без max-файлов — за годы `logs/` распухает
(`resolve_launcher_log_latest`, commands.rs:2217-2242, перебирает все файлы).
Плюс `allowed_log_roots` (commands.rs:2302) молча делает `create_dir_all` в
read-only песочнице (ошибка проглатывается — корректно, но см. F-23).

### 2.7 Прочие дефекты и мелочи

**F-34. Дубли `hide_console`** — minecraft.rs:508-514 и java.rs:1046-1054,
идентичные функции. **Дубли `canonicalize_clean`** — minecraft.rs:45-53 имеет
две одинаковые cfg-ветки (windows/not(windows)) с одинаковым телом
`crate::paths::canonical_clean(path)` — чистый dead code cfg.

**F-35. Три клона парсера ошибок в backend.rs**: `parse_auth` (175),
`parse_challenge_status` (193), `parse_login_result` (210) — идентичны на 95%;
ещё 15 мест с ручным `match resp.json::<ErrorBody>()` (385-388, 501-507, …).

**F-36. `network_error` дублируется**: backend.rs:225-235 (без URL — хорошо) и
minecraft.rs:2350-2358 (С URL — шумит в лог). Разная семантика без причины.

**F-37. `latest_neoforge_21_1` парсит XML сплитами** (minecraft.rs:1807-1814):
`xml.split("<version>")` — хрупко к форматированию maven-metadata (переносы
строк внутри тега сломают). Берёт `.last()` из отфильтрованных — надеется на
порядок документа, а не на semver-max.

**F-38. `game_running` — команда, вызываемая фронтом каждые 1.5 с, делает
fs::write на каждый тик** (commands.rs:3019-3039 → game_guard.rs:59-74:
`touch_session` перезаписывает game_session.json при любом изменении
`last_seen` — а оно меняется каждый вызов, т.к. метка до секунды).
Это ~57600 записей на диск за 24-часовую игровую сессию. На флешке
(portable-режим) — ощутимый износ. Mitigation: писать не чаще N секунд.

**F-39. `median_u64` переполнение** (commands.rs:3219): `(values[n/2-1] +
values[n/2]) / 2` — u64-сложение двух RTT; переполнение нереально (мс), но
идиоматично — `midpoint`.

**F-40. `mc_write_varint` некорректен для значений > 2^28 по духу протокола** —
протокол varint 5-байтовый signed; здесь пишется `0xFF_FF_FF_FF` (protocol -1)
как u32 — получается 5 байт, совпадает с эталоном, ок; но функция без
ограничения на 5 байт (shift-защита есть только в read, commands.rs:3247).
Мелочь, поведение верное.

**F-41. `ping_minecraft_server` возвращает разные JSON-формы при ошибке**
(commands.rs:3070 vs 3113): при невалидном хосте есть ключи `"max","ping"`,
при полном фейле — нет. Фронт обязан угадывать. Тип не описан (голый
`serde_json::Value`).

**F-42. `download_single` в legacy-апдейтере не проверяет размер после 200-на-Range**
(update.rs:665-691): при ответе 200 на Range-запрос файл пересоздаётся — верно;
но если сервер вернул 206 на устаревший temp (файл от ПРОШЛОГО релиза с тем же
именем в temp, setup.exe!), докачка склеит куски разных версий — спасает только
финальный SHA-256 (update.rs:1269-1281). SHA спасает, но попытка гарантированно
потрачена. Имя temp-файла = имя ассета без версии (update.rs:567) —
`stardust-setup.exe` одинаково для всех релизов.

**F-43. `cleanup_stale_update_artifacts` матчит `*.dmg`/`*.AppImage`/`*.sha256`
ВСЕГО temp-каталога** (update.rs:227-232): удалит `something.dmg` старше 7 дней,
скачанный пользователем в temp другим софтом. Паттерн `stardust` префиксом —
ок, остальное — широковато.

**F-44. `Stage::NeoForgeInstall`/`NeoForgeLibraries` используются для Fabric**
(progress.rs:27-28, minecraft.rs:1735, 181-188) — метки подменяются строками,
но enum-имена врут в логах/телеметрии. Симптом: типстейт этапов не обновлён
под вторую сборку (SPEC §2.17 требует две линейки первоклассно).

**F-45. `memory_limits`: max = 75% RAM, но `normalize_memory_mb` при
total < 8 ГБ даёт min=max=6144** (commands.rs:116-134) — ок; но
`Settings::default()` вызывает `normalize_memory_mb` → sysinfo-замер при
КАЖДОМ `read_settings` с битым/старым конфигом; кэш OnceLock спасает
(commands.rs:106-114) — задокументировано.

**F-46. `app_info().version` = CARGO_PKG_VERSION** (commands.rs:1568) — а это
плейсхолдер 0.0.0 между релизами (CLAUDE.md: версия из git-тега); UI «О
программе» на dev-сборках показывает 0.0.0, а `signed_check_update` сравнивает
с тегами — на dev-сборке is_newer(любой, "0.0.0") = true → постоянное
«доступно обновление». Известная вредность, не баг продакшена.

**F-47. `LaunchFeatures` всегда default()** (minecraft.rs:1407-1429): resolution,
quickPlay, demo навсегда выключены; ruled-аргументы, требующие эти фичи,
молча отбрасываются. Осознанно (дефолтные 1280×720 подставлены), но
возможность кастомного разрешения в новой версии потребует оживить фичи.

**F-48. `extract_zip` для natives игнорирует структуру каталогов**
(minecraft.rs:1080-1098): все файлы из natives-jar кладутся ПЛОСКО по
`file_name()` в natives-dir. Для LWJGL это совпадает с ожиданием; для любого
нативного jar с одинаковыми именами в разных подпапках — молчаливое
перезаписывание. Плюс нет zip-slip-проверки (в отличие от java.rs) — имя из
`file_name()` само по себе защищает от `..`, ок, но отсутствие проверки —
несимметрично.

**F-49. `parse_java_major` legacy-формата `1.8.0_402`** (java.rs:762-769): ок;
но `parse_java_version` (753-760) ищет `version "` в stderr — J9/GraalVM
печатают иначе (`openjdk version` есть у обоих, J9 — `Eclipse OpenJ9` отдельной
строкой; marker найдётся, ок). Версии вида `21-internal` дадут major=21 —
приемлемо.

**F-50. `probe_java_exe` на каждую найденную Java запускает процесс
последовательно** (java.rs:727-751): deep-scan по `/usr`, `/opt`, `$HOME`
(java.rs:819-826) с рекурсией 6 уровней может запустить десятки
`java -version` — синхронно, в `spawn_blocking` (commands.rs:1494-1499), но
пользователь ждёт секунды; нет ни таймаута на зависший java (чужой бинарь
может висеть — `Command::output()` без timeout!), ни параллелизма.
**Зависший «java» в $HOME подвесит команду list_java_installations_deep
навсегда** (блокирующий поток пула, UI-команда не вернётся).

**F-51. `which_java` на Windows зовёт `where java`** (java.rs:1028-1044) —
берёт первую строку; ок. Но `which` на Linux без полного PATH отработает;
`hide_console` применён. Мелочь: stderr не читается, fine.

**F-52. `microsoft_url` запинен на 21.0.7** (java.rs:622-640) — aka.ms ссылка на
конкретный патч-релиз; со временем устаревает (Temurin/Corretto берут latest,
Microsoft — нет). Заглушка, не покрытая обновлением.

**F-53. `corretto_url`/`oracle_url` `_ =>` fallback на linux-x64**
(java.rs:617, 663): для неизвестной ОС отдаётся linux-архив — на будущих
платформах молча скачается неработающий runtime. Лучше Err.

**F-54. `jvm_proxy_args` не маршрутизирует HTTPS-вызовы authlib к нашему
auth-серверу через прокси** — наоборот, сознательно исключает только loopback
(minecraft.rs:527-528). При Builtin-прокси запросы инжектора к
auth.zeragorn.xyz идут через assets.zeragorn.xyz:3128 — задумано (обход
блокировок), но токен authenticate ходит через прокси открытым для
оператора прокси (HTTPS — нет, TLS до auth.zeragorn.xyz, ок). Не дефект,
фиксирую как поведение.

**F-55. `persist_session` при ошибке записи на диск откатывает… нет, не
откатывает**: `write_saved_session(...)?` (commands.rs:698-704) — при Err
функция возвращает ошибку, но runtime-сессия ещё не установлена (ок), однако
пользователь получает «вход не удался» при УЖЕ выданной сервером сессии —
сервер считает его залогиненным, лаунчер — нет. Повторный логин создаст
вторую сессию. Мелкая рассинхронизация.

**F-56. `relocate_data_directory_on_disk`: `create_dir_all(destination)` ДО
проверки пустоты** (commands.rs:1677-1698): пользователь выбрал несуществующую
папку → мы её создали → проверка has_entries видит пустую — ок; но при
последующем Err (например, staging exists) созданная пустая папка остаётся —
мусор. Мелочь.

**F-57. `scan_directory`/`copy_directory` следуют symlink'ам непоследовательно**:
scan считает symlink файлом с 0 байт (commands.rs:1786-1792, bytes только для
is_file), copy создаёт symlink заново (1874-1887) — расхождение totals;
прогресс по байтам немного врёт. Плюс symlink за пределы data-dir копируется
как ссылка — после удаления source (1757) битые ссылки остаются.
Осознанный перенос «как есть», но стоит задокументировать.

**F-58. `time` форматирование `unwrap_or_default` → пустая строка как дата**
(commands.rs:2618-2621, game_guard.rs:60-65): Rfc3339-форматирование
OffsetDateTime практически не падает, но при падении `launched_at = ""` уезжает
в game_session.json и на сервер (record_session). Сервер отвергнет (невалидная
дата) — сессия потеряна молча.

**F-59. `AppState::default()` создаёт http-клиент с дефолтным прокси**
(commands.rs:427), а `bootstrap` перезаписывает (791) — двойное создание
reqwest-клиента на старте (~МБ памяти и пул соединений первого выбрасывается).
Мелочь, но RSS-бюджет новой версии такое не простит.

**F-60. Нет graceful shutdown игры**: при закрытии лаунчера `Child` дропается
без kill (осознанно — игра продолжает жить, game_guard это покрывает); но и
нет «kill game» команды вообще (SPEC §2.13 требует `kill-game` по IPC — в
старом лаунчере убить игру из UI нельзя).

---

## 3. Пробелы, TODO, недописанное, «временное»

- **G-01. Fabric-ветка недописана** (см. F-01): нет maven-path-вывода, нет
  скачивания библиотек Fabric, нет тестов. Коммит `d7cb658` — WIP, влитый в master.
- **G-02. `PLATFORM_DEFAULT_DISABLED` пуст на всех ОС** (modpack.rs:91-95) —
  механизм платформенных дефолтов есть, данных нет; macOS-патчи Better Clouds/
  AsyncParticles (minecraft.rs:584-722) делают похожую работу через конфиги —
  два конкурирующих механизма платформенных исключений.
- **G-03. Два апдейтера + bootstrap.exe** (update.rs целиком): legacy-путь —
  «временный до миграции» (update.rs:3-7), signed — основной. Фронт выбирает
  build-time флагом `VITE_LAUNCHER_UPDATE_CHANNEL`. Три механизма прогресса,
  два набора событий, один `INSTALL_RUNNING` только у legacy.
- **G-04. `Library.extract`/rules для natives не поддерживаются**
  (minecraft.rs:1080-1098): vanilla rules имеют `extract: {exclude: [...]}`
  (META-INF исключается хардкодом, 1087) — остальные exclude-правила
  игнорируются.
- **G-05. `mod_loader` kinds vanilla/quilt/forge из protocol не реализованы**:
  minecraft.rs:161-173 — всё не-Fabric идёт по NeoForge-ветке («их манифесты
  пока не создаются» — комментарий 163-164). `LoaderKind::Vanilla` запустит
  NeoForge installer!
- **G-06. `download_concurrency` тип u32 в Settings, но clamp(1,16) только в
  launch** (minecraft.rs:105); в UI-слайдере 1-16 — рассинхрон возможен через
  ручную правку settings.json (нормализация в read_settings его НЕ зажимает,
  commands.rs:136-149 — только память).
- **G-07. `titlebar`: macOS FFI-модуль без тестов и без fallback'а при изменении
  геометрии**; Windows/Linux — CSS-шапка во фронте (вне скоупа этого аудита).
- **G-08. `recovery` старых keyring-записей** — намеренно не реализован
  (commands.rs:300-307): мёртвые записи в Keychain пользователей остаются
  навсегда. Принятое решение, но в SPEC (§2.15, helper-бинарь) его надо
  учесть при миграции НАЗАД на keychain.
- **G-09. Закомментированного кода в src-tauri нет** (проверено чтением) —
  вся «мёртвечина» живёт в виде cfg-заглушек и legacy-апдейтера.
- **G-10. `#[allow(dead_code)]`** на VersionJson::main_class (minecraft.rs:2435)
  и ModLoaderProfile::id (2452) — формально не dead (поля формата JSON), но
  vanilla-запуск без лоадера не реализован (комментарий 2432-2434 прямо:
  «пригодится для vanilla-запуска» — его нет).

---

## 4. Поведения, которые надо сохранить в переписывании

### 4.1 Точные последовательности

**Запуск игры (`play_game` → `minecraft::launch`)** — порядок важен:
1. `launch_lock` на весь цикл (commands.rs:2537).
2. In-process guard + zombie-reaping через try_wait (2543-2556), затем
   кросс-процессный `game.pid` (2560).
3. skipBuildCheck требует серверной проверки `is_admin` КАЖДЫЙ раз (2578-2585).
4. Архивация `latest.log` → `latest.previous-<unixts>.log` ДО запуска
   (2587, 2765-2787).
5. Античит-скан до любых загрузок (minecraft.rs:84-88).
6. Java → version json → client jar → libraries → assets → манифест сборки
   (с кэш-фоллбэком) → ядро (маркер = profile json + patched client jar для
   NeoForge; для Fabric — profile json) → библиотеки ядра → natives →
   синк модпака → удаление заблокированных модов → classpath (лоадер ↑,
   дедуп group:artifact[:classifier], client jar последним) → JVM args
   (macOS: -XstartOnFirstThread ПЕРВЫМ, fml.earlyWindowControl=false;
   Xms=min(512,mem); ZGC + ZGenerational только managed; БЕЗ
   DisableExplicitGC) → прокси → authlib (-javaagent, prefetched base64,
   profileKey по мете) → -cp → mainClass → vanilla args → FML args →
   macOS-патчи конфигов → microphone permission → spawn(cwd=game_dir).
7. После спавна: `game.pid` + `game_session.json` (launched_at, pid,
   last_seen) → `state.game = child` → фон-ожидание (0.5 с первые 15 с,
   далее 2 с) → на выходе: crash-эвристики (маркер мода с pid АВТОРИТЕТЕН
   для нормального выхода; "Stopping!" в хвосте — фоллбэк; свежий <60 с
   crash-report; fatal/exception в хвосте 120 строк) → report ≤900 КБ/поле →
   record_session (при ошибке — очередь).

**Восстановление сессии при старте** (`current_profile`, commands.rs:1372-1408):
runtime → `session.json` (+`session-token.json`, владелец по profile_id,
case-insensitive) → `GET /api/session` → 401/403: чистим; сеть/5xx:
оффлайн с кэш-профилем. Затем `recover_pending_session` (игра жива — выход;
мёртва — duration по last_seen; легаси без heartbeat — кап 24 ч) и
stats-poller (15 мин, останавливается при потере токена, флаг сбрасывается
в конце задачи — commands.rs:1366).

**Синк модпака** (`modpack::sync`): снимок choices+профиля под CHOICES_LOCK
(только чтение!) → по файлам: 1) актуален под нужным именем → чистим дубль;
2) overwrite=false && мы ставили ранее → не трогаем правки; 3) содержимое под
другим именем → rename; 4) иначе — в очередь загрузок (buffer_unordered,
verify size+sha1 после, удаление inactive-дубля, tmp с pid+nanos, 5 попыток,
backoff 2→4→8, Range-resume только при 206, при обрыве стрима — ПОЛНАЯ
перезакачка без resume) → cleanup_stale (удалять только если sha1 файла ==
записанному — правки игрока бессмертны) → атомарной записи managed-files.json
НЕТ (прямая запись, modpack.rs:947-956 — расхождение с pending-sessions,
который атомарен).

### 4.2 Форматы файлов на диске (имена и поля — контракт с пользовательскими данными)

| Файл | Где | Формат |
|---|---|---|
| `settings.json` | data-dir | camelCase: memoryMb, downloadConcurrency, show3dModel, proxyType(system/builtin/builtinSocks/none), javaProvider(auto/temurin/corretto/microsoft/zulu/system/custom), javaCustomPath, skipBuildCheck (alias disableAllMods), autoUpdate, betaUpdates |
| `session.json` | data-dir | `{profile: PlayerProfile}` (DiskSession); легаси — `{profile, token}` (мигрируется при чтении, token уходит в token-файл) |
| `session-token.json` | data-dir, 0600 | `{token, profile_id?}` (snake_case!) |
| `data-location.json` | ВНЕ данных (portable: рядом с exe; installed: app_cache_dir) | `{path: <absolute>}` |
| `mod-choices.json` | рядом с data-location.json (НЕ в data-dir!) | `{modId_or_path: bool}` |
| `selected-profile.json` | там же | голая строка-ключ, НЕ JSON (modpack.rs:209 — write(key)) |
| `managed-files.json` | game-dir | `{files: {"rel/path[.dis]": "<sha1 hex>"}}`, pretty |
| `cached-manifest.json` | data-dir | `protocol::Manifest` |
| `cached-stats.json` | data-dir | `protocol::PlayerStats` |
| `pending-sessions.json` | data-dir | `[{profile_id, duration, attempts, launched_at}]`, untagged-легаси `{token, duration, launched_at}`; tmp+rename |
| `game.pid` | data-dir | голый PID |
| `game_session.json` | data-dir | `{launched_at: RFC3339, pid, last_seen?: RFC3339}` |
| `skin-cache/<uuid>.json` | data-dir | `Skin{dataUrl, model, capeUrl, source}` |
| `authlib-injector.jar` + `.marker` | data-dir | marker: `stardust-profile-key-v2\nversion=X\nsha256=<hex>\n` |
| `runtime/<vendor>/java-21/.complete` | data-dir | маркер распаковки |
| `logs/launcher.log[.YYYY-MM-DD]` | рядом с EXE (не data-dir!) | tracing fmt |
| `minecraft/game/stardust-crash-marker.json` | game-dir (пишет МОД) | `{pid, status: normal/crash, ...}` |
| Маркеры portable | рядом с exe | `portable.txt` / `.portable` / `.protable` (опечатка поддерживается!) |

### 4.3 Семантика (нельзя терять)

- **`.dis`-суффикс** — единственный механизм выключения модов; NeoForge грузит
  только `.jar`. Переключение = rename, без сети.
- **Профильный гейт накрывает и обязательные моды с тегами** (modpack.rs:152-164).
- **Ключ выбора мода** = mod_id, фоллбэк — путь (modpack.rs:341-343).
- **Оффлайн-матрица**: 401/403 чистит сессию; сеть/5xx — нет. Манифест: 404 =
  «нет сборки» (чистит кэш!), прочее — кэш. Authlib: 404/410 = legacy (принять
  без sha256), 5xx = transient (кэш), прочее = fatal. Без проверенного кэша
  authlib + недоступной metadata игра НЕ запускается (инвариант: никогда не
  стартовать с токеном без маршрутизации на свой auth-server).
- **`last_seen`-heartbeat** в game_session — единственное, что отличает
  «играл 3 часа» от «лаунчер лежал мёртвый сутки». Кап легаси 24 ч.
- **Правки игрока**: `overwrite=false` + managed-files sha1-сверка; файл,
  изменённый игроком, не удаляется и не перезаписывается НИКОГДА.
- **Внешние моды**: block_rules (sha256 | подстрока имени/modId/displayName)
  удаляют до спавна; отчёт о ≤32 неуправляемых jar после.
- **Резолв Java**: Auto = managed-кэш → системная → докачка Temurin; staging
  + `.complete`; старый runtime удаляется ПОСЛЕ готовности нового;
  `javaw.exe` предпочтителен на Windows, console `java.exe` — для installer.
- **Версии**: `is_newer` с `-fixN`/`-N` суффиксами (update.rs:308-350) —
  точные правила и тесты (update.rs:1479-1511) переносятся как есть.
- **Ping**: SRV `_minecraft._tcp.<host>` → 3 × server-list-ping (varint,
  protocol -1) → медиана; SSRF-фильтр (commands.rs:3058-3071).
- **Кэш-инцидент CDN**: `Cache-Control: no-cache` на latest.json
  (lib.rs:94-98) — обязательно сохранить в новом апдейтере.

### 4.4 Платформенные тонкости

- macOS: `-XstartOnFirstThread` первым аргументом; нативные декорации без
  рантайм-переключений (tao async main-queue); микрофон через TCC заранее;
  патчи Better Clouds + AsyncParticles; Keychain-инцидент → файл 0600;
  `\\?\`-префикс на Windows снимать (Java его не переваривает);
  CREATE_NO_WINDOW всем дочерним процессам на Windows; x86/arm64 отсечение
  natives (регрессии покрыты тестами minecraft.rs:2910-2934).

---

## 5. Оценка: что ложится в новую архитектуру (акторы + типстейты)

| Зона старого кода | Модуль новой системы | Комментарий |
|---|---|---|
| `AppState` (7 мьютексов), сессия, токен | актор `Auth` + типстейт-ось A | Весь F-11/F-17 исчезает: mailbox сериализует; токен — поле состояния `Authed`, невыразим вне его. Формат session/token-файлов — persistence-слой актора |
| `play_game`+`launch_lock`+`game_guard`+фон-ожидание | актор `Game` + ось C (`Idle→Spawning→Awaiting→Exited/Crashed`) | `game.pid` остаётся как IPC с чужими процессами; heartbeat — периодическое сообщение вместо записи-на-каждый-poll (F-38); крах-детекция — переход `Exited` с контекстом |
| `modpack::sync`, `download_jobs`, `download_inner` | актор `Sync` + ось B + `Net` (очередь загрузок) | Резолвинг (шаги 1-4) — чистая функция манифеста → плана (типстейт `PlanReady` с размером — требование SPEC M3); `.part`-resume по SPEC §2.22 вместо текущего tmp-pid-nanos; контент-адресный кэш заменяет и sha1-verify, и дедуп ассетов (F-31) |
| `Progress` (взвешенные этапы) | поток событий из машины | Этапы = состояния оси B; «вес» — проекция для UI. F-02/F-03 невыразимы: каждый переход сам по себе событие |
| `java.rs` discovery/download | актор `Java` | Зависший probe (F-50) — timeout на уровне актора; staging+`.complete` переносится |
| `update.rs` (оба) | ось Update + отдельный updater-процесс (SPEC §2.21) | legacy-путь и bootstrap.exe не переносятся вообще; `is_newer`+тесты — в общий крейт версий |
| `backend.rs` | клиентский крейт `pyl-core/net` | ~100% переиспользуем по форме (не кодом): типы из protocol, SessionError-матрица — это и есть типстейты оффлайна (оси A: `OfflineAuthed`) |
| `commands.rs` MC-ping, логи, перенос data-dir | мелкие акторы/сервисы `Ui`-слоя | ping — чистый tokio-код, переносится; read_log_tail — whitelist-корни как тип `ManagedPath` (SPEC §2.19.6) |
| `paths.rs` | `pyl-core/paths` | portable/installed, `\\?\`, data-location вне данных — перенести; 13 файлов состояния → единый журнал (SPEC §2.6) + явный реестр |
| `game_guard.rs` | часть `Game` + watcher | `process_alive`, PID-файл; античит — решение продукта (F-09) |
| `sha256.rs` | заменить крейтом `sha2` | Своя крипто-реализация не нужна в новой кодовой базе (тесты-эталоны переедут) |
| `lib.rs`/`macos_*`/Tauri-обвязка | не переносится | Chroix + winit вместо Tauri; macOS titlebar/TCC — Obj-C хелперы переиспользуются как native-код (вне scope аудита src-tauri/src, но build.rs их собирает) |
| Crash-пайплайн + pending-sessions | `Watcher` (SPEC §2.7) + журнал | Краш-репорт отправляет воскрешённый UI; очередь сессий = записи журнала с idempotency-key (SPEC §2.9) — F-16 (дубли статистики) исчезает |
| `signed_check/install` + latest.json | M6 по SPEC §2.21 | Свой манифест в формате tauri latest.json, minisign, staging, atomic swap |

**Главный урок аудита для новой архитектуры**: все критичные классы дефектов
старого ядра — это отсутствие машины состояний (готовность размазана по 4
местам: playLockRef, busy, launch_lock, game.pid), строковые фазы прогресса,
скрытые глобальные локи и файловые протоколы без атомарности. Акторы +
типстейты + журнал из SPEC закрывают именно эти классы, а не «делают код
красивее».

---

## 6. Сводка

| Категория | Находок |
|---|---|
| Критичные баги (F-01…F-06) | 6 |
| Безопасность (F-07…F-10) | 4 |
| Гонки/блокировки (F-11…F-16) | 6 |
| Паники unwrap/expect (F-17…F-22) | 6 |
| Проглатывание ошибок (F-23…F-27) | 5 |
| Ресурсы/уборка (F-28…F-33) | 6 |
| Прочие дефекты (F-34…F-60) | 27 |
| Пробелы/недописанное (G-01…G-10) | 10 |
| **Итого** | **70** |

Топ файлов по дефектам: `commands.rs` (≈25), `update.rs` (≈10),
`minecraft.rs` (≈12), `modpack.rs` (≈7), `java.rs` (≈6), `game_guard.rs` (≈4),
`progress.rs` (≈3), `backend.rs` (≈2), `paths.rs` (≈1).
