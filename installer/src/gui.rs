//! GUI-модуль StarDust: Slint-мастер установки и тихий апдейтер.
//!
//! Логики скачивания/установки здесь нет: GUI спавнит модули
//! установщика/апдейтера как дочерние процессы по трубам (Task 2/3),
//! рисует NDJSON-события прогресса и пишет команду отмены в stdin.
//! Окно обновления создаётся скрытым и показывается только при первом
//! событии с настоящей работой (`show_window_on_first_progress`).

use std::cell::RefCell;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};

use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use stardust_os::{kill_on_close_guard, KillOnCloseGuard, ModuleSpec, PlatformServices, RealPlatform};

use crate::progress::ProgressEvent;

slint::include_modules!();

// ---------------------------------------------------------------------------
// Телеметрия компонента `gui`: только режим и исход, без путей, имён
// пользователя и секретов (сообщения уходят в отчёты).
// ---------------------------------------------------------------------------

/// Открытие мастера (полный текст добавляет `mode=`).
pub const TELEMETRY_WIZARD_OPENED: &str = "wizard opened";
/// Ребёнок завершился успешно.
pub const TELEMETRY_INSTALL_FINISHED: &str = "install finished";
/// Ребёнок завершился отменой (код 2).
pub const TELEMETRY_INSTALL_CANCELLED: &str = "install cancelled";
/// Ребёнок завершился ошибкой или не запустился.
pub const TELEMETRY_INSTALL_FAILED: &str = "install failed";

/// Полное сообщение открытия мастера: `wizard opened mode=install|update`.
pub fn telemetry_wizard_opened(mode: GuiMode) -> String {
    let mode_name = match mode {
        GuiMode::Install => "install",
        GuiMode::Update => "update",
    };
    format!("{TELEMETRY_WIZARD_OPENED} mode={mode_name}")
}

/// Исход завершившегося ребёнка для телеметрии: код 2 — отмена (модуль шлёт
/// `failed{cancelled}` раньше кода 2, поэтому код важнее флага `failed`),
/// `failed` или любой иной ненулевой код — ошибка, чистый 0 — успех.
pub fn install_outcome_telemetry(
    code: i32,
    failed: bool,
) -> (stardust_telemetry::LogLevel, &'static str) {
    if code == 2 {
        (stardust_telemetry::LogLevel::Info, TELEMETRY_INSTALL_CANCELLED)
    } else if failed || code != 0 {
        (stardust_telemetry::LogLevel::Warn, TELEMETRY_INSTALL_FAILED)
    } else {
        (stardust_telemetry::LogLevel::Info, TELEMETRY_INSTALL_FINISHED)
    }
}

// ---------------------------------------------------------------------------
// Чистая логика над событиями (без Slint-рантайма: покрыта unit-тестами)
// ---------------------------------------------------------------------------

/// Итог применения одного события к модели строк.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApplyOutcome {
    /// Событие — настоящая работа: окно стоит показать (если ещё скрыто).
    pub shown: bool,
    /// Событие завершает процесс успешно (`done`).
    pub done: bool,
}

/// Байты в мегабайтах с одной цифрой после точки (десятичный разделитель —
// точка, как принято в логах проекта, не запятая RU-локали).
pub fn format_mb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_000_000.0)
}

fn row_for<'a>(rows: &'a mut Vec<ComponentRow>, name: &str) -> &'a mut ComponentRow {
    if let Some(pos) = rows.iter().position(|r| r.name == name) {
        return &mut rows[pos];
    }
    rows.push(ComponentRow {
        name: name.into(),
        status: String::new().into(),
        fraction: 0.0,
        done: false,
    });
    rows.last_mut().expect("строка только что добавлена")
}

/// Применить событие прогресса к строкам компонентов.
///
/// Идемпотентность: повторный `ComponentStarted` для того же имени
/// (seed-fallback может прислать его дважды) переиспользует и обновляет
/// существующую строку, а не плодит вторую.
pub fn apply_event(rows: &mut Vec<ComponentRow>, e: &ProgressEvent) -> ApplyOutcome {
    match e {
        ProgressEvent::ComponentStarted { name, version } => {
            let row = row_for(rows, name);
            row.done = false;
            row.fraction = 0.0;
            row.status = if version.is_empty() {
                "Подготовка…".into()
            } else {
                format!("версия {version}").into()
            };
            ApplyOutcome { shown: true, done: false }
        }
        ProgressEvent::Downloading { name, downloaded, total } => {
            let row = row_for(rows, name);
            row.status = if *total > 0 {
                format!("{} / {} MB", format_mb(*downloaded), format_mb(*total)).into()
            } else {
                format!("{} MB", format_mb(*downloaded)).into()
            };
            row.fraction = if *total > 0 {
                (*downloaded as f32 / *total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            ApplyOutcome { shown: true, done: false }
        }
        ProgressEvent::Verifying { name } => {
            let row = row_for(rows, name);
            row.status = "Проверка…".into();
            row.fraction = 1.0;
            ApplyOutcome { shown: true, done: false }
        }
        ProgressEvent::Installed { name, version, .. } => {
            let row = row_for(rows, name);
            row.done = true;
            row.fraction = 1.0;
            row.status = format!("установлено · версия {version}").into();
            ApplyOutcome { shown: true, done: false }
        }
        ProgressEvent::AlreadyCurrent { name, version } => {
            let row = row_for(rows, name);
            row.done = true;
            row.fraction = 1.0;
            row.status = format!("уже актуально · версия {version}").into();
            // Тихое обновление: актуальность — не повод показывать окно.
            ApplyOutcome { shown: false, done: false }
        }
        ProgressEvent::UpToDate => ApplyOutcome { shown: false, done: false },
        ProgressEvent::Migrating => {
            let row = row_for(rows, "Перенос входа");
            row.done = false;
            if row.status.is_empty() {
                row.status = "Выполняется…".into();
            }
            ApplyOutcome { shown: true, done: false }
        }
        ProgressEvent::Done => ApplyOutcome { shown: false, done: true },
        ProgressEvent::Failed { name, message } => {
            let row = row_for(rows, name.as_deref().unwrap_or("Ошибка"));
            row.done = false;
            row.status = message.clone().into();
            ApplyOutcome { shown: true, done: false }
        }
    }
}

/// Общий прогресс для «кометы»: среднее по строкам (пусто — 0).
pub fn overall_progress(rows: &[ComponentRow]) -> f32 {
    if rows.is_empty() {
        return 0.0;
    }
    let sum: f32 = rows.iter().map(|r| r.fraction.clamp(0.0, 1.0)).sum();
    sum / rows.len() as f32
}

/// Показывать окно в первый раз: только на первом рабочем событии.
/// `up_to_date` / `done`-без-работы окно не открывают и флаг не ставят.
pub fn show_window_on_first_progress(already_shown: &mut bool, outcome: &ApplyOutcome) -> bool {
    if *already_shown || !outcome.shown {
        return false;
    }
    *already_shown = true;
    true
}

/// Человеческая строка события для хвоста лога (`error-details`).
pub fn describe_event(e: &ProgressEvent) -> String {
    match e {
        ProgressEvent::ComponentStarted { name, version } => {
            format!("{name}: версия {version}")
        }
        ProgressEvent::Downloading { name, downloaded, total } => {
            if *total > 0 {
                format!("{name}: {} / {} MB", format_mb(*downloaded), format_mb(*total))
            } else {
                format!("{name}: {} MB", format_mb(*downloaded))
            }
        }
        ProgressEvent::Verifying { name } => format!("{name}: проверка…"),
        ProgressEvent::Installed { name, version, .. } => {
            format!("{name}: установлено {version}")
        }
        ProgressEvent::AlreadyCurrent { name, version } => {
            format!("{name}: уже актуально {version}")
        }
        ProgressEvent::UpToDate => "Всё уже актуально".to_string(),
        ProgressEvent::Migrating => "Перенос входа…".to_string(),
        ProgressEvent::Done => "Готово".to_string(),
        ProgressEvent::Failed { name, message } => match name {
            Some(name) => format!("{name}: {message}"),
            None => message.clone(),
        },
    }
}

/// Звёзды для фона: детерминированный псевдо-ранд (LCG, без зависимостей),
/// ~90 точек: x/y — доли окна, size — пиксели, phase — 0..1 для мерцания.
pub fn make_stars(count: usize) -> Vec<Star> {
    let mut state: u64 = 0x5EED_2026;
    let mut next = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((state >> 40) as f32) / ((1u64 << 24) as f32)
    };
    (0..count)
        .map(|_| Star {
            x: next(),
            y: next(),
            size: 1.0 + next() * 2.0,
            phase: next(),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Аргументы, пути модулей, env/args для спавна
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiMode {
    Install,
    Update,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuiArgs {
    pub mode: GuiMode,
    pub gpui: bool,
}

/// Разбор argv GUI: `--mode=update|install`, `--gpui`; неизвестное игнорируем
/// (аргументы могут дополнять шелл и ярлыки).
pub fn parse_gui_args(args: &[String]) -> GuiArgs {
    let mut out = GuiArgs { mode: GuiMode::Install, gpui: false };
    for arg in args {
        match arg.as_str() {
            "--mode=update" => out.mode = GuiMode::Update,
            "--mode=install" => out.mode = GuiMode::Install,
            "--gpui" => out.gpui = true,
            _ => {}
        }
    }
    out
}

/// Кандидаты пути модуля по порядку резолюции: `STARDUST_FS_ROOT/modules/<file>`,
/// соседний файл рядом с GUI, `<gui-dir>/modules/<file>`.
pub fn module_candidates(fs_root: Option<&Path>, gui_dir: &Path, file_name: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(root) = fs_root {
        candidates.push(root.join("modules").join(file_name));
    }
    candidates.push(gui_dir.join(file_name));
    candidates.push(gui_dir.join("modules").join(file_name));
    candidates
}

/// Первый существующий кандидат; если ни одного нет — первый по приоритету
/// (по нему спавн честно упадёт с внятным путём в ошибке).
pub fn resolve_module_path(fs_root: Option<&Path>, gui_dir: &Path, file_name: &str) -> PathBuf {
    let candidates = module_candidates(fs_root, gui_dir, file_name);
    candidates
        .iter()
        .find(|p| p.exists())
        .cloned()
        .unwrap_or_else(|| candidates[0].clone())
}

/// Апдейтер дополнительно: в установленной папке он живёт как
/// `StarDust.exe` / `StarDust-GPUI.exe` рядом с GUI (см. `install_self`).
pub fn resolve_updater_path(fs_root: Option<&Path>, gui_dir: &Path, gpui: bool) -> PathBuf {
    let resolved = resolve_module_path(fs_root, gui_dir, "stardust-updater.exe");
    if resolved.exists() {
        return resolved;
    }
    let installed = if gpui {
        vec![gui_dir.join("StarDust-GPUI.exe"), gui_dir.join("StarDust.exe")]
    } else {
        vec![gui_dir.join("StarDust.exe")]
    };
    installed.into_iter().find(|p| p.exists()).unwrap_or(resolved)
}

/// Env протокола труб для дочернего модуля. Пути из staging (`fs_root`)
/// выставляем явно, чтобы ручной запуск мастера тоже работал офлайн.
pub fn module_env(fs_root: Option<&Path>) -> Vec<(String, String)> {
    let mut env = vec![("STARDUST_PIPE_PROTOCOL".to_string(), "1".to_string())];
    if let Some(root) = fs_root {
        env.push((
            "STARDUST_COMPONENTS_DIR".to_string(),
            root.join("components").display().to_string(),
        ));
        env.push((
            "STARDUST_MIGRATOR_PATH".to_string(),
            root.join("modules").join("stardust-migrate.exe").display().to_string(),
        ));
        env.push((
            "STARDUST_GUI_MODULE".to_string(),
            root.join("modules").join("stardust-gui.exe").display().to_string(),
        ));
    }
    env
}

/// Аргументы установщика из выбора мастера. `--no-launch` всегда: запуск
/// клиента после финиша делает `finish(true)` (чекбокс шага 3), иначе
/// модуль запустил бы клиента ещё до этого шага.
pub fn installer_args(install_path: &str, gpui: bool) -> Vec<String> {
    let mut args = vec!["--dir".to_string(), install_path.to_string(), "--no-launch".to_string()];
    if gpui {
        args.push("--gpui".to_string());
    }
    args
}

/// Аргументы апдейтера в update-режиме: клиент запускает сам модуль.
pub fn updater_args(gpui: bool) -> Vec<String> {
    if gpui {
        vec!["--gpui".to_string()]
    } else {
        Vec::new()
    }
}

/// Отцепленный запуск (finish(true) после установки): без труб и без
/// pipe-env, ввод-вывод в null. Дочерний процесс переживает выход GUI.
pub fn spawn_detached_program(program: &Path, args: &[String]) -> std::io::Result<()> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .env_remove("STARDUST_PIPE_PROTOCOL");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn().map(|_| ())
}

/// Кандидаты апдейтера для `finish(true)`: сначала установленная папка
/// (`StarDust-GPUI.exe` / `StarDust.exe` по выбранному клиенту — установщик
/// кладёт оба файла именно туда), затем обычная резолюция рядом с GUI /
/// из `STARDUST_FS_ROOT`. Первый существующий; иначе первый по порядку.
pub fn resolve_finish_updater_path(
    install_root: &Path,
    fs_root: Option<&Path>,
    gui_dir: &Path,
    gpui: bool,
) -> PathBuf {
    let (chosen, other) = if gpui {
        ("StarDust-GPUI.exe", "StarDust.exe")
    } else {
        ("StarDust.exe", "StarDust-GPUI.exe")
    };
    let mut candidates = vec![install_root.join(chosen), install_root.join(other)];
    candidates.extend(module_candidates(fs_root, gui_dir, "stardust-updater.exe"));
    candidates.push(gui_dir.join(chosen));
    candidates.push(gui_dir.join(other));
    candidates
        .iter()
        .find(|candidate| candidate.exists())
        .cloned()
        .unwrap_or_else(|| candidates[0].clone())
}

/// Аргументы отцепленного запуска после установки: тот же `--dir`, что был
/// у установщика, консольный режим вместо pipe.
pub fn finish_launch_args(install_path: &str, gpui: bool) -> Vec<String> {
    let mut args = vec![
        "--dir".to_string(),
        install_path.to_string(),
        "--console".to_string(),
    ];
    if gpui {
        args.push("--gpui".to_string());
    }
    args
}

/// Попытка запуска после установки. Ошибка спавна возвращается `Err` с
/// человеческим текстом: вызывающий показывает её на шаге 4 и не выходит
/// с кодом 0 молча.
pub fn run_finish_launch(program: &Path, args: &[String]) -> Result<(), String> {
    spawn_detached_program(program, args).map_err(|err| {
        format!(
            "Не удалось запустить StarDust после установки ({}): {err}",
            program.display()
        )
    })
}

// ---------------------------------------------------------------------------
// Состояние UI-потока и спавн модуля с reader-потоком
// ---------------------------------------------------------------------------

type ChildStdin = std::process::ChildStdin;

struct UiState {
    rows: Vec<ComponentRow>,
    log: Vec<String>,
    stdin: Option<Arc<Mutex<ChildStdin>>>,
    shown: bool,
    close_after_cancel: bool,
    exit_code: i32,
    /// Поколение запуска: события/exit прошлого ребёнка после retry игнорируем.
    run_id: u64,
    /// Было событие `failed` (или ошибка спавна): поздний exit 0 не стирает ошибку.
    failed: bool,
}

impl UiState {
    fn new() -> Self {
        Self {
            rows: Vec::new(),
            log: Vec::new(),
            stdin: None,
            shown: false,
            close_after_cancel: false,
            exit_code: 0,
            run_id: 0,
            failed: false,
        }
    }

    fn cancel_child(&self) {
        if let Some(stdin) = &self.stdin {
            if let Ok(mut locked) = stdin.lock() {
                let _ = writeln!(locked, r#"{{"cmd":"cancel"}}"#);
                let _ = locked.flush();
            }
        }
    }

    fn push_log(&mut self, line: String) {
        self.log.push(line);
        if self.log.len() > 60 {
            let excess = self.log.len() - 60;
            self.log.drain(..excess);
        }
    }

    fn reset_for_run(&mut self) {
        self.rows.clear();
        self.log.clear();
        self.stdin = None;
        self.close_after_cancel = false;
        self.failed = false;
    }
}

type SharedState = Arc<Mutex<UiState>>;

/// Job Object guard живёт только в UI-потоке: на Windows `KillOnCloseGuard`
/// не `Send` (raw handle), поэтому его нельзя держать в `Arc<Mutex<_>>`,
/// который клонируется в reader-поток. Слот заменяется при retry (прежний
/// ребёнок к этому моменту уже вышел) и дропается при выходе GUI.
type GuardSlot = Rc<RefCell<Option<KillOnCloseGuard>>>;

fn lock_state(state: &SharedState) -> MutexGuard<'_, UiState> {
    state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Шаг после события. Приоритет: failed → 4 всегда поверх прогресса
/// (в update-режиме failed первым событием — сразу шаг 4, не шаг 2).
pub fn event_step(mode: GuiMode, should_show: bool, event: &ProgressEvent) -> Option<i32> {
    if matches!(event, ProgressEvent::Failed { .. }) {
        return Some(4);
    }
    if mode == GuiMode::Update && should_show {
        return Some(2);
    }
    if mode == GuiMode::Install && matches!(event, ProgressEvent::Done) {
        return Some(3);
    }
    None
}

/// Что делать по exit ребёнка: выйти, остаться (ошибка уже на экране) или шаг.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitAction {
    Quit,
    Stay,
    GoToStep(i32),
}

/// Решение по exit-ну модуля. `failed && code == 0`: ошибка не стирается
/// поздним успешным кодом — остаёмся на шаге 4 с кодом 1.
pub fn child_exit_action(
    mode: GuiMode,
    code: i32,
    failed: bool,
    current_step: i32,
    close_after_cancel: bool,
) -> ExitAction {
    if failed && code == 0 {
        return ExitAction::Stay;
    }
    match mode {
        GuiMode::Update => {
            if code == 0 || code == 2 {
                ExitAction::Quit
            } else if current_step == 4 {
                ExitAction::Stay
            } else {
                ExitAction::GoToStep(4)
            }
        }
        GuiMode::Install => match code {
            0 => {
                if current_step == 2 {
                    ExitAction::GoToStep(3)
                } else {
                    ExitAction::Stay
                }
            }
            2 => {
                if close_after_cancel {
                    ExitAction::Quit
                } else if current_step == 2 {
                    ExitAction::GoToStep(1)
                } else {
                    ExitAction::Stay
                }
            }
            _ => {
                if current_step == 2 {
                    ExitAction::GoToStep(4)
                } else {
                    ExitAction::Stay
                }
            }
        },
    }
}

fn set_models(ui: &InstallerWizard, state: &UiState) {
    ui.set_components(ModelRc::new(VecModel::from(state.rows.clone())));
    ui.set_overall(overall_progress(&state.rows));
}

fn handle_event(
    ui: &InstallerWizard,
    state: &SharedState,
    mode: GuiMode,
    run_id: u64,
    event: ProgressEvent,
) {
    let mut st = lock_state(state);
    if st.run_id != run_id {
        return; // событие прошлого поколения (после retry)
    }
    st.push_log(describe_event(&event));
    if let ProgressEvent::Failed { message, .. } = &event {
        st.failed = true;
        st.exit_code = 1;
        ui.set_error_text(message.clone().into());
    }
    let outcome = apply_event(&mut st.rows, &event);
    set_models(ui, &st);
    let should_show = show_window_on_first_progress(&mut st.shown, &outcome);
    if should_show {
        let _ = ui.show();
    }
    // Шаг выбирает event_step одним решением: failed (4) выигрывает у
    // прогресса (2) даже если это первое событие и окно только показалось.
    if let Some(step) = event_step(mode, should_show, &event) {
        if step == 4 {
            ui.set_error_details(st.log.join("\n").into());
        }
        if step == 3 {
            st.exit_code = 0;
        }
        ui.set_step(step);
    }
}

fn handle_child_exit(
    ui: &InstallerWizard,
    state: &SharedState,
    mode: GuiMode,
    run_id: u64,
    code: i32,
) {
    let mut st = lock_state(state);
    if st.run_id != run_id {
        return; // exit прошлого поколения (после retry)
    }
    let failed = st.failed;
    // Ошибка не стирается поздним exit 0: failed-путь остаётся с кодом 1.
    st.exit_code = if failed && code == 0 { 1 } else { code };
    st.stdin = None;
    // Исход забега сообщаем один раз здесь, по коду выхода ребёнка
    // (см. install_outcome_telemetry): только исход, без путей/секретов.
    let (level, message) = install_outcome_telemetry(code, failed);
    stardust_telemetry::capture_message(level, "gui", message);
    match child_exit_action(mode, code, failed, ui.get_step(), st.close_after_cancel) {
        ExitAction::Quit => {
            // Тихий путь закрыт: всё актуально (клиент запущен модулем) или отмена.
            if mode == GuiMode::Update {
                let _ = ui.hide();
            }
            let _ = slint::quit_event_loop();
        }
        ExitAction::Stay => {
            // Ошибка уже на шаге 4 — просто гарантируем видимость окна.
            if mode == GuiMode::Update {
                let _ = ui.show();
            }
        }
        ExitAction::GoToStep(step) => {
            if step == 4 {
                let what = match mode {
                    GuiMode::Update => "обновления",
                    GuiMode::Install => "установки",
                };
                ui.set_error_text(
                    format!("Модуль {what} завершился с ошибкой (код {code})").into(),
                );
                ui.set_error_details(st.log.join("\n").into());
            }
            ui.set_step(step);
            if mode == GuiMode::Update {
                let _ = ui.show();
            }
        }
    }
}

fn start_module(
    ui: &InstallerWizard,
    state: &SharedState,
    guard_slot: &GuardSlot,
    platform: &RealPlatform,
    spec: ModuleSpec,
    mode: GuiMode,
) {
    let run_id = {
        let mut st = lock_state(state);
        st.reset_for_run();
        st.run_id += 1;
        st.run_id
    };
    *guard_slot.borrow_mut() = None;
    ui.set_error_text("".into());
    ui.set_error_details("".into());
    ui.set_overall(0.0);
    ui.set_components(ModelRc::new(VecModel::from(Vec::<ComponentRow>::new())));
    ui.set_step(2);

    let program_for_error = spec.program.clone();
    let pipes = match platform.spawn_module(&spec) {
        Ok(pipes) => pipes,
        Err(err) => {
            let mut st = lock_state(state);
            st.failed = true;
            st.exit_code = 1;
            stardust_telemetry::capture_message(
                stardust_telemetry::LogLevel::Warn,
                "gui",
                TELEMETRY_INSTALL_FAILED,
            );
            st.push_log(format!("Не удалось запустить модуль: {err}"));
            ui.set_error_text(
                format!("Не найден модуль {}: {err}", program_for_error.display()).into(),
            );
            ui.set_error_details(st.log.join("\n").into());
            drop(st);
            ui.set_step(4);
            st_shown_set(state);
            let _ = ui.show();
            return;
        }
    };

    // Guard держим в UI-слоте на всё время жизни ребёнка:
    // drop закроет Job Object и (Windows) убьёт модуль.
    let guard = kill_on_close_guard(&pipes.child);
    *guard_slot.borrow_mut() = Some(guard);
    let stdin = Arc::new(Mutex::new(pipes.stdin));
    {
        let mut st = lock_state(state);
        st.stdin = Some(stdin);
    }

    let stdout = pipes.stdout;
    let mut child = pipes.child;
    let ui_weak: Weak<InstallerWizard> = ui.as_weak();
    let state_for_reader = Arc::clone(state);
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in stdout.lines() {
            let Ok(line) = line else { break };
            let Ok(event) = serde_json::from_str::<ProgressEvent>(line.trim()) else {
                continue;
            };
            let ui_weak = ui_weak.clone();
            let st = Arc::clone(&state_for_reader);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(ui) = ui_weak.upgrade() {
                    handle_event(&ui, &st, mode, run_id, event);
                }
            });
        }
        let code = child.wait().map(|s| s.code().unwrap_or(1)).unwrap_or(1);
        let ui_weak = ui_weak.clone();
        let st = Arc::clone(&state_for_reader);
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = ui_weak.upgrade() {
                handle_child_exit(&ui, &st, mode, run_id, code);
            }
        });
    });
}

fn st_shown_set(state: &SharedState) {
    lock_state(state).shown = true;
}

fn fs_root_from_env() -> Option<PathBuf> {
    std::env::var("STARDUST_FS_ROOT")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Точка входа бинаря `stardust-gui`. Возвращает код выхода процесса:
/// 0 — успех/тихий update, 1 — ошибка модуля, 2 — отмена.
pub fn run_gui() -> i32 {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let parsed = parse_gui_args(&argv);
    let mode = parsed.mode;
    let platform = Rc::new(RealPlatform::new());
    let gui_exe = std::env::current_exe().unwrap_or_default();
    let gui_dir = gui_exe
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let fs_root = fs_root_from_env();

    let ui = match InstallerWizard::new() {
        Ok(ui) => ui,
        Err(err) => {
            eprintln!("Не удалось создать окно: {err}");
            return 1;
        }
    };
    ui.set_stars(ModelRc::new(VecModel::from(make_stars(90))));
    ui.set_install_path(platform.install_dir().display().to_string().into());
    ui.set_client_gpui(parsed.gpui);
    ui.set_launch_after(true);
    ui.set_update_mode(mode == GuiMode::Update);
    // Мастер создан: фиксируем открытие и режим (без путей/секретов).
    stardust_telemetry::capture_message(
        stardust_telemetry::LogLevel::Info,
        "gui",
        &telemetry_wizard_opened(mode),
    );

    let state: SharedState = Arc::new(Mutex::new(UiState::new()));
    let guard_slot: GuardSlot = Rc::new(RefCell::new(None));
    if mode == GuiMode::Install {
        lock_state(&state).shown = true;
    }

    // next / back (шаги 0→1→0)
    {
        let weak = ui.as_weak();
        ui.on_next(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_step(1);
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_back(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_step(0);
            }
        });
    }

    // install: спавн установщика с выбором мастера
    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        let platform = Rc::clone(&platform);
        let guard_slot = Rc::clone(&guard_slot);
        let gui_dir = gui_dir.clone();
        let fs_root = fs_root.clone();
        ui.on_install(move || {
            let Some(ui) = weak.upgrade() else { return };
            let gpui = ui.get_client_gpui();
            let path = ui.get_install_path().to_string();
            let spec = ModuleSpec {
                program: resolve_module_path(
                    fs_root.as_deref(),
                    &gui_dir,
                    "stardust-installer.exe",
                ),
                args: installer_args(&path, gpui),
                env: module_env(fs_root.as_deref()),
                cwd: None,
            };
            start_module(&ui, &state, &guard_slot, &platform, spec, GuiMode::Install);
        });
    }

    // cancel: команда в stdin модуля
    {
        let state = Arc::clone(&state);
        ui.on_cancel(move || {
            lock_state(&state).cancel_child();
        });
    }

    // retry: повторный спавн того же режима с теми же выборами
    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        let platform = Rc::clone(&platform);
        let guard_slot = Rc::clone(&guard_slot);
        let gui_dir = gui_dir.clone();
        let fs_root = fs_root.clone();
        let retry_gpui = parsed.gpui;
        ui.on_retry(move || {
            let Some(ui) = weak.upgrade() else { return };
            let gpui = ui.get_client_gpui() || retry_gpui;
            let spec = match mode {
                GuiMode::Update => ModuleSpec {
                    program: resolve_updater_path(fs_root.as_deref(), &gui_dir, gpui),
                    args: updater_args(gpui),
                    env: module_env(fs_root.as_deref()),
                    cwd: None,
                },
                GuiMode::Install => {
                    let path = ui.get_install_path().to_string();
                    ModuleSpec {
                        program: resolve_module_path(
                            fs_root.as_deref(),
                            &gui_dir,
                            "stardust-installer.exe",
                        ),
                        args: installer_args(&path, gpui),
                        env: module_env(fs_root.as_deref()),
                        cwd: None,
                    }
                }
            };
            start_module(&ui, &state, &guard_slot, &platform, spec, mode);
        });
    }

    // finish(bool): шаг 3 «Готово» (bool = launch-after) или шаг 4 «Закрыть»
    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        let gui_dir = gui_dir.clone();
        let fs_root = fs_root.clone();
        ui.on_finish(move |launch_after| {
            let Some(ui) = weak.upgrade() else {
                let _ = slint::quit_event_loop();
                return;
            };
            if launch_after && mode == GuiMode::Install {
                let gpui = ui.get_client_gpui();
                let root = ui.get_install_path().to_string();
                // Сначала апдейтер из установленной папки, не рядом с GUI:
                // кастомный путь без fs_root иначе молча не запускал бы клиент.
                let program =
                    resolve_finish_updater_path(Path::new(&root), fs_root.as_deref(), &gui_dir, gpui);
                let args = finish_launch_args(&root, gpui);
                if let Err(message) = run_finish_launch(&program, &args) {
                    // Не молча: ошибка на шаге 4, код 1; «Закрыть» выйдет с ним.
                    {
                        let mut st = lock_state(&state);
                        st.failed = true;
                        st.exit_code = 1;
                    }
                    ui.set_error_text(message.into());
                    ui.set_error_details(
                        format!("Модуль запуска: {}", program.display()).into(),
                    );
                    ui.set_step(4);
                    return;
                }
            }
            let code = if ui.get_step() == 4 {
                lock_state(&state).exit_code
            } else {
                0
            };
            lock_state(&state).exit_code = code;
            let _ = slint::quit_event_loop();
        });
    }

    // Закрытие окна на шаге 2 = отмена; остальное закрытие выходит из GUI.
    {
        let weak = ui.as_weak();
        let state = Arc::clone(&state);
        ui.window().on_close_requested(move || {
            use slint::CloseRequestResponse;
            let Some(ui) = weak.upgrade() else {
                return CloseRequestResponse::HideWindow;
            };
            let step = ui.get_step();
            {
                let mut st = lock_state(&state);
                if step == 2 && st.stdin.is_some() {
                    st.close_after_cancel = true;
                    st.exit_code = 2;
                    st.cancel_child();
                    return CloseRequestResponse::HideWindow;
                }
                if step != 4 {
                    st.exit_code = 0;
                }
            }
            let _ = slint::quit_event_loop();
            CloseRequestResponse::HideWindow
        });
    }

    match mode {
        GuiMode::Install => {
            let _ = ui.show();
        }
        GuiMode::Update => {
            // Окно скрыто: тихий апдейтер решает, появляться ли окну.
            let gpui = parsed.gpui;
            let spec = ModuleSpec {
                program: resolve_updater_path(fs_root.as_deref(), &gui_dir, gpui),
                args: updater_args(gpui),
                env: module_env(fs_root.as_deref()),
                cwd: None,
            };
            start_module(&ui, &state, &guard_slot, &platform, spec, GuiMode::Update);
        }
    }

    let _ = slint::run_event_loop_until_quit();
    let code = lock_state(&state).exit_code;
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::ProgressEvent;

    fn row<'a>(rows: &'a [ComponentRow], name: &str) -> &'a ComponentRow {
        rows.iter().find(|r| r.name == name).expect("строка компонента")
    }

    #[test]
    fn format_mb_uses_dot_decimal_separator() {
        assert_eq!(format_mb(12_400_000), "12.4");
        assert_eq!(format_mb(32_000_000), "32.0");
        assert!(!format_mb(12_400_000).contains(','), "десятичный разделитель — точка");
    }

    #[test]
    fn apply_event_table() {
        let mut rows: Vec<ComponentRow> = Vec::new();

        // started → строка
        let out = apply_event(
            &mut rows,
            &ProgressEvent::ComponentStarted {
                name: "core".into(),
                version: "0.2.0".into(),
            },
        );
        assert!(out.shown, "component_started показывает окно");
        assert!(!out.done);
        assert_eq!(rows.len(), 1);
        assert_eq!(row(&rows, "core").name, "core");
        assert!(row(&rows, "core").status.contains("0.2.0"), "{:?}", row(&rows, "core"));

        // downloading → status `12.4 / 32.0 MB` + fraction
        let out = apply_event(
            &mut rows,
            &ProgressEvent::Downloading {
                name: "core".into(),
                downloaded: 12_400_000,
                total: 32_000_000,
            },
        );
        assert!(out.shown);
        assert_eq!(row(&rows, "core").status, "12.4 / 32.0 MB");
        let fraction = row(&rows, "core").fraction;
        assert!((fraction - 0.3875).abs() < 1e-6, "fraction {fraction}");

        // duplicate started (seed-fallback) — идемпотентно: та же строка
        let _ = apply_event(
            &mut rows,
            &ProgressEvent::ComponentStarted {
                name: "core".into(),
                version: "0.2.0".into(),
            },
        );
        assert_eq!(rows.len(), 1, "повторный ComponentStarted не плодит строку");
        assert_eq!(row(&rows, "core").fraction, 0.0);

        // installed → done + версия в status
        let out = apply_event(
            &mut rows,
            &ProgressEvent::Installed {
                name: "core".into(),
                version: "0.2.0".into(),
                source: crate::progress::InstallSource::Remote,
            },
        );
        assert!(out.shown);
        assert!(row(&rows, "core").done, "installed помечает строку готовой");
        assert!(row(&rows, "core").status.contains("0.2.0"), "{:?}", row(&rows, "core"));
        assert_eq!(row(&rows, "core").fraction, 1.0);

        // already_current → строка готова, но окно не показывает
        let out = apply_event(
            &mut rows,
            &ProgressEvent::AlreadyCurrent {
                name: "winui".into(),
                version: "0.2.0".into(),
            },
        );
        assert!(!out.shown, "already_current не показывает окно (тихий update)");
        assert!(row(&rows, "winui").done);
        assert!(row(&rows, "winui").status.contains("0.2.0"));

        // migrating → строка «Перенос входа»
        let out = apply_event(&mut rows, &ProgressEvent::Migrating);
        assert!(out.shown);
        assert!(rows.iter().any(|r| r.name == "Перенос входа"), "{rows:?}");

        // failed → status с сообщением
        let out = apply_event(
            &mut rows,
            &ProgressEvent::Failed {
                name: Some("gpui".into()),
                message: "сеть недоступна".into(),
            },
        );
        assert!(out.shown);
        assert!(row(&rows, "gpui").status.contains("сеть недоступна"), "{:?}", row(&rows, "gpui"));

        // up_to_date → shown=false, done=false (Done придёт после запуска)
        let out = apply_event(&mut rows, &ProgressEvent::UpToDate);
        assert!(!out.shown, "up_to_date не показывает окно");
        assert!(!out.done);

        // done → done=true, но без работ окно не показывает
        let out = apply_event(&mut rows, &ProgressEvent::Done);
        assert!(out.done);
        assert!(!out.shown, "done-без-работы окно не показывает");
    }

    #[test]
    fn show_window_on_first_progress_only_once_and_not_on_quiet_events() {
        let mut shown = false;
        let quiet = apply_event(&mut Vec::new(), &ProgressEvent::UpToDate);
        assert!(!show_window_on_first_progress(&mut shown, &quiet));
        assert!(!shown, "тихое событие не открывает окно и не ставит флаг");
        let work = apply_event(
            &mut Vec::new(),
            &ProgressEvent::ComponentStarted { name: "core".into(), version: "1".into() },
        );
        assert!(show_window_on_first_progress(&mut shown, &work), "первое рабочее событие показывает");
        assert!(!show_window_on_first_progress(&mut shown, &work), "второй раз не показываем");
    }

    #[test]
    fn overall_progress_is_average_fraction() {
        assert_eq!(overall_progress(&[]), 0.0);
        let mut rows: Vec<ComponentRow> = Vec::new();
        let _ = apply_event(&mut rows, &ProgressEvent::Installed {
            name: "core".into(), version: "1".into(),
            source: crate::progress::InstallSource::Embedded,
        });
        let _ = apply_event(&mut rows, &ProgressEvent::Downloading {
            name: "winui".into(), downloaded: 1, total: 2,
        });
        let overall = overall_progress(&rows);
        assert!((overall - 0.75).abs() < 1e-6, "overall {overall}");
    }

    #[test]
    fn parse_gui_args_modes() {
        let a = parse_gui_args(&["--mode=update".into()]);
        assert_eq!(a.mode, GuiMode::Update);
        assert!(!a.gpui);
        let a = parse_gui_args(&["--mode=update".into(), "--gpui".into()]);
        assert_eq!(a.mode, GuiMode::Update);
        assert!(a.gpui);
        let a = parse_gui_args(&[]);
        assert_eq!(a.mode, GuiMode::Install);
        let a = parse_gui_args(&["--mode=install".into()]);
        assert_eq!(a.mode, GuiMode::Install);
    }

    #[test]
    fn make_stars_count_and_ranges_deterministic() {
        let stars = make_stars(90);
        assert_eq!(stars.len(), 90);
        for s in &stars {
            assert!((0.0..=1.0).contains(&s.x), "x {}", s.x);
            assert!((0.0..=1.0).contains(&s.y), "y {}", s.y);
            assert!((1.0..=3.0).contains(&s.size), "size {}", s.size);
            assert!((0.0..=1.0).contains(&s.phase), "phase {}", s.phase);
        }
        let again = make_stars(90);
        for (a, b) in stars.iter().zip(&again) {
            assert_eq!((a.x, a.y, a.size, a.phase), (b.x, b.y, b.size, b.phase), "звёзды детерминированы");
        }
    }

    fn temp_gui_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("stardust-gui-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("создать temp-каталог");
        dir
    }

    #[test]
    fn resolve_module_prefers_fs_root_then_sibling() {
        let base = temp_gui_dir("resolve");
        let fs_root = base.join("fs");
        let gui_dir = base.join("bin");
        std::fs::create_dir_all(fs_root.join("modules")).unwrap();
        std::fs::create_dir_all(&gui_dir).unwrap();
        std::fs::write(fs_root.join("modules/stardust-updater.exe"), b"fs").unwrap();
        std::fs::write(gui_dir.join("stardust-updater.exe"), b"sibling").unwrap();
        assert_eq!(
            resolve_module_path(Some(&fs_root), &gui_dir, "stardust-updater.exe"),
            fs_root.join("modules/stardust-updater.exe"),
            "STARDUST_FS_ROOT побеждает sibling"
        );
        assert_eq!(
            resolve_module_path(None, &gui_dir, "stardust-updater.exe"),
            gui_dir.join("stardust-updater.exe")
        );
        // Ни одного файла: приоритетный кандидат (по нему честная ошибка спавна).
        let empty = base.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(
            resolve_module_path(Some(&fs_root), &empty, "stardust-installer.exe"),
            fs_root.join("modules/stardust-installer.exe")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn resolve_updater_falls_back_to_installed_names() {
        let base = temp_gui_dir("updater-fallback");
        std::fs::write(base.join("StarDust.exe"), b"stub").unwrap();
        assert_eq!(
            resolve_updater_path(None, &base, false),
            base.join("StarDust.exe")
        );
        std::fs::write(base.join("StarDust-GPUI.exe"), b"stub").unwrap();
        assert_eq!(
            resolve_updater_path(None, &base, true),
            base.join("StarDust-GPUI.exe")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn module_env_and_spawn_args() {
        let env = module_env(Some(Path::new("/staging")));
        assert!(env.iter().any(|(k, v)| k == "STARDUST_PIPE_PROTOCOL" && v == "1"));
        assert!(
            env.iter().any(|(k, v)| k == "STARDUST_COMPONENTS_DIR" && v.ends_with("components")),
            "{env:?}"
        );
        assert!(env.iter().any(|(k, _)| k == "STARDUST_MIGRATOR_PATH"));
        assert!(env.iter().any(|(k, _)| k == "STARDUST_GUI_MODULE"));

        let args = installer_args("/tmp/StarDust", true);
        assert!(args.windows(2).any(|w| w == ["--dir", "/tmp/StarDust"]), "{args:?}");
        assert!(args.contains(&"--gpui".to_string()), "{args:?}");
        assert!(args.contains(&"--no-launch".to_string()), "{args:?}");
        let args = installer_args("/tmp/x", false);
        assert!(!args.contains(&"--gpui".to_string()));

        assert_eq!(updater_args(true), vec!["--gpui".to_string()]);
        assert!(updater_args(false).is_empty());
    }

    #[test]
    fn update_failed_first_event_ends_on_step4_not_step2() {
        // Failed первым событием (типично: сеть недоступна) — окно показывается
        // (outcome.shown), но шаг обязан остаться 4, а не перезаписаться в 2.
        let event = ProgressEvent::Failed {
            name: None,
            message: "installer.network: сеть".into(),
        };
        let mut shown = false;
        let outcome = apply_event(&mut Vec::new(), &event);
        let should_show = show_window_on_first_progress(&mut shown, &outcome);
        assert!(should_show, "failed показывает окно");
        assert_eq!(event_step(GuiMode::Update, should_show, &event), Some(4));
        // Обычное рабочее событие в update — шаг 2.
        let started = ProgressEvent::ComponentStarted {
            name: "core".into(),
            version: "0.2.0".into(),
        };
        assert_eq!(event_step(GuiMode::Update, true, &started), Some(2));
        assert_eq!(event_step(GuiMode::Update, false, &started), None);
        // Install: Done — шаг 3, Failed — шаг 4.
        assert_eq!(event_step(GuiMode::Install, true, &ProgressEvent::Done), Some(3));
        assert_eq!(event_step(GuiMode::Install, true, &event), Some(4));
    }

    #[test]
    fn child_exit_zero_after_failed_does_not_erase_error() {
        // Поздний exit 0 после Failed: не Quit и не GoToStep — ошибка на экране.
        assert_eq!(
            child_exit_action(GuiMode::Update, 0, true, 4, false),
            ExitAction::Stay
        );
        assert_eq!(
            child_exit_action(GuiMode::Install, 0, true, 4, false),
            ExitAction::Stay
        );
        // Без failed прежнее поведение не меняется.
        assert_eq!(
            child_exit_action(GuiMode::Update, 0, false, 2, false),
            ExitAction::Quit
        );
        assert_eq!(
            child_exit_action(GuiMode::Update, 1, false, 2, false),
            ExitAction::GoToStep(4)
        );
        assert_eq!(
            child_exit_action(GuiMode::Update, 1, true, 4, false),
            ExitAction::Stay
        );
        assert_eq!(
            child_exit_action(GuiMode::Install, 0, false, 2, false),
            ExitAction::GoToStep(3)
        );
        assert_eq!(
            child_exit_action(GuiMode::Install, 2, false, 2, true),
            ExitAction::Quit
        );
    }

    #[test]
    fn finish_updater_resolution_prefers_install_path() {
        let base = temp_gui_dir("finish-resolve");
        let install = base.join("install");
        let fs_root = base.join("fs");
        let gui_dir = base.join("bin");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::create_dir_all(fs_root.join("modules")).unwrap();
        std::fs::create_dir_all(&gui_dir).unwrap();
        std::fs::write(install.join("StarDust-GPUI.exe"), b"gpui").unwrap();
        std::fs::write(install.join("StarDust.exe"), b"winui").unwrap();
        std::fs::write(fs_root.join("modules/stardust-updater.exe"), b"fs").unwrap();
        std::fs::write(gui_dir.join("StarDust.exe"), b"sibling").unwrap();

        // Установленная папка побеждает и fs_root, и sibling рядом с GUI.
        assert_eq!(
            resolve_finish_updater_path(&install, Some(&fs_root), &gui_dir, true),
            install.join("StarDust-GPUI.exe")
        );
        assert_eq!(
            resolve_finish_updater_path(&install, Some(&fs_root), &gui_dir, false),
            install.join("StarDust.exe")
        );
        // Нет файла в установленной папке — прежняя резолюция (fs_root).
        let empty_install = base.join("empty-install");
        std::fs::create_dir_all(&empty_install).unwrap();
        assert_eq!(
            resolve_finish_updater_path(&empty_install, Some(&fs_root), &gui_dir, false),
            fs_root.join("modules/stardust-updater.exe")
        );
        // Нигде нет: первый кандидат установленной папки (по нему внятная ошибка).
        let nowhere = base.join("nowhere");
        std::fs::create_dir_all(&nowhere).unwrap();
        assert_eq!(
            resolve_finish_updater_path(&nowhere, None, &nowhere, true),
            nowhere.join("StarDust-GPUI.exe")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn finish_launch_failure_is_surfaced_error() {
        // Несуществующая программа: Err с человеческим текстом и путём,
        // а не тихий Ok — вызывающий показывает шаг 4 и код 1.
        let program = Path::new("/no-such-dir-xyz/StarDust.exe");
        let err = run_finish_launch(program, &finish_launch_args("/install", false))
            .expect_err("спавн отсутствующего апдейтера обязан быть ошибкой");
        assert!(err.contains("Не удалось запустить StarDust после установки"), "{err}");
        assert!(err.contains("StarDust.exe"), "{err}");

        let args = finish_launch_args("/install", true);
        assert!(args.windows(2).any(|w| w == ["--dir", "/install"]), "{args:?}");
        assert!(args.contains(&"--console".to_string()), "{args:?}");
        assert!(args.contains(&"--gpui".to_string()), "{args:?}");
        let args = finish_launch_args("/install", false);
        assert!(!args.contains(&"--gpui".to_string()), "{args:?}");
    }

    #[cfg(unix)]
    #[test]
    fn spawn_detached_true_program() {
        assert!(spawn_detached_program(Path::new("true"), &[]).is_ok());
        assert!(spawn_detached_program(Path::new("/no-such-program-xyz"), &[]).is_err());
    }

    #[test]
    fn telemetry_messages_exact_and_free_of_paths_and_secrets() {
        // Step 1 (Task 7): сообщения телеметрии фиксируются константами;
        // ни одна не содержит полного пути с юзером или секрета.
        let messages = [
            telemetry_wizard_opened(GuiMode::Install),
            telemetry_wizard_opened(GuiMode::Update),
            TELEMETRY_INSTALL_FINISHED.to_string(),
            TELEMETRY_INSTALL_CANCELLED.to_string(),
            TELEMETRY_INSTALL_FAILED.to_string(),
        ];
        assert_eq!(messages[0], "wizard opened mode=install");
        assert_eq!(messages[1], "wizard opened mode=update");
        assert_eq!(TELEMETRY_INSTALL_FINISHED, "install finished");
        assert_eq!(TELEMETRY_INSTALL_CANCELLED, "install cancelled");
        assert_eq!(TELEMETRY_INSTALL_FAILED, "install failed");

        // Куски собраны concat!, чтобы сам тест не ловился grep-ом по путям.
        let forbidden = [
            concat!("/", "Users/"),
            concat!("C:", "\\Users"),
            "http",
            "key",
            "token",
            "secret",
            "session",
            "dsn",
            "password",
        ];
        for message in &messages {
            let lowered = message.to_lowercase();
            for needle in forbidden {
                assert!(
                    !lowered.contains(needle),
                    "телеметрия без следов секретов/путей: {message}"
                );
            }
            assert!(!message.contains('/'), "без разделителей путей: {message}");
            assert!(!message.contains('\\'), "без разделителей путей: {message}");
        }
    }

    #[test]
    fn install_outcome_telemetry_table() {
        use stardust_telemetry::LogLevel;
        // Успех ребёнка.
        assert_eq!(
            install_outcome_telemetry(0, false),
            (LogLevel::Info, TELEMETRY_INSTALL_FINISHED)
        );
        // Failed-событие не стирается поздним exit 0.
        assert_eq!(
            install_outcome_telemetry(0, true),
            (LogLevel::Warn, TELEMETRY_INSTALL_FAILED)
        );
        // Обычная ошибка модуля.
        assert_eq!(
            install_outcome_telemetry(1, false),
            (LogLevel::Warn, TELEMETRY_INSTALL_FAILED)
        );
        assert_eq!(
            install_outcome_telemetry(1, true),
            (LogLevel::Warn, TELEMETRY_INSTALL_FAILED)
        );
        // Отмена: код 2 важнее failed-флага (модуль шлёт failed{cancelled}).
        assert_eq!(
            install_outcome_telemetry(2, false),
            (LogLevel::Info, TELEMETRY_INSTALL_CANCELLED)
        );
        assert_eq!(
            install_outcome_telemetry(2, true),
            (LogLevel::Info, TELEMETRY_INSTALL_CANCELLED)
        );
        // Иные коды (краш/сигнал) — ошибка, не успех и не отмена.
        assert_eq!(
            install_outcome_telemetry(-1, false),
            (LogLevel::Warn, TELEMETRY_INSTALL_FAILED)
        );
    }
}
