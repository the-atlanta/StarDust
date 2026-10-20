#!/bin/sh
# Каноничная сборка watcher'а (SPEC §2.7/§2.20).
# build-std-конфиг живёт в crates/stardust-watcher/.cargo/ и подхватывается
# только когда cwd = member-дира — поэтому cd обязателен.
# Результат: target/x86_64-unknown-linux-musl/watcher/stardust-watcher
# Ожидание: бинарь ~67 КБ, RSS 92–96 КБ (self-measured, замер scripts/ ниже).
set -e
export PATH="$HOME/.local/bin:$PATH" # ld.lld = симлинк на rust-lld
cd "$(dirname "$0")/../crates/stardust-watcher"
cargo build --profile watcher --target x86_64-unknown-linux-musl
BIN=../../target/x86_64-unknown-linux-musl/watcher/stardust-watcher
echo "built: $BIN ($(stat -c%s "$BIN") bytes)"