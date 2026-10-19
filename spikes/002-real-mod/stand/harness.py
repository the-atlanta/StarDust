#!/usr/bin/env python3
"""Харнесс спайка 002: прогон dedicated-сервера с модом A или B.

Один прогон:
  1. копирует шаблон сервера (с прегенерированным миром) в runs/<side>/<i>
  2. кладёт мод, eula, server.properties, конфиг stardust
  3. стартует java, ждёт строку "Done" (startup time)
  4. держит сервер DURATION сек; шторм `say` через stdin; семплирует RSS
  5. SIGTERM, собирает логи

Выход: results/<side>-<i>.json (+ сырые логи в runs/).
"""
import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import threading
import time

sys.path.insert(0, HERE := os.path.dirname(os.path.abspath(__file__)))
from bot import run_bot
JAVA = os.path.expanduser("~/.hermes/cache/scratch/spike001/jdk-21.0.12.1+1/bin/java")
ARGS_FILE = "libraries/net/neoforged/neoforge/21.1.234/unix_args.txt"
MOCK_PORT = 18099

SERVER_PROPERTIES = f"""# spike002
online-mode=false
enforce-secure-profile=false
spawn-protection=0
max-players=20
view-distance=6
simulation-distance=6
network-compression-threshold=256
sync-chunk-writes=true
"""

STARDUST_CONFIG = f"""#Stardust server config
stardust.auth-url=http://127.0.0.1:{MOCK_PORT}
stardust.refresh-interval-seconds=5
stardust.debug=true
stardust.server-token=spike002-token
"""


def read_rss_kb(pid: int) -> int:
    try:
        with open(f"/proc/{pid}/status") as f:
            for line in f:
                if line.startswith("VmRSS:"):
                    return int(line.split()[1])
    except FileNotFoundError:
        pass
    return 0


def wait_line(path: str, pattern: str, timeout: float, proc: subprocess.Popen) -> float | None:
    """Ждать regex в файле лога; вернуть время от старта до матча (сек)."""
    start = time.monotonic()
    deadline = start + timeout
    pos = 0
    rx = re.compile(pattern)
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            return None
        try:
            with open(path) as f:
                f.seek(pos)
                chunk = f.read()
                pos = f.tell()
        except FileNotFoundError:
            chunk = ""
        m = rx.search(chunk)
        if m:
            return time.monotonic() - start
        time.sleep(0.1)
    return None


def run_once(side: str, idx: int, duration: int, storm: int, storm_rate: float) -> dict:
    run_dir = os.path.join(HERE, "runs", side, str(idx))
    if os.path.exists(run_dir):
        shutil.rmtree(run_dir)
    template = os.path.join(HERE, "server-template")
    shutil.copytree(template, run_dir, symlinks=True)

    mods_dir = os.path.join(run_dir, "mods")
    os.makedirs(mods_dir, exist_ok=True)
    if side == "a":
        shutil.copy(os.path.join(HERE, "mod-a.jar"), mods_dir)
    else:
        shutil.copy(os.path.join(HERE, "mod-b.jar"), mods_dir)
    shutil.copy(os.path.join(HERE, "spark-neoforge.jar"), mods_dir)

    with open(os.path.join(run_dir, "eula.txt"), "w") as f:
        f.write("eula=true\n")
    with open(os.path.join(run_dir, "server.properties"), "w") as f:
        f.write(SERVER_PROPERTIES)
    cfg_dir = os.path.join(run_dir, "config")
    os.makedirs(cfg_dir, exist_ok=True)
    with open(os.path.join(cfg_dir, "stardust-server.properties"), "w") as f:
        f.write(STARDUST_CONFIG)

    log_path = os.path.join(run_dir, "logs", "latest.log")
    # на всякий случай: старый лог не должен дать ложный матч маркера стартапа
    if os.path.exists(log_path):
        os.remove(log_path)
    mock_log = os.path.join(HERE, "results", f"mock-{side}-{idx}.jsonl")
    # сбросить лог мока перед прогоном
    open(mock_log, "w").close()
    # мок читает фиксированный путь; используем симлинк-совместимый подход:
    # мок запущен с LOG_PATH=current-mock.jsonl, мы копируем его после прогона.
    cur_mock = os.path.join(HERE, "current-mock.jsonl")
    open(cur_mock, "w").close()

    user_args = os.path.join(run_dir, "user_jvm_args.txt")
    with open(user_args, "w") as f:
        f.write("-Xmx2G\n-Xms2G\n")

    cmd = [JAVA, "-Xmx2G", "-Xms2G", "@" + ARGS_FILE, "nogui"]
    env = dict(os.environ)
    env["STARDUST_SERVER_TOKEN"] = ""  # чтобы файл был источником токена
    t0 = time.monotonic()
    proc = subprocess.Popen(
        cmd, cwd=run_dir, stdin=subprocess.PIPE,
        stdout=open(os.path.join(run_dir, "console.log"), "wb"),
        stderr=subprocess.STDOUT, env=env, text=True,
        start_new_session=True,
    )
    result = {"side": side, "idx": idx, "pid": proc.pid}

    startup = wait_line(log_path, r'For help, type "help"', 420, proc)
    if startup is None:
        result["error"] = "startup timeout/failure"
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        return result
    result["startup_s"] = round(startup, 3)

    rss_samples = []
    bot_results = []

    def bot_worker():
        # 4 цикла join → 25 чатов (80мс) → stay → quit
        for k in range(4):
            try:
                r = run_bot("127.0.0.1", 25565, f"Bot{k}", 25, 80, 1500)
                bot_results.append(r)
            except Exception as e:
                bot_results.append({"error": str(e)[:200]})
            time.sleep(1.5)

    bt = threading.Thread(target=bot_worker, daemon=True)
    bt.start()

    delay = 1.0 / storm_rate
    sent = 0
    end = time.monotonic() + duration
    while time.monotonic() < end:
        rss = read_rss_kb(proc.pid)
        if rss:
            rss_samples.append(rss)
        if sent < storm and proc.stdin:
            try:
                proc.stdin.write(f"say spike-msg-{sent} " + "x" * 32 + "\n")
                proc.stdin.flush()
                sent += 1
                time.sleep(delay)
            except (BrokenPipeError, ValueError):
                pass
        else:
            time.sleep(0.25)

    result["say_sent"] = sent
    bt.join(timeout=30)
    result["bots"] = bot_results

    # Независимый источник TPS/MSPT: spark стоит на обеих сторонах.
    if proc.stdin:
        try:
            proc.stdin.write("spark tps\n")
            proc.stdin.flush()
        except (BrokenPipeError, ValueError):
            pass
        time.sleep(3)
    rss = read_rss_kb(proc.pid)
    if rss:
        rss_samples.append(rss)
    result["rss_peak_mb"] = round(max(rss_samples) / 1024, 1) if rss_samples else None
    result["rss_median_mb"] = (
        round(sorted(rss_samples)[len(rss_samples) // 2] / 1024, 1) if rss_samples else None
    )

    # мягкая остановка
    if proc.stdin:
        try:
            proc.stdin.write("stop\n")
            proc.stdin.flush()
        except (BrokenPipeError, ValueError):
            pass
    try:
        proc.wait(timeout=60)
    except subprocess.TimeoutExpired:
        os.killpg(proc.pid, signal.SIGKILL)
        result["kill"] = "hard"
    result["wall_total_s"] = round(time.monotonic() - t0, 1)

    # забрать лог мока
    shutil.copy(cur_mock, mock_log)

    # разбор серверного лога
    cant_keep_up = 0
    ms_behind = []
    spark_tps = None
    spark_mspt = None
    try:
        with open(log_path, errors="replace") as f:
            pending_tps = False
            pending_mspt = False
            for line in f:
                clean = re.sub(r"§.", "", line)
                if "Can't keep up!" in clean:
                    cant_keep_up += 1
                    m = re.search(r"running (\d+)ms", clean)
                    if m:
                        ms_behind.append(int(m.group(1)))
                if "TPS from last" in clean:
                    pending_tps = True
                    continue
                if "Tick durations" in clean:
                    pending_mspt = True
                    continue
                if pending_tps:
                    vals = re.findall(r"\*?([\d.]+)", clean.split("⚡]")[-1])
                    if len(vals) >= 4:
                        spark_tps = [float(v) for v in vals[:4]]  # 10s,1m,5m,15m
                        pending_tps = False
                if pending_mspt:
                    nums = re.findall(r"([\d.]+)", clean.split("⚡]")[-1])
                    if len(nums) >= 4:
                        # первый блок (до ';') — окно 10s: min/med/p95/max
                        spark_mspt = [float(v) for v in nums[:4]]
                        pending_mspt = False
    except FileNotFoundError:
        pass
    result["cant_keep_up_count"] = cant_keep_up
    result["ms_behind_max"] = max(ms_behind) if ms_behind else 0
    result["spark_tps_1m_5m_15m"] = spark_tps
    result["spark_mspt_min_med_p95_max"] = spark_mspt

    # телеметрия из лога мока
    tps_vals, mspt_vals = [], []
    try:
        with open(mock_log) as f:
            for line in f:
                rec = json.loads(line)
                if rec["kind"] == "/api/server/telemetry" and rec["body"]:
                    try:
                        body = json.loads(rec["body"])
                        tps_vals.append(body["tps"])
                        mspt_vals.append(body["mspt"])
                    except (json.JSONDecodeError, KeyError):
                        pass
    except FileNotFoundError:
        pass
    result["telemetry_count"] = len(tps_vals)
    if tps_vals:
        result["tps_median"] = sorted(tps_vals)[len(tps_vals) // 2]
        result["mspt_median"] = sorted(mspt_vals)[len(mspt_vals) // 2]
        result["mspt_max"] = max(mspt_vals)

    return result


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("side", choices=["a", "b"])
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--duration", type=int, default=95)
    ap.add_argument("--storm", type=int, default=400)
    ap.add_argument("--storm-rate", type=float, default=10.0)
    args = ap.parse_args()

    os.makedirs(os.path.join(HERE, "results"), exist_ok=True)
    results = []
    for i in range(1, args.runs + 1):
        print(f"=== run {args.side}/{i} ===", flush=True)
        r = run_once(args.side, i, args.duration, args.storm, args.storm_rate)
        print(json.dumps(r, ensure_ascii=False), flush=True)
        results.append(r)
    out = os.path.join(HERE, "results", f"runs-{args.side}.json")
    with open(out, "w") as f:
        json.dump(results, f, indent=2, ensure_ascii=False)
    print(f"saved {out}")


if __name__ == "__main__":
    main()
