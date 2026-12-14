#!/usr/bin/env bash
# Сборка релиза macOS-версии установщика StarDust (запускать на Mac):
#   ./installer/package-macos.sh [версия]
# Версия по умолчанию — workspace.version из корневого Cargo.toml.
# Параллельный скрипт — installer/package-windows.ps1; стадии зеркалят его.
# Нужны: cargo, zip, sips, iconutil, codesign (все штатные на macOS).
# Приватный ключ подписи манифестов — STARDUST_SIGNING_SEED_HEX
# (без него скрипт подпишет тестовым ключом и честно предупредит).
# Телеметрия ОБТ запекается в бинари из env вызывающего (в git ключей нет):
#   STARDUST_HYPERDX_ENDPOINT=https://telemetry.qsx.ltd/v1/logs
#   STARDUST_HYPERDX_API_KEY=<ingestion key>
# Уровень по умолчанию для ОБТ — debug, окружение — obt (задаём ниже, если не заданы).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [ $# -ge 1 ] && [ -n "$1" ]; then
  VERSION="$1"
else
  VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)"
fi
OUT="installer/out"
WWW="$OUT/www"
STABLE="$WWW/stable"
PAYLOAD="$OUT/payload"

# Телеметрия ОБТ: уровень debug по умолчанию (перекрывается env вызывающего);
# эндпоинт/ключ HDX приходят из env и запекаются в бинари при сборке cargo.
if [ -z "${STARDUST_TELEMETRY_LEVEL:-}" ]; then
  export STARDUST_TELEMETRY_LEVEL='debug'
fi
if [ -z "${STARDUST_HYPERDX_API_KEY:-}" ]; then
  echo "Предупреждение: STARDUST_HYPERDX_API_KEY не задан: HDX-телеметрия в пакете будет выключена" >&2
fi

echo "== 1/6 сборка ядра и GPUI =="
cargo build --release -p stardust-core -p stardust-gpui

echo "== 2/6 пакеты компонентов =="
# На macOS собираются только core и gpui: winui — Windows-клиент, его пакета
# в macOS-payload нет (winui.zip в payload не кладётся).
rm -rf "$WWW"
mkdir -p "$STABLE"

# stage dir -> zip в stable с файлом у корня архива (как Compress-Archive);
# печатает sha256 zip.
zip_hash() {
  stage_dir="$1"
  comp="$2"
  zip_path="$ROOT/$STABLE/$comp.zip"
  rm -f "$zip_path"
  (cd "$stage_dir" && zip -q "$zip_path" *)
  shasum -a 256 "$zip_path" | awk '{print $1}'
}

stage_core="$OUT/stage-core"
mkdir -p "$stage_core"
cp "target/release/stardust-core" "$stage_core/"
hash_core="$(zip_hash "$stage_core" core)"

stage_gpui="$OUT/stage-gpui"
mkdir -p "$stage_gpui"
cp "target/release/stardust-gpui" "$stage_gpui/"
hash_gpui="$(zip_hash "$stage_gpui" gpui)"

echo "== 3/6 мигратор, установщик и GUI =="
cargo build --release -p stardust-installer --bin stardust-migrate
mkdir -p "installer/assets"
# Имя ассета с .exe — контракт вшитого мигратора (main.rs), на обеих ОС:
# сборка ставит сюда настоящий бинарник платформы до сборки установщика.
cp "target/release/stardust-migrate" "installer/assets/stardust-migrate.exe"
cargo build --release -p stardust-installer --bin stardust-installer
cargo build --release -p stardust-installer --bin stardust-gui

echo "== 4/6 подпись манифестов компонентов =="
cargo build --release -p stardust-installer --bin sign-manifest
if [ -z "${STARDUST_SIGNING_SEED_HEX:-}" ]; then
  echo "Предупреждение: STARDUST_SIGNING_SEED_HEX не задан: манифесты подпишутся ТЕСТОВЫМ ключом" >&2
fi
signer="$ROOT/target/release/sign-manifest"
for comp in core gpui; do
  if [ "$comp" = "core" ]; then hash="$hash_core"; else hash="$hash_gpui"; fi
  unsigned="$OUT/manifest-$comp-unsigned.json"
  cat > "$unsigned" <<EOF
{
  "version": "$VERSION",
  "channel": "stable",
  "url": "https://star.mitsuki.cc/launcher/stable/$comp.zip",
  "sha256": "$hash",
  "signature_hex": "",
  "min_protocol": "1",
  "rollout_percent": 100,
  "mandatory": false
}
EOF
  # Подписант печатает манифест в stdout; пустой вывод — провал ниже.
  "$signer" < "$unsigned" > "$STABLE/$comp.json"
  if [ ! -s "$STABLE/$comp.json" ]; then
    echo "ОШИБКА: sign-manifest не вернул манифест для $comp" >&2
    exit 1
  fi
  rm -f "$unsigned"
done

echo "== 5/6 payload и оболочка =="
cargo build --release -p stardust-fs --bin pack-archive
rm -rf "$PAYLOAD"
mkdir -p "$PAYLOAD/modules" "$PAYLOAD/components"
# Имена модулей в payload едины на обеих ОС (спека, SDAR-список): потребители
# (шелл стадий-выше и GUI) ищут именно *.exe; собранные бинари на Mac — без
# расширения, поэтому при укладке переименовываем копии. Один и тот же файл
# установщика кладём под двумя именами: SDAR дедупит по sha256 (один blob).
cp "target/release/stardust-installer" "$PAYLOAD/modules/stardust-installer.exe"
cp "target/release/stardust-installer" "$PAYLOAD/modules/stardust-updater.exe"
cp "target/release/stardust-gui" "$PAYLOAD/modules/stardust-gui.exe"
cp "target/release/stardust-migrate" "$PAYLOAD/modules/stardust-migrate.exe"
cp "$STABLE"/* "$PAYLOAD/components/"
mkdir -p "tools"
"$ROOT/target/release/pack-archive" pack "$PAYLOAD" "tools/payload.sdar"
"$ROOT/target/release/pack-archive" list "tools/payload.sdar"
cp "tools/payload.sdar" "installer/assets/payload.sdar"
cargo build --release -p stardust-installer --bin stardust-archive

echo "== 6/6 бандл .app =="
APP="dist/StarDust Installer.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "target/release/stardust-archive" "$APP/Contents/MacOS/StarDust-Setup"
chmod +x "$APP/Contents/MacOS/StarDust-Setup"

# Иконка бандла: app.icns из assets/app.png (нет файла — рендерим PNG из логотипа).
icon_png="installer/assets/app.png"
if [ ! -f "$icon_png" ]; then
  mkdir -p "installer/assets"
  sips -s format png "installer/ui/stardust-logo.svg" --out "$icon_png" >/dev/null
  sips -z 1024 1024 "$icon_png" --out "$icon_png" >/dev/null
fi
iconset="$(mktemp -d)/app.iconset"
mkdir -p "$iconset"
make_icon() {
  # размер_файла имя_в_iconset
  sips -z "$1" "$1" "$icon_png" --out "$iconset/$2" >/dev/null
}
make_icon 16   icon_16x16.png
make_icon 32   icon_16x16@2x.png
make_icon 32   icon_32x32.png
make_icon 64   icon_32x32@2x.png
make_icon 128  icon_128x128.png
make_icon 256  icon_128x128@2x.png
make_icon 256  icon_256x256.png
make_icon 512  icon_256x256@2x.png
make_icon 512  icon_512x512.png
make_icon 1024 icon_512x512@2x.png
iconutil -c icns "$iconset" -o "$APP/Contents/Resources/app.icns"
rm -rf "$(dirname "$iconset")"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleDisplayName</key>
	<string>StarDust Installer</string>
	<key>CFBundleExecutable</key>
	<string>StarDust-Setup</string>
	<key>CFBundleIconFile</key>
	<string>app</string>
	<key>CFBundleIdentifier</key>
	<string>com.stardust.installer</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>StarDust Installer</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$VERSION</string>
	<key>LSMinimumSystemVersion</key>
	<string>11.0</string>
</dict>
</plist>
EOF

# Ad-hoc подпись: сертификата разработчика в ОБТ нет (не-цель спеки v2).
codesign --force -s - "$APP"
codesign --verify --verbose "$APP"

setup_bin="$APP/Contents/MacOS/StarDust-Setup"
echo ""
echo "Готово: $APP"
echo "  $(du -sh "$APP" | awk '{print $1}')  $APP"
ls -lh "$setup_bin" "installer/assets/payload.sdar"
echo "Установщик для тестеров: $APP"
