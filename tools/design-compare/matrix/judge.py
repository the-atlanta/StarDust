"""Судья пары кадров: снимает окно GPUI из памяти и сравнивает с кадром оригинала.

Протокол - по строке JSON в stdin: {"id","screen","pid","old": base64 PNG}.
Ответ в stdout: {"id","score","regions":[[x,y,w,h]],"cluster"}. На диск пишутся
только первые примеры каждой новой группы расхождений.
"""
import base64
import ctypes
import io
import json
import sys
from ctypes import wintypes
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage

user32, gdi32 = ctypes.windll.user32, ctypes.windll.gdi32
user32.SetProcessDPIAware()
user32.GetWindowDC.restype = user32.GetDC.restype = wintypes.HDC
gdi32.CreateCompatibleDC.restype = wintypes.HDC
gdi32.CreateCompatibleBitmap.restype = wintypes.HBITMAP
gdi32.SelectObject.restype = wintypes.HGDIOBJ
for fn, types in [
    (gdi32.CreateCompatibleDC, [wintypes.HDC]),
    (gdi32.CreateCompatibleBitmap, [wintypes.HDC, ctypes.c_int, ctypes.c_int]),
    (gdi32.SelectObject, [wintypes.HDC, wintypes.HGDIOBJ]),
    (gdi32.DeleteObject, [wintypes.HGDIOBJ]),
    (gdi32.DeleteDC, [wintypes.HDC]),
    (user32.ReleaseDC, [wintypes.HWND, wintypes.HDC]),
    (user32.PrintWindow, [wintypes.HWND, wintypes.HDC, wintypes.UINT]),
    (gdi32.GetDIBits, [wintypes.HDC, wintypes.HBITMAP, wintypes.UINT, wintypes.UINT, ctypes.c_void_p, ctypes.c_void_p, wintypes.UINT]),
]:
    fn.argtypes = types


def window_of(pid):
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def each(hwnd, _):
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(hwnd):
            rect = wintypes.RECT()
            user32.GetClientRect(hwnd, ctypes.byref(rect))
            found.append((rect.right * rect.bottom, hwnd, rect.right, rect.bottom))
        return True

    user32.EnumWindows(each, 0)
    return max(found, key=lambda f: f[0])[1:]


class Header(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("width", wintypes.LONG), ("height", wintypes.LONG),
                ("planes", wintypes.WORD), ("bits", wintypes.WORD), ("rest", wintypes.DWORD * 6)]


def capture(pid):
    """Клиентская область окна как массив RGB."""
    hwnd, w, h = window_of(pid)
    screen = user32.GetDC(None)
    dc = gdi32.CreateCompatibleDC(screen)
    bitmap = gdi32.CreateCompatibleBitmap(screen, w, h)
    previous = gdi32.SelectObject(dc, bitmap)
    # PW_CLIENTONLY | PW_RENDERFULLCONTENT: без второго DirectX-окно чёрное.
    user32.PrintWindow(hwnd, dc, 1 | 2)
    gdi32.SelectObject(dc, previous)
    header = Header(ctypes.sizeof(Header), w, -h, 1, 32)
    pixels = np.empty((h, w, 4), np.uint8)
    gdi32.GetDIBits(dc, bitmap, 0, h, pixels.ctypes.data_as(ctypes.c_void_p), ctypes.byref(header), 0)
    gdi32.DeleteObject(bitmap)
    gdi32.DeleteDC(dc)
    user32.ReleaseDC(None, screen)
    return pixels[:, :, 2::-1].copy()


def regions(old, new):
    """Заметные глазу отличия: после размытия 5x5 мелкое сглаживание пропадает."""
    h, w = min(old.shape[0], new.shape[0]), min(old.shape[1], new.shape[1])
    blur = lambda a: ndimage.uniform_filter(a[:h, :w].astype(np.float32), size=(5, 5, 1))
    mask = np.abs(blur(old) - blur(new)).max(axis=2) > 24
    share = float(mask.mean())
    labels, _ = ndimage.label(ndimage.binary_dilation(mask, iterations=3))
    boxes = []
    for ys, xs in ndimage.find_objects(labels):
        bw, bh = xs.stop - xs.start, ys.stop - ys.start
        if bw * bh >= 400:
            boxes.append([xs.start, ys.start, bw, bh])
    boxes.sort(key=lambda b: -b[2] * b[3])
    return share, boxes[:12]


def main(out):
    out = Path(out)
    (out / "examples").mkdir(parents=True, exist_ok=True)
    clusters = {p.stem for p in (out / "examples").glob("*.png")}
    for line in sys.stdin:
        job = json.loads(line)
        try:
            old = np.array(Image.open(io.BytesIO(base64.b64decode(job["old"]))).convert("RGB"))
            new = capture(job["pid"])
            share, boxes = regions(old, new)
            size_differs = old.shape != new.shape
            # Группа - экран плюс крупные области с шагом 32px.
            key = [job["screen"], size_differs] + sorted([v // 32 for v in b] for b in boxes[:4])
            cluster = f"{job['screen']}-{abs(hash(json.dumps(key))) % 10**10:010d}"
            if boxes and cluster not in clusters:
                clusters.add(cluster)
                h = max(old.shape[0], new.shape[0])
                sheet = Image.new("RGB", (old.shape[1] + new.shape[1] + 8, h), (255, 0, 0))
                for x, frame in ((0, old), (old.shape[1] + 8, new)):
                    picture = Image.fromarray(frame)
                    draw = ImageDraw.Draw(picture)
                    for bx, by, bw, bh in boxes:
                        draw.rectangle([bx, by, bx + bw, by + bh], outline=(255, 64, 64))
                    sheet.paste(picture, (x, 0))
                sheet.save(out / "examples" / f"{cluster}.png")
            reply = {"id": job["id"], "score": round(share, 5), "regions": boxes, "cluster": cluster, "size_differs": size_differs}
        except Exception as error:  # один сбойный кадр не должен ронять ночной прогон
            reply = {"id": job["id"], "error": f"{type(error).__name__}: {error}"}
        print(json.dumps(reply), flush=True)


if __name__ == "__main__":
    main(sys.argv[1])
