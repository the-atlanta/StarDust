#!/usr/bin/env bash
# Сборка стороны B: rust-core (rcj) → релокация keyword-пакетов → gradle-шим.
set -euo pipefail
cd "$(dirname "$0")"

export JAVA_HOME="${JAVA_HOME:-$HOME/.hermes/cache/scratch/spike001/jdk-21.0.12.1+1}"
export PATH="$JAVA_HOME/bin:$PATH"

echo "== 1/4 cargo jvm package (rust-core)"
cd rust-core
cargo jvm package --lib --release --output stardust-core.jar
cd ..

echo "== 2/4 relocate (ASM)"
A="$HOME/.gradle/caches/modules-2/files-2.1/org.ow2.asm"
CP="$A/asm/9.8/dc19ecb3f7889b7860697215cae99c0f9b6f6b4b/asm-9.8.jar:$A/asm-commons/9.8/36e4d212970388e5bd2c5180292012502df461bb/asm-commons-9.8.jar:$A/asm-tree/9.8/18419ca5b77a2f81097c741e7872e6ab8d2f40d/asm-tree-9.8.jar"
cd tools
[ -f RelocateRj.class ] && rm -f RelocateRj.class
javac -cp "$CP" RelocateRj.java
java -cp "$CP:." RelocateRj ../rust-core/stardust-core.jar ../rust-core/stardust-core-relocated.jar
cp ../rust-core/stardust-core-relocated.jar ../shim/libs/stardust-core.jar
cd ..

echo "== 3/4 gradle build (shim)"
cd shim
./gradlew build --console=plain -x test
cd ..

echo "== 4/4 deploy"
cp shim/build/libs/stardust-rs-0.1.0.jar ../stand/mod-b.jar
echo "BUILT → stand/mod-b.jar"
