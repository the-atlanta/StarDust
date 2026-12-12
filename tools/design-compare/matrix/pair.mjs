#!/usr/bin/env node
// Один набор состояний в полном размере: PNG оригинала, блоки DOM и JSON состояния.
//   node matrix/pair.mjs OUT_DIR name:dim=i,dim=i ...   (пустой список = всё по нулям)
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { chromium } from "playwright";
import { shoot } from "./old.mjs";
import { dimensions, stateOf } from "./states.mjs";

const [out, ...specs] = process.argv.slice(2);
await mkdir(out, { recursive: true });
const browser = await chromium.launch({ headless: false, channel: "msedge" });
const zone = Intl.DateTimeFormat().resolvedOptions().timeZone;
for (const spec of specs) {
  const [name, list = ""] = spec.split(":");
  const changes = Object.fromEntries(list.split(",").filter(Boolean).map((c) => c.split("=")));
  const state = stateOf(Object.keys(dimensions).map((k) => Number(changes[k] ?? 0)));
  const shot = await shoot(browser, state, zone, "http://localhost:1421/", {});
  await writeFile(path.join(out, `${name}-old.png`), shot.png);
  await writeFile(path.join(out, `${name}.json`), JSON.stringify(state));
  await writeFile(path.join(out, `${name}-boxes.json`), JSON.stringify(shot.boxes));
}
await browser.close();
