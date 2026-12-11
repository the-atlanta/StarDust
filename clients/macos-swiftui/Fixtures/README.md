# Stardust stress-log fixture

Fully synthetic NDJSON log fixture for load-testing the macOS SwiftUI
client's log ingestion, filtering and rendering. Every line is generated
programmatically from a fixed seed; nothing here was copied from a real
log, person or machine.

## Files

| File | Purpose |
| --- | --- |
| `stress-logs.ndjson` | The fixture: 11,157 lines, 1,939,829 bytes, UTF-8, LF endings |
| `generate_stress_logs.py` | Deterministic generator (requires `tiktoken`) |
| `verify_stress_logs.py` | Schema, coverage, Unicode, token-count and checksum verifier |

## Schema

One JSON object per line, with exactly these keys:

| Key | Type | Values / notes |
| --- | --- | --- |
| `timestamp` | integer | Unix epoch **milliseconds**, strictly increasing |
| `source` | string | `game` or `launcher` |
| `level` | string | `trace`, `debug`, `info`, `warn`, `error` or `unknown` |
| `target` | string | Logger target, e.g. `stardust::render::sky`, `launcher::ipc` |
| `message` | string | Human-readable message; may contain Unicode |

Example (truncated for display):

```json
{"timestamp":1794700800250,"source":"game","level":"warn","target":"stardust::worldgen::constellation","message":"Locale fr_fr is missing 44 keys; falling back to en_us"}
```

## Exact token count

- **524,288 tokens** = 512 × 1024, counted over the **entire file byte
  stream**: every line, every newline and the final trailing newline,
  with **no chat wrapper, BOS or EOS**.
- Tokenizer: **`cl100k_base`** via **tiktoken 0.14.0** (pinned public
  tokenizer).
- **This is not a SubQ Savant token count.** No official SubQ Savant 1.4
  tokenizer or exact provider `countTokens` API was available in this
  environment, so `cl100k_base` is used as a reproducible public proxy.
  524,288 cl100k tokens is not 524,288 SubQ tokens, and this number is not
  a claim about any model's context window.
- Line count and word count are not token counts; only the tokenizer
  result above is recorded as the token count.

## Coverage

- Both sources (`game`: 6,890 lines; `launcher`: 4,267 lines) and all six
  levels (`trace`: 1,027; `debug`: 2,145; `info`: 4,395; `warn`: 1,785;
  `error`: 1,184; `unknown`: 621).
- Unicode text in Cyrillic, CJK (Japanese/Chinese), Arabic, emoji and
  accented Latin, e.g. `Мир Мицуки`, `星屑の世界`, `تم تطبيق اللغة`,
  `Élodie_Roux`, `🌟`, `⚡`.
- Minecraft/game and Rust-launcher style messages: chunk meshing, sky
  shaders, constellations, particles, locales, artifact downloads, IPC
  frames, instance validation, JVM arguments, process exits.
- The final line is a `launcher::ipc` trace line whose message carries a
  deterministic run of padding tokens (`the the the …`). It exists only to
  land the whole file exactly on the 524,288-token budget.

## Reproduce

Requires Python 3 and `tiktoken==0.14.0`:

```sh
python3 -m venv .venv
.venv/bin/pip install tiktoken==0.14.0
.venv/bin/python generate_stress_logs.py
.venv/bin/python verify_stress_logs.py
```

The generator uses a counter-based SHA-256 PRNG seeded with
`stardust-stress-2026-12-08` (timestamps start at 2026-11-15T00:00:00Z), so
the same tiktoken encoding reproduces byte-identical output. The first run
may download the public `cl100k_base` BPE file; tiktoken caches it.

## Recorded verification

Command:

```sh
.venv/bin/python verify_stress_logs.py
```

Expected result:

```text
bytes:      1939829
lines:      11157
tokens:     524288 (cl100k_base, tiktoken 0.14.0)
sha256:     204addc20913692be7f9f08addcba7357d1dbb1fd915c88b8ac1b9ea7ac59d1a
OK
```

## Safety

All content is synthetic: fictional players, worlds, instances, mods and
paths. No real people, credentials, API keys, endpoints or captured logs
are included, and there are no URLs.
