//! Апдейтер-запускалка StarDust (схема Discord).
//!
//! Один бинарь на все случаи: как установщик (`StarDust-Setup.exe` /
//! `stardust-installer.exe`) ставит апдейтер, ярлыки и мигратор, как
//! `StarDust.exe` при каждом запуске проверяет канал на
//! `star.mitsuki.cc`, обновляет компоненты (ядро/WinUI/GPUI по отдельности,
//! подпись+хэш до установки) и запускает актуальный лаунчер. Ядро и клиент
//! внутри установщика не лежат; мигатор вшит и достаётся при установке.

#![feature(default_field_values, nonpoison_mutex, sync_nonpoison, duration_constants,
    thread_sleep_until, string_replace_in_place, path_absolute_method, once_cell_try,
    iter_map_windows, likely_unlikely, postfix_match, yeet_expr, mut_ref, derive_from, splat,
    contracts, field_projections, extern_types, profiling_marker_api, unsafe_fields,
    inherent_associated_types, associated_type_defaults)]
#![allow(incomplete_features, unused_features)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use stardust_core::paths::DataPaths;
use stardust_installer::install::{
    is_safe_version, load_state, rollback_components, save_state, InstallState,
};
use stardust_installer::launch::{
    create_shortcuts, default_install_dir, launch, resolve_gui_exe,
};
use stardust_installer::progress::{
    spawn_stdin_cancel_reader, CancelToken, CliSink, NdjsonSink, ProgressEvent, ProgressSink,
};
use stardust_installer::updater::{ensure_component, fetch_manifest, COMPONENTS};
use stardust_installer::{InstallError, Result, DEFAULT_CHANNEL_URL};

/// Мигратор внутри установщика: формально отдельная программа, по факту
/// один файл у тестера. Пустой файл-заглушка на dev-сборке — шаг пропускается.
const BUNDLED_MIGRATOR: &[u8] = include_bytes!("../assets/stardust-migrate.exe");

#[derive(Default)]
struct Opts {
    dir: Option<PathBuf>,
    channel: String,
    channel_explicit: bool,
    manifest_override: Option<String>,
    check: bool,
    no_launch: bool,
    no_migrate: bool,
    rollback: bool,
    force_install: bool,
    gpui: bool,
    console: bool,
}

fn parse_args(args: &[String]) -> std::result::Result<Opts, String> {
    let mut opts = Opts { channel: DEFAULT_CHANNEL_URL.to_string(), ..Default::default() };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--dir" if i + 1 < args.len() => { opts.dir = Some(PathBuf::from(&args[i + 1])); i += 2; }
            "--channel-url" if i + 1 < args.len() => {
                opts.channel = args[i + 1].clone();
                opts.channel_explicit = true;
                i += 2;
            }
            "--manifest-url" if i + 1 < args.len() => {
                opts.manifest_override = Some(args[i + 1].clone());
                i += 2;
            }
            "--check" => { opts.check = true; i += 1; }
            "--no-launch" => { opts.no_launch = true; i += 1; }
            "--no-migrate" => { opts.no_migrate = true; i += 1; }
            "--rollback" => { opts.rollback = true; i += 1; }
            "--install" => { opts.force_install = true; i += 1; }
            "--gpui" => { opts.gpui = true; i += 1; }
            "--winui" => { opts.gpui = false; i += 1; }
            "--console" => { opts.console = true; i += 1; }
            other => return Err(format!("неизвестный аргумент: {other}")),
        }
    }
    Ok(opts)
}

/// Контекст запуска из env: pipe-режим (события NDJSON в stdout, команды
/// отмены в stdin), офлайн-сид и пути модулей из staging архива.
/// `--console` отключает pipe даже при `STARDUST_PIPE_PROTOCOL=1`.
struct PipeCtx {
    pipe: bool,
    sink: Box<dyn ProgressSink>,
    cancel: CancelToken,
    channel_url: Option<String>,
    components_dir: Option<PathBuf>,
    migrator_path: Option<PathBuf>,
}

impl PipeCtx {
    fn from_env(console: bool) -> Self {
        let pipe = !console
            && matches!(std::env::var("STARDUST_PIPE_PROTOCOL").as_deref(), Ok("1"));
        let env_nonempty = |name: &str| {
            std::env::var(name)
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        let cancel = CancelToken::new();
        if pipe {
            spawn_stdin_cancel_reader(std::io::stdin(), cancel.clone());
        }
        Self {
            pipe,
            sink: if pipe {
                Box::new(NdjsonSink::new())
            } else {
                Box::new(CliSink)
            },
            cancel,
            channel_url: env_nonempty("STARDUST_CHANNEL_URL"),
            components_dir: env_nonempty("STARDUST_COMPONENTS_DIR").map(PathBuf::from),
            migrator_path: env_nonempty("STARDUST_MIGRATOR_PATH").map(PathBuf::from),
        }
    }

    fn check_cancelled(&self) -> Result<()> {
        if self.cancel.is_cancelled() {
            Err(InstallError::new("installer.cancelled", "cancelled"))
        } else {
            Ok(())
        }
    }
}

fn main() {
    let code = {
        let _telemetry = stardust_telemetry::init(stardust_telemetry::TelemetryConfig::from_env(), "installer");
        real_main()
    };
    stardust_telemetry::flush_current(std::time::Duration::from_secs(2));
    std::process::exit(code);
}

fn real_main() -> i32 {
    let argv0 = std::env::args().next().unwrap_or_default();
    let argv0_name = Path::new(&argv0)
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut opts = match parse_args(&args) {
        Ok(opts) => opts,
        Err(err) => {
            eprintln!("{err}");
            return 2;
        }
    };
    if argv0_name.contains("gpui") {
        opts.gpui = true;
    }
    let install_mode = opts.force_install
        || argv0_name.contains("setup")
        || argv0_name.contains("installer");
    let root = opts.dir.clone().unwrap_or_else(default_install_dir);
    let ctx = PipeCtx::from_env(opts.console);
    if let Err(err) = run(&root, &opts, install_mode, &ctx) {
        stardust_telemetry::capture_error(&err, "installer run");
        if err.code == "installer.cancelled" {
            if ctx.pipe {
                ctx.sink.on_event(&ProgressEvent::Failed {
                    name: None,
                    message: "cancelled".to_string(),
                });
            }
            return 2;
        }
        if ctx.pipe {
            ctx.sink.on_event(&ProgressEvent::Failed {
                name: None,
                message: err.to_string(),
            });
        } else {
            eprintln!("Ошибка: {err}");
            eprintln!("Старый лаунчер не тронут. Можно вернуться в него и написать в поддержку.");
        }
        return 1;
    }
    0
}

fn run(root: &Path, opts: &Opts, install_mode: bool, ctx: &PipeCtx) -> Result<()> {
    std::fs::create_dir_all(root)
        .map_err(|e| InstallError::new("installer.fs", format!("каталог установки: {e}")))?;
    let mut migrator = None;
    if install_mode {
        migrator = install_self(root, opts)?;
    }
    // Канал: явный --channel-url важнее всего, затем env-override
    // STARDUST_CHANNEL_URL, затем config.json и дефолт.
    let channel = if opts.channel_explicit {
        opts.channel.clone()
    } else if let Some(channel_url) = &ctx.channel_url {
        channel_url.clone()
    } else {
        read_config_channel(root).unwrap_or_else(|| opts.channel.clone())
    };
    let mut state = load_state(root)?;
    seed_legacy_state(root, &mut state)?;

    if opts.rollback {
        let done = rollback_components(root)?;
        let text = if done { "Откат выполнен" } else { "Откатывать некуда" };
        if ctx.pipe {
            eprintln!("{text}");
        } else {
            println!("{text}");
        }
        if opts.no_launch {
            return Ok(());
        }
        return launch(root, &load_state(root)?, client_of(opts), false, ctx.pipe);
    }
    if opts.check {
        for comp in COMPONENTS {
            let dto = fetch_manifest(&channel, comp)?;
            let line = match (&dto, state.get(comp)) {
                (Some(dto), installed) => format!(
                    "{comp}: установлена {:?}, доступна {}",
                    installed, dto.version
                ),
                (None, installed) => format!("{comp}: канал недоступен, установлена {:?}", installed),
            };
            if ctx.pipe {
                eprintln!("{line}");
            } else {
                println!("{line}");
            }
        }
        return Ok(());
    }

    let state_before = state.clone();
    for comp in COMPONENTS {
        let override_url = if comp == "winui" { opts.manifest_override.as_deref() } else { None };
        ensure_component(
            root,
            &channel,
            comp,
            state_before.get(comp),
            override_url,
            ctx.sink.as_ref(),
            &ctx.cancel,
            ctx.components_dir.as_deref(),
        )?;
    }
    ctx.check_cancelled()?;
    state = load_state(root)?;
    let all_present = COMPONENTS.iter().all(|comp| state.get(comp).is_some());
    let any_change =
        COMPONENTS.iter().any(|comp| state.get(comp) != state_before.get(comp));
    if all_present && !any_change {
        ctx.sink.on_event(&ProgressEvent::UpToDate);
    }
    migration_step(root, opts, migrator, ctx);
    ctx.check_cancelled()?;
    launch(root, &state, client_of(opts), opts.no_launch, ctx.pipe)?;
    ctx.sink.on_event(&ProgressEvent::Done);
    Ok(())
}

fn client_of(opts: &Opts) -> &'static str {
    if opts.gpui { "gpui" } else { "winui" }
}

/// Режим установщика: постоянный апдейтер и мигратор в корень, конфиг, ярлыки.
fn install_self(root: &Path, opts: &Opts) -> Result<Option<PathBuf>> {
    let exe = std::env::current_exe()
        .map_err(|e| InstallError::new("installer.fs", format!("свой exe: {e}")))?;
    for name in ["StarDust.exe", "StarDust-GPUI.exe"] {
        let dest = root.join(name);
        if same_file(&exe, &dest) {
            continue;
        }
        std::fs::copy(&exe, &dest)
            .map_err(|e| InstallError::new("installer.fs", format!("апдейтер {name}: {e}")))?;
    }
    let migrator = extract_migrator(root);
    let config = root.join("config.json");
    if !config.exists() {
        let body = serde_json::json!({
            "channel_url": opts.channel,
            "default_client": client_of(opts),
        });
        std::fs::write(&config, body.to_string())
            .map_err(|e| InstallError::new("installer.fs", format!("конфиг: {e}")))?;
    }
    match copy_gui_module(root, &exe) {
        Some(gui_exe) => create_shortcuts(root, &gui_exe),
        None => eprintln!("GUI-модуль не найден рядом с апдейтером — ярлыки рабочего стола пропущены"),
    }
    Ok(migrator)
}

/// Скопировать GUI-модуль (`STARDUST_GUI_MODULE` или соседний `stardust-gui`)
/// в корень рядом с апдейтером; ярлыки ведут на постоянную копию. Без
/// модуля — `None` (ярлыки пропускаются прежним сообщением).
fn copy_gui_module(root: &Path, exe: &Path) -> Option<PathBuf> {
    let src = resolve_gui_exe(exe)?;
    let dest = root.join(src.file_name()?);
    if same_file(&src, &dest) {
        return Some(dest);
    }
    match std::fs::copy(&src, &dest) {
        Ok(_) => Some(dest),
        Err(_) => Some(src),
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Достать вшитый мигратор в корень установки. `None` — в сборке нет.
fn extract_migrator(root: &Path) -> Option<PathBuf> {
    if BUNDLED_MIGRATOR.is_empty() {
        return None;
    }
    let path = root.join("stardust-migrate.exe");
    if std::fs::write(&path, BUNDLED_MIGRATOR).is_err() {
        eprintln!("Мигратор не распаковался — миграция пропущена");
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
    }
    Some(path)
}

/// Миграция по маркеру: старый вход есть, миграции ещё не было — запустить
/// отдельный `stardust-migrate`. Ошибка не валит запуск (ядро само
/// переносит вход при старте).
fn migration_step(root: &Path, opts: &Opts, migrator: Option<PathBuf>, ctx: &PipeCtx) {
    if opts.no_migrate {
        return;
    }
    let marker = root.join("state").join("migrated.txt");
    if marker.exists() {
        return;
    }
    let legacy_dir = DataPaths::legacy_launcher_dir();
    let has_legacy = legacy_dir
        .as_ref()
        .map(|dir| dir.join("session.json").exists())
        .unwrap_or(false);
    if !has_legacy {
        let _ = write_marker(root, "no-legacy");
        return;
    }
    // Путь мигратора из staging архива важнее вшитого.
    let migrator = match ctx
        .migrator_path
        .clone()
        .or_else(|| migrator.or_else(|| extract_migrator(root)))
    {
        Some(path) => path,
        None => {
            if !ctx.pipe {
                println!("Мигратор не вшит в эту сборку — вход перенесёт ядро при старте.");
            }
            return;
        }
    };
    ctx.sink.on_event(&ProgressEvent::Migrating);
    // В pipe-режиме stdout мигратора отрезаем: мигатор печатает обычный
    // текст, а stdout установщика — чистый NDJSON. В консоли — как раньше.
    let mut migrator_cmd = Command::new(&migrator);
    if ctx.pipe {
        migrator_cmd.stdout(Stdio::null());
    }
    match migrator_cmd.status() {
        Ok(status) if status.success() => {
            let _ = write_marker(root, "ok");
            if !ctx.pipe {
                println!("Миграция выполнена.");
            }
        }
        Ok(status) => eprintln!("Мигратор завершился с кодом {status} — продолжим без него."),
        Err(err) => eprintln!("Мигратор не запустился: {err} (продолжаем без него)"),
    }
}

fn write_marker(root: &Path, text: &str) -> Result<()> {
    let dir = root.join("state");
    std::fs::create_dir_all(&dir)
        .map_err(|e| InstallError::new("installer.fs", format!("каталог состояния: {e}")))?;
    std::fs::write(dir.join("migrated.txt"), text)
        .map_err(|e| InstallError::new("installer.fs", format!("маркер миграции: {e}")))
}

/// Старая раскладка одного пакета (`current.txt` + `app-<v>`): подхватить
/// версию WinUI в новое состояние, каталог при этом не трогаем.
fn seed_legacy_state(root: &Path, state: &mut InstallState) -> Result<()> {
    if state.winui.is_some() {
        return Ok(());
    }
    let Ok(text) = std::fs::read_to_string(root.join("current.txt")) else {
        return Ok(());
    };
    let version = text.trim();
    if is_safe_version(version) && root.join(format!("app-{version}")).is_dir() {
        state.winui = Some(version.to_string());
        save_state(root, state)?;
    }
    Ok(())
}

fn read_config_channel(root: &Path) -> Option<String> {
    let bytes = std::fs::read(root.join("config.json")).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    value.get("channel_url")?.as_str().map(str::to_string)
}
