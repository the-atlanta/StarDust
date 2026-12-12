#!/usr/bin/env node
// Оригинал: каждый экран, прокрутка, и каждая видимая кнопка в состояниях
// «наведена» и «нажата». Пишет кадры и список состояний для interact.py.
//   node matrix/interact.mjs OUT_DIR
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { chromium } from "playwright";
import { shoot } from "./old.mjs";
import { dimensions, stateOf } from "./states.mjs";

const out = process.argv[2];
await mkdir(out, { recursive: true });
const browser = await chromium.launch({ headless: false, channel: "msedge" });
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
const lane = {};
const list = [];
async function take(state, extra) {
  const shot = await shoot(browser, state, zone, "http://localhost:1421/", lane);
  const n = list.length;
  await writeFile(path.join(out, `${n}-old.png`), shot.png);
  list.push({ n, state: { ...state, wantTargets: undefined, id: `i${n}` }, ...extra });
  return shot;
}
const keys = Object.keys(dimensions);
for (const theme of [0, 1]) {
  for (const [screen, name] of dimensions.screen.entries()) {
    const base = stateOf(keys.map((k) => (k === "screen" ? screen : k === "theme" ? theme : 0)));
    const seen = new Set();
    for (const scroll of [0, 200, 100000]) {
      const shot = await take({ ...base, scroll, wantTargets: true }, { kind: "base", screen: String(name), theme, scroll });
      // Экран не прокручивается дальше - повтор не нужен.
      if (seen.has(shot.scrolled)) { list.pop(); continue; }
      seen.add(shot.scrolled);
      const baseN = list.length - 1;
      for (const t of shot.targets) {
        // Уже проверенную кнопку на другой прокрутке повторять незачем.
        const key = `${t.label}|${t.rect[2]}x${t.rect[3]}|${t.x}`;
        if (seen.has(key)) continue;
        seen.add(key);
        for (const kind of ["hover", "down"]) {
          await take({ ...base, scroll, pointer: { x: t.x, y: t.y, down: kind === "down" } }, { kind, base: baseN, screen: String(name), theme, scroll, label: t.label, rect: t.rect, disabled: t.disabled });
        }
      }
    }
  }
}
await writeFile(path.join(out, "list.json"), JSON.stringify(list));
await browser.close();
console.log(`состояний: ${list.length}`);
