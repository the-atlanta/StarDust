# R1 — Память: аллокаторы, раскладки данных, размер бинаря

Дата: 2026-10-18. Окружение: Debian 13, kernel 6.12.107, glibc 2.41,
rustc 1.101.0-nightly (8006091eb 2026-10-17), x86_64, 6 ядер.
Харнесс: `docs/research/r1-bench/` (`run.sh`, `hello/matrix.sh`), полные логи — `logs/`.
Метод: RSS из `/proc/self/statm` на границах фаз; кросс-чек с `ps` сошёлся
точно (`hold 20`: ps=23380K, self=23380K). Версии: mimalloc 0.1.52,
tikv-jemallocator 0.6.1 (jemalloc 5.3.0), compact_str 0.9.1, smartstring 1.0.1,
smallvec 1.16.3, bumpalo 3.20.3, typed-arena 2.0.2, string-interner 0.19.0, lasso 0.7.3.

## 1. Аллокаторы: system(glibc) vs mimalloc vs jemalloc

Налог на пустой процесс (только линковка аллокатора, hello-world, gnu):

| Аллокатор | Размер бинаря | RSS пустого | ΔRSS к glibc |
|---|---|---|---|
| system glibc | 460 176 B | 1 928 K | — |
| mimalloc | 620 632 B | 6 248 K | **+4,3 МБ** |
| jemalloc | 927 424 B | 8 648 K | **+6,7 МБ** |

Ворклоад `churn` (50k мелких строк «манифеста» → 200 раундов × 10k аллокаций
16–128 B с половиной живущих → пик 64 МБ → всё отпущено):

| Фаза | glibc | mimalloc | jemalloc |
|---|---|---|---|
| parse 50k строк, RSS-Δ | +5,0 МБ / 11,7 ms | +6,1 МБ / 8,1 ms | +3,9 МБ / 7,7 ms |
| churn 200×10k, dt | 99,0 ms | **25,6 ms** (−3,9×) | 48,5 ms (−2,0×) |
| churn, RSS-Δ после | +1,2 МБ | +2,1 МБ | +0,5 МБ |
| spike 64 МБ alloc+free, dt | 109,4 ms | 33,4 ms | 71,9 ms |
| RSS сразу после free (live 3,0 МБ) | 89,2 МБ | 86,3 МБ | 83,5 МБ |
| RSS после 12 с idle (0 аллокаций) | 84,1 МБ | 80,2 МБ | 77,4 МБ |

**Никто не возвращает память ОС на простое по умолчанию** — подтверждено
сном 12 с без аллокаций. Способы возврата (после пика 64–81 МБ, RSS → после):

| Способ | RSS после | dt | Комментарий |
|---|---|---|---|
| glibc `malloc_trim(0)` | 84,2 → **2,2 МБ** | 22 ms | единственный способ для glibc |
| mimalloc `mi_collect(true)` | 80,2 → **5,2 МБ** | 0,46 ms | дёшево, можно дергать часто |
| mimalloc env `MIMALLOC_PURGE_DELAY=0` | 80,2 → 5,2 МБ | — | неудобно: env до старта |
| jemalloc `mallctl("arena.4096.purge")` | 81,5 → **16,0 МБ** | 4,0 ms | символ `_rjem_mallctl` (префикс!) |
| jemalloc background_thread+decay 1s | 72,9 → 11,0 МБ за 12 с | — | конфиг ТОЛЬКО через статик `_rjem_malloc_conf`; `MALLOC_CONF` env префиксованной сборкой **игнорируется** (проверено: `stats_print` не срабатывает) |

Грабли FFI: `mallctl` — НЕ varargs, фиксированные 5 аргументов; tikv-jemalloc-sys
собирает с префиксом `_rjem_`.

### Вердикт по аллокатору

- **UI: system (glibc) + явный `malloc_trim(0)` хуком на переходе машины в idle**
  (после `Synced`, после закрытия модалок). +4–6,6 МБ базового RSS mimalloc/jemalloc
  недопустимы при бюджете 10–30 МБ; скорость churn у glibc хуже, но лаунчер не
  аллокационно-bound (весь churn-цикл — ~100 ms раз в синк).
- mimalloc — запасной кандидат, если профилирование покажет аллокационное узкое
  место (churn в 3,9× быстрее, `mi_collect(true)` за 0,46 ms). Цена: +4,3 МБ RSS,
  +160 КБ бинаря.
- jemalloc — нет: худший baseline (+6,7 МБ), худший возврат (16,0 МБ после purge),
  конфиг ломается префиксацией.
- **watcher: musl static, без кастомного аллокатора** (см. §3: RSS 76 K).

## 2. Раскладки данных (system аллокатор, свежий процесс на вариант)

100k реалистичных строк лаунчера (пути/URL/sha1/версии/ники; payload 3,77 МБ,
уникальных 35 905). `sizeof`: String = CompactString = SmartString = 24 B,
Symbol/Spur = 4 B.

| Вариант | RSS-Δ | dt | vs String |
|---|---|---|---|
| `Vec<String>` | 9 984 K | 20,6 ms | — (2,65× overhead к payload) |
| `Vec<CompactString>` | 6 148 K | 8,6 ms | **−38 %** (inline ≤24 B) |
| `Vec<SmartString>` | 6 172 K | 9,3 ms | −38 % |
| интернер (string-interner) + `Vec<u32>` | 2 604 K | 9,7 ms | **−74 %** |
| lasso ThreadedRodeo + `Vec<u32>` | 5 584 K | 30,2 ms | −44 % |

100k мелких векторов (0–8 × u32): `Vec` = 5 464 K / 6,2 ms / 100k heap-аллокаций;
`SmallVec<[u32;8]>` = 4 688 K / 2,5 ms / **0 heap-аллокаций** (−14 % RSS, −60 % dt;
sizeof 48 B vs 24 B — на стеке/в struct это окупается отсутствием кучи).

SoA (20k записей мода 72 B: name u32, size u64, sha1[20], flags, deps SmallVec[4]):
AoS 1 408 K vs SoA 1 280 K — всего −9 %; выигрыш SoA в кэш-локальности колонок,
не в футпринте. Не дефолт, только для горячих колонок.

Арены, «кадр UI» = 200 узлов, 50k кадров:

| Вариант | dt | RSS-Δ |
|---|---|---|
| `bumpalo::Bump` + `reset()` | **13,0 ms** | **+4 K** |
| `typed_arena` (нет reset) | 36,5 ms | +79 108 K (копится — не для кадров) |
| `Box` на узел | 121,4 ms | +0 K |

### Вердикт по структурам

- `CompactString` (compact_str) — дефолт для UI-строк и мелких идентификаторов.
- Интернирование (string-interner, не lasso) — для манифеста/путей/sha1/имён:
  дублей много, символ u32; −74 % на реалистичном наборе.
- `SmallVec<[T; 4..8]>` — deps, аргументы JVM, capability-списки.
- `bumpalo` с `reset()` — кадровые аллокации Chroix (в 9× быстрее Box, ~0 RSS).

## 3. Размер бинаря и RSS hello-world

gnu = динамическая glibc (ldd=4), musl = статика (ldd=1). Каждая строка —
свежая сборка, RSS замерен у запущенного процесса (`--sleep`, self-report).

| # | Конфиг | Команда/флаги | Размер | RSS |
|---|---|---|---|---|
| 01 | gnu baseline (release) | — | 460 176 B | 1 928 K |
| 02 | +opt-level=z | `CARGO_PROFILE_RELEASE_OPT_LEVEL=z` | 459 448 B | 2 080 K |
| 03 | +opt-level=s | =s | 459 176 B | 2 048 K |
| 04 | +lto=thin | `CARGO_PROFILE_RELEASE_LTO=thin` | 426 744 B | 2 036 K |
| 05 | +lto=fat | =fat | 377 936 B | 1 872 K |
| 06 | +panic=abort | `CARGO_PROFILE_RELEASE_PANIC=abort` | 457 968 B | 1 952 K |
| 07 | +strip | `CARGO_PROFILE_RELEASE_STRIP=symbols` | 348 376 B | 2 088 K |
| 08 | sizemax: z+fat+cu1+abort+strip | все выше +`CODEGEN_UNITS=1` | **292 032 B** | 1 884 K |
| 09 | 08 + build-std + panic=immediate-abort | `-Z build-std=std,panic_abort`, `PANIC=immediate-abort` | **25 096 B** | 1 328 K |
| 10 | musl baseline | `--target x86_64-unknown-linux-musl` | 565 352 B | 472 K |
| 11 | musl sizemax | 08 + musl target | 385 728 B | 344 K |
| 12 | musl + build-std + immediate-abort | 09 + musl target | **47 200 B** | **76 K** |

Заметки:
- build-std требует nightly + `cargo-features = ["panic-immediate-abort"]` в
  Cargo.toml (с 2026 panic_immediate_abort — стратегия panic, не build-std-feature).
- RSS почти не зависит от strip/lto/opt; решают libc (динамическая glibc ≈ 1,9 МБ,
  musl static ≈ 0,4 МБ) и build-std.
- 12 < 11 по размеру и RSS (47 КБ / 76 К): musl build-std выкидывает
  неиспользуемое из libc-прослойки std; RSS 76 K — весь процесс ~19 страниц.
- Грабли шелла: `VAR=x build ...` для shell-функции протекает в последующие
  вызовы — matrix.sh чистит `CARGO_PROFILE_RELEASE_*` после каждой строки.

### Вердикт по сборке

- **watcher (`pyl-watcher`): musl + build-std + panic=immediate-abort → 47 КБ,
  RSS 76 K — бюджет 1,5 МБ перекрыт в ~20×.** Nightly допустим (уже есть).
- **UI (`pyl-ui`): stable, профиль sizemax** (292 КБ hello; реальный UI будет
  мегабайты — но −37 % к дефолту бесплатно). build-std для UI — отложить
  (nightly-риск на весь воркспейс), вернуться в M8.
- `panic=abort` даёт ~0 в чистом hello, но убирает landing pads из всех крейтов —
  оставляем в sizemax (SPEC §3 это уже предполагает).

## 4. Решения, которые уходят в кодбазу

1. Хук `trim_memory()` в переходах машины в idle (`Synced`, `Exited`→idle):
   glibc `malloc_trim(0)` / при смене аллокатора — соотв. вызов. Без этого
   пик синка (64+ МБ) остаётся в RSS навсегда — измерено.
2. `CompactString` как дефолт строки UI; string-interner в манифесте/кэше путей.
3. `SmallVec` для мелких списков; `bumpalo`-арена на кадр в Chroix.
4. Аллокатор: system. mimalloc — только по профилю, за фичей.
5. CI-гейт: RSS замеряется через `/proc/self/statm` (матч с `ps` подтверждён).

## 5. Команды воспроизведения

```bash
cd docs/research/r1-bench
bash run.sh | tee logs/full.log          # аллокаторы + структуры данных
cd hello && bash matrix.sh | tee ../logs/matrix.log   # матрица размера/RSS
# разовые:
./target/sys/release/r1bench churn --trim     # glibc + malloc_trim
MIMALLOC_PURGE_DELAY=0 ./target/mim/release/r1bench settle 12
cargo build --release --no-default-features --features jem_tune --target-dir target/jemt
./target/jemt/release/r1bench settle 12       # jemalloc background_thread+decay
```
