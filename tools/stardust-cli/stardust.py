#!/usr/bin/env python3
"""Stardust CLI: talk to the local core's LauncherService/CoreService.

The core is the supervisor/broker: it launches launcher designs
detached and stops the tracked one safely when switching. This CLI
only sends commands; it never spawns or kills processes itself.

Usage:
    stardust core status
    stardust launcher open    <macos|gpui> [--force]   (alias: launch)
    stardust launcher switch  <macos|gpui> [--force]
    stardust launcher state
    stardust launcher kill    [--force]

Variant aliases: macos|native|mac -> macos, gpui|legacy -> gpui.
Address: --addr takes precedence, else $STARDUST_GRPC_ADDR,
else 127.0.0.1:47627.  --force is required to stop a launcher while
the core reports it unsafe (game running / operations active).

Requires the `grpcio` pip package (see README.md in this directory).
Exit codes: 0 ok, 1 core RPC error, 2 usage/unavailable core.
"""

import argparse
import os
import sys

DEFAULT_ADDR = "127.0.0.1:47627"
VARIANTS = {
    "macos": "macos",
    "native": "macos",
    "mac": "macos",
    "gpui": "gpui",
    "legacy": "gpui",
}


def load_stubs():
    """Import grpc + generated stubs, with a friendly error when missing."""
    try:
        import grpc  # noqa: F401
    except ImportError:
        print(
            "error: the `grpcio` package is not installed.\n"
            "Install it with:  pip install grpcio\n"
            "(see tools/stardust-cli/README.md)",
            file=sys.stderr,
        )
        raise SystemExit(2)
    # Generated stubs live in stardust_proto/ (renamed from the proto
    # package `stardust` so it cannot shadow this very file).
    from stardust_proto.core.v1 import core_pb2, core_pb2_grpc

    return grpc, core_pb2, core_pb2_grpc


def variant_arg(text):
    key = text.strip().lower()
    if key not in VARIANTS:
        raise argparse.ArgumentTypeError(
            f"unknown variant {text!r} (want macos|gpui, aliases native|legacy)"
        )
    return VARIANTS[key]


def print_kv(**fields):
    for key, value in fields.items():
        print(f"{key}={value}")


def rpc_error(err):
    """Print a core RPC error (message carries the stable error code)."""
    code = err.code().name if hasattr(err, "code") else "UNKNOWN"
    detail = err.details() if hasattr(err, "details") else str(err)
    print(f"error: {detail} (grpc {code})", file=sys.stderr)
    if "launcher.unsafe_to_stop" in str(detail):
        print("hint: retry with --force to stop the launcher anyway", file=sys.stderr)
    if "launcher.already_running" in str(detail):
        print("hint: another design is running; use `launcher switch`", file=sys.stderr)
    return 1


def cmd_core_status(args, grpc, pb, stubs):
    core = stubs.CoreServiceStub(args.channel)
    version = core.GetVersion(pb.Empty(), timeout=10)
    health = core.Health(pb.Empty(), timeout=10)
    print_kv(
        serving=str(health.serving).lower(),
        core=version.core,
        protocol=version.protocol,
        demo_mode=str(bool(version.demo_mode)).lower(),
        safe_to_stop=str(health.safe_to_stop).lower(),
        active_operations=health.active_operations,
        game_running=str(health.game_running).lower(),
    )
    return 0


def cmd_launcher_open(args, grpc, pb, stubs):
    launcher = stubs.LauncherServiceStub(args.channel)
    variant = getattr(pb, f"LAUNCHER_VARIANT_{args.variant.upper()}")
    resp = launcher.LaunchLauncher(pb.LaunchLauncherRequest(variant=variant), timeout=15)
    print_kv(pid=resp.pid, variant=args.variant)
    return 0


def cmd_launcher_switch(args, grpc, pb, stubs):
    launcher = stubs.LauncherServiceStub(args.channel)
    variant = getattr(pb, f"LAUNCHER_VARIANT_{args.variant.upper()}")
    resp = launcher.SwitchLauncher(
        pb.SwitchLauncherRequest(variant=variant, force=args.force), timeout=30
    )
    print_kv(
        pid=resp.pid,
        variant=args.variant,
        killed_previous=str(resp.killed_previous).lower(),
    )
    return 0


def cmd_launcher_state(args, grpc, pb, stubs):
    launcher = stubs.LauncherServiceStub(args.channel)
    state = launcher.GetLauncherState(pb.GetLauncherStateRequest(), timeout=10)
    names = {0: "unspecified", 1: "macos", 2: "gpui"}
    print_kv(
        alive=str(state.alive).lower(),
        pid=state.pid,
        variant=names.get(state.variant, str(state.variant)),
        started_at_ms=state.started_at_ms,
        safe_to_stop=str(state.safe_to_stop).lower(),
    )
    return 0


def cmd_launcher_kill(args, grpc, pb, stubs):
    launcher = stubs.LauncherServiceStub(args.channel)
    resp = launcher.KillLauncher(pb.KillLauncherRequest(force=args.force), timeout=15)
    print_kv(killed=str(resp.killed).lower())
    return 0


def build_parser():
    parser = argparse.ArgumentParser(prog="stardust", description=__doc__.splitlines()[0])
    parser.add_argument(
        "--addr",
        default=os.environ.get("STARDUST_GRPC_ADDR", DEFAULT_ADDR),
        help="core gRPC address (default: $STARDUST_GRPC_ADDR or 127.0.0.1:47627)",
    )
    sub = parser.add_subparsers(dest="command", required=True)

    p_core = sub.add_parser("core", help="core commands")
    core_sub = p_core.add_subparsers(dest="core_command", required=True)
    core_sub.add_parser("status", help="version + health snapshot").set_defaults(func=cmd_core_status)

    p_launch = sub.add_parser("launcher", help="launcher supervision via the core")
    launch_sub = p_launch.add_subparsers(dest="launcher_command", required=True)

    p_open = launch_sub.add_parser("open", help="launch a design detached (core-supervised)")
    p_open.add_argument("variant", type=variant_arg, help="macos|gpui (aliases: native|legacy)")
    p_open.add_argument("--force", action="store_true", help="accepted for symmetry; open never kills")
    p_open.set_defaults(func=cmd_launcher_open)

    p_launch_alias = launch_sub.add_parser("launch", help="alias of open")
    p_launch_alias.add_argument("variant", type=variant_arg, help="macos|gpui (aliases: native|legacy)")
    p_launch_alias.add_argument("--force", action="store_true", help="accepted for symmetry; open never kills")
    p_launch_alias.set_defaults(func=cmd_launcher_open)

    p_switch = launch_sub.add_parser("switch", help="stop current design safely, launch the other")
    p_switch.add_argument("variant", type=variant_arg, help="macos|gpui (aliases: native|legacy)")
    p_switch.add_argument(
        "--force",
        action="store_true",
        help="stop the current launcher even when the core says unsafe",
    )
    p_switch.set_defaults(func=cmd_launcher_switch)

    launch_sub.add_parser("state", help="tracked launcher state").set_defaults(func=cmd_launcher_state)

    p_kill = launch_sub.add_parser("kill", help="stop the tracked launcher (safe or --force)")
    p_kill.add_argument("--force", action="store_true", help="kill even when unsafe")
    p_kill.set_defaults(func=cmd_launcher_kill)
    return parser


def main(argv=None):
    args = build_parser().parse_args(argv)
    grpc, pb, stubs = load_stubs()
    args.channel = grpc.insecure_channel(args.addr)
    try:
        return args.func(args, grpc, pb, stubs)
    except grpc.RpcError as err:
        return rpc_error(err)


if __name__ == "__main__":
    raise SystemExit(main())
