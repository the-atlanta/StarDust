#!/usr/bin/env node
// Снимает ОРИГИНАЛЬНЫЙ лаунчер во всех состояниях из states.mjs. Исходники не
// меняются: подменяется window.__TAURI_INTERNALS__, через который он ходит в Rust.
//
//   node matrix/old.mjs [--limit N] [--seed N] [--workers N] [--out DIR]
//
// Прерванный прогон продолжается: готовые id берутся из results.jsonl.
// Нужен запущенный vite (`npm run dev` в old_source/launcher) на --url.

import { createHash } from "node:crypto";
import { appendFile, mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { chromium } from "playwright";
import { generate, total } from "./states.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(HERE, "..", "..", "..");
const args = Object.fromEntries(process.argv.slice(2).join(" ").split("--").filter(Boolean).map((a) => a.trim().split(" ")));
const out = path.resolve(args.out ?? path.join(HERE, "..", "out", "matrix", "old"));
const url = args.url ?? "http://localhost:1420/";
const limit = Number(args.limit ?? 100);
const workers = Number(args.workers ?? 2);
const skin = "data:image/png;base64," + (await readFile(path.join(REPO, "clients/gpui/assets/skins/default.png"))).toString("base64");

// Выполняется в странице до скриптов приложения.
function mock() {
  if (!window.name) return;
  let replies;
  const apply = () => {
  // Состояние лежит в имени окна: оно переживает перезагрузку той же вкладки.
  const { state, skin } = JSON.parse(window.name);
  localStorage.clear();
  localStorage.setItem("launcher.animations", "0");
  localStorage.setItem("launcher.onboarded", "1");
  // «Новинки кастомизации» GPUI не отслеживает: считаем их просмотренными.
  localStorage.setItem("whats-new-seen-v1", JSON.stringify({ version: "1.0.42", viewed: ["skin", "nick"] }));
  localStorage.setItem("launcher-appearance", JSON.stringify({ theme: state.theme, accent: state.accent }));
  const id = "a9de8c4221e94a38a4a0b4b80ceb81cf";
  const profile = { id, name: state.nick, activeBadge: state.badge, activeGradient: state.gradient, ban: null, newsSeenAt: "2026-12-01T00:00:00Z" };
  const newest = state.news[0] ?? null;
  replies = {
    get_data_directory_info: { path: "C:\\data", defaultPath: "C:\\data", selectionRequired: false },
    current_profile: profile,
    account_info: { profile, telegramLinked: state.telegram, isAdmin: state.admin, ban: null },
    get_settings: { memoryMb: 4096, downloadConcurrency: 8, show3dModel: true, proxyType: "system", javaProvider: "temurin", javaCustomPath: null, skipBuildCheck: false, autoUpdate: true, betaUpdates: false },
    get_memory_limits: { minMb: 4096, maxMb: 12189, totalMb: 16253 },
    get_stats: { playtimeSeconds: state.playtime, lastJoinedAt: state.lastJoined },
    get_news_highlight: { featured: newest, latestUpdatedAt: newest?.updatedAt ?? null },
    get_news: state.news,
    mark_news_seen: profile,
    list_optional_mods: state.mods.list,
    list_mod_profiles: [],
    total_mod_count: state.mods.total,
    ping_minecraft_server: { ...state.server, sample: state.server.sample.map((name) => ({ name, id })) },
    load_skin_cache: { dataUrl: skin, model: "classic", capeUrl: null, source: null },
    get_skin: { dataUrl: skin, model: "classic", capeUrl: null, source: null },
    get_player_skin: skin,
    app_info: { mode: "installed", exeDir: "C:\\app", portableMarker: false, dataDir: "C:\\data", version: "1.0.49" },
    check_update: { available: false, currentVersion: "1.0.49" },
    signed_check_update: { available: false, currentVersion: "1.0.49" },
    game_running: false,
    get_java_status: { requiredMajor: 25, active: null, vulnerable: false, repairable: false },
    list_java_installations: [],
    list_java_download_vendors: [],
    crash_history: [],
  };
  window.__unknown = [];
  };
  apply();
  window.__apply = apply;
  let callback = 0;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: () => ++callback,
    unregisterCallback: () => {},
    convertFileSrc: (p) => p,
    invoke: async (cmd) => {
      if (cmd.startsWith("plugin:")) return 0;
      if (cmd in replies) return structuredClone(replies[cmd]);
      window.__unknown.push(cmd);
      return null;
    },
  };
}

const FREEZE = "*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important}";

async function open(page, screen) {
  const click = (selector) => page.click(selector, { timeout: 5000 });
  if (screen === "players") await click('[aria-label="Игроки онлайн"]');
  else if (screen === "news") await click(".hero__news-banner");
  else if (screen === "build") await click('[aria-label="Редактировать сборку"]');
  else if (screen.startsWith("settings")) {
    await click('.main__actions button:has-text("Настройки")');
    const tab = { "settings-interface": "Интерфейс", "settings-account": "Аккаунт", "settings-about": "О лаунчере" }[screen];
    if (tab) await click(`.settings__nav-item:has-text("${tab}")`);
  }
  // Ждём сам экран: иначе кадр и выбор действия достаются ещё главной.
  const ready = { players: "text=Игроки онлайн", news: ".hero__news-banner", build: "text=Сборка" }[screen];
  if (screen === "news") await page.waitForSelector(ready, { state: "detached", timeout: 5000 });
  else if (screen.startsWith("settings")) await page.waitForSelector(".settings__body", { timeout: 5000 });
  else if (ready) await page.waitForSelector(ready, { timeout: 5000 });
}

// Два кадра вместо паузы «на глазок»: React уже отрисовал ответы подмены.
const frames = (page) => page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));

/** Одна вкладка на дорожку: контекст и подмена создаются один раз. */
async function tab(browser, timezoneId) {
  const context = await browser.newContext({ viewport: { width: 1100, height: 700 }, deviceScaleFactor: 1, colorScheme: "dark", reducedMotion: "reduce", locale: "ru-RU", timezoneId });
  await context.addInitScript(mock);
  // Клики не должны уводить вкладку в интернет и плодить окна.
  await context.route(/^https?:\/\/(?!(localhost|127\.0\.0\.1)[:/])/, (route) => route.abort());
  const page = await context.newPage();
  context.on("page", (other) => { if (other !== page) other.close().catch(() => {}); });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  return { context, page, errors, loaded: false };
}

// Эти кнопки кликом не проверяются: у GPUI они открывают окна и программы Windows.
const UNSAFE = /Закрыть|Свернуть|папк|Telegram|Открыть|файл|Обзор|Выбрать|Сбросить|Импорт|Загрузить|Карта/i;

async function plan(page, act, width, height) {
  const { kind, n } = act;
  if (kind === "scroll") return { scroll: [200, 100000, 90][n % 3] };
  if (kind === "spin") {
    const at = await page.evaluate(() => { const c = document.querySelector(".hero__skin canvas"); if (!c) return null; const r = c.getBoundingClientRect(); if (document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2) !== c) return null; return { x: Math.round(r.x + r.width / 2), y: Math.round(r.y + r.height / 2) }; });
    return at ? { spin: { ...at, dx: [-150, -60, 40, 120, 310, -320][n % 6], dy: [0, -90, 70, 0, 40][n % 5] } } : {};
  }
  const targets = await page.evaluate(() => [...document.querySelectorAll("button,[role=switch],[role=radio]")]
    .map((el) => { const r = el.getBoundingClientRect(); const x = Math.round(r.x + r.width / 2), y = Math.round(r.y + r.height / 2);
      const top = document.elementFromPoint(x, y);
      return top && el.contains(top) && r.width > 4 ? { x, y, label: (el.getAttribute("aria-label") || el.textContent || "").trim().slice(0, 40) } : null; })
    .filter(Boolean));
  const usable = kind === "click" ? targets.filter((t) => !UNSAFE.test(t.label)) : targets;
  if (!usable.length) return {};
  const t = usable[n % usable.length];
  return { pointer: { x: t.x, y: t.y, down: kind === "down", click: kind === "click", label: t.label } };
}

export async function shoot(browser, state, timezoneId = "Europe/Moscow", at = url, lane = {}) {
  const [width, height] = state.size;
  lane.tab ??= await tab(browser, timezoneId);
  const { page, errors } = lane.tab;
  try {
    await page.setViewportSize({ width, height });
    if (!lane.tab.loaded) await page.goto(at, { waitUntil: "load" });
    lane.tab.loaded = true;
    await page.evaluate((name) => { window.name = name; }, JSON.stringify({ state, skin: state.skinUrl ?? skin }));
    // Первая загрузка идёт без подмены, её ошибки не в счёт.
    errors.length = 0;
    // Сборка build-remount.sh умеет перемонтировать приложение без перезагрузки.
    const remounted = lane.tab.styled && !lane.reload && await page.evaluate(() => {
      if (!window.__remount) return false;
      window.__apply();
      window.__remount();
      return true;
    });
    if (!remounted) {
      await page.reload({ waitUntil: "load" });
      await page.addStyleTag({ content: FREEZE });
      lane.tab.styled = true;
    }
    await page.waitForSelector(".main", { timeout: 15000 });
    await frames(page);
    if (state.screen !== "main") {
      await open(page, state.screen).catch((e) => errors.push(`open: ${e.message.split("\n")[0]}`));
      // Курсор остаётся на нажатом пункте, и :hover перекрывает подсветку активного.
      await page.mouse.move(width - 1, height - 1);
      await frames(page);
    }
    // --features прогона: что именно сделать с этим состоянием, решается по месту.
    const done = {};
    if (state.act) state = { ...state, ...(await plan(page, state.act, width, height)) };
    for (const k of ["scroll", "pointer", "spin"]) if (state[k]) done[k] = state[k];
    if (state.spin) {
      await page.mouse.move(state.spin.x, state.spin.y);
      await page.mouse.down();
      await page.mouse.move(state.spin.x + state.spin.dx, state.spin.y + state.spin.dy);
      await page.mouse.up();
      // Без анимаций оригинал рисует модель только по событию: шевелим мышь над ней.
      await page.mouse.move(state.spin.x + 1, state.spin.y);
      await frames(page);
      await page.mouse.move(width - 1, height - 1);
      await frames(page);
    }
    // Прокрутка - тем же числом пикселей, что и колесо в GPUI.
    let scrolled = 0;
    if (state.scroll) {
      scrolled = await page.evaluate(([x, y, by]) => {
        for (let el = document.elementFromPoint(x, y); el; el = el.parentElement) {
          if (el.scrollHeight > el.clientHeight + 1 && /(auto|scroll)/.test(getComputedStyle(el).overflowY)) {
            el.scrollTop = by;
            return el.scrollTop;
          }
        }
        return 0;
      }, [width * 0.65, height * 0.6, state.scroll]);
      await frames(page);
    }
    if (state.pointer) {
      await page.mouse.move(state.pointer.x, state.pointer.y);
      if (state.pointer.down || state.pointer.click) await page.mouse.down();
      if (state.pointer.click) {
        await page.mouse.up();
        await page.mouse.move(width - 1, height - 1);
        await frames(page);
      }
      await frames(page);
    }
    await page.evaluate(() => document.fonts.ready);
    const png = await page.screenshot({ caret: "hide" });
    // Геометрия видимых блоков: по ней сравнение не зависит от растеризации текста.
    const boxes = await page.evaluate(() => [...document.querySelectorAll("button,h1,h2,h3,p,[class*=card],[class*=item],[class*=hero__skin]")]
      .filter((el) => { const r = el.getBoundingClientRect(); const top = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2); return !top || el.contains(top); })
      .map((el) => { const r = el.getBoundingClientRect(); return [el.className.toString().split(" ")[0] || el.tagName, Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)]; })
      .filter((b) => b[3] > 0 && b[4] > 0));
    const targets = !state.wantTargets ? undefined : await page.evaluate(() => [...document.querySelectorAll("button,a[href],input,[role=switch],[role=radio],[role=button]")]
      .map((el) => { const r = el.getBoundingClientRect(); const x = Math.round(r.x + r.width / 2), y = Math.round(r.y + r.height / 2);
        const top = document.elementFromPoint(x, y);
        return top && el.contains(top) && r.width > 4 ? { x, y, rect: [Math.round(r.x), Math.round(r.y), Math.round(r.width), Math.round(r.height)], disabled: !!el.disabled, label: (el.getAttribute("aria-label") || el.textContent || el.placeholder || el.tagName).trim().slice(0, 40) } : null; })
      .filter(Boolean));
    // Нажатие отпускается в стороне: клик не срабатывает.
    if (state.pointer) {
      await page.mouse.move(width - 1, height - 1);
      if (state.pointer.down) await page.mouse.up();
    }
    const unknown = await page.evaluate(() => [...new Set(window.__unknown)]);
    return { png, boxes, targets, scrolled, done, errors: [...errors], unknown };
  } catch (e) {
    // Зависшая вкладка не должна тянуться в следующее состояние.
    await lane.tab?.context.close().catch(() => {});
    lane.tab = undefined;
    throw e;
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) await main();

async function main() {
await mkdir(path.join(out, "png"), { recursive: true });
const log = path.join(out, "results.jsonl");
const done = new Set((await readFile(log, "utf8").catch(() => "")).split("\n").filter(Boolean).map((l) => JSON.parse(l).id));
const queue = generate(Number(args.seed ?? 1));
const browser = await chromium.launch({ headless: true, args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"] });
let count = 0;
const started = Date.now();

async function worker() {
  const lane = {};
  for (let next = queue.next(); !next.done && count < limit; next = queue.next()) {
    const state = next.value;
    if (done.has(state.id)) continue;
    count++;
    let record;
    try {
      const { png, boxes, errors, unknown } = await shoot(browser, state, undefined, url, lane);
      // Одинаковые картинки хранятся один раз.
      const hash = createHash("sha1").update(png).digest("hex").slice(0, 16);
      await writeFile(path.join(out, "png", `${hash}.png`), png);
      record = { id: state.id, screen: state.screen, hash, boxes, errors, unknown };
    } catch (e) {
      record = { id: state.id, screen: state.screen, errors: [e.message.split("\n")[0]] };
    }
    await appendFile(log, JSON.stringify(record) + "\n");
  }
}

await Promise.all(Array.from({ length: workers }, worker));
await browser.close();
const seconds = (Date.now() - started) / 1000;
console.log(`снято ${count} за ${seconds.toFixed(0)} с (${(seconds / Math.max(count, 1)).toFixed(2)} с на состояние), всего возможных ${total}`);
}
