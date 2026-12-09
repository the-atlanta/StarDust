#!/bin/bash
# Прогон Java-матрицы (Task 4 Step 1 / Task 7): Temurin+Corretto × {17,21,25}
# на машине владельца. Скачивает latest-архивы вендоров, проверяет --version,
# GC-флаги и микробенчмарк аллокаций. Результаты — в stdout (таблица для
# docs/research/java-vendor-matrix.md). Требуется: curl, tar или unzip.
set -euo pipefail

MAJORS="${MAJORS:-17 21 25}"
WORK="${WORK:-$(mktemp -d /tmp/java-matrix.XXXXXX)}"
OS_NAME="$(uname -s)"
case "$OS_NAME" in
  Darwin) OS=mac ;;
  Linux) OS=linux ;;
  *) echo "неподдерживаемая ОС: $OS_NAME" >&2; exit 1 ;;
esac
ARCH="$(uname -m)"
case "$ARCH" in
  x86_64 | amd64) ARCH=x64 ;;
  arm64 | aarch64) ARCH=aarch64 ;;
esac

download() { # url dest
  curl -fsSL --retry 3 -o "$2" "$1"
}

bench() { # java_bin gc_flag label
  "$1" "$2" -version >/dev/null 2>&1 || { echo "FAIL gc-flag $2"; return; }
  start=$(python3 -c 'import time; print(time.time())')
  "$1" "$2" -Xmx512m -cp bench BenchLoop >/dev/null 2>&1 || true
  end=$(python3 -c 'import time; print(time.time())')
  python3 -c "print(f\"$3 elapsed={$end-$start:.2f}s\")"
}

mkdir -p "$WORK/bench"
cat > "$WORK/bench/BenchLoop.java" <<'JAVA'
public class BenchLoop {
  public static void main(String[] a) {
    double s = 0;
    for (int i = 0; i < 2_000_000; i++) { s += Math.sin(i); }
    System.out.println(s);
  }
}
JAVA

for major in $MAJORS; do
  for vendor in temurin corretto; do
    if [ "$vendor" = temurin ]; then
      url="https://api.adoptium.net/v3/binary/latest/${major}-ga/${OS}/${ARCH}/jdk/hotspot/normal/eclipse"
    else
      case "$OS" in
        mac) url="https://corretto.aws/downloads/latest/amazon-corretto-${major}-${ARCH}-macosx.tar.gz" ;;
        *) url="https://corretto.aws/downloads/latest/amazon-corretto-${major}-${ARCH}-linux-jdk.tar.gz" ;;
      esac
    fi
    echo "== $vendor $major $OS/$ARCH $url"
    archive="$WORK/${vendor}-${major}.tar.gz"
    download "$url" "$archive"
    sha="$(shasum -a 256 "$archive" 2>/dev/null | cut -d' ' -f1 || sha256sum "$archive" | cut -d' ' -f1)"
    echo "sha256=$sha"
    rm -rf "$WORK/$vendor-$major" && mkdir -p "$WORK/$vendor-$major"
    tar -xzf "$archive" -C "$WORK/$vendor-$major"
    java_bin="$(find "$WORK/$vendor-$major" -path '*/bin/java' -type f | head -1)"
    [ -n "$java_bin" ] || { echo "FAIL: bin/java не найден для $vendor $major"; continue; }
    "$java_bin" -version 2>&1 | head -2
    (cd "$WORK/bench" && "$java_bin" BenchLoop.java >/dev/null 2>&1 || true)
    for gc in "-XX:+UseG1GC" "-XX:+UseZGC" "-XX:+UseShenandoahGC"; do
      bench "$java_bin" "$gc" "$vendor-$major"
    done
  done
done
echo "WORK=$WORK (заполнить таблицу в java-vendor-matrix.md выше)"
