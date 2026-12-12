"""Тепловая карта расхождений по всему прогону: на экран и размер окна, поверх примера кадра.
    python matrix/heat.py RUN_DIR PAIR_DIR   (PAIR_DIR - кадры matrix/pair.mjs для подложки)"""
import collections, glob, json, os, sys
import numpy as np
from PIL import Image, ImageDraw

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from report import grid as draw_grid

run, pairs = sys.argv[1], sys.argv[2]
SIZES = [(1100, 700), (1000, 640), (1400, 900)]
heat, seen = {}, collections.Counter()
for line in open(os.path.join(run, "results.jsonl"), encoding="utf-8"):
    try:
        r = json.loads(line)
    except ValueError:
        continue
    if "regions" not in r:
        continue
    size = SIZES[int(r["id"].split("-")[0].split(".")[1])]
    key = (r["screen"], size)
    hits = heat.setdefault(key, np.zeros((size[1], size[0]), np.float32))
    seen[key] += 1
    for x, y, w, h in r["regions"]:
        hits[y:y + h, x:x + w] += 1
os.makedirs(os.path.join(run, "heat"), exist_ok=True)
base = {}
for state_file in glob.glob(os.path.join(pairs, "*.json")):
    if state_file.endswith("-boxes.json"):
        continue
    s = json.load(open(state_file, encoding="utf-8"))
    base[(s["screen"], tuple(s["size"]))] = state_file[:-5] + "-old.png"
for (screen, size), hits in heat.items():
    share = hits / seen[(screen, size)]
    under = Image.open(base[(screen, size)]).convert("L").convert("RGB") if (screen, size) in base else Image.new("RGB", size)
    under = np.array(under.resize(size)).astype(np.float32) * 0.6
    # Жёлтый - расходится изредка, красный - почти всегда.
    color = np.dstack([np.full(share.shape, 255.0), 255 * (1 - share), np.zeros(share.shape)])
    alpha = np.where(share > 0, 0.25 + 0.6 * share, 0)[..., None]
    out = under * (1 - alpha) + color * alpha
    image = Image.fromarray(out.astype(np.uint8))
    draw_grid(ImageDraw.Draw(image, "RGBA"), *size)
    image.save(os.path.join(run, "heat", f"{screen}-{size[0]}.png"))
print(f"карт: {len(heat)} -> {os.path.join(run, 'heat')}")
