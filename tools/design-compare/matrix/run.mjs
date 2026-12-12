#!/usr/bin/env node
// Ночной прогон пар «оригинал против GPUI».
//
//   node matrix/run.mjs --python PATH --gpui PATH [--lanes 4] [--until 09:00] [--limit N]
//
// Прерванный прогон продолжается по out/matrix/pairs/results.jsonl.

import { spawn } from "node:child_process";
import { mkdir, open, readFile, stat, writeFile } from "node:fs/promises";
import { createReadStream } from "node:fs";
import { createHash } from "node:crypto";
import path from "node:path";
import { serve } from "./dashboard.mjs";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { shoot } from "./old.mjs";
import { dimensions, generate, stateOf } from "./states.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const args = Object.fromEntries(process.argv.slice(2).join(" ").split("--").filter(Boolean).map((a) => {
  const [key, ...rest] = a.trim().split(" ");
  return [key, rest.join(" ")];
}));
const out = path.resolve(args.out ?? path.join(HERE, "..", "out", "matrix", "pairs"));
const lanes = Number(args.lanes ?? 4);
const limit = Number(args.limit ?? Infinity);
// --features scroll,hover,down,click,spin: действия поверх состояний, по очереди.
const acts = ["none", ...(args.features ? args.features.split(",").map((f) => f.trim()).filter(Boolean) : [])];
let turn = 0;
// Раз в 3 секунды одна пара целиком уходит на страницу: что проверяется сейчас.
const live = path.join(out, "live");
let shownAt = 0;
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;

function deadline() {
  if (!args.until) return Infinity;
  const [h, m] = args.until.split(":").map(Number);
  const at = new Date();
  at.setHours(h, m, 0, 0);
  if (at <= new Date()) at.setDate(at.getDate() + 1);
  return at.getTime();
}

/** Дочерний процесс с построчным ответом на запрос. */
function child(cmd, cmdArgs, env) {
  const proc = spawn(cmd, cmdArgs, { env: { ...process.env, ...env }, stdio: ["pipe", "pipe", "ignore"] });
  const waiting = [];
  createInterface({ input: proc.stdout }).on("line", (line) => waiting.shift()?.resolve(line));
  proc.on("exit", () => waiting.splice(0).forEach((w) => w.reject(new Error("process exited"))));
  return {
    proc,
    ask(line, timeout = 15000) {
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => reject(new Error("timeout")), timeout);
        waiting.push({ resolve: (v) => { clearTimeout(timer); resolve(v); }, reject });
        proc.stdin.write(line + "\n");
      });
    },
  };
}

await mkdir(path.join(out, "live"), { recursive: true });
const log = path.join(out, "results.jsonl");
// Журнал читается построчно: за долгий прогон он перерастает предел строки в Node.
const done = new Set();
if (await stat(log).catch(() => null)) {
  for await (const line of createInterface({ input: createReadStream(log), crlfDelay: Infinity })) {
    try {
      const r = JSON.parse(line);
      if (!r.error) done.add(r.id);
    } catch { /* обрезанная при остановке строка */ }
  }
}
const journal = await open(log, "a+");
// Пропажа питания: теряется не больше 20 пар. Сброс на диск идёт в фоне каждые 10,
// и дорожки ждут его, только если диск отстал на все 20.
let unsynced = 0;
let syncing = null;
let writing = Promise.resolve();
function keep(line) {
  writing = writing.then(async () => {
    await journal.write(line);
    unsynced++;
    if (unsynced >= 20 && syncing) await syncing;
    if (unsynced >= 10 && !syncing) {
      unsynced = 0;
      syncing = journal.sync().finally(() => { syncing = null; });
    }
  });
  return writing;
}
// Оборванный хвост после сбоя закрывается переводом строки, чтобы не склеиться с новой записью.
const { size: written } = await journal.stat();
if (written) {
  const last = Buffer.alloc(1);
  await journal.read(last, 0, 1, written - 1);
  if (last[0] !== 10) await journal.write("\n");
}
const queue = generate(Number(args.seed ?? 1));
const end = deadline();
// Обычные окна: видно, что происходит, и скин рисует видеокарта.
const browser = await chromium.launch({ headless: false, channel: "msedge", args: ["--ignore-gpu-blocklist", "--disable-backgrounding-occluded-windows", "--disable-renderer-backgrounding"] });
const clusters = new Map();
let started = Date.now();
let warm = false;
let count = 0;
let failed = 0;
let inRow = 0;
// --skins a.png,b.png: настоящие скины по очереди, одни и те же обоим лаунчерам.
const skins = await Promise.all((args.skins ? args.skins.split(",") : []).map(async (file) => ({
  name: path.basename(file, ".png"),
  path: path.resolve(file),
  url: "data:image/png;base64," + (await readFile(file)).toString("base64"),
})));
let worst = [];

async function lane(n) {
  const data = path.join(out, `data-${n}`);
  await mkdir(data, { recursive: true });
  const launch = () => child(args.gpui, [], { STARDUST_GPUI_FIXTURE: "1", STARDUST_DATA_DIR: data, STARDUST_GPUI_NO_ACTIVATE: "1" });
  // --judge: GPU-судья (gpujudge); без него numpy-судья на Python.
  const judge = args.judge ? child(args.judge, [out]) : child(args.python, [path.join(HERE, "judge.py"), out]);
  // Первые кадры идут, пока грузятся шрифт и фон: судья может увидеть старый.
  const warm = async (proc) => {
    await new Promise((r) => setTimeout(r, 8000));
    for (const i of [0, 3, 0]) await proc.ask(JSON.stringify(stateOf(Object.keys(dimensions).map((k) => (k === "screen" ? i : 0)))), 30000).catch(() => {});
    await new Promise((r) => setTimeout(r, 1000));
  };
  let app = launch();
  const page = {};
  await warm(app);
  let age = 0;
  while (Date.now() < end && count < limit) {
    // Долгий прогон: окно GPUI и вкладка пересоздаются, чтобы память не росла.
    if (++age > 500) {
      age = 0;
      app.proc.kill();
      await page.tab?.context.close().catch(() => {});
      page.tab = undefined;
      app = launch();
      await warm(app);
    }
    const next = queue.next();
    if (next.done) break;
    // Скин у дорожки постоянный: оригинал кеширует головы игроков в памяти.
    const skin = skins[n % (skins.length || 1)];
    let state = skin ? { ...next.value, id: `${next.value.id}-${skin.name}`, skinPath: skin.path } : next.value;
    const kind = acts[turn % acts.length];
    if (kind !== "none") state = { ...state, id: `${state.id}-${kind}`, // Цель действия зависит только от самого состояния: тогда прогоны сравнимы по id.
      act: { kind, n: createHash("md5").update(state.id).digest().readUInt32BE(0) } };
    turn++;
    if (done.has(state.id)) continue;
    // Отсчёт скорости - с первой пары, без запуска приложений.
    if (!warm) { warm = true; started = Date.now(); }
    count++;
    let record = { id: state.id, screen: state.screen };
    try {
      // Действие выбирается по кадру оригинала, поэтому GPUI получает его после.
      const first = shoot(browser, { ...state, skinUrl: skin?.url }, zone, args.url, page);
      const [old] = await Promise.all([first, state.act ? first.then((o) => app.ask(JSON.stringify({ ...state, ...o.done }))) : app.ask(JSON.stringify(state))]);
      if (state.act) record.done = old.done;
      const show = Date.now() - shownAt > 3000;
      if (show) shownAt = Date.now();
      const verdict = await judge.ask(JSON.stringify({ id: state.id, screen: state.screen, pid: app.proc.pid, boxes: old.boxes, old: old.png.toString("base64"), save: show ? path.join(live, "new.png") : undefined }), 30000);
      if (show) {
        await writeFile(path.join(live, "old.png"), old.png);
        await writeFile(path.join(live, "live.json"), JSON.stringify({ at: Date.now(), screen: state.screen, size: state.size, kind: state.act?.kind ?? "состояние", label: old.done?.pointer?.label, skin: skin?.name, score: JSON.parse(verdict).score, lanes }));
      }
      inRow = 0;
      record = { ...record, ...JSON.parse(verdict), oldErrors: old.errors.length ? old.errors : undefined };
      if (record.cluster && record.regions.length) clusters.set(record.cluster, (clusters.get(record.cluster) ?? 0) + 1);
    } catch (e) {
      failed++;
      // Подряд падает всё: умер сервер или браузер, пусть перезапустит night.ps1.
      if (++inRow > 20) process.exit(3);
      record.error = e.message.split("\n")[0];
      app.proc.kill();
      app = launch();
      await warm(app);
    }
    await keep(JSON.stringify(record) + "\n");
    if (count % 500 === 0) await report();
  }
  app.proc.kill();
  judge.proc.kill();
}

async function report() {
  const seconds = (Date.now() - started) / 1000;
  const top = [...clusters].sort((a, b) => b[1] - a[1]);
  await writeFile(path.join(out, "report.json"), JSON.stringify({ count, failed, seconds, perPair: seconds / Math.max(count, 1), clusters: top }, null, 1));
}

// Живая страница прогона; сервер не держит процесс после конца.
serve(out, { host: args.host ?? "127.0.0.1", total: Number.isFinite(limit) ? limit : 0 }).unref();

// --python: наложения, сетки, сдвиги блоков и тепловые карты - в начале, чтобы
// на странице сразу были кадры, и в конце, по всем парам.
function report2() {
  if (!args.python) return Promise.resolve();
  return new Promise((done) => spawn(args.python, [path.join(HERE, "report.py"), out, args.gpui], { stdio: "inherit", env: { ...process.env, PYTHONIOENCODING: "utf-8" } }).on("exit", done));
}
const early = report2();

await Promise.all(Array.from({ length: lanes }, (_, n) => lane(n)));
await report();
await browser.close();
await early;
await report2();
const seconds = (Date.now() - started) / 1000;
console.log(`пар ${count}, сбоев ${failed}, групп расхождений ${clusters.size}, ${seconds.toFixed(0)} с, ${(seconds / Math.max(count, 1)).toFixed(3)} с на пару`);
// Открытая панель держит соединение с сервером: выходим явно.
process.exit(0);
