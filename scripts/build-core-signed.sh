#!/bin/sh
# Builds the release core and signs it with the local Apple Development
# certificate, so the Keychain keeps trusting it across rebuilds (an unsigned
# binary is trusted by hash only and re-prompts after every build).
# Own target dir and output: a running core or a plain `cargo build` is never
# touched. Run the result: target/signed/stardust-core
set -eu
cd "$(dirname "$0")/.."
identity="${STARDUST_SIGN_IDENTITY:-$(security find-identity -v -p codesigning |
    sed -n 's/.*"\(Apple Development[^"]*\)".*/\1/p' | head -1)}"
[ -n "$identity" ] || { echo "no Apple Development identity" >&2; exit 1; }
CARGO_TARGET_DIR="$PWD/target/signed-build" cargo build --release -p stardust-core
mkdir -p target/signed
cp target/signed-build/release/stardust-core target/signed/stardust-core.new
codesign --force --sign "$identity" --identifier com.stardust.core target/signed/stardust-core.new
codesign --verify --strict target/signed/stardust-core.new
# Atomic replace: a running core keeps its old file.
mv target/signed/stardust-core.new target/signed/stardust-core
echo "signed: target/signed/stardust-core"
