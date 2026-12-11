# stardust-cli

Small Python CLI that talks to the local Stardust core (gRPC loopback).
The core is the supervisor/broker for launcher designs: it spawns
variant binaries detached (only allowlisted paths from its own
configuration — `STARDUST_LAUNCHER_PATH_MACOS` /
`STARDUST_LAUNCHER_PATH_GPUI`) and stops only a launcher it tracks,
and only when the core reports it safe to stop or the caller passes
`--force`. The CLI itself never spawns or kills processes.

## Install

Requires Python 3.10+ and the `grpcio` package:

```sh
pip install grpcio
```

The generated stubs in `stardust_proto/core/v1/` (`core_pb2.py`,
`core_pb2_grpc.py`) were generated from `proto/stardust/core/v1/core.proto`
with `grpc_tools.protoc`. The output directory is renamed from
`stardust/` to `stardust_proto/` so the package cannot shadow the
`stardust.py` entry point, and the import in `core_pb2_grpc.py` is
patched accordingly:

```sh
python3 -m grpc_tools.protoc -I ../../proto \
    --python_out=. --grpc_python_out=. stardust/core/v1/core.proto
mv stardust stardust_proto
sed -i '' 's/from stardust.core.v1 import/from stardust_proto.core.v1 import/' \
    stardust_proto/core/v1/core_pb2_grpc.py
```

## Usage

```sh
# Core snapshot: version, protocol, demo flag, safe_to_stop, active ops
python3 stardust.py core status

# Launch a design detached via the core (idempotent for the same design)
python3 stardust.py launcher open macos
python3 stardust.py launcher open legacy        # alias for gpui

# Switch design: core stops the tracked launcher (when safe) and
# detached-launches the other variant. --force overrides unsafe.
python3 stardust.py launcher switch gpui
python3 stardust.py launcher switch native --force

# Tracked launcher state / stop it
python3 stardust.py launcher state
python3 stardust.py launcher kill
python3 stardust.py launcher kill --force
```

Variant aliases: `macos|native|mac`, `gpui|legacy`.
Address: `--addr`, else `$STARDUST_GRPC_ADDR`, else `127.0.0.1:47627`.

Output is `key=value` lines. Exit codes: `0` ok, `1` core RPC error
(the stable core code, e.g. `launcher.unsafe_to_stop`, is printed),
`2` usage error or unreachable core.
