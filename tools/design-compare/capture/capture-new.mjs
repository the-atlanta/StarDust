#!/usr/bin/env node
// Capture the NEW GPUI launcher window on macOS.
//
// Launches the GPUI executable detached (with --mock when supported), waits
// for its window, finds the CGWindow id with a small Swift helper, captures
// the window with `screencapture -l<id>` and terminates the process again.
//
// The capture has to happen quickly: in some desktop setups (Stage Manager /
// Dock) the window is minimized by the system a couple of seconds after it
// appears. The adapter therefore captures as soon as the geometry is stable,
// verifies the PNG size and retries the whole launch if the window shrank.
//
// Usage:
//   node capture/capture-new.mjs [--exe PATH] [--out DIR] [--state NAME]
//                                [--mock|--no-mock] [--timeout SEC]
//                                [--settle MS] [--attempts N] [--title SUBSTR]
//
// Default exe: <repo>/target/debug/stardust-gpui (relative to this tool).
// Exits with code 2 and a clear message when the binary does not exist, so
// the harness can keep working in --old-only mode.

import { execFile, execFileSync, spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, readFile, stat, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const TOOL_ROOT = path.resolve(HERE, "..");
const REPO_ROOT = path.resolve(TOOL_ROOT, "..", "..");

function parseArgs(argv) {
  const opts = {
    exe: path.join(REPO_ROOT, "target", "debug", "stardust-gpui"),
    out: path.join(TOOL_ROOT, "out", "new"),
    state: "main",
    mock: true,
    timeoutSec: 20,
    settleMs: 250,
    attempts: 3,
    title: null,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const next = () => {
      const v = argv[++i];
      if (v === undefined) throw new Error(`missing value for ${a}`);
      return v;
    };
    if (a === "--exe") opts.exe = path.resolve(next());
    else if (a === "--out") opts.out = path.resolve(next());
    else if (a === "--state") opts.state = next();
    else if (a === "--mock") opts.mock = true;
    else if (a === "--no-mock") opts.mock = false;
    else if (a === "--timeout") opts.timeoutSec = Number(next());
    else if (a === "--settle") opts.settleMs = Number(next());
    else if (a === "--attempts") opts.attempts = Number(next());
    else if (a === "--title") opts.title = next();
    else if (a === "--help" || a === "-h") {
      console.log("usage: node capture/capture-new.mjs [--exe PATH] [--out DIR] [--state NAME] [--mock|--no-mock] [--timeout SEC] [--settle MS] [--attempts N] [--title SUBSTR]");
      process.exit(0);
    } else throw new Error(`unknown argument: ${a}`);
  }
  return opts;
}

const opts = parseArgs(process.argv.slice(2));

if (!opts.exe || !existsSync(opts.exe)) {
  console.error(`[new] GPUI executable not found: ${opts.exe}`);
  console.error(`[new] build the GPUI client first (cargo build -p stardust-gpui) or pass --exe PATH.`);
  console.error(`[new] the harness still works without it: run with --old-only.`);
  process.exit(2);
}

await mkdir(opts.out, { recursive: true });
const binDir = path.join(TOOL_ROOT, "out", "bin");
await mkdir(binDir, { recursive: true });
const helper = path.join(binDir, "window");

// Compile the tiny CGWindowList helper once (cached next to the output).
if (!existsSync(helper)) {
  console.log(`[new] compiling window helper -> ${helper}`);
  execFileSync("xcrun", ["swiftc", "-O", path.join(HERE, "window.swift"), "-o", helper], {
    stdio: "inherit",
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function run(cmd, args, timeout = 10_000) {
  return new Promise((resolve) => {
    execFile(cmd, args, { timeout, encoding: "utf8" }, (err, stdout, stderr) => {
      resolve({ code: err ? (err.code ?? 1) : 0, stdout: stdout ?? "", stderr: stderr ?? "" });
    });
  });
}

function alive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

function launch(extraArgs) {
  const child = spawn(opts.exe, extraArgs, { detached: true, stdio: "ignore", cwd: REPO_ROOT });
  child.unref();
  return child.pid;
}

async function terminate(pid) {
  if (!alive(pid)) return;
  try {
    process.kill(pid, "SIGTERM");
  } catch {}
  for (let i = 0; i < 20 && alive(pid); i++) await sleep(250);
  if (alive(pid)) {
    try {
      process.kill(pid, "SIGKILL");
    } catch {}
  }
}

/** Largest normal window of the process (tooltips/IME surfaces are ignored). */
async function listWindows(pid) {
  const res = await run(helper, [String(pid), "--activate"]);
  if (res.code !== 0) return [];
  return res.stdout
    .trim()
    .split("\n")
    .filter(Boolean)
    .map((line) => {
      const [id, title, size] = line.split("\t");
      const [w, h] = (size ?? "").split("x").map(Number);
      return { id: Number(id), title: title ?? "", size: size ?? "", w, h };
    })
    .filter((w) => w.w >= 100 && w.h >= 100)
    .filter((w) => !opts.title || w.title.includes(opts.title))
    // Stage Manager reports a thumbnail-sized bounds for the real window,
    // while GPUI also owns an unnamed auxiliary surface. Prefer the named
    // window; screencapture still returns its full backing-store image.
    .sort((a, b) => {
      const aNamed = a.title.trim().length > 0 ? 1 : 0;
      const bNamed = b.title.trim().length > 0 ? 1 : 0;
      return bNamed - aNamed || b.w * b.h - a.w * a.h;
    });
}

/** Width/height straight from the PNG IHDR chunk. */
async function pngSize(file) {
  const buf = await readFile(file);
  if (buf.length < 24 || buf.toString("ascii", 1, 4) !== "PNG") return null;
  return { w: buf.readUInt32BE(16), h: buf.readUInt32BE(20) };
}

async function captureOnce(attempt) {
  let pid = launch(opts.mock ? ["--mock"] : []);
  console.log(`[new] attempt ${attempt}: launched ${opts.exe}${opts.mock ? " --mock" : ""} (pid ${pid})`);
  try {
    // If the binary rejects --mock it usually exits immediately; retry plain.
    await sleep(700);
    if (!alive(pid) && opts.mock) {
      console.log(`[new] process exited with --mock, retrying without it`);
      pid = launch([]);
      console.log(`[new] launched ${opts.exe} (pid ${pid})`);
    }

    // Wait for a stable, reasonably sized window.
    let window = null;
    let previous = null;
    const deadline = Date.now() + opts.timeoutSec * 1000;
    while (Date.now() < deadline) {
      if (!alive(pid)) throw new Error(`GPUI process ${pid} exited before a window appeared`);
      const candidates = await listWindows(pid);
      const best = candidates[0];
      if (best) {
        const key = `${best.id}:${best.w}x${best.h}`;
        if (previous === key) {
          window = best;
          break;
        }
        previous = key;
      } else {
        previous = null;
      }
      await sleep(100);
    }
    if (!window) throw new Error(`no GPUI window found for pid ${pid} within ${opts.timeoutSec}s`);

    if (opts.settleMs > 0) await sleep(opts.settleMs);

    // The system may minimize the window (Stage Manager / Dock) shortly after
    // it appears. Refuse to save a thumbnail as if it were the launcher.
    const current = (await listWindows(pid)).find((w) => w.id === window.id);
    if (!current || current.w < window.w * 0.6 || current.h < window.h * 0.6) {
      throw new Error(
        `window ${window.id} shrank from ${window.size} to ${current?.size ?? "nothing"} ` +
          `before capture (system minimized it?)`,
      );
    }

    const file = path.join(opts.out, `${opts.state}.png`);
    const shot = await run("screencapture", ["-x", "-o", `-l${window.id}`, file], 30_000);
    if (shot.code !== 0) {
      throw new Error(
        `screencapture failed (exit ${shot.code}): ${shot.stderr.trim()}\n` +
          `macOS needs Screen Recording permission for this terminal: ` +
          `System Settings > Privacy & Security > Screen & System Audio Recording.`,
      );
    }
    const info = await stat(file).catch(() => null);
    const size = info ? await pngSize(file) : null;
    if (!info || info.size === 0 || !size) throw new Error(`screencapture produced no usable image at ${file}`);
    if (size.w < window.w * 0.6 || size.h < window.h * 0.6) {
      throw new Error(`captured PNG ${size.w}x${size.h} is much smaller than window ${window.size}`);
    }

    const manifest = {
      kind: "new",
      capturedAt: new Date().toISOString(),
      exe: opts.exe,
      pid,
      window: { ...window, capturedSize: size },
      states: [{ state: opts.state, file }],
    };
    await writeFile(path.join(opts.out, "manifest.json"), JSON.stringify(manifest, null, 2));
    console.log(`[new] captured ${opts.state} -> ${file} (${size.w}x${size.h})`);
    return true;
  } finally {
    console.log(`[new] terminating pid ${pid}`);
    await terminate(pid);
  }
}

let lastError = null;
for (let attempt = 1; attempt <= opts.attempts; attempt++) {
  try {
    await captureOnce(attempt);
    process.exit(0);
  } catch (err) {
    lastError = err;
    console.error(`[new] attempt ${attempt} failed: ${err.message}`);
    if (attempt < opts.attempts) await sleep(500);
  }
}
console.error(`[new] could not capture the GPUI window after ${opts.attempts} attempts: ${lastError?.message}`);
process.exit(1);
