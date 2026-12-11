#!/bin/sh
set -eu

package=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
proto="$package/../../proto"
output="$package/Sources/StardustClient/Generated"

mkdir -p "$output"
# GRPC Swift 2 client stubs and SwiftProtobuf messages. Both protoc plugins
# must be on PATH; see README.md for the versions and build commands.
protoc -I "$proto" --swift_out="$output" --swift_opt=Visibility=Internal \
    --grpc-swift-2_out="$output" --grpc-swift-2_opt=Visibility=Internal,Server=false \
    "$proto/stardust/core/v1/core.proto"
