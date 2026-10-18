#!/usr/bin/env bash
# R1 memory bench suite. Использование: ./run.sh | tee logs/full.log
set -u
cd "$(dirname "$0")"
# изоляция от CARGO_PROFILE_RELEASE_* в окружении (ломает сборку без cargo-features)
for v in $(env | grep -o '^CARGO_PROFILE_[A-Z_]*' ); do unset "$v"; done

echo "### build"
cargo build --release --no-default-features --features alloc_system  --target-dir target/sys 2>&1 | grep -E '^error|Finished'
cargo build --release --no-default-features --features alloc_mimalloc --target-dir target/mim 2>&1 | grep -E '^error|Finished'
cargo build --release --no-default-features --features alloc_jemalloc --target-dir target/jem 2>&1 | grep -E '^error|Finished'

for a in sys mim jem; do
  echo; echo "### [$a] churn";   ./target/$a/release/r1bench churn
  echo; echo "### [$a] spike";   ./target/$a/release/r1bench spike
  echo; echo "### [$a] trimtest"; ./target/$a/release/r1bench trimtest
done
echo; echo "### [sys] churn --trim"; ./target/sys/release/r1bench churn --trim

for a in sys mim jem; do
  echo; echo "### [$a] settle 12s"; ./target/$a/release/r1bench settle 12
done
echo; echo "### [mim] settle PURGE_DELAY=0"; MIMALLOC_PURGE_DELAY=0 ./target/mim/release/r1bench settle 12
echo; echo "### [jem tuned] build + settle 12s (background_thread, decay 1s)"
cargo build --release --no-default-features --features jem_tune --target-dir target/jemt 2>&1 | grep -E '^error|Finished'
./target/jemt/release/r1bench settle 12

B=./target/sys/release/r1bench
echo; echo "### data structures (system allocator, свежий процесс на вариант)"
for v in string compact smart interner lasso; do echo "--- strings $v"; $B strings $v; done
for v in vec smallvec; do echo "--- vecs $v"; $B vecs $v; done
for v in aos soa; do echo "--- soa $v"; $B soa $v; done
for v in bump typed boxed; do echo "--- arena $v"; $B arena $v; done
