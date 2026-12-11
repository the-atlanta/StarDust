#!/usr/bin/env python3
"""Generate a deterministic, fully synthetic Stardust stress-log fixture.

Output is NDJSON: one JSON object per line with exactly these keys:

    timestamp  integer Unix epoch milliseconds
    source     "game" or "launcher"
    level      trace | debug | info | warn | error | unknown
    target     logger target, e.g. "stardust::render::sky"
    message    human-readable log message

The document is sized to exactly 524288 cl100k_base tokens over the full
UTF-8 byte stream, including every newline and the trailing newline, with
no chat wrapper, BOS or EOS.  cl100k_base is a pinned public tokenizer used
as a reproducible proxy: this is NOT a SubQ Savant token count.  See
README.md.

Everything is synthetic: fictional players, worlds, mods and paths.  No
real people, credentials, endpoints or captured logs are used.  All names,
numbers and messages come from a counter-based SHA-256 PRNG seeded with
SEED, so the same tiktoken encoding reproduces byte-identical output.

Usage:
    python3 generate_stress_logs.py [--output PATH] [--tokens N]

Requires tiktoken (tested with 0.14.0).
"""

from __future__ import annotations

import argparse
import hashlib
import json
from datetime import datetime, timezone
from pathlib import Path

TARGET_TOKENS = 524_288  # 512 * 1024
SEED = "stardust-stress-2026-12-08"
BASE_TS = int(datetime(2026, 11, 15, tzinfo=timezone.utc).timestamp() * 1000)
ENCODING_NAME = "cl100k_base"

LEVELS = ("trace", "debug", "info", "warn", "error", "unknown")
GAME_LEVEL_WEIGHTS = {
    "trace": 10,
    "debug": 20,
    "info": 40,
    "warn": 15,
    "error": 10,
    "unknown": 5,
}
LAUNCHER_LEVEL_WEIGHTS = {
    "trace": 8,
    "debug": 18,
    "info": 38,
    "warn": 18,
    "error": 12,
    "unknown": 6,
}


class Rng:
    """Counter-based SHA-256 PRNG: deterministic across Python versions."""

    def __init__(self, seed: str) -> None:
        self._seed = seed.encode("utf-8")
        self._counter = 0

    def _u64(self) -> int:
        digest = hashlib.sha256(
            self._seed + b":" + str(self._counter).encode("ascii")
        ).digest()
        self._counter += 1
        return int.from_bytes(digest[:8], "big")

    def below(self, n: int) -> int:
        return self._u64() % n

    def between(self, lo: int, hi: int) -> int:
        return lo + self.below(hi - lo + 1)

    def choice(self, seq):
        return seq[self.below(len(seq))]

    def chance(self, percent: int) -> bool:
        return self.below(100) < percent


PLAYERS = [
    "Mitsuki_Kagamin",
    "Sora_Pixel",
    "KazeBuilder",
    "Nox_Artisan",
    "Ирина_Луна",
    "星野ミツキ",
    "Élodie_Roux",
    "Tomas_Reed",
]
WORLDS = [
    "Мир Мицуки",
    "星屑の世界",
    "Aurora Fields",
    "Overworld",
    "Мир Звёзд",
    "Skyline Valley",
]
DIMENSIONS = [
    "minecraft:overworld",
    "minecraft:the_nether",
    "minecraft:the_end",
    "stardust:astral_plane",
]
CONSTELLATIONS = [
    "violet-veil",
    "cassiopeia-minor",
    "lumen-wreath",
    "Северная Пыль",
    "星屑の環",
    "orion-drift",
    "ember-crown",
]
SLUGS = [
    "violet_veil",
    "cassiopeia_minor",
    "lumen_wreath",
    "northern_dust",
    "star_ring",
    "orion_drift",
]
ARTIFACTS = [
    "cosmic-core-0.9.7.jar",
    "starfield-api-0.9.7.jar",
    "launcher-native-0.9.7.dylib",
    "constellation-data-2026.11.zip",
    "stardust-assets-12.zip",
]
INSTANCES = ["Мир Мицуки", "Aurora Test", "星屑テスト", "Default"]
EVENTS = [
    "sky_state",
    "star_twinkle",
    "chunk_dirty",
    "profile_changed",
    "download_progress",
    "telemetry_queued",
]
FILES = [
    "config/stardust.json",
    "config/sky_events.toml",
    "instances/aurora/instance.json",
    "logs/latest.log",
]
REASONS = [
    "timeout while reading artifact index",
    "checksum mismatch",
    "connection reset",
    "manifest entry not found",
    "disk quota exceeded",
    "unexpected end of stream",
]
DRIVERS = ["Apple M4 Pro / Metal", "Mesa 24.2", "NVIDIA 560.94", "Intel Iris Xe"]
UNIFORMS = ["uStarPhase", "uSkyTint", "uConstellationMask", "uTwinkle"]
DETAILS = [
    "mesh buffer was already released",
    "unexpected particle batch size",
    "shader program not linked",
    "section is outside build height",
]
LOCALES = ["ru_ru", "ja_jp", "zh_cn", "ar_sa", "de_de", "pt_br", "fr_fr"]
PROFILES = ["stable", "beta", "nightly", "default"]
CHANNELS = ["stable", "beta", "canary"]
PLATFORMS = ["macos-aarch64", "windows-x86_64", "linux-x86_64"]

GAME_TARGETS = [
    "stardust::render::sky",
    "stardust::render::chunk",
    "stardust::worldgen::constellation",
    "stardust::particle",
    "stardust::network::payload",
    "stardust::config",
    "stardust::locale",
    "stardust::server::tick",
]
LAUNCHER_TARGETS = [
    "launcher::download",
    "launcher_lib::auth",
    "launcher_lib::instance",
    "launcher::ipc",
    "launcher::process",
    "launcher::settings",
    "launcher::update",
    "launcher_lib::content",
]

GAME_TEMPLATES = {
    "trace": [
        "tick {tick}: sky dome update took {ms} ms ({stars} stars visible)",
        "particle emitter '{emitter}' spawned {n} particles at ({x}, {y}, {z})",
        "constellation cache hit for '{constellation}' (age {ticks} ticks)",
        "render pass {pass_name}: {draws} draws, {verts} vertices",
        "chunk mesh upload section ({cx}, {cy}, {cz}) took {ms} ms",
        "sky event '{event}' dispatched to {n} listeners",
    ],
    "debug": [
        "Chunk section ({cx}, {cy}, {cz}) queued for mesh rebuild (dirty layers: {layers})",
        "Loaded constellation '{constellation}' from data/stardust/constellations/{slug}.json",
        "Sky shader uniform {uniform} set to {phase}",
        "Player '{player}' entered dimension {dimension} at ({x}, {y}, {z})",
        "Scheduled starfield twinkle event in {ticks} ticks (priority {priority})",
        "Resolved stardust config value {key}={value} from {source_kind}",
        "Locale {locale} applied: {strings} strings, {missing} missing keys",
    ],
    "info": [
        "Stardust {version} initialized for Minecraft {mc_version} (profile: {profile})",
        "Loaded {count} constellation definitions in {ms} ms",
        "World '{world}' joined: dimension {dimension}, seed hash {seedhash}",
        "Applied locale {locale}: {strings} strings loaded",
        "Registered {count} sky events and {count2} particle emitters",
        "Server tick average {tps} TPS over last {seconds}s ({players} players online)",
        "日本語ロケールを適用しました: {strings} 件の文字列を読み込み",
        "تم تطبيق اللغة {locale}: {strings} سلسلة نصية",
    ],
    "warn": [
        "Skipping constellation '{constellation}': missing texture stardust:textures/constellation/{slug}.png",
        "Chunk mesh rebuild took {ms} ms for section ({cx}, {cy}, {cz}) (budget {budget} ms)",
        "Unknown block entity key 'stardust:{key}' at ({x}, {y}, {z}); using fallback renderer",
        "Particle count {n} exceeds soft cap {cap}; dropping oldest {dropped}",
        "Locale {locale} is missing {missing} keys; falling back to en_us",
        "Starfield shader uniform '{uniform}' not found (driver: {driver})",
    ],
    "error": [
        "Failed to bind starfield shader: GL error {gl} at uniform {uniform}",
        "Could not load constellation '{constellation}': invalid JSON at line {line}, column {col}",
        "Chunk mesh upload failed for section ({cx}, {cy}, {cz}): buffer allocation returned null",
        "Disconnected from integrated server: {reason}",
        "Exception in sky render thread: java.lang.IllegalStateException: {detail}",
    ],
    "unknown": [
        "Received custom payload 'stardust:{event}' with {bytes} bytes; decoder not registered",
        "Unrecognized sky event type '{event}'; ignoring",
        "Unknown log level marker '{marker}' from game bridge; treating as unknown",
        "🌟 Unmapped sky packet id {n}; payload preserved for diagnostics",
    ],
}

LAUNCHER_TEMPLATES = {
    "trace": [
        "ipc: launcher -> game handshake frame {frame}/{total} ({bytes} bytes)",
        "download: artifact {artifact} already cached ({size} MiB)",
        "profile: resolved variable game_directory -> {path_like}",
        "process: spawned child pid {pid} with {args} arguments",
        "net: request completed in {ms} ms (status {status}, {bytes} bytes)",
        "jvm: parsed {n} arguments from user_jvm_args.txt",
    ],
    "debug": [
        "instance::validate: {count} libraries checked, {missing} missing",
        "download::queue: enqueued {count} artifacts for profile '{profile}'",
        "auth::session: refreshed session for account '{account}' (expires in {minutes} min)",
        "settings: loaded {count} values from config (schema {schema})",
        "content::scan: found {count} mods in {path_like}",
        "ipc: received event '{event}' with {bytes} bytes",
    ],
    "info": [
        "stardust_launcher {version} starting (channel: {channel}, platform: {platform})",
        "Resolved profile '{profile}': Minecraft {mc_version}, loader {loader_version}",
        "Launching instance '{instance}' with {mods} mods ({memory} MiB heap)",
        "Update check complete: {status} (current {version})",
        "Downloaded {count} artifacts ({size} MiB) in {ms} ms",
        "Game process exited with code {code} after {seconds}s",
        "Профиль «{profile}» применён: Minecraft {mc_version}",
    ],
    "warn": [
        "Session refresh deferred (rate limited); retrying in {seconds}s (attempt {attempt}/{max})",
        "Manifest signature metadata missing for artifact '{artifact}'; continuing with size check",
        "Instance '{instance}' uses {count} mods with duplicate ids; keeping highest version",
        "Java runtime {major} is older than recommended {recommended}; some mods may fail",
        "Disk space low: {free} MiB available, {needed} MiB recommended",
        "IPC frame {frame} arrived late by {ms} ms",
    ],
    "error": [
        "instance::validate: missing library 'com.stardust:cosmic-core:{version}'; repair suggested",
        "Download failed for artifact '{artifact}' after {attempts} attempts ({reason})",
        "Could not start game process: {reason}",
        "Config parse error in {file}: expected ':' at line {line}",
        "Auth flow failed: {reason}",
    ],
    "unknown": [
        "Received unrecognized launcher event '{event}'; ignoring",
        "Unknown manifest schema version {schema}; falling back to v1 parser",
        "Unmapped log level '{marker}' from tracing subscriber; using unknown",
        "⚡ Unhandled IPC opcode {n}; frame stored for diagnostics",
    ],
}

TEMPLATES = {"game": GAME_TEMPLATES, "launcher": LAUNCHER_TEMPLATES}
TARGETS = {"game": GAME_TARGETS, "launcher": LAUNCHER_TARGETS}
WEIGHTS = {"game": GAME_LEVEL_WEIGHTS, "launcher": LAUNCHER_LEVEL_WEIGHTS}


def weighted_level(rng: Rng, weights: dict) -> str:
    roll = rng.below(sum(weights.values()))
    for name, weight in weights.items():
        if roll < weight:
            return name
        roll -= weight
    return "info"


def make_values(rng: Rng) -> dict:
    return {
        "tick": rng.between(1, 24000),
        "ms": rng.between(1, 480),
        "stars": rng.between(200, 18000),
        "emitter": rng.choice(
            ["shooting-star", "dust-mote", "constellation-glow", "aurora-ribbon"]
        ),
        "n": rng.between(1, 4096),
        "x": rng.between(-2048, 2048),
        "y": rng.between(-64, 320),
        "z": rng.between(-2048, 2048),
        "constellation": rng.choice(CONSTELLATIONS),
        "ticks": rng.between(1, 400),
        "pass_name": rng.choice(["sky", "particles", "constellations", "clouds"]),
        "draws": rng.between(1, 900),
        "verts": rng.between(100, 250000),
        "cx": rng.between(-32, 32),
        "cy": rng.between(-4, 20),
        "cz": rng.between(-32, 32),
        "event": rng.choice(EVENTS),
        "layers": rng.choice(
            ["SOLID", "SOLID, TRANSLUCENT", "CUTOUT", "SOLID, CUTOUT, TRANSLUCENT"]
        ),
        "slug": rng.choice(SLUGS),
        "uniform": rng.choice(UNIFORMS),
        "phase": round(rng.between(0, 628) / 100, 2),
        "player": rng.choice(PLAYERS),
        "world": rng.choice(WORLDS),
        "dimension": rng.choice(DIMENSIONS),
        "priority": rng.between(0, 9),
        "key": rng.choice(
            ["twinkle_rate", "star_density", "sky_tint", "particle_budget", "locale_override"]
        ),
        "value": rng.choice(["0.75", "128", "#7A5CFF", "true", "ru_ru", "1.21.4"]),
        "source_kind": rng.choice(["defaults", "instance config", "server override"]),
        "locale": rng.choice(LOCALES),
        "strings": rng.between(100, 4000),
        "missing": rng.between(0, 64),
        "version": rng.choice(["0.9.7", "0.10.0-rc.2", "1.0.0-beta.3"]),
        "mc_version": rng.choice(["1.21.4", "1.21.5", "1.20.6"]),
        "profile": rng.choice(PROFILES),
        "count": rng.between(1, 512),
        "count2": rng.between(1, 128),
        "tps": round(rng.between(150, 200) / 10, 1),
        "seconds": rng.between(1, 600),
        "players": rng.between(0, 24),
        "budget": rng.between(8, 64),
        "cap": rng.between(1000, 20000),
        "dropped": rng.between(1, 500),
        "driver": rng.choice(DRIVERS),
        "gl": rng.choice(["GL_INVALID_OPERATION", "GL_OUT_OF_MEMORY", "GL_INVALID_VALUE"]),
        "line": rng.between(1, 900),
        "col": rng.between(1, 160),
        "reason": rng.choice(REASONS),
        "detail": rng.choice(DETAILS),
        "bytes": rng.between(8, 65536),
        "marker": rng.choice(["NOTICE", "VERBOSE", "FATAL", "CUSTOM"]),
        "frame": rng.between(1, 16),
        "total": 16,
        "artifact": rng.choice(ARTIFACTS),
        "size": round(rng.between(1, 4096) / 10, 1),
        "path_like": rng.choice(
            [
                "~/.stardust/instances/aurora",
                "~/.stardust/meta/libraries",
                "~/.stardust/assets/indexes/12",
            ]
        ),
        "pid": rng.between(1000, 99999),
        "args": rng.between(3, 64),
        "status": rng.choice(["ok", "not-modified", "rate-limited"]),
        "account": rng.choice(["Mitsuki_Kagamin", "Sora_Pixel", "星野ミツキ"]),
        "minutes": rng.between(5, 240),
        "schema": rng.choice([2, 3, 4]),
        "channel": rng.choice(CHANNELS),
        "platform": rng.choice(PLATFORMS),
        "loader_version": rng.choice(["0.16.9", "0.17.2"]),
        "instance": rng.choice(INSTANCES),
        "mods": rng.between(1, 240),
        "memory": rng.choice([2048, 4096, 6144, 8192]),
        "code": rng.between(0, 3),
        "attempt": rng.between(1, 5),
        "max": 5,
        "major": rng.choice([17, 21, 22]),
        "recommended": rng.choice([21, 22]),
        "free": rng.between(200, 20000),
        "needed": rng.between(500, 8000),
        "attempts": rng.between(1, 5),
        "file": rng.choice(FILES),
        "seedhash": f"{rng.below(0xFFFFFF):06x}",
    }


def make_line(rng: Rng, timestamp: int) -> dict:
    source = "game" if rng.chance(62) else "launcher"
    level = weighted_level(rng, WEIGHTS[source])
    template = rng.choice(TEMPLATES[source][level])
    values = make_values(rng)
    return {
        "timestamp": timestamp,
        "source": source,
        "level": level,
        "target": rng.choice(TARGETS[source]),
        "message": template.format(**values),
    }


def dump(obj: dict) -> str:
    return json.dumps(obj, ensure_ascii=False, separators=(",", ":"))


def next_timestamp(rng: Rng, timestamp: int) -> int:
    step = rng.between(3, 900)
    if rng.chance(4):
        step += rng.between(1000, 90000)
    return timestamp + step


def build_document(enc, target_tokens: int) -> tuple[str, int]:
    """Return (text, line_count) whose cl100k token count is exact."""
    rng = Rng(SEED)
    timestamp = BASE_TS
    lines: list[str] = []
    approx = 0
    margin = 8192

    while True:
        timestamp = next_timestamp(rng, timestamp)
        obj = make_line(rng, timestamp)
        line = dump(obj) + "\n"
        line_tokens = len(enc.encode(line))
        if approx + line_tokens > target_tokens - margin:
            break
        lines.append(line)
        approx += line_tokens

    prefix = "".join(lines)

    timestamp = next_timestamp(rng, timestamp)
    base = make_line(rng, timestamp)
    base.update({"source": "launcher", "level": "trace", "target": "launcher::ipc"})
    base_message = "ipc: trailing frame padding for exact fixture budget:"

    # Each unit is (near) a single token, so a short fixed-point search can
    # land exactly on the target.  Alternative units are tried if one skips
    # over the target.
    for unit in [" the", " a", " of", " and", " tick", " star", " 0", " .", " ·"]:

        def render(k: int) -> str:
            obj = dict(base)
            obj["message"] = base_message + unit * k
            return dump(obj) + "\n"

        def count(k: int) -> int:
            return len(enc.encode(prefix + render(k)))

        k = max(0, target_tokens - count(0))
        for _ in range(12):
            current = count(k)
            if current == target_tokens:
                return prefix + render(k), len(lines) + 1
            k = max(0, k + target_tokens - current)

        for candidate in range(max(0, k - 64), k + 65):
            if count(candidate) == target_tokens:
                return prefix + render(candidate), len(lines) + 1

    raise SystemExit("could not hit the exact token target")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output",
        type=Path,
        default=Path(__file__).with_name("stress-logs.ndjson"),
        help="output NDJSON path (default: next to this script)",
    )
    parser.add_argument(
        "--tokens",
        type=int,
        default=TARGET_TOKENS,
        help=f"exact cl100k_base token target (default: {TARGET_TOKENS})",
    )
    args = parser.parse_args()

    try:
        import tiktoken
    except ImportError:
        print("error: tiktoken is required (pip install tiktoken==0.14.0)", file=__import__("sys").stderr)
        return 2

    enc = tiktoken.get_encoding(ENCODING_NAME)
    text, line_count = build_document(enc, args.tokens)
    count = len(enc.encode(text))
    if count != args.tokens:
        raise SystemExit(f"internal error: built {count} tokens, wanted {args.tokens}")

    data = text.encode("utf-8")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_bytes(data)

    digest = hashlib.sha256(data).hexdigest()
    print(f"wrote {args.output}")
    print(f"lines: {line_count}")
    print(f"bytes: {len(data)}")
    print(f"tokens ({ENCODING_NAME}, tiktoken {getattr(__import__('tiktoken'), '__version__', '?')}): {count}")
    print(f"sha256: {digest}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
