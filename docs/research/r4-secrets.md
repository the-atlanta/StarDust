# R4 — Секреты: хранение токена и передача в JVM

Дата: 2026-10-18. Скоуп: клиент. Токен — Bearer сессии StarDust (TTL 30 дней),
плюс его же игра использует как `--accessToken` (Yggdrasil через authlib-injector).

Модель угроз (явно): (1) другие пользователи ОС на shared-машине; (2) утечка в
логи/краш-репорты/телеметрию; (3) офлайн-доступ к диску (чужой компьютер, бэкапы);
(4) вредонос под тем же uid — вне скоупа: он читает любой 0600-файл, аттачится к
JVM (jcmd/ptrace), так что его наличие не дискриминирует варианты.

Статус-кво старого лаунчера: `session-token.json` 0600 на диске (keyring выпилен),
токен в JVM — через `${auth_access_token}` в game-аргументах → виден в `ps`
всем пользователям (`minecraft.rs:1212`).

---

## (а) Хранение токена

### Windows — Credential Manager / DPAPI

- **Credential Manager** (`CredWriteW`/`CredReadW`, generic credentials):
  per-user, шифруется DPAPI под капотом, не привязан к подписи приложения,
  не показывает UI-промптов вообще. Лимит blob — 2560 байт
  (`CRED_MAX_CREDENTIAL_BLOB_SIZE`, wincred.h) — для токена с запасом.
  Источники: MS Learn, CredWriteW / CREDENTIALW.
- **DPAPI напрямую** (`CryptProtectData` → blob в свой файл): расшифровка
  доступна любому процессу того же пользователя на той же машине (+roaming
  profile). Т.е. защита — от других пользователей и офлайн-копии, не от
  same-uid. Ровно тот же уровень доверия, что у Credential Manager и у файла
  0600 на Linux. Из Rust — `windows-sys` (feature `Win32_Security_Cryptography`),
  отдельный зрелый crate не нужен (crate `dpapi` на crates.io отсутствует).
- Вывод: Credential Manager — идиоматично, стабильно, без сюрпризов.

### macOS — Keychain: что реально ломалось

Механика инцидента старого лаунчера (подтверждена независимыми источниками):

- ACL записи Keychain привязан к **Designated Requirement** (подписи) приложения,
  создавшего запись. У ad-hoc/linker-signed бинаря нет signing identity → DR
  деградирует до cdhash конкретных байт. Каждая пересборка/обновление = «другое
  приложение» → промпт доступа при КАЖДОМ чтении, «Always Allow» не липнет
  (github.com/dmwyatt/granz#100 — тот же баг с `keyring`; openclaw/gogcli#569 —
  то же после каждого `brew upgrade`).
- С Sierra у записей есть partition list: даже permissive ACL молча ограничен
  Apple-signed процессами, если запись создана без `-A`/правильных
  partition-list (опыт Jarvis, gunbark.dev).
- Даже чтение/удаление чужой (старой) записи триггерит диалог — отсюда выпил
  миграции в старом лаунчере (commands.rs:300-305). Урок сохранить: на macOS
  не трогаем записи, созданные не нами/старыми сборками.
- Что чинит: (1) **Developer ID подпись + нотаризация** → стабильный DR →
  «Always allow» работает, промптов нет (gogcli#569, рекомендация). (2) Запись
  через `/usr/bin/security add-generic-password -A` (permissive ACL, Apple-signed
  tool) — ноль диалогов с любых процессов, но читаема любым процессом
  пользователя = уровень файла 0600 (честный трейдофф, gunbark.dev). (3)
  Data-protection keychain (`kSecUseDataProtectionKeychain`) — ACL по
  `keychain-access-groups` entitlement, стабилен при пересборках, но требует
  командной подписи (mahui.me).
- Вывод: keyring на macOS жизнеспособен **только при подписанных релизах**.
  Для unsigned-сборок — файл 0600 (статус-кво, честно) либо трюк с `-A`.

### Linux — libsecret / Secret Service / keyutils

- **Secret Service** (org.freedesktop.secrets): gnome-keyring, KWallet
  (с KDE Frameworks 5.97.0 — ArchWiki), KeePassXC, oo7. Спека допускает
  locked-состояние → возможен unlock-промпт при первом доступе (обычно
  PAM auto-unlock при логине). На минимальных DE/WM провайдера может не быть
  вообще → вызов падает с NoService; возможны конфликты авто-активации
  провайдеров (KDE bug 458339). Обязателен грейсфул-фоллбэк.
- **keyutils (kernel keyring)**: НЕ подходит для 30-дневного токена — ядерные
  связки не переживают ребут; persistent keyring имеет админ-контролируемый TTL
  «несколько дней» и может протухнуть, пока пользователь разлогинен
  (docs.rs/linux-keyutils-keyring-store, раздел Persistence).
- Вывод: secret-service где есть, иначе — файл 0600. Демон/headless — сразу файл.

### Шифрованный файл: чем и имеет ли смысл

- Без внешнего ключа шифрование файла с ключом рядом = обфускация. Осмысленно
  только с OS-привязанным ключом: на Windows это DPAPI (см. выше), на macOS —
  Keychain-хранимый ключ (та же проблема ACL), на Linux вне secret-service
  машинного ключа нет.
- Если всё же шифровать: `chacha20poly1305` (RustCrypto, 0.11, 96M загрузок —
  зрелый). `age`/`rage` 0.12.1 до сих пор помечены «[BETA]», rage-as-library
  используется мало (rage: 147k all-time vs chacha20poly1305: 96M) — для
  одного токена age-формат избыточен, XChaCha20-Poly1305 достаточно.
- Честный вердикт: шифрованный файл ничего не даёт сверх 0600 против живого
  same-uid, а против офлайн-копии на Windows даёт DPAPI, на Linux — ничего.

### Крейты: зрелость (crates.io, 2026-10)

| crate | версия | загрузки (all/recent) | комментарий |
|---|---|---|---|
| keyring | 4.2.0 (2026-08) | 32.1M / 14.8M | фасад; default-фича `v1` = нативные сторы Win/mac/*nix |
| keyring-core | 1.0.1 | 4.8M / 4.1M | API; сторы вынесены в отдельные крейты |
| windows-native-keyring-store | 1.1.0 | 2.7M / 2.3M | Credential Manager (Win32) |
| apple-native-keyring-store | 1.0.2 | 2.7M / 2.3M | legacy SecKeychain API, default ACL (см. выше про macOS) |
| zbus-secret-service-keyring-store | 1.0.1 | 2.8M / 2.5M | чистый Rust, без libsecret C-зависимости |
| linux-keyutils-keyring-store | 1.0.0 | 0.6M / 0.5M | не персистентно для нашего TTL — не брать |
| keyutils | 0.4.0 (2023) | 4.2M / 0.5M | низкоуровневый, развивается вяло |

Экосистема keyring-rs зрелая и живая (open-source-cooperative, CI, релизы 2026).
Риск только в macOS-сторе (legacy API + ACL) — он и есть корень старого инцидента.

### Вердикт (а)

1. **Windows:** Credential Manager через `keyring`. Фоллбэк — DPAPI-blob в файл.
2. **macOS:** Keychain только если лаунчер будет подписан Developer ID +
   нотаризован (решение Ники/Ромы про подпись релизов — записать в раздел 7
   SPEC: от него зависит выбор хранилища). Для unsigned-сборок — файл 0600
   (как сейчас). Чужие/старые keychain-записи не читать и не удалять.
3. **Linux:** secret-service (zbus-стор) с фоллбэком на файл 0600 при
   NoService/locked; keyutils не использовать (TTL).
4. Общий фоллбэк `session-token.json` 0600 остаётся на всех ОС — он уже
   соответствует модели угроз; keyring-слой — улучшение UX/гигиены, не безопасности
   против same-uid. Шифрованный файл без OS-ключа не внедрять (обфускация).

---

## (б) Передача токена в JVM

### Читаемость каналов (проверено/задокументировано)

| Канал | Linux | macOS | Windows |
|---|---|---|---|
| argv (`/proc/pid/cmdline`) | **всем** (0444; hidepid не смонтирован — замерено) | всем локально (`ps`) | same-user штатно (Task Manager/Process Explorer); чужим — с админом |
| env (`/proc/pid/environ`) | **только владелец** (0400 — замерено) + root | владелец + root (`ps -E`, KERN_PROCARGS2) | не экспонируется штатно; same-user читает PEB (ReadProcessMemory) |
| stdin-пайп | владелец (через /proc/pid/fd) | владелец | владелец |
| файл 0600 | владелец | владелец | ACL пользователя |

Вывод: env > argv везде, но **ванильная игра токен из env не читает** —
`--accessToken` обязан быть game-аргументом (есть с 13w38a, minecraft.wiki).
Поэтому env сам по себе не решает задачу: нужен либо argfile, либо свой main.

### Как делают другие

- **PrismLauncher (и MultiMC-потомки): stdin-пайп.** Процесс стартует как
  `java -cp <NewLaunch.jar;...> org.prismlauncher.EntryPoint` — БЕЗ токена в
  argv; launch-скрипт (`mainClass`, `param --accessToken`, `param <token>`…)
  пишется в stdin процесса после старта, затем команда `launch`
  (`launcher/minecraft/launch/LauncherPartLaunch.cpp`: `createLaunchScript`,
  `m_process.write(m_launchScript)`, `proceed() → write("launch\n")`). EntryPoint
  рефлексивно вызывает настоящий mainClass. Токен в логах цензурится
  (`createCensorFilterFromSession`). Хранение: `accounts.json` (JSON с токенами).
- **Modrinth App (theseus, Rust): argv.** Свой bootstrap
  `com.modrinth.theseus.MinecraftLaunch` есть, но токен подставляется в
  game-аргументы командной строки (`packages/app-lib/src/launcher/args.rs`:
  `.replace("${auth_access_token}", access_token)`) → виден в ps. Прецедент
  «bootstrap есть, а токен всё равно в argv» — не повторять.
- **Официальный лаунчер Mojang / minecraft-launcher-lib и масса мелких
  лаунчеров:** argv (`--accessToken <token>`), виден в ps.
- **Старый StarDust:** argv (аудит §1.5 п.11).

### authlib-injector

Опций для транспорта токена НЕТ. Полный список из репо (README, ветка develop):
noLogFile, mojangNamespace, mojangProxy, legacySkinPolyfill, debug,
ignoredPackages, disableHttpd, httpdPort, noShowServerName, mojangAntiFeatures,
profileKey, usernameCheck (+ используемый нами yggdrasil.prefetched). Агент
работает на уровне HTTP/authlib, сессия клиента строится из `--accessToken`
game-аргумента — т.е. транспорт токена целиком зона ответственности лаунчера.
Просить Рому расширять StarDust-сборку инжектора НЕ нужно.

### Варианты, проверенные вживую (Temurin 21.0.12, Debian 13, 2026-10-18)

Тест: probe-класс печатает полученные args; смотрим `ps` и `jcmd`.

1. **argv (база):** `ps` показывает `--accessToken SECRET_ARGV_123`. Дефект
   воспроизведён.
2. **@argfile 0600:** `java @jvm.args` — `ps`/`/proc/pid/cmdline` видят только
   `@jvm.args`; программа токен получила; **файл можно удалить сразу после
   спавна** (JVM читает argfile один раз при разборе аргументов — процесс
   живёт дальше). Поддержка с Java 9, наша цель Java 21. ⚠️ `jcmd <pid>
   VM.command_line` показывает РАЗВЁРНУТУЮ команду с токеном — но это
   same-uid интроспекция, тот же класс доступа, что и чтение session-token.json.
3. **@/proc/self/fd/N (memfd, Linux):** аргументы пишутся в memfd, fd
   наследуется ребёнком — ноль байт на диске; `ps` видит `java @/proc/self/fd/3`;
   после закрытия fd родителем JVM живёт. Работает. macOS-аналог `/dev/fd/N`
   (не проверял — нет железа).
4. **stdin + свой bootstrap-main (паттерн Prism):** `java -cp … Bootstrap
   --username Nika`, токен одной строкой в stdin, затем `launch`; bootstrap
   рефлексивно вызывает настоящий main. `ps` чист; **дополнительно токен
   невидим и в `jcmd VM.command_line`** (JVM никогда не получает его как
   аргумент — механически гарантировано). Bootstrap-jar — ~2 КБ нашего кода,
   бэкенд не трогаем, совместимость с NeoForge/Fabric доказана годами у Prism.

### Логи (критично для краш-пайплайна)

modlauncher (NeoForge/FML-линейка) цензурит токен в своих логах:
`Launcher.java:72` и `LaunchServiceHandler.java:52` выводят args через
`hideAccessToken()` → `❄❄❄❄❄❄❄❄` (проверено в теге 10.0 — линейка 1.21.x).
Ванильный клиент game-аргументы в лог не печатает. Тем не менее в краш-репорт
(`/api/report-crash` забирает latest.log до 900 КБ) добавить дешёвый фильтр
подстроки токена — как у Prism (`createCensorFilterFromSession`).

### Вердикт (б)

1. **Цель (M4): stdin-bootstrap** — свой микро-jar с main, токен по stdin-пайпу,
   протокол «token\nlaunch\n»; максимальное сокрытие (ps + jcmd), прецедент
   Prism, бэкенд не меняется, кивок Ромы не нужен.
2. **MVP/страховка: @argfile 0600** (генерится на запуск, удаляется после
   спавна; на Linux — memfd через `/proc/self/fd`). Ноль Java-кода, закрывает
   угрозу №1 (ps) уже сегодня; оставляет same-uid jcmd, что вне скоупа.
3. env/stdin-файл без bootstrap — не работают с ванилью; argv — запретить
   (регрессионный тест в M4: токен не найден в `ps`/`/proc/<pid>/cmdline`).
4. Вне зависимости от канала: цензура токена в логах лаунчера и краш-репортах.

## Источники

- MS Learn: CredWriteW, CREDENTIALW, CryptProtectData (DPAPI).
- github.com/dmwyatt/granz#100; openclaw/gogcli#569; gunbark.dev (Jarvis);
  mahui.me — механика Keychain ACL/DR/partition list/data-protection keychain.
- freedesktop.org Secret Service spec; ArchWiki KDE Wallet; KDE bug 458339;
  planet.kde.org (2025-04) — Secret Service в KDE.
- crates.io API (2026-10-18): keyring 4.2.0 и стор-крейты; docs.rs
  linux-keyutils-keyring-store (Persistence).
- PrismLauncher: launcher/minecraft/launch/LauncherPartLaunch.cpp,
  libraries/README.md (формат launch-скрипта), MinecraftAccount.h.
- modrinth/code: packages/app-lib/src/launcher/{mod.rs,args.rs}.
- yushijinhun/authlib-injector: README.md (develop), wiki SUMMARY.
- McModLauncher/modlauncher: Launcher.java, LaunchServiceHandler.java
  (`hideAccessToken`, тег 10.0).
- Живые тесты: Temurin 21.0.12 на Debian 13 (этот хост), /proc perms,
  @argfile / memfd / stdin-bootstrap, jcmd VM.command_line — 2026-10-18.
