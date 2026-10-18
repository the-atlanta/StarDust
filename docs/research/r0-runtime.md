# R0 — Рантайм акторов: tokio vs smol vs mio vs std::thread

Дата: 2026-10-18. Автор: исследовательский сабагент R0.
Статус: финал. Все цифры — живые замеры на этой машине (см. «Воспроизведение»).

**Стенд:** Linux 6.12.107+deb13-cloud-amd64, AMD Ryzen 9 5950X (видно 6 ядер),
12 ГБ RAM, rustc 1.101.0-nightly (8006091eb 2026-10-17), page = 4096.
Версии: tokio 1.53.3, smol 2.0.2, mio 1.2.4 (нужны фичи `os-ext` — см. грабли).
Профиль: `cargo build --release`, дефолтный (opt-level 3, без LTO/strip).

## Методология

Шесть бинарей (`research/r0-bench`): `baseline` (пустой main, спит),
`std_threads`, `tokio_current`, `tokio_multi`, `smol_rt`, `mio_loop`.
В каждом (кроме baseline) — 10 «акторов»: 9 спящих на mailbox + 1 эхо-актор.

- **RSS** — `/proc/self/statm` (2-е поле × 4 КБ) сразу после создания акторов;
  кросс-чек извне: `VmRSS` из `/proc/<pid>/status` в idle-фазе (после замеров).
- **Потоки** — `Threads:` из `/proc/self/status` + `ps -L` извне.
- **Wake-latency** — эхо ping-pong: внешний std-поток будит актора
  (mpsc / tokio unbounded / smol send_blocking / mio::Waker), актор отвечает;
  RTT, 10k итераций после 1k прогрева. Для mio отдельно замерена односторонняя
  wake-latency (t_poll_return − t_wake) внутри лупа.
- **Idle wakeups** — дельта `voluntary_ctxt_switches` за 4 с окна посреди
  8-секундного сна (strace недоступен: нет root; метод эквивалентен —
  каждое пробуждение спящего потока = voluntary switch).

## Результаты (glibc, dynamic)

Медиана по 3 прогонам; RSS в КБ. Полные логи: `docs/research/r0-results/`.

| Вариант | RSS после setup | RSS idle (внешн.) | Потоки | VmSize | RTT p50 | RTT p99 | Wakeups idle |
|---|---|---|---|---|---|---|---|
| baseline | 1928–2048 | 1996–2116 | 1 | 3 МБ | — | — | 0 / 4с |
| **std::thread + mpsc** | 2172–2272 | 2416–2508 | **11** | 679 МБ | 12.4–13.5 мкс | 27–72 мкс | 0 / 4с |
| **tokio current_thread** | 2688–2732 | 2916–3040 | 1 | 4.4 МБ | 13.1–14.0 мкс | 28–48 мкс | 0 / 4с |
| **tokio multi_thread** | 2956–3208 | 3252–3380 | **7** | 410 МБ | 14.5–16.4 мкс | 55–89 мкс | 0 / 4с |
| **smol** | 2408–2452 | 2612–2736 | **2** | 71 МБ | 12.9–14.5 мкс | 33–35 мкс | 0 / 4с |
| **mio hand-rolled** | 2004–2196 | 2416–2508 | 1 | 3.2 МБ | RTT p50 13.0–13.4 мкс; **wake p50 6.7–6.9 мкс** | wake p99 19–42 мкс | 0 / 4с |

Надбавка рантайма к пустому процессу (RSS после setup, прибл.):
mio **+0.1 МБ** < std(+10 потоков) **+0.2 МБ** < smol **+0.4 МБ** <
tokio-ct **+0.7 МБ** < tokio-mt **+1.1 МБ**.

Размер бинаря (как собран / `strip -s`):

| Вариант | Бинарь | Stripped |
|---|---|---|
| baseline | 461 КБ | 350 КБ |
| std_threads | 583 КБ | 436 КБ |
| mio_loop | 584 КБ | 437 КБ |
| smol_rt | 813 КБ | 583 КБ |
| tokio (оба) | 986 КБ | 687 КБ |

## musl static (важно для watcher, §2.7)

| Бинарь | RSS (VmRSS) | Потоки |
|---|---|---|
| baseline musl | **452 КБ** | 1 |
| mio_loop musl | **~470–696 КБ** | 1 |
| std_threads musl | **~596–692 КБ** | 11 |

glibc-dynamic baseline = ~2.0 МБ RSS — **один пустой процесс уже превышает
бюджет watcher 1.5 МБ**. musl-static даёт 3× запас под бюджетом.
Watcher = std-only (spawn/waitpid/exec), без какого-либо рантайма — обязателен
musl static (или эквивалент). Это подтверждает §3 SPEC (musl на Linux).

## Интерпретация

- **RTT у всех ~одинаковый (13–16 мкс p50)** — доминирует futex/scheduler
  ядра, а не рантайм. Wake-latency — НЕ дифференциатор; дифференциаторы —
  RSS, число потоков, VmSize.
- Все варианты дают **0 wakeups/сек в idle** — бюджет §5 достижим на любом.
- tokio multi_thread на 6 ядрах: 6 воркеров (стеки 2 МБ каждый, VmSize
  410 МБ), +1.1 МБ RSS, худший p99 — при ~10 акторах не даёт ничего.
- std::thread на актора: 11 потоков, VmSize 679 МБ (стеки 8 МБ glibc × 10 +
  арены). RSS-цена мала, но «поток на актора» не масштабируется и шумит
  в ps; musl смягчает (стек 128 КБ → VmSize 21 МБ).
- mio hand-rolled: минимум по всем осям, 1 поток, акторы = данные
  (регистрация Waker ~бесплатна), wake p50 ~6.8 мкс. Цена — пишем луп сами
  (~100 строк для такого сценария).
- smol: +1 поток (реактор async-io), +0.4 МБ, приличная экосистема.

## Аналоги (что делают известные проекты)

- **Zed** (редактор, фанат про отзывчивость): НЕ tokio. `async-task` +
  платформенный dispatcher (macOS — GCD main_queue; на Linux — свой
  dispatcher). [zed.dev/blog/zed-decoded-async-rust]
- **rust-analyzer**: осознанно БЕЗ async-рантайма: std::thread +
  crossbeam-channel, главный цикл = `select!` по каналам, вся работа —
  на фоновых потоках. [rust-analyzer#2879, комментарии matklad;
  lsp-server/src/stdio.rs]
- **WezTerm**: **smol** (mux-server: `smol::Async`, `smol::channel`;
  при daemonize «сбрасывает reactor smol»). [wezterm/mux, dispatch.rs]
- **Firecracker** (Amazon, microVM): hand-rolled epoll через
  rust-vmm `event-manager`, без async-рантайма вообще.
- **Helix**: tokio (rt + rt-multi-thread), главный цикл на current-thread,
  воркеры для I/O. [helix-term/Cargo.toml]
- **GDLauncher Carbon** (единственный крупный MC-лаунчер на Rust):
  `tokio = "full"` + axum + reqwest; UI — SolidJS/webview (не наш путь).
  [GDLauncher-Carbon/develop/Cargo.toml]

Паттерн «лёгких» проектов: один платформенный event loop, задачи/акторы —
данные, а не потоки; тяжёлый multi-thread runtime берут только когда он
уже нужен по экосистеме (Helix/GDL: LSP/HTTP-клиенты).

## Вердикт для StarDust (~10 акторов, бюджеты §5)

1. **Рантайм акторов: hand-rolled луп на mio, один поток** (склонение SPEC
   §7.1 подтверждено цифрами): +0.1 МБ к baseline, 1 поток, 0 wakeups,
   wake p50 ~7 мкс. Акторы = состояния с mailbox'ами, будимые через
   `mio::Waker`; таймеры — своя wheel/heap поверх `poll` с таймаутом.
   Запас до бюджета M0 (каркас ≤ 5 МБ): ×2.5.
2. **Запасной вариант: smol** (+0.4 МБ, 2 потока) — если понадобится
   async-экосистема без самописного лупа.
3. **tokio — не брать**: current_thread +0.7 МБ без выигрыша; multi_thread
   +1.1 МБ, 7 потоков, худший p99. Экосистему (reqwest и т.п.) заменяем
   блокирующими вызовами на выделенном io-потоке — у нас ~10 акторов,
   а не 10k соединений.
4. **Watcher: std-only, musl static, panic=abort** → ~0.5 МБ RSS, что
   в 3 раза под бюджетом 1.5 МБ. glibc-dynamic даже пустой (~2.0 МБ)
   бюджет НЕ проходит — musl обязателен.
5. UI-поток (winit/Chroix) отдельно; связь UI↔акторный луп через
   Waker/pipe — та же схема, что у Zed (dispatcher поверх платформенного
   лупа). Проверить интеграцию winit↔mio в спайке M1.

## Грабли при воспроизведении

- **mio 1.x: `default = ["log"]`!** `Poll`/`Waker` недоступны без фич:
  нужно `mio = { version = "1", features = ["os-ext"] }` (тянет `os-poll`).
- smol: канонический паттерн `let ex = &smol::Executor::new();
  smol::block_on(ex.run(async { ... }))` — иначе borrow-конфликт run/spawn.
- tokio current_thread: нельзя блокировать поток рантайма std-recv во время
  эхо-замера — пингер должен быть отдельным std-потоком, а главная фьючерса
  — `.await` на tokio-канале.
- `strace` на машине нет и root нет → wakeups считались через
  `voluntary_ctxt_switches`; для CI-гейта §5 нужен strace в окружении CI.

## Воспроизведение

```bash
cd /home/nika/stardust/research/r0-bench
cargo build --release
./run_all.sh                      # 3 прогона × 6 бинарей, логи → docs/research/r0-results/
# точечно:
IDLE_SECS=8 ./target/release/mio_loop &  # внутренний RSS/threads + RTT
grep -E 'VmRSS|^Threads' /proc/$!/status # внешний кросс-чек
# musl:
cargo build --release --target x86_64-unknown-linux-musl --bin baseline
IDLE_SECS=5 ./target/x86_64-unknown-linux-musl/release/baseline
```

Сырые данные: `docs/research/r0-results/{summary.txt, *.log, *.external.txt}`.
