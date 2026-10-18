#!/usr/bin/env bash
# Матрица размера бинаря и RSS hello-world. Запуск: bash matrix.sh | tee ../logs/matrix.log
set -u
cd "$(dirname "$0")"
# изоляция от CARGO_PROFILE_RELEASE_* в окружении вызывающего шелла
for v in $(env | grep -o '^CARGO_PROFILE_[A-Z_]*'); do unset "$v"; done
OUT=out; rm -rf "$OUT" t; mkdir -p "$OUT"

measure() { # $1=name $2=binpath
  local name="$1" bin="$2"
  local sz; sz=$(stat -c%s "$bin")
  local rss; rss=$("$bin" --sleep 1 | grep -oP 'self_rss=\K[0-9]+')
  local dyn; dyn=$(ldd "$bin" 2>/dev/null | wc -l)
  printf "%-28s size=%8dB rss=%6sK ldd_lines=%s\n" "$name" "$sz" "${rss:-?}" "$dyn"
}

build() { # $1=name $2=targetdir $3=target extra env через окружение вызывающего
  local name="$1" td="$2" tgt="$3"
  cargo build --release -q --target-dir "t/$td" ${tgt:+--target "$tgt"} 2>err.log || { echo "FAIL $name"; cat err.log; return; }
  local bin="t/$td/${tgt:+$tgt/}release/hello"
  cp "$bin" "$OUT/$name"
  measure "$name" "$bin"
  # VAR=x build ... для shell-функции ПРОТЕКАЕТ в последующие вызовы — чистим ПОСЛЕ
  for v in $(env | grep -o '^CARGO_PROFILE_[A-Z_]*'); do unset "$v"; done
}

echo "### gnu dynamic"
build 01-baseline        01 ""
CARGO_PROFILE_RELEASE_OPT_LEVEL=z build 02-opt-z 02 ""
CARGO_PROFILE_RELEASE_OPT_LEVEL=s build 03-opt-s 03 ""
CARGO_PROFILE_RELEASE_LTO=thin    build 04-lto-thin 04 ""
CARGO_PROFILE_RELEASE_LTO=fat     build 05-lto-fat 05 ""
CARGO_PROFILE_RELEASE_PANIC=abort build 06-panic-abort 06 ""
CARGO_PROFILE_RELEASE_STRIP=symbols build 07-strip 07 ""
CARGO_PROFILE_RELEASE_OPT_LEVEL=z CARGO_PROFILE_RELEASE_LTO=fat \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_PANIC=abort \
  CARGO_PROFILE_RELEASE_STRIP=symbols build 08-sizemax 08 ""

echo "### gnu build-std (nightly, std opt-level=z, panic=immediate-abort)"
CARGO_PROFILE_RELEASE_OPT_LEVEL=z CARGO_PROFILE_RELEASE_LTO=fat \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_STRIP=symbols \
  CARGO_PROFILE_RELEASE_PANIC=immediate-abort \
  cargo build --release -q --target-dir t/09 \
    -Z build-std=std,panic_abort 2>err.log \
  && cp t/09/release/hello "$OUT/09-buildstd" && measure 09-buildstd t/09/release/hello || { echo FAIL 09; cat err.log; }
for v in $(env | grep -o '^CARGO_PROFILE_[A-Z_]*'); do unset "$v"; done

echo "### musl static"
build 10-musl-baseline   10 x86_64-unknown-linux-musl
CARGO_PROFILE_RELEASE_OPT_LEVEL=z CARGO_PROFILE_RELEASE_LTO=fat \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_PANIC=abort \
  CARGO_PROFILE_RELEASE_STRIP=symbols build 11-musl-sizemax 11 x86_64-unknown-linux-musl
CARGO_PROFILE_RELEASE_OPT_LEVEL=z CARGO_PROFILE_RELEASE_LTO=fat \
  CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_STRIP=symbols \
  CARGO_PROFILE_RELEASE_PANIC=immediate-abort \
  cargo build --release -q --target-dir t/12 --target x86_64-unknown-linux-musl \
    -Z build-std=std,panic_abort 2>err.log \
  && cp t/12/x86_64-unknown-linux-musl/release/hello "$OUT/12-musl-buildstd" \
  && measure 12-musl-buildstd t/12/x86_64-unknown-linux-musl/release/hello || { echo FAIL 12; cat err.log; }
for v in $(env | grep -o '^CARGO_PROFILE_[A-Z_]*'); do unset "$v"; done

echo "### allocator overhead (gnu, baseline profile)"
cargo build --release -q --target-dir t/mim --features alloc_mimalloc 2>err.log \
  && measure hello-mimalloc t/mim/release/hello || cat err.log
cargo build --release -q --target-dir t/jem --features alloc_jemalloc 2>err.log \
  && measure hello-jemalloc t/jem/release/hello || cat err.log

if command -v upx >/dev/null; then
  upx -9 -o "$OUT/08-sizemax.upx" "$OUT/08-sizemax" >/dev/null 2>&1 \
    && measure 08-sizemax-upx "$OUT/08-sizemax.upx"
fi
