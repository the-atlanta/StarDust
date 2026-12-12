#!/usr/bin/env bash
# Сборка оригинала с window.__remount: новое состояние без перезагрузки страницы.
# main.tsx правится только на время сборки и возвращается как был.
set -euo pipefail
cd "$(dirname "$0")/../../../old_source/launcher"
git diff --quiet -- src/main.tsx || { echo "src/main.tsx уже изменён, не трогаю"; exit 1; }
trap 'git checkout -q -- src/main.tsx' EXIT
node - <<'JS'
const fs = require("fs");
const s = fs.readFileSync("src/main.tsx", "utf8");
const from = 'ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(';
const at = s.indexOf(from);
if (at < 0) throw new Error("main.tsx изменился");
const tree = s.slice(at + from.length, s.lastIndexOf(");")).trim().replace(/,$/, "");
fs.writeFileSync("src/main.tsx", s.slice(0, at) + `const host = document.getElementById("root") as HTMLElement;
const tree = () => (${tree});
let root = ReactDOM.createRoot(host);
root.render(tree());
(window as any).__remount = () => {
  root.unmount();
  applyAppearance(storedAppearance());
  root = ReactDOM.createRoot(host);
  root.render(tree());
};
`);
JS
npx vite build --outDir ../../tools/design-compare/out/dist-remount --emptyOutDir
