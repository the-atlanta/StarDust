#!/usr/bin/env node
// Проверка, что судья видит кадр именно отправленного состояния: в каждой
// дорожке чередуются A и B, хеши кадров должны чередоваться так же.
//
//   node matrix/fresh.mjs --judge PATH --gpui PATH [--lanes 8] [--rounds 20]

import { spawn } from "node:child_process";
import { mkdir } from "node:fs/promises";
import path from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { dimensions, stateOf } from "./states.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const args = Object.fromEntries(process.argv.slice(2).join(" ").split("--").filter(Boolean).map((a) => {
  const [key, ...rest] = a.trim().split(" ");
  return [key, rest.join(" ")];
}));
const out = path.join(HERE, "..", "out", "matrix", "fresh");
const rounds = Number(args.rounds ?? 20);
// Пиксель оригинала здесь не важен: достаточно любого PNG.
const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

const keys = Object.keys(dimensions);
const state = (changes) => stateOf(keys.map((k) => changes[k] ?? 0));
// Пары с разным видом: другой ник, другой экран, другой размер, другая тема.
const pairs = [{ nick: 2 }, { screen: keys.length && 3 }, { size: 1 }, { theme: 1 }, { playtime: 1 }];

function child(cmd, cmdArgs, env) {
  const proc = spawn(cmd, cmdArgs, { env: { ...process.env, ...env }, stdio: ["pipe", "pipe", "ignore"] });
  const waiting = [];
  createInterface({ input: proc.stdout }).on("line", (line) => waiting.shift()?.(line));
  return { proc, ask: (line) => new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("timeout")), 30000);
    waiting.push((v) => { clearTimeout(timer); resolve(v); });
    proc.stdin.write(line + "\n");
  }) };
}

async function lane(n) {
  const data = path.join(out, `data-${n}`);
  await mkdir(data, { recursive: true });
  const app = child(args.gpui, [], { STARDUST_GPUI_FIXTURE: "1", STARDUST_DATA_DIR: data, STARDUST_GPUI_NO_ACTIVATE: "1" });
  const judge = child(args.judge, [data]);
  await new Promise((r) => setTimeout(r, 8000));
  for (const changes of [{}, { screen: 3 }, {}]) await app.ask(JSON.stringify(state(changes)));
  await new Promise((r) => setTimeout(r, 1000));
  const bad = [];
  const names = new Map();
  const trace = [];
  const b = pairs[n % pairs.length];
  const seen = [new Map(), new Map()];
  for (let i = 0; i < rounds * 2; i++) {
    const s = state(i % 2 ? b : {});
    await app.ask(JSON.stringify(s));
    const v = JSON.parse(await judge.ask(JSON.stringify({ id: s.id, screen: s.screen, pid: app.proc.pid, boxes: [], old: png, hash: true })));
    const key = v.frame ?? v.error;
    seen[i % 2].set(key, (seen[i % 2].get(key) ?? 0) + 1);
    if (!names.has(key)) names.set(key, String.fromCharCode(97 + names.size));
    trace.push(names.get(key));
  }
  const overlap = [...seen[0].keys()].filter((k) => seen[1].has(k));
  app.proc.kill();
  judge.proc.kill();
  return `дорожка ${n} ${JSON.stringify(b)}: вариантов A=${seen[0].size} B=${seen[1].size}, общих=${overlap.length} [A ${[...seen[0].values()]} | B ${[...seen[1].values()]}]${bad.join()} :: ${trace.join("")}`;
}

const lines = await Promise.all(Array.from({ length: Number(args.lanes ?? 8) }, (_, n) => lane(n)));
console.log(lines.join("\n"));
process.exit(0);
