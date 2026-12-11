use super::*;

/// Правдоподобный мок: строки latest.log игры и лога лаунчера вперемешку,
/// по возрастанию времени. НЕ реальные данные пользователя.
pub static MOCK_ENTRIES: &[LogEntry] = &[
    LogEntry { time: "14:02:03.112", source: S::Launcher, level: L::Info, thread: "main", origin: "launcher", message: "Stardust 2.4.1 · macOS (arm64) · канал stable" },
    LogEntry { time: "14:02:03.204", source: S::Launcher, level: L::Debug, thread: "main", origin: "launcher", message: "Конфиг: ~/Library/Application Support/Stardust/config.json" },
    LogEntry { time: "14:02:03.318", source: S::Launcher, level: L::Info, thread: "main", origin: "launcher", message: "Проверка обновлений…" },
    LogEntry { time: "14:02:03.902", source: S::Launcher, level: L::Debug, thread: "updater", origin: "net/updater", message: "GET https://dl.stardust.example/stable.json → 200 (84 мс)" },
    LogEntry { time: "14:02:04.010", source: S::Launcher, level: L::Info, thread: "main", origin: "launcher", message: "Сборка «Stardust SMP» актуальна: 47 модов, хеш совпал" },
    LogEntry { time: "14:02:04.655", source: S::Launcher, level: L::Info, thread: "main", origin: "net/ping", message: "Пинг mc.stardust.example:27015 — 38 мс" },
    LogEntry { time: "14:02:05.120", source: S::Launcher, level: L::Debug, thread: "main", origin: "skin", message: "Кеш скина: хит (UUID 7f3a…c21e)" },
    LogEntry { time: "14:02:07.444", source: S::Launcher, level: L::Warn, thread: "main", origin: "net/avatar", message: "Не удалось загрузить аватар: таймаут сети 10 c, повтор позже" },
    LogEntry { time: "14:02:09.871", source: S::Launcher, level: L::Info, thread: "main", origin: "launcher", message: "Запуск игры: Java 21.0.5+11-LTS, -Xmx4096M" },
    LogEntry { time: "14:02:09.930", source: S::Launcher, level: L::Debug, thread: "main", origin: "launcher", message: "classpath: 214 записей, natives: arm64" },
    LogEntry { time: "14:02:10.104", source: S::Game, level: L::Info, thread: "main", origin: "minecraft", message: "Setting user: Kitsune_9" },
    LogEntry { time: "14:02:10.118", source: S::Game, level: L::Info, thread: "main", origin: "LWJGL", message: "Backend library: LWJGL 3.3.3+9" },
    LogEntry { time: "14:02:10.241", source: S::Game, level: L::Debug, thread: "main", origin: "minecraft", message: "JVM args: -XX:+UseG1GC -Xmx4G (из лаунчера)" },
    LogEntry { time: "14:02:10.512", source: S::Game, level: L::Info, thread: "main", origin: "modloading", message: "Found mod files: 47 in mods/ (Fabric Loader 0.16.9)" },
    LogEntry { time: "14:02:11.020", source: S::Game, level: L::Info, thread: "main", origin: "Sodium", message: "Renderer: OpenGL 4.1 Metal — Sodium 0.5.13 загружен" },
    LogEntry { time: "14:02:11.388", source: S::Game, level: L::Warn, thread: "Render thread", origin: "minecraft:client", message: "Missing texture: stardust:textures/gui/map_frame.png" },
    LogEntry { time: "14:02:11.902", source: S::Game, level: L::Debug, thread: "Render thread", origin: "minecraft:client", message: "Atlas: blocks 128×128, свет пересчитан" },
    LogEntry { time: "14:02:12.140", source: S::Game, level: L::Info, thread: "main", origin: "minecraft:sound", message: "Loaded 1 284 sounds from resource packs" },
    LogEntry { time: "14:02:12.655", source: S::Game, level: L::Info, thread: "Render thread", origin: "minecraft:client", message: "Created: 1920×1080, фулскрин выкл." },
    LogEntry { time: "14:02:13.301", source: S::Game, level: L::Debug, thread: "Netty Client IO", origin: "netty", message: "Netty 4.1: epoll недоступен, fallback на NIO" },
    LogEntry { time: "14:02:13.977", source: S::Game, level: L::Info, thread: "main", origin: "minecraft:client", message: "Загрузка мира «Stardust SMP-1»…" },
    LogEntry { time: "14:02:15.440", source: S::Game, level: L::Info, thread: "Server thread", origin: "minecraft:server", message: "Preparing spawn area: 100%" },
    LogEntry { time: "14:02:16.208", source: S::Game, level: L::Warn, thread: "Server thread", origin: "minecraft:server", message: "Can't keep up! Running 2043ms behind" },
    LogEntry { time: "14:02:18.764", source: S::Game, level: L::Info, thread: "main", origin: "minecraft:client", message: "Kitsune_9 joined the game" },
    LogEntry { time: "14:02:20.031", source: S::Game, level: L::Debug, thread: "main", origin: "minecraft:client", message: "ChunkBuilder: 12 чанков в очереди на рендер" },
    LogEntry { time: "14:02:24.517", source: S::Game, level: L::Info, thread: "main", origin: "chat", message: "Система: добро пожаловать на Stardust SMP!" },
    LogEntry { time: "14:03:05.882", source: S::Game, level: L::Warn, thread: "Render thread", origin: "minecraft:client", message: "Shader warning: uniform frame_time не используется" },
    LogEntry { time: "14:03:12.880", source: S::Launcher, level: L::Debug, thread: "updater", origin: "launcher", message: "Heartbeat ядра: ok (пинг 2 мс)" },
    LogEntry { time: "14:03:41.205", source: S::Game, level: L::Info, thread: "main", origin: "minecraft:client", message: "Kitsune_9 открыл инвентарь" },
    LogEntry { time: "14:03:58.410", source: S::Game, level: L::Error, thread: "main", origin: "minecraft:sound", message: "Failed to load sound: minecraft:entity.ender_dragon.growl" },
    LogEntry { time: "14:03:58.455", source: S::Game, level: L::Debug, thread: "main", origin: "minecraft:sound", message: "Пропущен повреждённый ogg (пропущено 3)" },
    LogEntry { time: "14:04:44.120", source: S::Game, level: L::Info, thread: "main", origin: "minecraft:client", message: "Сохранение мира…" },
    LogEntry { time: "14:04:44.690", source: S::Game, level: L::Debug, thread: "Server thread", origin: "minecraft:server", message: "RegionFile: r.0.-1.mca записан (18 МБ)" },
    LogEntry { time: "14:05:02.778", source: S::Game, level: L::Warn, thread: "Netty Client IO", origin: "netty", message: "Read timeout: канал /127.0.0.1:54321 закрыт локально" },
    LogEntry { time: "14:05:19.330", source: S::Game, level: L::Info, thread: "main", origin: "chat", message: "Kitsune_9 advances: [Войди в Незер]" },
    LogEntry { time: "14:05:27.310", source: S::Launcher, level: L::Warn, thread: "main", origin: "launcher", message: "Свободно на диске: 3.1 ГБ — сборке нужно ~900 МБ" },
    LogEntry { time: "14:06:11.095", source: S::Game, level: L::Error, thread: "main", origin: "minecraft:client", message: "Exception in player tick: NullPointerException (мод weather2)" },
    LogEntry { time: "14:06:11.140", source: S::Game, level: L::Debug, thread: "main", origin: "minecraft:client", message: "Стэк: WeatherHandler.tick ← PlayerEntity.tick" },
    LogEntry { time: "14:06:47.521", source: S::Game, level: L::Info, thread: "Render thread", origin: "minecraft:client", message: "Скриншот: ~/Pictures/Screenshots/2026-09-12_14.06.47.png" },
    LogEntry { time: "14:07:02.664", source: S::Launcher, level: L::Error, thread: "main", origin: "launcher", message: "Не удалось сохранить скриншот: ~/Pictures/Screenshots — нет доступа" },
    LogEntry { time: "14:07:33.860", source: S::Game, level: L::Warn, thread: "main", origin: "minecraft:client", message: "Entity 1842 (zombie) превысил лимит пассажиров, лодка удалена" },
    LogEntry { time: "14:08:02.214", source: S::Game, level: L::Debug, thread: "main", origin: "minecraft:recipes", message: "RecipeManager: 2 817 рецептов загружено" },
    LogEntry { time: "14:08:15.509", source: S::Launcher, level: L::Info, thread: "main", origin: "launcher", message: "Автосейв настроек выполнен" },
    LogEntry { time: "14:09:12.640", source: S::Game, level: L::Info, thread: "Render thread", origin: "minecraft:client", message: "Render thread FPS: 144, GPU: Apple M3" },
    LogEntry { time: "14:09:31.142", source: S::Launcher, level: L::Debug, thread: "main", origin: "launcher", message: "GC ядра: 12 МБ за 40 мс" },
    LogEntry { time: "14:09:44.301", source: S::Game, level: L::Error, thread: "Netty Client IO", origin: "netty", message: "Не удалось подключиться к mc.stardust.example:25565: Connection refused" },
    LogEntry { time: "14:09:48.925", source: S::Launcher, level: L::Info, thread: "main", origin: "launcher", message: "Вышел в меню — сессия игры завершена кодом 0" },
];

pub fn log_path(source: SourceFilter) -> &'static str {
    match source {
        SourceFilter::All => "~/Library/Application Support/Stardust/logs/",
        SourceFilter::Game => "~/Library/Application Support/Stardust/logs/latest.log",
        SourceFilter::Launcher => "~/Library/Application Support/Stardust/logs/launcher.log",
    }
}

pub fn show_in_label() -> &'static str {
    if cfg!(target_os = "windows") {
        "Show in Explorer"
    } else if cfg!(target_os = "macos") {
        "Show in Finder"
    } else {
        "Open folder"
    }
}

// ── Мини-regex превью: . * ? ^ $ | [...] \d \w \s, без групп ────────
