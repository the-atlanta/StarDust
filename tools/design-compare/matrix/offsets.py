"""Сдвиг каждого блока оригинала в кадре GPUI: на сколько пикселей он уехал.
    python matrix/offsets.py PAIR_DIR"""
import collections, glob, json, os, sys
import numpy as np
from PIL import Image

pairs, R = sys.argv[1], 14
found = collections.defaultdict(list)
for boxes_file in glob.glob(os.path.join(pairs, "*-boxes.json")):
    name = boxes_file[: -len("-boxes.json")]
    load = lambda kind: np.array(Image.open(f"{name}-{kind}.png").convert("L"), dtype=np.float32)
    old, new = load("old"), load("new")
    h, w = min(old.shape[0], new.shape[0]), min(old.shape[1], new.shape[1])
    for cls, x, y, bw, bh in json.load(open(boxes_file, encoding="utf-8")):
        if x < 0 or y < 0 or x + bw > w or y + bh > h or bw < 8 or bh < 8:
            continue
        # Сравниваются перепады яркости: фон и свечения на сдвиг не влияют.
        edges = lambda a: np.abs(np.diff(a, axis=0))[:, :-1] + np.abs(np.diff(a, axis=1))[:-1, :]
        want = edges(old[y:y + bh, x:x + bw])
        if want.mean() < 1:
            continue
        best = None
        for dy in range(-R, R + 1):
            for dx in range(-R, R + 1):
                if x + dx < 0 or y + dy < 0 or x + dx + bw > w or y + dy + bh > h:
                    continue
                err = np.abs(want - edges(new[y + dy:y + dy + bh, x + dx:x + dx + bw])).mean() + 0.001 * (abs(dx) + abs(dy))
                if best is None or err < best[0]:
                    best = (err, dx, dy)
        if best:
            found[(os.path.basename(name), cls)].append((best[1], best[2], round(float(best[0] / want.mean()), 2), x, y))
print("кадр / блок: сдвиг GPUI (dx,dy), остаток после сдвига (0 - совпал полностью), где блок")
rows = [(k, v) for k, items in found.items() for v in items]
for (name, cls), (dx, dy, rest, x, y) in sorted(rows, key=lambda r: (r[0][0], r[1][4], r[1][3])):
    if dx or dy or rest > 0.5:
        print(f"{name:8} {cls:28} ({dx:+d},{dy:+d}) остаток {rest:4} @{x},{y}")
