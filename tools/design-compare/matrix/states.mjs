// Модель состояний лаунчера, общая для оригинала и новых клиентов.
// Состояние = индексы значений по измерениям; id повторяет их, поэтому любую
// находку можно воспроизвести по одной строке.

const names = ["nikki", "a", "WWWWWWWWWWWWWWWW", "Lostiii0_0", "iiiiiiiiiiiiiiii"];
const players = (n) => Array.from({ length: n }, (_, i) => names[i % names.length] + (i || ""));
const long = "Очень длинное описание, которое обязано переноситься и не растягивать экран: ".repeat(4);
const mod = (i, extra = {}) => ({
  modId: `mod${i}`, name: `Mod ${i}`, description: "Короткое описание", enabled: i % 2 === 0,
  size: 1024 * 1024 * (i + 1), conflictsWith: [], profiles: [], optional: true, locked: false, ...extra,
});
const post = (title, markdown, pinned = false) => ({
  id: 1, title, markdown, excerpt: markdown.slice(0, 160), authorName: "Zeragorn", pinned,
  createdAt: "2026-07-24T01:35:32Z", updatedAt: "2026-07-24T01:35:32Z",
});

export const dimensions = {
  screen: ["main", "players", "news", "build", "settings", "settings-interface", "settings-account", "settings-about"],
  size: [[1100, 700], [1000, 640], [1400, 900]],
  nick: names,
  badge: [null, { id: 1, emoji: "69", color: "#ff00e6" }, { id: 2, emoji: "★", color: "#ffd24a" }],
  gradient: [null, { id: 1, colorStart: "#7aa2ff", colorEnd: "#ff7ad9" }],
  playtime: [146100, 0, 59, 3600000],
  lastJoined: ["2026-12-11T17:17:00Z", null],
  server: [
    { online: true, players: 6, max: 40, ping: 108, sample: players(6) },
    { online: true, players: 0, max: 40, ping: 12, sample: [] },
    { online: true, players: 40, max: 40, ping: 1999, sample: players(40) },
    { online: false, players: null, max: null, ping: null, sample: [] },
    { online: true, players: 7, max: null, ping: null, sample: players(7) },
  ],
  mods: [
    { total: 112, list: [mod(1), mod(2), mod(3)] },
    { total: 0, list: [] },
    { total: 112, list: [mod(1, { description: long }), mod(2, { name: "Очень-длинное-имя-мода-".repeat(5), description: null })] },
    { total: 999, list: Array.from({ length: 30 }, (_, i) => mod(i)) },
  ],
  news: [
    [post("Новости!", "Начиная с этой версии лаунчера в новостях будет информация о нововведениях.", true)],
    [],
    [post("Длинный заголовок новости ".repeat(6), long)],
    Array.from({ length: 6 }, (_, i) => ({ ...post(`Пост ${i}`, "Текст **жирный** и [ссылка](https://example.invalid)"), id: i + 1 })),
  ],
  theme: ["classic", "amoled"],
  accent: ["violet", "gold"],
  telegram: [true, false],
  admin: [false, true],
};

const keys = Object.keys(dimensions);
export const total = keys.reduce((n, k) => n * dimensions[k].length, 1);

export function stateOf(indices) {
  const state = { id: indices.join(".") };
  keys.forEach((k, i) => { state[k] = dimensions[k][indices[i]]; });
  return state;
}

function mulberry32(seed) {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Порядок прогона: каждый экран с каждым одиночным отклонением, затем случайные сочетания. */
export function* generate(seed = 1) {
  const seen = new Set();
  const emit = function* (indices) {
    const id = indices.join(".");
    if (!seen.has(id)) { seen.add(id); yield stateOf(indices); }
  };
  for (let screen = 0; screen < dimensions.screen.length; screen++) {
    const base = keys.map((k) => (k === "screen" ? screen : 0));
    yield* emit(base);
    for (let i = 1; i < keys.length; i++) {
      for (let v = 1; v < dimensions[keys[i]].length; v++) {
        const next = [...base];
        next[i] = v;
        yield* emit(next);
      }
    }
  }
  const rnd = mulberry32(seed);
  while (seen.size < total) {
    yield* emit(keys.map((k) => Math.floor(rnd() * dimensions[k].length)));
  }
}
