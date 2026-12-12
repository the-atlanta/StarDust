"""Досъёмка GPUI к interact.mjs и сравнение РЕАКЦИИ кнопок: что изменилось в кадре от
наведения и нажатия у оригинала и у GPUI.
    python matrix/interact.py OUT_DIR GPUI_EXE"""
import collections, json, os, subprocess, sys, time
import numpy as np
from PIL import Image, ImageDraw, ImageFont

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import judge

out, exe = sys.argv[1], sys.argv[2]
items = json.load(open(os.path.join(out, "list.json"), encoding="utf-8"))
env = dict(os.environ, STARDUST_GPUI_FIXTURE="1", STARDUST_GPUI_NO_ACTIVATE="1", STARDUST_DATA_DIR=os.path.abspath(out + "/data"))
os.makedirs(env["STARDUST_DATA_DIR"], exist_ok=True)
app = subprocess.Popen([exe], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8")
time.sleep(8)

def send(state):
    app.stdin.write(json.dumps(state) + "\n")
    app.stdin.flush()
    app.stdout.readline()
    time.sleep(0.12)

send(items[0]["state"])
time.sleep(1)
for item in items:
    send(item["state"])
    Image.fromarray(judge.capture(app.pid)[..., :3].astype(np.uint8)).save(f"{out}/{item['n']}-new.png")
app.kill()

load = lambda n, kind: np.array(Image.open(f"{out}/{n}-{kind}.png").convert("RGB"), dtype=np.int16)
bad, scrolls, total = [], [], 0
for item in items:
    if item["kind"] == "base":
        if item["scroll"]:
            a, b = load(item["n"], "old"), load(item["n"], "new")
            h, w = min(a.shape[0], b.shape[0]), min(a.shape[1], b.shape[1])
            scrolls.append((item["screen"], item["scroll"], 100 * (1 - (np.abs(a[:h, :w] - b[:h, :w]).max(2) > 24).mean())))
        continue
    total += 1
    x, y, w, h = item["rect"]
    area = (slice(max(y - 14, 0), y + h + 14), slice(max(x - 14, 0), x + w + 14))
    delta = {}
    for kind in ("old", "new"):
        d = load(item["n"], kind)[area] - load(item["base"], kind)[area]
        delta[kind] = (int((np.abs(d).max(2) > 6).sum()), d.reshape(-1, 3).mean(0))
    old_reacts, new_reacts = delta["old"][0] > 25, delta["new"][0] > 25
    if old_reacts and not new_reacts:
        verdict = "у GPUI нет реакции"
    elif new_reacts and not old_reacts:
        verdict = "реагирует только GPUI"
    elif old_reacts and np.abs(delta["old"][1] - delta["new"][1]).max() > 5:
        verdict = "реакция другая"
    else:
        continue
    bad.append(dict(item, verdict=verdict, strength=float(np.abs(delta["old"][1] - delta["new"][1]).max())))

lines = [f"проверено состояний кнопок: {total}, расходятся: {len(bad)}"]
for verdict, count in collections.Counter(r["verdict"] for r in bad).most_common():
    lines.append(f"  {verdict}: {count}")
lines += [f"прокрутка {s} на {p}: совпадение {v:.1f}%" for s, p, v in scrolls]
seen, unique = set(), []
for r in sorted(bad, key=lambda r: -r["strength"]):
    key = (r["screen"], r["label"], r["kind"])
    if key not in seen:
        seen.add(key)
        unique.append(r)
        lines.append(f"{r['screen']:20} «{r['label'][:30]}» {'наведение' if r['kind'] == 'hover' else 'нажатие'}: {r['verdict']}")
open(f"{out}/interact.txt", "w", encoding="utf-8").write("\n".join(lines))
# Лист примеров: покой и состояние у оригинала, потом то же у GPUI.
font = ImageFont.truetype("segoeui.ttf", 15)
sheet = Image.new("RGB", (1240, 40 + 130 * min(len(unique), 14)), (20, 20, 30))
draw = ImageDraw.Draw(sheet)
for i, title in enumerate(["оригинал: покой", "оригинал: состояние", "GPUI: покой", "GPUI: состояние"]):
    draw.text((10 + 310 * i, 8), title, font=font, fill=(255, 255, 255))
for row, r in enumerate(unique[:14]):
    x, y, w, h = r["rect"]
    top = 40 + 130 * row
    draw.text((10, top), f"{r['screen']} · {r['label'][:40]} · {'наведение' if r['kind'] == 'hover' else 'нажатие'} · {r['verdict']}", font=font, fill=(255, 220, 0))
    for i, (n, kind) in enumerate([(r["base"], "old"), (r["n"], "old"), (r["base"], "new"), (r["n"], "new")]):
        crop = Image.open(f"{out}/{n}-{kind}.png").crop((x - 14, y - 14, x + w + 14, y + h + 14))
        crop.thumbnail((300, 104))
        sheet.paste(crop, (10 + 310 * i, top + 22))
sheet.save(f"{out}/sheet.png")
print("\n".join(lines[:60]))
