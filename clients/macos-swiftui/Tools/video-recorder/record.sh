#!/bin/sh
# Builds the recorder and a Debug app, then records into out/videos.
set -eu
cd "$(dirname "$0")/../.."
export DEVELOPER_DIR="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
work="${1:-${TMPDIR:-/tmp}/stardust-video}"
mkdir -p "$work" out/videos
xcodebuild -project Stardust.xcodeproj -scheme StardustMac -configuration Debug \
  -destination platform=macOS -derivedDataPath "$work/dd" -quiet build
xcrun swiftc -o "$work/recorder" Tools/video-recorder/*.swift
exec caffeinate -d -u "$work/recorder" "$work/dd/Build/Products/Debug/Stardust.app" \
  "$PWD/../../target/release/stardust-core" "$work" "$PWD/out/videos"
