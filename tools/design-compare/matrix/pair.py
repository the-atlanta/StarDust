"""Досъёмка GPUI к matrix/pair.mjs и наложения: красное - только оригинал, голубое - только GPUI.
    python matrix/pair.py OUT_DIR GPUI_EXE"""
import json, os, subprocess, sys, time, glob
import numpy as np
from PIL import Image

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import judge

out, exe = sys.argv[1], sys.argv[2]
env = dict(os.environ, STARDUST_GPUI_FIXTURE="1", STARDUST_GPUI_NO_ACTIVATE="1", STARDUST_DATA_DIR=os.path.abspath(out + "/data"))
os.makedirs(env["STARDUST_DATA_DIR"], exist_ok=True)
app = subprocess.Popen([exe], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding="utf-8")
time.sleep(8)

def overlay(old, new):
    """Совпадающее - тусклое серое; различия всегда поверх: красное ярче у оригинала, голубое у GPUI."""
    old, new = old.astype(np.int16), new.astype(np.int16)
    luma = lambda a: a @ np.array([0.299, 0.587, 0.114])
    base = np.clip((luma(old) + luma(new)) * 0.5 * 0.5, 0, 110).astype(np.uint8)
    out = np.dstack([base, base, base])
    differs = np.abs(old - new).max(axis=2) > 24
    brighter = luma(old) >= luma(new)
    out[differs & brighter] = (255, 40, 40)
    out[differs & ~brighter] = (0, 235, 255)
    return out

def send(state):
    app.stdin.write(json.dumps(state) + "\n")
    app.stdin.flush()
    app.stdout.readline()
    time.sleep(0.4)

names = [p[:-5] for p in glob.glob(out + "/*.json") if not p.endswith("-boxes.json")]
send(json.load(open(names[0] + ".json", encoding="utf-8")))
time.sleep(1)
for name in names:
    send(json.load(open(name + ".json", encoding="utf-8")))
    new = judge.capture(app.pid)[..., :3]
    Image.fromarray(new.astype(np.uint8)).save(name + "-new.png")
    old = np.array(Image.open(name + "-old.png").convert("RGB"))
    h, w = min(old.shape[0], new.shape[0]), min(old.shape[1], new.shape[1])
    Image.fromarray(overlay(old[:h, :w], new[:h, :w])).save(name + "-overlay.png")
    for label, a in (("old", old), ("new", new)):
        print(os.path.basename(name), label, "фон", a[h - 20, w // 2].tolist())
app.kill()
