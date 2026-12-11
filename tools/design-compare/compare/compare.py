#!/usr/bin/env -S uv run --script
# /// script
# requires-python = ">=3.10,<3.15"
# dependencies = ["pillow", "numpy", "scikit-image"]
# ///
"""Visual comparison for the launcher design harness.

Compares screenshots of the old launcher with screenshots of the new GPUI
launcher (or a fresh old capture with the golden baseline). Produces SSIM,
colour-histogram and edge metrics overall and per region, a side-by-side +
diff-heatmap PNG for every state, and a JSON report. Exits non-zero when a
state misses the thresholds.

Usage:
  uv run compare/compare.py --a out/old --b out/new --out out/report
  uv run compare/compare.py --a out/old --b out/self --out out/report-self \
      --min-ssim 0.995 --min-hist 0.99 --min-edge 0.9
  uv run compare/compare.py --mode golden --a out/old --golden golden --out out/report-golden
  uv run compare/compare.py --mode update-golden --a out/old --golden golden
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import sys
from datetime import datetime, timezone
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from skimage.color import rgb2gray
from skimage.feature import canny
from skimage.metrics import structural_similarity
from skimage.morphology import dilation, disk

IMAGE_SUFFIXES = {".png", ".jpg", ".jpeg", ".webp"}

# Fractional regions of the window. The old launcher is a full-window layout:
# a header strip, a left hero (skin + play column) and the right content card.
REGIONS = {
    "header": (0.0, 0.0, 1.0, 0.12),
    "hero": (0.0, 0.12, 0.45, 1.0),
    "content": (0.45, 0.12, 1.0, 1.0),
}

DEFAULT_THRESHOLDS = {
    # Cross-toolkit (old React vs new GPUI) design-similarity defaults:
    # deliberately lenient - two different UI stacks cannot be pixel-identical.
    # Golden regression mode uses much stricter values (see mode_golden).
    "ssim": 0.40,
    "histogram": 0.60,
    "edge": 0.10,
}


# ---------------------------------------------------------------------------
# Metrics
# ---------------------------------------------------------------------------


def load_rgb(path: Path, size: tuple[int, int], mask_top: int) -> tuple[np.ndarray, tuple[int, int]]:
    """Load an image, resize to the common logical size and crop the mask."""
    img = Image.open(path).convert("RGB")
    original = img.size
    if img.size != size:
        img = img.resize(size, Image.Resampling.LANCZOS)
    arr = np.asarray(img)
    if mask_top > 0:
        arr = arr[mask_top:, :]
    return arr, original


def ssim_metric(a: np.ndarray, b: np.ndarray) -> float:
    ga, gb = rgb2gray(a), rgb2gray(b)
    return float(structural_similarity(ga, gb, data_range=1.0))


def histogram_similarity(a: np.ndarray, b: np.ndarray, bins: int = 8) -> float:
    """Bhattacharyya coefficient of joint RGB histograms (1.0 == identical)."""
    ranges = ((0, 256),) * 3
    ha = np.histogramdd(a.reshape(-1, 3), bins=(bins,) * 3, range=ranges)[0].astype(np.float64)
    hb = np.histogramdd(b.reshape(-1, 3), bins=(bins,) * 3, range=ranges)[0].astype(np.float64)
    ha /= ha.sum() or 1
    hb /= hb.sum() or 1
    return float(np.sum(np.sqrt(ha * hb)))


def edge_f1(a: np.ndarray, b: np.ndarray) -> float:
    """F1 of Canny edges with a 1px tolerance (dilation) on both sides."""
    ea = canny(rgb2gray(a), sigma=1.2)
    eb = canny(rgb2gray(b), sigma=1.2)
    if not ea.any() and not eb.any():
        return 1.0
    if not ea.any() or not eb.any():
        return 0.0
    da = dilation(ea, disk(1))
    db = dilation(eb, disk(1))
    precision = float((eb & da).sum()) / float(eb.sum())
    recall = float((ea & db).sum()) / float(ea.sum())
    if precision + recall == 0:
        return 0.0
    return 2 * precision * recall / (precision + recall)


def mean_abs_error(a: np.ndarray, b: np.ndarray) -> float:
    return float(np.mean(np.abs(a.astype(np.int16) - b.astype(np.int16))))


def region_crop(arr: np.ndarray, region: tuple[float, float, float, float]) -> np.ndarray:
    h, w = arr.shape[:2]
    x0, y0, x1, y1 = region
    return arr[int(y0 * h) : int(y1 * h), int(x0 * w) : int(x1 * w)]


def measure(a: np.ndarray, b: np.ndarray) -> dict:
    return {
        "ssim": round(ssim_metric(a, b), 6),
        "histogram": round(histogram_similarity(a, b), 6),
        "edge_f1": round(edge_f1(a, b), 6),
        "mae": round(mean_abs_error(a, b), 4),
    }


def passes(metrics: dict, thresholds: dict) -> bool:
    return (
        metrics["ssim"] >= thresholds["ssim"]
        and metrics["histogram"] >= thresholds["histogram"]
        and metrics["edge_f1"] >= thresholds["edge"]
    )


# ---------------------------------------------------------------------------
# Visual report
# ---------------------------------------------------------------------------


def diff_heatmap(a: np.ndarray, b: np.ndarray) -> Image.Image:
    diff = np.abs(a.astype(np.int16) - b.astype(np.int16)).max(axis=2).astype(np.float32) / 255.0
    stops = np.array([0.0, 0.2, 0.4, 0.6, 0.8, 1.0])
    r = np.interp(diff, stops, [0, 0, 120, 255, 255, 255])
    g = np.interp(diff, stops, [0, 0, 40, 0, 160, 255])
    bl = np.interp(diff, stops, [0, 80, 180, 80, 0, 255])
    rgb = np.stack([r, g, bl], axis=-1).astype(np.uint8)
    return Image.fromarray(rgb, "RGB")


def labeled(img: Image.Image, text: str) -> Image.Image:
    out = img.copy()
    draw = ImageDraw.Draw(out)
    draw.rectangle((0, 0, min(out.width, 8 * len(text) + 12), 18), fill=(0, 0, 0))
    draw.text((6, 3), text, fill=(255, 255, 255))
    return out


def write_visuals(a: np.ndarray, b: np.ndarray, out_dir: Path, state: str, mask_top: int) -> dict:
    ia, ib = Image.fromarray(a, "RGB"), Image.fromarray(b, "RGB")
    gap = 12
    side = Image.new("RGB", (ia.width + gap + ib.width, ia.height), (24, 24, 24))
    side.paste(labeled(ia, "old"), (0, 0))
    side.paste(labeled(ib, "new"), (ia.width + gap, 0))
    side_path = out_dir / f"{state}-side-by-side.png"
    side.save(side_path)

    heat = labeled(diff_heatmap(a, b), "diff")
    if heat.width != side.width:
        heat = heat.resize((side.width, max(1, round(heat.height * side.width / heat.width))), Image.Resampling.NEAREST)
    heat_path = out_dir / f"{state}-diff.png"
    heat.save(heat_path)

    composite = Image.new("RGB", (side.width, side.height + gap + heat.height), (24, 24, 24))
    composite.paste(side, (0, 0))
    composite.paste(heat, (0, side.height + gap))
    composite_path = out_dir / f"{state}-compare.png"
    composite.save(composite_path)

    return {
        "side_by_side": str(side_path),
        "diff_heatmap": str(heat_path),
        "composite": str(composite_path),
    }


# ---------------------------------------------------------------------------
# Files / manifests
# ---------------------------------------------------------------------------


def list_images(directory: Path) -> dict[str, Path]:
    if not directory.is_dir():
        raise SystemExit(f"error: not a directory: {directory}")
    return {
        p.stem: p
        for p in sorted(directory.iterdir())
        if p.is_file() and p.suffix.lower() in IMAGE_SUFFIXES
    }


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def read_manifest(directory: Path) -> dict | None:
    manifest = directory / "manifest.json"
    if not manifest.is_file():
        return None
    try:
        return json.loads(manifest.read_text())
    except json.JSONDecodeError:
        return None


def now_iso() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


# ---------------------------------------------------------------------------
# Modes
# ---------------------------------------------------------------------------


def mode_compare(args: argparse.Namespace) -> int:
    a_dir, b_dir = Path(args.a), Path(args.b)
    out_dir = Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)

    images_a, images_b = list_images(a_dir), list_images(b_dir)
    states = sorted(set(images_a) & set(images_b))
    if args.states:
        wanted = {s.strip() for s in args.states.split(",") if s.strip()}
        states = [s for s in states if s in wanted]
    missing = sorted(set(images_a) ^ set(images_b))
    if missing:
        print(f"warning: states only present on one side: {', '.join(missing)}", file=sys.stderr)
    if not states:
        raise SystemExit(f"error: no common screenshot states between {a_dir} and {b_dir}")

    thresholds = {
        "ssim": args.min_ssim if args.min_ssim is not None else DEFAULT_THRESHOLDS["ssim"],
        "histogram": args.min_hist if args.min_hist is not None else DEFAULT_THRESHOLDS["histogram"],
        "edge": args.min_edge if args.min_edge is not None else DEFAULT_THRESHOLDS["edge"],
    }

    # Common logical size: the old side's first image unless --size given.
    if args.size:
        size = tuple(int(v) for v in args.size.lower().split("x"))
    else:
        size = Image.open(images_a[states[0]]).size

    results = []
    for state in states:
        arr_a, orig_a = load_rgb(images_a[state], size, args.mask_top)
        arr_b, orig_b = load_rgb(images_b[state], size, args.mask_top)
        # After the top mask the two arrays always share a shape.
        h = min(arr_a.shape[0], arr_b.shape[0])
        w = min(arr_a.shape[1], arr_b.shape[1])
        arr_a, arr_b = arr_a[:h, :w], arr_b[:h, :w]

        metrics = measure(arr_a, arr_b)
        regions = {
            name: measure(region_crop(arr_a, rect), region_crop(arr_b, rect))
            for name, rect in REGIONS.items()
        }
        files = write_visuals(arr_a, arr_b, out_dir, state, args.mask_top)
        ok = passes(metrics, thresholds)
        results.append(
            {
                "state": state,
                "pass": ok,
                "metrics": metrics,
                "regions": regions,
                "source": {
                    "a": {"file": str(images_a[state]), "size": list(orig_a)},
                    "b": {"file": str(images_b[state]), "size": list(orig_b)},
                },
                "files": files,
            }
        )
        status = "PASS" if ok else "FAIL"
        print(
            f"[{status}] {state}: ssim={metrics['ssim']:.4f} "
            f"hist={metrics['histogram']:.4f} edge={metrics['edge_f1']:.4f} mae={metrics['mae']:.2f}"
        )

    passed = sum(1 for r in results if r["pass"])
    report = {
        "generatedAt": now_iso(),
        "mode": "compare",
        "a": str(a_dir),
        "b": str(b_dir),
        "targetSize": list(size),
        "maskTop": args.mask_top,
        "thresholds": thresholds,
        "states": results,
        "summary": {
            "states": len(results),
            "passed": passed,
            "failed": len(results) - passed,
            "pass": passed == len(results),
        },
    }
    (out_dir / "report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    print(f"report: {out_dir / 'report.json'}")
    return 0 if report["summary"]["pass"] else 1


def mode_golden(args: argparse.Namespace) -> int:
    golden_dir = Path(args.golden)
    baseline = golden_dir / "old"
    if not baseline.is_dir():
        raise SystemExit(f"error: no golden baseline at {baseline} (run --update-golden first)")
    # Same comparison machinery, strict defaults unless overridden.
    ns = argparse.Namespace(
        a=str(baseline),
        b=args.a,
        out=args.out,
        states=args.states,
        mask_top=args.mask_top,
        size=args.size,
        min_ssim=args.min_ssim if args.min_ssim is not None else 0.98,
        min_hist=args.min_hist if args.min_hist is not None else 0.98,
        min_edge=args.min_edge if args.min_edge is not None else 0.80,
    )
    code = mode_compare(ns)
    report_path = Path(args.out) / "report.json"
    if report_path.is_file():
        report = json.loads(report_path.read_text())
        report["mode"] = "golden"
        report["golden"] = str(baseline)
        report_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    return code


def mode_update_golden(args: argparse.Namespace) -> int:
    src_dir, golden_dir = Path(args.a), Path(args.golden)
    images = list_images(src_dir)
    if not images:
        raise SystemExit(f"error: no screenshots in {src_dir}")
    dest = golden_dir / "old"
    if dest.exists():
        shutil.rmtree(dest)
    dest.mkdir(parents=True)
    entries = []
    for state, file in images.items():
        target = dest / f"{state}.png"
        shutil.copy2(file, target)
        with Image.open(target) as img:
            size = list(img.size)
        entries.append({"state": state, "file": str(target), "size": size, "sha256": sha256(target)})
    manifest = {
        "updatedAt": now_iso(),
        "source": str(src_dir),
        "sourceManifest": read_manifest(src_dir),
        "states": entries,
    }
    (golden_dir / "manifest.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n")
    print(f"golden updated: {len(entries)} state(s) in {dest}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--mode", choices=["compare", "golden", "update-golden"], default="compare")
    parser.add_argument("--a", help="first screenshot dir (old side / current capture)")
    parser.add_argument("--b", help="second screenshot dir (new side)")
    parser.add_argument("--golden", default="golden", help="golden baseline dir")
    parser.add_argument("--out", default="out/report", help="report output dir")
    parser.add_argument("--states", help="comma separated subset of states")
    parser.add_argument("--mask-top", type=int, default=0, help="crop N pixels off the top of both images")
    parser.add_argument("--size", help="target WxH (default: size of the first old image)")
    parser.add_argument("--min-ssim", type=float, default=None)
    parser.add_argument("--min-hist", type=float, default=None)
    parser.add_argument("--min-edge", type=float, default=None)
    args = parser.parse_args()

    if args.mode == "update-golden":
        if not args.a:
            parser.error("--a is required for update-golden")
        return mode_update_golden(args)
    if not args.a:
        parser.error("--a is required")
    if args.mode == "golden":
        return mode_golden(args)
    if not args.b:
        parser.error("--b is required for compare mode")
    return mode_compare(args)


if __name__ == "__main__":
    sys.exit(main())
