#!/usr/bin/env node
// Перемонтирование против перезагрузки: кадры одних состояний должны совпасть байт в байт.
//
//   node matrix/remount-check.mjs --url http://localhost:1422/ [--limit 300] [--skin a.png]

import { readFile, writeFile, mkdir } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { shoot } from "./old.mjs";
import { generate } from "./states.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const args = Object.fromEntries(process.argv.slice(2).join(" ").split("--").filter(Boolean).map((a) => a.trim().split(" ")));
const out = path.join(HERE, "..", "out", "matrix", "remount-check");
const skinUrl = args.skin ? "data:image/png;base64," + (await readFile(args.skin)).toString("base64") : undefined;
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
await mkdir(out, { recursive: true });
const browser = await chromium.launch({ headless: false, channel: "msedge", args: ["--ignore-gpu-blocklist", "--disable-backgrounding-occluded-windows", "--disable-renderer-backgrounding"] });
const slow = { reload: true };
const fast = {};
const queue = generate(Number(args.seed ?? 1));
const spent = { slow: 0, fast: 0 };
const bad = [];
let count = 0;
const timed = async (key, lane, state) => {
  const from = Date.now();
  const shot = await shoot(browser, state, zone, args.url, lane);
  spent[key] += Date.now() - from;
  return shot;
};
while (count < Number(args.limit ?? 300)) {
  const state = { ...queue.next().value, skinUrl };
  const b = await timed("fast", fast, state);
  const a = await timed("slow", slow, state);
  count++;
  if (!a.png.equals(b.png) || JSON.stringify(a.boxes) !== JSON.stringify(b.boxes) || a.errors.join() !== b.errors.join()) {
    bad.push({ id: state.id, screen: state.screen, errors: b.errors });
    {
      await writeFile(path.join(out, `${state.id}-reload.png`), a.png);
      await writeFile(path.join(out, `${state.id}-remount.png`), b.png);
    }
  }
}
await browser.close();
console.log(`состояний ${count}, расхождений ${bad.length}; перезагрузка ${(spent.slow / count).toFixed(0)} мс, перемонтирование ${(spent.fast / count).toFixed(0)} мс`);
console.log(JSON.stringify(bad.slice(0, 10)));
