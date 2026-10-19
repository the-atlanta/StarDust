#!/usr/bin/env python3
"""Aggregate runs.jsonl into a median table (markdown)."""
import json
import os
import statistics
import sys

RESULTS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "results")

FIELDS = [
    ("wall_s", "wall, s"),
    ("startup_s", "startup, s"),
    ("cpu_s", "CPU (u+s), s"),
    ("rss_kb", "peak RSS, MB"),
    ("gc_pauses", "GC паузы, шт"),
    ("gc_total_ms", "GC суммарно, ms"),
    ("gc_max_ms", "GC max, ms"),
]


def med(xs):
    xs = [x for x in xs if x is not None]
    return statistics.median(xs) if xs else None


def main():
    path = os.path.join(RESULTS, "runs.jsonl")
    by_tag = {}
    with open(path) as f:
        for line in f:
            rec = json.loads(line)
            by_tag.setdefault(rec["tag"], []).append(rec)

    tags = ["java-default", "rust-default", "java-256m", "rust-256m"]
    tags = [t for t in tags if t in by_tag] + [t for t in by_tag if t not in tags]

    header = "| Метрика | " + " | ".join(tags) + " |"
    sep = "|" + "---|" * (len(tags) + 1)
    print(header)
    print(sep)
    for field, label in FIELDS:
        row = [label]
        for t in tags:
            vals = []
            for r in by_tag[t]:
                v = r.get(field)
                if v is None:
                    continue
                if field == "rss_kb":
                    v = v / 1024.0
                vals.append(v)
            m = med(vals)
            if m is None:
                row.append("—")
            elif field == "gc_pauses":
                row.append(str(int(m)))
            elif field in ("wall_s", "cpu_s"):
                row.append(f"{m:.2f}")
            elif field == "startup_s":
                row.append(f"{m:.3f}")
            else:
                row.append(f"{m:.1f}")
        print("| " + " | ".join(row) + " |")
    # checksums + exits sanity
    row = ["checksum ok"]
    for t in tags:
        oks = [r.get("checksum") == "e059d540d6bb5605" and r.get("exit") == 0 for r in by_tag[t]]
        row.append(f"{sum(oks)}/{len(oks)}")
    print("| " + " | ".join(row) + " |")
    row = ["прогонов"]
    for t in tags:
        row.append(str(len(by_tag[t])))
    print("| " + " | ".join(row) + " |")


if __name__ == "__main__":
    main()
