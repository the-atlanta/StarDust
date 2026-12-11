#!/usr/bin/env node
// Capture deterministic screenshots of the ORIGINAL Tauri/React launcher
// from old_source/launcher, running in a plain browser (vite dev server).
//
// The launcher ships browser fallbacks for every Tauri command (src/api.ts),
// so the whole UI is reachable without the Rust backend. We seed
// localStorage and drive the UI with clicks, exactly like a user would.
//
// Usage:
//   node capture/capture-old.mjs [--out DIR] [--url URL] [--states a,b]
//                                [--width 1100] [--height 700] [--port 1420]
//
// Without --url the script starts `npm run dev` (vite, port 1420) itself and
// stops it afterwards. node_modules must already be installed:
//   (cd old_source/launcher && npm ci --ignore-scripts && node scripts/patch-skin-renderer.js)

import { spawn } from "node:child_process";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const TOOL_ROOT = path.resolve(HERE, "..");
const REPO_ROOT = path.resolve(TOOL_ROOT, "..", "..");
const LAUNCHER_DIR = path.join(REPO_ROOT, "old_source", "launcher");

function parseArgs(argv) {
  const opts = {
    out: path.join(TOOL_ROOT, "out", "old"),
    url: null,
    states: null,
    width: 1100,
    height: 700,
    port: 1420,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const next = () => {
      const v = argv[++i];
      if (v === undefined) throw new Error(`missing value for ${a}`);
      return v;
    };
    if (a === "--out") opts.out = path.resolve(next());
    else if (a === "--url") opts.url = next();
    else if (a === "--states") opts.states = next().split(",").map((s) => s.trim()).filter(Boolean);
    else if (a === "--width") opts.width = Number(next());
    else if (a === "--height") opts.height = Number(next());
    else if (a === "--port") opts.port = Number(next());
    else if (a === "--help" || a === "-h") {
      console.log(`usage: node capture/capture-old.mjs [--out DIR] [--url URL] [--states a,b] [--width N] [--height N] [--port N]`);
      process.exit(0);
    } else throw new Error(`unknown argument: ${a}`);
  }
  return opts;
}

const opts = parseArgs(process.argv.slice(2));
const outDir = opts.out;
await mkdir(outDir, { recursive: true });

// ---------------------------------------------------------------------------
// Vite dev server (unless the caller already has one at --url)
// ---------------------------------------------------------------------------

let vite = null;

async function probe(url) {
  try {
    const res = await fetch(url, { signal: AbortSignal.timeout(2000) });
    return res.ok;
  } catch {
    return false;
  }
}

async function waitForServer(url, timeoutMs = 60_000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    if (await probe(url)) return;
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error(`vite dev server did not come up at ${url} within ${timeoutMs} ms`);
}

function stopVite() {
  if (!vite) return;
  try {
    process.kill(-vite.pid, "SIGTERM");
  } catch {
    // already gone
  }
  vite = null;
}

if (!opts.url) {
  const url = `http://localhost:${opts.port}/`;
  if (await probe(url)) {
    console.log(`[old] reusing dev server already listening on ${url}`);
  } else {
    console.log(`[old] starting vite dev server in ${LAUNCHER_DIR}`);
    vite = spawn("npm", ["run", "dev", "--", "--port", String(opts.port), "--strictPort"], {
      cwd: LAUNCHER_DIR,
      stdio: ["ignore", "pipe", "pipe"],
      detached: true, // own process group so we can kill vite + its children
    });
    let viteLog = "";
    vite.stdout.on("data", (d) => (viteLog += d.toString()));
    vite.stderr.on("data", (d) => (viteLog += d.toString()));
    vite.on("exit", (code) => {
      if (code !== null && code !== 0) console.error(`[old] vite exited with ${code}\n${viteLog}`);
    });
    try {
      await waitForServer(url);
    } catch (err) {
      console.error(viteLog);
      stopVite();
      throw err;
    }
  }
  opts.url = url;
} else {
  console.log(`[old] using already running server at ${opts.url}`);
}

// ---------------------------------------------------------------------------
// Determinism helpers
// ---------------------------------------------------------------------------

// Injected before any app script runs. The launcher reads these synchronously
// at import time (src/preferences.ts).
const INIT_SCRIPT = `
  try {
    localStorage.setItem("launcher.animations", "0");   // no motion, no staggered entrance
    localStorage.setItem("launcher.onboarded", "1");
    localStorage.removeItem("dev.skin.dataUrl");          // default built-in skin
    localStorage.removeItem("dev.skin.model");
    localStorage.removeItem("launcher.news.seen");
  } catch {}
`;

// Kill anything that could still move between two runs: CSS animations,
// transitions, blinking carets, smooth scrolling.
const FREEZE_CSS = `
  *, *::before, *::after {
    animation-duration: 0s !important;
    animation-delay: 0s !important;
    animation-iteration-count: 1 !important;
    transition-duration: 0s !important;
    transition-delay: 0s !important;
    scroll-behavior: auto !important;
  }
  * { caret-color: transparent !important; }
  html { scrollbar-width: none; }
`;

async function settle(page) {
  await page.evaluate(() => document.fonts?.ready ?? Promise.resolve());
  // Let React effects (stats/settings/news fetches, skin renderer) flush.
  await page.waitForTimeout(600);
  await page.mouse.move(0, 0);
}

async function settleSkin(page) {
  // Headless Chromium can leave document.hasFocus() false, which pauses the
  // WebGL skin viewer before its first frame (white canvas in the capture).
  await page.bringToFront().catch(() => {});
  await page.mouse.move(120, 300);
  await page.waitForTimeout(800);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.waitForTimeout(300);
  await page.mouse.move(0, 0);
}

async function shot(page, name, states) {
  const file = path.join(outDir, `${name}.png`);
  await page.screenshot({ path: file, animations: "disabled", caret: "hide" });
  states.push({ state: name, file });
  console.log(`[old] captured ${name} -> ${file}`);
}

// ---------------------------------------------------------------------------
// UI walk
// ---------------------------------------------------------------------------

const states = [];
const want = (name) => !opts.states || opts.states.includes(name);

const browser = await chromium.launch({
  headless: true,
  args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"],
});

try {
  const context = await browser.newContext({
    viewport: { width: opts.width, height: opts.height },
    deviceScaleFactor: 1, // compare in logical points, not retina pixels
    colorScheme: "dark",
    reducedMotion: "reduce",
    locale: "ru-RU",
    timezoneId: "Europe/Moscow",
  });
  await context.addInitScript(INIT_SCRIPT);
  const page = await context.newPage();
  page.on("console", (msg) => {
    if (msg.type() === "error" && !msg.text().includes("transformCallback")) {
      console.log(`[old:console] ${msg.text()}`);
    }
  });
  page.on("pageerror", (err) => {
    // Expected noise: Tauri event listeners fail in a plain browser.
    if (!err.message.includes("transformCallback")) console.log(`[old:pageerror] ${err.message}`);
  });

  console.log(`[old] opening ${opts.url}`);
  await page.goto(opts.url, { waitUntil: "domcontentloaded" });
  await page.addStyleTag({ content: FREEZE_CSS });

  // The browser fallback reports selectionRequired=true, so the app always
  // starts on onboarding even with the "onboarded" flag seeded.
  await page.waitForSelector(".onboarding, .login", { timeout: 30_000 });
  if (want("onboarding") && (await page.$(".onboarding"))) {
    await settle(page);
    await shot(page, "onboarding", states);
  }

  // Onboarding -> login. In the browser the relocate fallback is a no-op.
  if (await page.$(".onboarding__cta")) await page.click(".onboarding__cta");
  await page.waitForSelector(".login", { timeout: 15_000 });
  await settle(page);
  if (want("login")) await shot(page, "login", states);

  // Login (browser fallback accepts any non-empty credentials).
  await page.fill('.login__form input[placeholder="Имя игрока"]', "Stardust");
  await page.fill('.login__form input[type="password"]', "design-compare");
  await page.click('.login__form button[type="submit"]');
  await page.waitForSelector(".main", { timeout: 20_000 });
  await settle(page);
  await settleSkin(page);
  if (want("main")) await shot(page, "main", states);

  const back = async () => {
    for (let i = 0; i < 3 && !(await page.$(".main")); i++) {
      const b = page.locator('button:has-text("Назад"), [aria-label="Закрыть"], [aria-label="Назад"]').first();
      if (await b.count()) await b.click().catch(() => {});
      else await page.keyboard.press("Escape");
      await page.waitForTimeout(500);
    }
    await page.keyboard.press("Escape");
    await page.waitForTimeout(300);
  };
  const step = async (name, fn) => {
    try {
      await fn();
      await settle(page);
      await shot(page, name, states);
    } catch (e) {
      console.log(`[old] ${name} FAILED: ${e.message.split("\n")[0]}`);
    }
  };
  // Все секции настроек, включая прокрученный низ.
  await page.click('.main__actions button:has-text("Настройки")');
  await page.waitForSelector(".settings", { timeout: 15_000 });
  const items = await page.locator(".settings__nav-item").allInnerTexts();
  console.log("[old] nav", JSON.stringify(items));
  for (let i = 0; i < items.length; i++) {
    await step(`settings-${i}`, () => page.locator(".settings__nav-item").nth(i).click());
    const scrolled = await page.evaluate(() => {
      const el = [...document.querySelectorAll(".settings, .settings *")].find((e) => e.scrollHeight > e.clientHeight + 40 && /(auto|scroll)/.test(getComputedStyle(e).overflowY));
      if (!el) return false;
      el.scrollTop = el.scrollHeight;
      return true;
    });
    if (scrolled) await step(`settings-${i}-bottom`, async () => {});
  }
  await back();
  await step("build", () => page.click('[aria-label="Редактировать сборку"]'));
  await back();
  // Все кликабельные элементы главного экрана по очереди.
  const buttons = await page.evaluate(() => [...document.querySelectorAll(".main button, .main [role=button]")].map((b) => (b.getAttribute("aria-label") || b.innerText || b.className).trim().split("\n")[0]));
  console.log("[old] main buttons", JSON.stringify(buttons));
  for (let i = 0; i < buttons.length; i++) {
    if (/Настройки|Выйти|Играть|Редактировать сборку/.test(buttons[i])) continue;
    await step(`main-btn-${i}`, () => page.locator(".main button, .main [role=button]").nth(i).click({ timeout: 3000 }));
    await back();
  }
  await step("main-play", async () => {
    await page.click('.main button:has-text("Играть")', { timeout: 3000 });
    await page.waitForTimeout(900);
  });
} finally {
  await browser.close();
  stopVite();
}

const manifest = {
  kind: "old",
  capturedAt: new Date().toISOString(),
  url: opts.url,
  viewport: { width: opts.width, height: opts.height, deviceScaleFactor: 1 },
  states,
};
await writeFile(path.join(outDir, "manifest.json"), JSON.stringify(manifest, null, 2));
console.log(`[old] done: ${states.length} screenshot(s) in ${outDir}`);
