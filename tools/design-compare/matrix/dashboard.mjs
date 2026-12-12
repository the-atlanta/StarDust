#!/usr/bin/env node
// Страница прогона: http://localhost:8765. Всё читает из папки прогона,
// поэтому годится и для идущего, и для законченного.
//
//   node matrix/dashboard.mjs RUN_DIR [--host 0.0.0.0] [--total N]

import { createServer } from "node:http";
import { open, readFile, stat } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));

export function serve(out, { host = "127.0.0.1", port = 8765, total = 0 } = {}) {
  const log = path.join(out, "results.jsonl");
  const screens = {};
  const kinds = {};
  let offset = 0, tail = "", count = 0, failed = 0, sum = 0, first = 0, last = 0, busy = null;

  // Журнал растёт: дочитываются только новые строки.
  async function read() {
    const info = await stat(log).catch(() => null);
    if (!info || info.size <= offset) return;
    const file = await open(log, "r");
    const chunk = Buffer.alloc(info.size - offset);
    await file.read(chunk, 0, chunk.length, offset);
    await file.close();
    offset = info.size;
    const lines = (tail + chunk.toString("utf8")).split("\n");
    tail = lines.pop();
    for (const line of lines) {
      let r;
      try { r = JSON.parse(line); } catch { continue; }
      count++;
      if (r.score === undefined) { failed++; continue; }
      sum += r.score;
      const kind = /-(scroll|hover|down|click|spin)$/.exec(r.id)?.[1] ?? "none";
      const k = (kinds[kind] ??= { count: 0, sum: 0 });
      k.count++;
      k.sum += r.score;
      const s = (screens[r.screen] ??= { count: 0, sum: 0 });
      s.count++;
      s.sum += r.score;
    }
    first ||= info.birthtimeMs;
    last = info.mtimeMs;
  }

  async function data() {
    await (busy ??= read().finally(() => (busy = null)));
    const report = path.join(out, "report", "offsets.json");
    const offsets = JSON.parse(await readFile(report, "utf8").catch(() => "{}"));
    const version = Math.round((await stat(report).catch(() => ({ mtimeMs: 0 }))).mtimeMs);
    const parity = (n, s) => (n ? 100 * (1 - s / n) : null);
    return {
      count, failed, total, offsets, version,
      live: JSON.parse(await readFile(path.join(out, "live", "live.json"), "utf8").catch(() => "null")),
      elapsed: first ? Math.round((last - first) / 1000) : 0,
      kinds: Object.fromEntries(Object.entries(kinds).map(([k, v]) => [k, { count: v.count, parity: parity(v.count, v.sum) }])),
      rate: last > first ? (count / ((last - first) / 1000)).toFixed(1) : "0",
      parity: parity(count - failed, sum),
      screens: Object.fromEntries(Object.entries(screens).map(([k, s]) => [k, { count: s.count, parity: parity(s.count, s.sum) }])),
    };
  }

  const server = createServer(async (req, res) => {
    const url = req.url.split("?")[0];
    const send = (code, type, body) => { res.writeHead(code, { "content-type": type, "cache-control": "no-store" }); res.end(body); };
    // Только картинки из трёх папок прогона, имена без разделителей пути.
    const image = url.match(/^\/img\/(report|heat|pairs|live)\/([a-z0-9-]+\.png)$/);
    try {
      if (url === "/data") return send(200, "application/json", JSON.stringify(await data()));
      if (image) return send(200, "image/png", await readFile(path.join(out, image[1], image[2])));
      if (url === "/") return send(200, "text/html; charset=utf-8", await readFile(path.join(HERE, "dashboard.html")));
      send(404, "text/plain", "нет");
    } catch {
      send(404, "text/plain", "ещё не готово");
    }
  });
  server.listen(port, host);
  return server;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [dir, ...rest] = process.argv.slice(2);
  const option = (name, fallback) => (rest.includes(name) ? rest[rest.indexOf(name) + 1] : fallback);
  serve(path.resolve(dir), { host: option("--host", "127.0.0.1"), total: Number(option("--total", 0)) });
  console.log(`страница прогона ${dir}: порт 8765`);
}
