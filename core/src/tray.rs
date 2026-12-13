//! Значок в области уведомлений Windows — пара MenuBarExtra на маке:
//! звёздочки и точка состояния. Живёт в ядре, поэтому один на оба дизайна
//! и не пропадает при их смене.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::launcher_supervisor::LauncherSupervisor;
use crate::minecraft::launch::LaunchActor;

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Зовёт только бинарь ядра: тесты поднимают сервер без значка.
pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

pub(crate) fn start(supervisor: Arc<LauncherSupervisor>, launch: LaunchActor, root: PathBuf) {
    #[cfg(windows)]
    if ENABLED.load(Ordering::Relaxed) {
        let game = game::Game { launch, runtime: tokio::runtime::Handle::current(), root };
        std::thread::spawn(move || win::run(supervisor, game));
    }
    #[cfg(not(windows))]
    let _ = (supervisor, launch, root);
}

#[path = "tray_game.rs"]
mod game;
pub(crate) use game::remember;

#[cfg(windows)]
#[path = "tray_win.rs"]
mod win;
