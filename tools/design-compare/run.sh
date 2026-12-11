#!/usr/bin/env bash
# Design comparison harness: old Tauri/React launcher vs new GPUI launcher.
#
#   ./run.sh                     capture old + new, compare
#   ./run.sh --old-only          capture old, check against golden baseline
#   ./run.sh --update-golden     capture old, store it as the golden baseline
#   ./run.sh --self-check        capture old twice, verify ~1.0 determinism
#   ./run.sh --skip-old          reuse out/old, only capture new + compare
#
# Options: --gpui-exe PATH --mock --no-mock --states a,b --mask-top N
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"
REPO_ROOT="$(cd "$ROOT/../.." && pwd)"
LAUNCHER_DIR="$REPO_ROOT/old_source/launcher"

OLD_ONLY=0
UPDATE_GOLDEN=0
SELF_CHECK=0
SKIP_OLD=0
GPUI_EXE=""
MOCK=""
STATES=""
MASK_TOP=0

while [ $# -gt 0 ]; do
  case "$1" in
    --old-only) OLD_ONLY=1 ;;
    --update-golden) UPDATE_GOLDEN=1 ;;
    --self-check) SELF_CHECK=1 ;;
    --skip-old) SKIP_OLD=1 ;;
    --gpui-exe) GPUI_EXE="${2:?--gpui-exe needs a path}"; shift ;;
    --mock) MOCK="--mock" ;;
    --no-mock) MOCK="--no-mock" ;;
    --states) STATES="${2:?--states needs a value}"; shift ;;
    --mask-top) MASK_TOP="${2:?--mask-top needs a value}"; shift ;;
    -h|--help) sed -n '2,12p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 64 ;;
  esac
  shift
done

need_cmd() { command -v "$1" >/dev/null 2>&1 || { echo "error: $1 not found in PATH" >&2; exit 1; }; }
need_cmd node
need_cmd uv

# Playwright (JS deps of the harness itself).
if [ ! -d node_modules/playwright ]; then
  echo "==> installing harness node deps (playwright)"
  npm install --no-audit --no-fund
fi

# Vite deps of the old launcher (node_modules is gitignored).
if [ ! -d "$LAUNCHER_DIR/node_modules" ]; then
  echo "==> installing old launcher node deps"
  (cd "$LAUNCHER_DIR" && npm ci --ignore-scripts --no-audit --no-fund && node scripts/patch-skin-renderer.js)
fi

capture_old() { # $1 = output dir
  local out="$1"
  local args=(--out "$out")
  [ -n "$STATES" ] && args+=(--states "$STATES")
  echo "==> capturing old launcher -> $out"
  node capture/capture-old.mjs "${args[@]}"
}

if [ "$SELF_CHECK" = 1 ]; then
  capture_old out/old
  capture_old out/self
  echo "==> comparing the two old captures (expect ~1.0)"
  uv run compare/compare.py --a out/old --b out/self --out out/report-self \
    --min-ssim 0.995 --min-hist 0.99 --min-edge 0.9
  exit $?
fi

[ "$SKIP_OLD" = 1 ] || capture_old out/old

if [ "$UPDATE_GOLDEN" = 1 ]; then
  echo "==> updating golden baseline"
  uv run compare/compare.py --mode update-golden --a out/old --golden golden
  uv run compare/compare.py --mode golden --a out/old --golden golden --out out/report-golden || true
  if [ -f out/report-golden/report.json ]; then
    cp out/report-golden/report.json golden/report.json
  fi
  echo "golden baseline updated: $ROOT/golden"
  exit 0
fi

if [ "$OLD_ONLY" = 1 ]; then
  if [ -f golden/old/main.png ] || [ -d golden/old ]; then
    echo "==> old-only: checking capture against golden"
    uv run compare/compare.py --mode golden --a out/old --golden golden --out out/report
    exit $?
  fi
  echo "==> old-only: no golden baseline yet, writing capture inventory"
  mkdir -p out/report
  node -e '
    const fs = require("fs"), path = require("path"), crypto = require("crypto");
    const dir = "out/old";
    const states = fs.readdirSync(dir).filter(f => f.endsWith(".png")).sort().map(f => {
      const p = path.join(dir, f), buf = fs.readFileSync(p);
      return { state: f.replace(/\.png$/, ""), file: p, bytes: buf.length, sha256: crypto.createHash("sha256").update(buf).digest("hex") };
    });
    fs.writeFileSync(path.join("out/report/report.json"), JSON.stringify({ generatedAt: new Date().toISOString(), mode: "old-only", states }, null, 2) + "\n");
    console.log("report: out/report/report.json");
  '
  exit 0
fi

# Full run: new side next.
NEW_ARGS=(--out out/new)
[ -n "$GPUI_EXE" ] && NEW_ARGS+=(--exe "$GPUI_EXE")
[ -n "$MOCK" ] && NEW_ARGS+=("$MOCK")
echo "==> capturing new GPUI launcher"
node capture/capture-new.mjs "${NEW_ARGS[@]}"

echo "==> comparing old vs new"
COMPARE_ARGS=(--a out/old --b out/new --out out/report)
[ "$MASK_TOP" != 0 ] && COMPARE_ARGS+=(--mask-top "$MASK_TOP")
uv run compare/compare.py "${COMPARE_ARGS[@]}"
