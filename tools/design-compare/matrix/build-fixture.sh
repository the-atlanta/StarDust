#!/usr/bin/env bash
# Сборка GPUI для стенда сравнения (ввод фикстуры нужен локально пропатченный gpui).
# Cargo.lock возвращается как был; готовый exe кладётся туда, откуда его берёт night.ps1.
cd "$(dirname "$0")/../../.." || exit 1
out=tools/design-compare/out
cp Cargo.lock "$out/Cargo.lock.keep"
CARGO_PROFILE_DEV_OPT_LEVEL=3 cargo build -p stardust-gpui --features fixture-input --target-dir target/night \
  --config "patch.crates-io.gpui.path='$out/gpui-patched'"
code=$?
cp "$out/Cargo.lock.keep" Cargo.lock
[ $code = 0 ] && cp target/night/debug/stardust-gpui.exe "$out/night-bin/night-gpui.exe" && echo BUILT
exit $code
