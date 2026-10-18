# R3 — Синк сборки: кэш, дельта-стратегии, resume

Дата: 2026-10-18. Все числа — живые замеры (команды и хэши ниже).

## 0. Контракт (заморожен, аудит §1.4/§3)

Манифест: `GET {admin}/manifest` → `files[]: {path, url, sha1, size, side, kind,
overwrite, optional, enabledByDefault, modId?, conflictsWith[], profiles[]}`.
URL файлов **уже контент-адресованы**: `https://admin.zeragorn.xyz/files/<sha1>`
(проверено на живом манифесте StarDustWinter2026 2.0.0, NeoForge 21.1.256).
Сервер: nginx/1.24.0. **Range поддерживается** — проверено: `curl -r 0-99`
→ `HTTP/2 206`, `accept-ranges: bytes`, `content-range: bytes 0-99/1292934`.
Resume против замороженного бэкенда возможен без изменений сервера.

## 1. Контент-адресованные системы: что крадём

| Система | Устройство | Что крадём |
|---|---|---|
| **casync** (Poettering, 0pointer.net/blog/casync…) | чанк-стор keyed by SHA-256, индекс (.caidx) отдельно от чанков, buzhash-чанкование, отдача по plain HTTP, детерминированная сериализация, seeds + reflink/hardlink | Индекс (манифест) отделён от стора; объект неизменяем; **apply = hardlink/reflink из стора** в game-dir; детерминизм = воспроизводимая верификация |
| **borg** (borgbackup.rtfd, internals/chunker) | репо = транзакционный key/value, key = id_hash(content), append-only сегменты + fsync | Append-only + fsync до репорта успеха (у нас это журнал SPEC §2.6); GC по достижимости |
| **git-annex** | key = хэш содержимого, рабочая копия — указатели (symlinks) на объекты | Разделение «указатель в game-dir» ↔ «объект в кэше»; объекты read-only |
| **IPFS** | UnixFS-чанкование + CID | Ничего сверх per-file CAS: chunk-level обмен требует кооперации сервера, которой нет |

Общий паттерн всех четырёх: **иммутабельный стор keyed by hash + отдельный
индекс + атомарная материализация**. У нас хэш уже задан контрактом (sha1) —
часть дизайна бесплатна.

## 2. Как синкают модпаки лаунчеры

- **PrismLauncher** (repo: launcher/modplatform/*, NetJob/metacache): per-file
  загрузки через `NetJob`, кэш `metacache->resolveEntry(...)` + `setStale`,
  валидаторы `ChecksumValidator(Sha1|Md5)` на каждом скачивании; ATLauncher-паки:
  списки deletes/keeps, чтобы правки игрока переживали update (аналог нашего
  managed-files.json). Никакой бинарной дельты нет — единица синка = файл.
- **Modrinth App / theseus** (modrinth/code, packages/app-lib): глобальный кэш
  `~/.cache/modrinth-app` с `CachedEntry` (SQLite) и политикой
  `StaleWhileRevalidateSkipOffline`; `fetch_mirrors` — фоллбэк по списку
  зеркал; sha1/sha512 из манифеста пака; `fetch_semaphore` ограничивает
  конкурентность; per-instance локи на мутации контента.
- **ATLauncher**: манифест пака с per-mod URL + MD5, optional-моды выбираются
  диалогом до загрузки (у нас — тумблеры + rename `.dis`, лучше).
- **GDLauncher** (gorilla-devs): legacy делал **restore point перед апдейтом
  пака с откатом при сбое** (релиз v1.1.24); Carbon — Rust-ядро, те же
  per-file манифесты CurseForge/Modrinth.

Вывод: индустрия синкает **по файлам с хэшами**, дельту не делает никто.
Крадём: stale-while-revalidate кэш (Modrinth), restore point = наш журнал
(уже есть, SPEC §2.6), зеркала-фоллбэки (если появятся).

## 3. Дельта-обновления: применимость к jar'ам — замерено

jar = zip с deflate-записями (проверено: jei-nf.jar — 3990/3990 entries
compress_type=8). Любое изменение сдвигает весь deflate-поток.

Бенч (машина: cloud amd64, файлы с cdn.modrinth.com, sha1 сверены с API):

| Пара версий | 4K fixed-chunk overlap (sha1) | zstd --patch-from -19 |
|---|---|---|
| sodium-neoforge 0.9.3-alpha.1 → 0.9.3-beta.1 (1.2 МБ) | **2/296 чанков = 0.7%** | 85.2% от нового файла |
| fabric-api 0.162.3 → 0.163.0 (1.8 МБ) | **0/433 = 0.0%** | 42.7% от нового файла |

- **rsync/zsync**: zsync требует серверного .zsync-контрольного файла —
  контракт заморожен, генерить негде. Даже если бы был: overlap ~0%.
- **FastCDC** (USENIX ATC'16, ~10× быстрее Rabin-CDC): решает boundary-shift
  в сыром потоке, но deflate-поток между версиями jar не содержит длинных
  общих подстрок — дедуп останется околонулевым (см. overlap выше).
- **Дельта по распакованному содержимому** (re-zip determinístico): требует
  серверной логики и новых полей манифеста — вне контракта.

**Вердикт: дельта-синк не делаем.** Единица дедупа — файл целиком (sha1 из
манифеста). Экономия идёт из дедупа файлов между сборками (NeoForge-линейка ↔
Fabric-линейка делят моды/библиотеки/ассеты) и rename-без-перекачки.

## 4. Resume-протокол (под наш бэкенд, Range подтверждён)

Дизайн (крадём у zsync-клиента: «не портить локальный файл до полной
верификации», «не выбрасывать скачанное»):

1. Загрузка → `cache/tmp/<sha1>.part`, инкрементальный sha1 поверх потока.
2. Обрыв/рестарт: `.part` переживает рестарт (журнал SPEC §2.6 знает intent).
   На возобновлении: `Range: bytes=<текущий размер>-`; ответ 200 (не 206) →
   сервер Range проигнорировал → начать с нуля (у нас 206 подтверждён).
3. Завершение: size == manifest.size **и** полный sha1 == manifest.sha1 →
   fsync → атомарный `rename` в `cache/objects/<sha1>` (иммутабельный).
4. Verify-на-старте: существующий `objects/<sha1>` доверяется по имени
   (CAS-инвариант); `.dis`-переключения optional-модов — rename без сети
   (как в аудите §1.4).
5. Ассеты Mojang уже CAS по sha1 — тот же стор, тот же путь кода.

## 5. Сжатие модов: бенч на реальных jar

| Файл | zstd -3 | zstd -19 | xz -6 | xz -9e | lz4 |
|---|---|---|---|---|---|
| sodium-nf-beta.jar (1 209 577 B) | 0.988 / 10 мс | 0.986 / 252 мс | 0.987 / 389 мс | 0.987 / 513 мс | 0.987 / 36 мс |
| jei-nf.jar (7 361 800 B) | 0.893 / 48 мс | **0.883** / 2805 мс | 0.889 / 3277 мс | 0.888 / 3597 мс | 0.896 / 183 мс |

(ratio = сжатый/исходный; меньше = лучше; полный лог в scratch r3.)

**Вердикт: не жмём.** Jar'ы уже deflate: выигрыш 1–11%, xz дороже zstd-3 в
40–70 раз по CPU. Транспорт и кэш хранят jar as-is; `size` в манифесте —
размер jar. Content-Encoding на nginx не просим (изменение контракта).

## 6. Вердикт: дизайн кэша + синка под наш манифест

```
cache/
  objects/<sha1>        # иммутабельные файлы, единственный источник истины
  tmp/<sha1>.part       # недокачанные, резюмятся по Range
game-dir/…              # hardlink (та же FS) или copy из objects/; fallback copy
```

- **Diff** (Diffing → PlanReady): sha1+size совпали → skip; тот же sha1 под
  другим путём → link/rename; `overwrite=false` + запись в managed-files.json
  отличается → правки игрока не трогаем (аудит §1.4 — сохраняем семантику).
- **Downloading**: пул 4–8 потоков (настройка 1–16 из аудита), per-file
  idempotency key, wall-clock retry-дедлайны (SPEC §2.9); зеркал нет.
- **Verifying**: sha1+size каждого файла перед rename в CAS; манифест целиком
  кэшируется (оффлайн-старт, аудит §1.10).
- **Applying**: hardlink/reflink из CAS; атомарность через журнал намерений;
  откат = replay журнала (GDLauncher-style restore point, только дешевле).
- **GC**: объект жив, если достижим из текущего манифеста, предыдущего
  манифеста (offline-откат) или managed-files.json; остальное — кандидаты
  на удаление по LRU с потолком размера кэша.
- **Бюджет RSS Sync (закрывает «уточняется в R3» из SPEC §5): предлагаю
  ≤ 64 МБ пик** — стриминговый sha1, 8 × 64 КБ буферов, rustls-сессии;
  замер телеметрией `rss_mb`, гейт в CI как остальные бюджеты.

## Источники

0pointer.net/blog/casync-a-tool-for-distributing-file-system-images.html ·
zsync.moria.org.uk/paper · borgbackup.readthedocs.io/en/master/internals/chunker.html ·
USENIX ATC'16 FastCDC (atc16-paper-xia.pdf) ·
github.com/PrismLauncher/PrismLauncher (ATLPackInstallTask.cpp) ·
github.com/modrinth/code (app-lib: install_mrpack.rs, state/cache) ·
github.com/gorilla-devs/GDLauncher(-Carbon) · бенчи: скретч r3, sha1 сверены
с api.modrinth.com и admin.zeragorn.xyz (Range — 206, проверено 2026-10-18).
