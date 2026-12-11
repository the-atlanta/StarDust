#!/usr/bin/env python3
"""Verify stress-logs.ndjson: schema, coverage, Unicode, tokens, checksum.

The token count is cl100k_base (tiktoken), a pinned public tokenizer used
as a reproducible proxy.  It is NOT a SubQ Savant token count and says
nothing about any model's context window.

Usage:
    python3 verify_stress_logs.py [PATH]

Exit status is 0 only if every check passes.  Requires tiktoken (tested
with 0.14.0).
"""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path

EXPECTED_TOKENS = 524_288  # 512 * 1024
EXPECTED_SHA256 = "204addc20913692be7f9f08addcba7357d1dbb1fd915c88b8ac1b9ea7ac59d1a"
EXPECTED_LINES = 11_157
EXPECTED_BYTES = 1_939_829
ENCODING_NAME = "cl100k_base"

SOURCES = {"game", "launcher"}
LEVELS = {"trace", "debug", "info", "warn", "error", "unknown"}
KEYS = {"timestamp", "source", "level", "target", "message"}
FORBIDDEN = ("http://", "https://", "://", "bearer ", "password", "api_key", "sk-")
DEFAULT_PATH = Path(__file__).with_name("stress-logs.ndjson")


def fail(message: str) -> None:
    raise SystemExit(f"FAIL: {message}")


def has_script(text: str, predicate) -> bool:
    return any(predicate(ch) for ch in text)


def main() -> int:
    path = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_PATH
    if not path.is_file():
        fail(f"missing fixture: {path}")

    data = path.read_bytes()
    if data.startswith(b"\xef\xbb\xbf"):
        fail("file starts with a UTF-8 BOM")
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as exc:
        fail(f"not valid UTF-8: {exc}")
    if not text.endswith("\n"):
        fail("file does not end with a newline")
    if "\r" in text:
        fail("file contains carriage returns (expected LF only)")
    if "<|" in text:
        fail("file contains a tokenizer special-token marker")

    lines = text.splitlines()
    if len(lines) != EXPECTED_LINES:
        fail(f"expected {EXPECTED_LINES} lines, found {len(lines)}")

    source_counts: dict[str, int] = {s: 0 for s in sorted(SOURCES)}
    level_counts: dict[str, int] = {l: 0 for l in sorted(LEVELS)}
    previous_ts: int | None = None
    for number, line in enumerate(lines, 1):
        if not line:
            fail(f"line {number} is empty")
        try:
            obj = json.loads(line)
        except json.JSONDecodeError as exc:
            fail(f"line {number} is not JSON: {exc}")
        if not isinstance(obj, dict) or set(obj) != KEYS:
            fail(f"line {number} keys are {sorted(obj) if isinstance(obj, dict) else type(obj)}")
        ts = obj["timestamp"]
        if not isinstance(ts, int) or isinstance(ts, bool):
            fail(f"line {number} timestamp is not an integer")
        if previous_ts is not None and ts <= previous_ts:
            fail(f"line {number} timestamp is not strictly increasing")
        previous_ts = ts
        if obj["source"] not in SOURCES:
            fail(f"line {number} has invalid source {obj['source']!r}")
        if obj["level"] not in LEVELS:
            fail(f"line {number} has invalid level {obj['level']!r}")
        for key in ("target", "message"):
            if not isinstance(obj[key], str) or not obj[key]:
                fail(f"line {number} has an empty/non-string {key}")
            if any(ord(ch) < 32 for ch in obj[key]):
                fail(f"line {number} {key} contains a control character")
        source_counts[obj["source"]] += 1
        level_counts[obj["level"]] += 1
        lowered = (obj["target"] + " " + obj["message"]).lower()
        for needle in FORBIDDEN:
            if needle in lowered:
                fail(f"line {number} looks like it contains an endpoint/secret marker {needle!r}")

    for source, count in source_counts.items():
        if count == 0:
            fail(f"source {source!r} never appears")
    for level, count in level_counts.items():
        if count == 0:
            fail(f"level {level!r} never appears")

    unicode_checks = {
        "Cyrillic": has_script(text, lambda ch: 0x0400 <= ord(ch) <= 0x04FF),
        "CJK": has_script(
            text,
            lambda ch: 0x4E00 <= ord(ch) <= 0x9FFF
            or 0x3040 <= ord(ch) <= 0x30FF,
        ),
        "Arabic": has_script(text, lambda ch: 0x0600 <= ord(ch) <= 0x06FF),
        "emoji": has_script(text, lambda ch: ord(ch) >= 0x1F000),
        "accented Latin": has_script(text, lambda ch: 0x00C0 <= ord(ch) <= 0x024F),
    }
    for name, present in unicode_checks.items():
        if not present:
            fail(f"no {name} text found")

    try:
        import tiktoken
    except ImportError:
        fail("tiktoken is required (pip install tiktoken==0.14.0)")
    encoding = tiktoken.get_encoding(ENCODING_NAME)
    token_count = len(encoding.encode(text))

    digest = hashlib.sha256(data).hexdigest()

    print(f"file:       {path}")
    print(f"bytes:      {len(data)} (expected {EXPECTED_BYTES})")
    print(f"lines:      {len(lines)} (expected {EXPECTED_LINES})")
    print(f"tokens:     {token_count} ({ENCODING_NAME}, tiktoken {tiktoken.__version__})")
    print(f"sha256:     {digest}")
    print(f"sources:    {source_counts}")
    print(f"levels:     {level_counts}")
    print(f"unicode:    {unicode_checks}")
    print("note:       cl100k_base token count is a reproducible proxy, NOT a SubQ Savant token count")

    if len(data) != EXPECTED_BYTES:
        fail(f"byte count {len(data)} != {EXPECTED_BYTES}")
    if token_count != EXPECTED_TOKENS:
        fail(f"token count {token_count} != {EXPECTED_TOKENS}")
    if digest != EXPECTED_SHA256:
        fail(f"sha256 {digest} != {EXPECTED_SHA256}")

    print("OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
