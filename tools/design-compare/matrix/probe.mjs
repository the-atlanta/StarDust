// Проба фич: по кадру оригинала на действие; GPUI досъёмывает pair.py.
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
const cases = [["spin-a", 0, "spin", 3], ["spin-b", 0, "spin", 4], ["click", 0, "click", 0], ["click2", 4, "click", 3], ["hover", 4, "hover", 8], ["scroll", 4, "scroll", 1]];
for (const [name, screen, kind, n] of cases) {
  const state = stateOf(Object.keys(dimensions).map((k) => (k === "screen" ? screen : 0)));
  const shot = await shoot(browser, { ...state, id: name, act: { kind, n } }, zone, "http://localhost:1422/", lane);
  await writeFile(path.join(out, `${name}-old.png`), shot.png);
  await writeFile(path.join(out, `${name}.json`), JSON.stringify({ ...state, id: name, ...shot.done }));
  await writeFile(path.join(out, `${name}-boxes.json`), "[]");
  console.log(name, JSON.stringify(shot.done), shot.errors.join());
}
await browser.close();
