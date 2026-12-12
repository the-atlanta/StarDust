"""Картинки по прогону: для каждого экрана и размера окна - наложение с сеткой и
положением блоков, тепловая карта расхождений и список сдвигов.
    python matrix/report.py RUN_DIR GPUI_EXE"""
import collections, glob, json, os, subprocess, sys
import numpy as np
from PIL import Image, ImageDraw

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
SIZES = [(1100, 700), (1000, 640), (1400, 900)]
SCREENS = ["main", "players", "news", "build", "settings", "settings-interface", "settings-account", "settings-about"]
R = 14

def grid(draw, w, h):
    for x in range(0, w, 50):
        draw.line([(x, 0), (x, h)], fill=(120, 120, 140, 90 if x % 100 == 0 else 40))
        if x % 100 == 0:
            draw.text((x + 2, h - 12), str(x), fill=(210, 210, 230, 220))
    for y in range(0, h, 50):
        draw.line([(0, y), (w, y)], fill=(120, 120, 140, 90 if y % 100 == 0 else 40))
        if y % 100 == 0:
            draw.text((2, y + 1), str(y), fill=(210, 210, 230, 220))

def offsets(name):
    """Для каждого блока оригинала: сдвиг (dx, dy), при котором кадр GPUI совпадает лучше всего."""
    load = lambda kind: np.array(Image.open(f"{name}-{kind}.png").convert("L"), dtype=np.float32)
    old, new = load("old"), load("new")
    h, w = min(old.shape[0], new.shape[0]), min(old.shape[1], new.shape[1])
    # Сравниваются перепады яркости: фон и свечения на сдвиг не влияют.
    edges = lambda a: np.abs(np.diff(a, axis=0))[:, :-1] + np.abs(np.diff(a, axis=1))[:-1, :]
    for cls, x, y, bw, bh in json.load(open(f"{name}-boxes.json", encoding="utf-8")):
        if x < 0 or y < 0 or x + bw > w or y + bh > h or bw < 8 or bh < 8:
            continue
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
        yield cls, x, y, bw, bh, best[1], best[2], float(best[0] / want.mean())

def annotate(name, target):
    im = Image.open(f"{name}-overlay.png").convert("RGB")
    draw = ImageDraw.Draw(im, "RGBA")
    grid(draw, *im.size)
    rows, data = [], []
    for cls, x, y, w, h, dx, dy, rest in offsets(name):
        # 1 px и остаток до 1.3 - это сглаживание текста, а не расхождение.
        moved = max(abs(dx), abs(dy)) >= 2
        missing = rest > 1.3
        if missing:
            # Нигде рядом не нашлось похожего: блока нет или он другой.
            draw.rectangle([x, y, x + w, y + h], outline=(255, 40, 200, 255))
            label = "нет/другой"
        elif moved:
            draw.rectangle([x, y, x + w, y + h], outline=(255, 60, 60, 230))
            draw.rectangle([x + dx, y + dy, x + dx + w, y + dy + h], outline=(255, 220, 0, 230))
            label = f"{dx:+d},{dy:+d}"
        else:
            draw.rectangle([x, y, x + w, y + h], outline=(60, 220, 120, 110))
            continue
        data.append({"cls": cls, "x": x, "y": y, "w": w, "h": h, "dx": dx, "dy": dy, "missing": missing})
        draw.rectangle([x + w - 62, y, x + w, y + 11], fill=(0, 0, 0, 200))
        draw.text((x + w - 60, y), label if label.isascii() else "?", fill=(255, 220, 0, 255))
        rows.append(f"{os.path.basename(name):28} {cls:28} @{x},{y} {w}x{h}: {label} остаток {rest:.2f}")
    im.save(target)
    return rows, data

def main(run, exe):
    pairs, report = os.path.join(run, "pairs"), os.path.join(run, "report")
    os.makedirs(report, exist_ok=True)
    specs = [f"{screen}-{SIZES[j][0]}:screen={i},size={j}" for i, screen in enumerate(SCREENS) for j in range(3)]
    subprocess.run(["node", "matrix/pair.mjs", pairs, *specs], cwd=ROOT, check=True)
    subprocess.run([sys.executable, "matrix/pair.py", pairs, exe], cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    rows, moved = [], {}
    for spec in specs:
        name = spec.split(":")[0]
        found, moved[name] = annotate(os.path.join(pairs, name), os.path.join(report, f"{name}.png"))
        rows += found
    with open(os.path.join(report, "offsets.txt"), "w", encoding="utf-8") as out:
        out.write("\n".join(rows) + "\n")
    with open(os.path.join(report, "offsets.json"), "w", encoding="utf-8") as out:
        json.dump(moved, out)
    if os.path.exists(os.path.join(run, "results.jsonl")):
        subprocess.run([sys.executable, "matrix/heat.py", run, pairs], cwd=ROOT, check=True)
    print(f"наложения и сдвиги -> {report} (блоков со сдвигом или отличием: {len(rows)})")

if __name__ == "__main__":
    main(os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]))
