#!/usr/bin/env python3
"""Measurement harness for spike 001: Java vs Rust->JVM.

Spawns a benchmark process N times via fork/exec + wait4, capturing:
  - wall time (spawn -> exit)
  - startup time (spawn -> first stdout line)
  - peak RSS (ru_maxrss), user CPU, sys CPU (from wait4 rusage)
  - GC pause count / total/max pause time (from -Xlog:gc file, when enabled)

Writes one JSON record per run to results/runs.jsonl.
"""
import json
import os
import re
import sys
import time

JDK = os.path.expanduser("~/.hermes/cache/scratch/spike001/jdk-21.0.12.1+1/bin")
SCRATCH = os.path.expanduser("~/.hermes/cache/scratch/spike001")
RESULTS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "results")

# -Xlog:gc lines: [1.234s][info][gc] GC(5) Pause Young (...) 24M->8M(256M) 3.456ms
GC_PAUSE_RE = re.compile(r"Pause .*? ([0-9.]+)ms\s*$")


def parse_gc_file(path: str) -> dict:
    count = 0
    total_ms = 0.0
    max_ms = 0.0
    try:
        with open(path) as f:
            for line in f:
                m = GC_PAUSE_RE.search(line)
                if m:
                    count += 1
                    v = float(m.group(1))
                    total_ms += v
                    max_ms = max(max_ms, v)
    except FileNotFoundError:
        pass
    return {
        "gc_pauses": count,
        "gc_total_ms": round(total_ms, 2),
        "gc_max_ms": round(max_ms, 2),
    }


def run_once(tag: str, cmd: list, run_dir: str, gc: bool, run_idx: int) -> dict:
    os.makedirs(run_dir, exist_ok=True)
    gc_path = os.path.join(run_dir, f"gc-{run_idx}.log")
    full_cmd = list(cmd)
    if gc:
        full_cmd = [cmd[0], f"-Xlog:gc:file={gc_path}"] + cmd[1:]

    env = dict(os.environ)
    env["PATH"] = JDK + ":" + env.get("PATH", "")

    read_fd, write_fd = os.pipe()
    t0 = time.monotonic()
    pid = os.fork()
    if pid == 0:
        # child: stdout -> pipe, stderr -> /dev/null
        try:
            os.close(read_fd)
            os.dup2(write_fd, 1)
            devnull = os.open("/dev/null", os.O_WRONLY)
            os.dup2(devnull, 2)
            os.execvpe(full_cmd[0], full_cmd, env)
        finally:
            os._exit(127)

    os.close(write_fd)
    startup = None
    captured = []
    buf = b""
    with os.fdopen(read_fd, "rb") as f:
        while True:
            chunk = f.readline()
            if not chunk:
                break
            if startup is None and chunk.strip():
                startup = time.monotonic() - t0
            captured.append(chunk)
            buf += chunk
    _, status, ru = os.wait4(pid, 0)
    wall = time.monotonic() - t0

    rec = {
        "tag": tag,
        "run": run_idx,
        "wall_s": round(wall, 3),
        "startup_s": round(startup, 4) if startup is not None else None,
        "exit": os.waitstatus_to_exitcode(status),
        "user_s": round(ru.ru_utime, 3),
        "sys_s": round(ru.ru_stime, 3),
        "cpu_s": round(ru.ru_utime + ru.ru_stime, 3),
        "rss_kb": ru.ru_maxrss,
    }
    if gc:
        rec.update(parse_gc_file(gc_path))
    for line in buf.decode(errors="replace").splitlines():
        if line.startswith("checksum="):
            rec["checksum"] = line.split("=", 1)[1]
    return rec


def main():
    config_path = sys.argv[1]
    only_tag = sys.argv[2] if len(sys.argv) > 2 else None
    with open(config_path) as f:
        jobs = json.load(f)
    os.makedirs(RESULTS, exist_ok=True)
    out_path = os.path.join(RESULTS, "runs.jsonl")
    with open(out_path, "a") as out:
        for job in jobs:
            tag = job["tag"]
            if only_tag and tag != only_tag:
                continue
            runs = job.get("runs", 5)
            gc = job.get("gc", True)
            for i in range(runs):
                run_dir = os.path.join(SCRATCH, "bench", tag)
                rec = run_once(tag, job["cmd"], run_dir, gc, i)
                rec["cmd"] = " ".join(job["cmd"])
                out.write(json.dumps(rec) + "\n")
                out.flush()
                print(json.dumps(rec), flush=True)


if __name__ == "__main__":
    main()
