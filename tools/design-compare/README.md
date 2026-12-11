# design-compare

Automated visual-comparison harness for the launcher redesign: it renders the
**original Tauri/React launcher** in a headless browser, captures the **new GPUI
launcher** window on macOS, and scores how closely the two designs match.

```
old_source/launcher  ──vite dev server──▶  Playwright Chromium  ──▶  out/old/*.png
clients/gpui (binary) ──launch detached──▶  CGWindowList + screencapture ──▶ out/new/*.png
                                                                      │
                                            compare/compare.py (uv) ──┴─▶ out/report/report.json
                                                                          out/report/*-compare.png
```

## Requirements

- macOS with Xcode command line tools (`swiftc` is used for a 30-line window helper)
- Node.js ≥ 20 and `npm`
- [`uv`](https://docs.astral.sh/uv/) for the Python comparison (deps are declared inline
  in `compare/compare.py`: Pillow, numpy, scikit-image)
- Screen Recording permission for the terminal that runs the GPUI capture
  (System Settings → Privacy & Security → Screen & System Audio Recording)

## Setup

```bash
# 1. harness JS dependencies (Playwright) + browser
cd tools/design-compare
npm install
npx playwright install chromium

# 2. old launcher dependencies (node_modules is gitignored)
cd ../../old_source/launcher
npm ci --ignore-scripts
node scripts/patch-skin-renderer.js
```

`run.sh` installs missing npm dependencies itself, but it cannot download the
Playwright browser for you.

## Usage

```bash
cd tools/design-compare

./run.sh                 # capture old + new, compare
./run.sh --old-only      # capture old, check it against the golden baseline
./run.sh --self-check    # capture old twice, verify deterministic ~1.0 score
./run.sh --update-golden # capture old and store it as the golden baseline
./run.sh --skip-old      # reuse out/old, only capture new + compare

# options
./run.sh --gpui-exe path/to/stardust-gpui
./run.sh --mask-top 32           # crop N px off both images (title bars)
./run.sh --states main,settings  # subset of old states
./run.sh --mock | --no-mock      # how the GPUI binary is launched
```

The GPUI side is optional. If `target/debug/stardust-gpui` does not exist,
`capture-new.mjs` exits with a clear message and `--old-only` keeps working.

## What is captured

Old launcher (`capture/capture-old.mjs`), at **1100×700, deviceScaleFactor 1**,
which is exactly the logical window size from `tauri.conf.json`:

| state                | how it is reached                                    |
| -------------------- | ---------------------------------------------------- |
| `onboarding`         | initial screen (browser fallback forces it)          |
| `login`              | "Продолжить" on onboarding                            |
| `main`               | log in with any non-empty credentials (browser stub)  |
| `settings`           | "Настройки" on the main screen                        |
| `settings-interface` | "Интерфейс" tab inside settings                       |
| `build`              | gear button on the "Сборка" card                      |

The launcher ships browser fallbacks for every Tauri command (`src/api.ts`), so
the whole UI runs in plain Chromium. Determinism is forced by:

- seeding `localStorage` (`launcher.animations=0`, `launcher.onboarded=1`, no skin),
- `reducedMotion: "reduce"`, fixed locale/timezone, viewport and DPR,
- injecting CSS that zeroes animation/transition durations and blinking carets,
- moving the mouse to (0,0) and waiting for fonts + React effects before each shot.

Two independent old captures are byte-identical in practice (verified by
`--self-check`).

New GPUI launcher (`capture/capture-new.mjs`): launches the binary detached
(with `--mock` by default), finds the largest normal window of that PID through
`CGWindowListCopyWindowInfo` (compiled `capture/window.swift` helper), captures
it with `screencapture -x -o -l<id>`, verifies the PNG size and terminates the
process. Because some desktop setups minimize a background window a couple of
seconds after launch, the adapter captures as soon as the geometry is stable,
validates that the window did not shrink, and retries the launch if needed.
Only the `main` window is captured for now (the GPUI app has no scriptable
navigation yet).

## Comparison

`compare/compare.py` (run through `uv`, dependencies inline):

1. Both images are resized to the same logical size (the old side's size by
   default, `--size WxH` to override; `--mask-top N` crops the title bar first).
2. Per state it computes:
   - **SSIM** on grayscale (`skimage.metrics.structural_similarity`),
   - **colour histogram similarity** - Bhattacharyya coefficient of joint 8×8×8
     RGB histograms (1.0 = identical palette distribution),
   - **edge F1** - Canny edges with a 1 px tolerance, harmonic mean of
     precision/recall,
   - **MAE** for reference,
   - the same SSIM/histogram/edge metrics for three regions: `header` (top 12%),
     `hero` (left 45% below the header) and `content` (right 55% below the header).
3. It writes `<state>-side-by-side.png`, `<state>-diff.png` (heatmap) and
   `<state>-compare.png` (side-by-side + heatmap) plus `report.json`.
4. It exits non-zero if any state misses the thresholds.

Default thresholds for **old vs new** are deliberately lenient (two different UI
toolkits cannot be pixel-identical): SSIM ≥ 0.40, histogram ≥ 0.60, edge F1 ≥ 0.10.
Override with `--min-ssim/--min-hist/--min-edge`. **Golden regression** mode uses
strict defaults: SSIM ≥ 0.98, histogram ≥ 0.98, edge F1 ≥ 0.80.

## Golden baseline

`golden/old/*.png` holds the old-side reference screenshots, `golden/manifest.json`
their sizes and SHA-256 hashes, and `golden/report.json` the metrics recorded when
the baseline was taken. Update it only on purpose:

```bash
./run.sh --update-golden
```

`--old-only` compares a fresh capture against it and fails on any regression.

## Outputs

```
out/old/        old screenshots + manifest.json
out/new/        GPUI screenshot + manifest.json
out/report/     report.json, <state>-compare.png, <state>-diff.png, ...
out/bin/window  compiled Swift window helper (cached)
golden/         committed baseline
```

`out/` and `node_modules/` are gitignored; `golden/` is committed.

## Known limitations

- The GPUI client is under active development; the comparison is only as
  meaningful as its current UI. The adapter accepts any executable via `--exe`.
- Only the GPUI main window is captured; settings/build screens on the new side
  would need accessibility scripting that is not implemented.
- `screencapture` requires Screen Recording permission; the adapter prints the
  exact System Settings path when it fails.
- A background GPUI window may be minimized by the system (Stage Manager / Dock)
  shortly after it appears. The adapter captures in the first ~1.5 s and retries;
  if every attempt fails it reports the shrink instead of saving a thumbnail.
