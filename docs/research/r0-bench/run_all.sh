#!/bin/bash
# Полный прогон R0-бенчей: внутренние метрики + внешняя верификация.
# strace недоступен (нет root), wakeups считаем через /proc/<pid>/status
# voluntary_ctxt_switches: дельта за 4с окна в idle-фазе.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
cd "$HERE/target/release"
OUT="/home/nika/stardust/docs/research/r0-results"
rm -rf "$OUT"; mkdir -p "$OUT"
TS=$(date -Is)
{
  echo "run at $TS"
  echo "kernel: $(uname -r)"
  echo "cpu: $(nproc) cores, $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2-)"
  echo "rustc: $(rustc --version)"
} > "$OUT/summary.txt"

for b in baseline std_threads tokio_current tokio_multi smol_rt mio_loop; do
  echo "===== $b ====="
  for run in 1 2 3; do
    IDLE_SECS=8 ./$b > "$OUT/${b}.run${run}.log" 2>&1 &
    PID=$!
    for i in $(seq 1 100); do grep -q IDLE_START "$OUT/${b}.run${run}.log" 2>/dev/null && break; sleep 0.1; done
    if grep -q IDLE_START "$OUT/${b}.run${run}.log"; then
      VmRSS=$(grep VmRSS /proc/$PID/status | awk '{print $2}')
      THR=$(grep '^Threads:' /proc/$PID/status | awk '{print $2}')
      NLWP=$(ps -L -p $PID --no-headers 2>/dev/null | wc -l)
      V0=$(grep '^voluntary_ctxt' /proc/$PID/status | awk '{print $2}')
      N0=$(grep '^nonvoluntary_ctxt' /proc/$PID/status | awk '{print $2}')
      sleep 4
      V1=$(grep '^voluntary_ctxt' /proc/$PID/status | awk '{print $2}')
      N1=$(grep '^nonvoluntary_ctxt' /proc/$PID/status | awk '{print $2}')
      echo "run$run: VmRSS=${VmRSS}kB Threads(proc)=${THR} ps-L=${NLWP} wakeups_4s: voluntary=$((V1-V0)) nonvoluntary=$((N1-N0))" >> "$OUT/${b}.external.txt"
    else
      echo "run$run: IDLE not reached" >> "$OUT/${b}.external.txt"
    fi
    wait $PID
  done
done
echo "done" >> "$OUT/summary.txt"
