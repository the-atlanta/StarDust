//! Win32-часть значка: скрытое окно, меню и отрисовка.

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Arc;

use crate::launcher_supervisor::{LauncherSupervisor, LauncherVariantKind};
use super::game::Game;

#[path = "tray_icon.rs"]
mod art;
#[path = "tray_flyout.rs"]
mod flyout;
#[path = "tray_canvas.rs"]
mod canvas;
#[path = "tray_flyout_sys.rs"]
mod flyout_sys;
#[path = "tray_windows.rs"]
mod windows;
use windows::launcher_windows;

type Handle = *mut c_void;
type WndProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

const WM_CLOSE: u32 = 0x10; // 0x80 — WM_SETICON (значок окна: у GPUI своего нет)
const WM_TIMER: u32 = 0x113;
const WM_LBUTTONUP: u32 = 0x202;
const WM_RBUTTONUP: u32 = 0x205;
const CALLBACK: u32 = 0x8001;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const OPEN: usize = 1;
const QUIT: usize = 2;
const PLAY: usize = 3;
const STOP: usize = 4;

#[repr(C)]
struct WndClass {
    style: u32,
    proc: WndProc,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu_name: *const u16,
    class_name: *const u16,
}

#[repr(C)]
struct Message {
    window: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    point: [i32; 2],
}

#[repr(C)]
struct IconData {
    size: u32,
    window: Handle,
    id: u32,
    flags: u32,
    callback: u32,
    icon: Handle,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: [u8; 16],
    balloon: Handle,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(class: *const WndClass) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Handle, menu: Handle, instance: Handle, param: Handle) -> Handle;
    fn DefWindowProcW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    fn GetMessageW(message: *mut Message, window: Handle, min: u32, max: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn SetTimer(window: Handle, id: usize, elapse: u32, callback: Handle) -> usize;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn ShowWindow(window: Handle, command: i32) -> i32;
    fn IsIconic(window: Handle) -> i32;
    fn PostMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
    fn DestroyIcon(icon: Handle) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(message: u32, data: *const IconData) -> i32;
}

struct Tray {
    supervisor: Arc<LauncherSupervisor>,
    game: std::rc::Rc<Game>,
    taskbar_created: u32,
    playing: bool,
    /// Дизайн, который открывать, если окна сейчас нет.
    last: LauncherVariantKind,
    /// Значок приложения и окна, которым он уже выдан.
    app_icon: Handle,
    dressed: Vec<Handle>,
}

thread_local!(static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) });

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn notify(window: Handle, message: u32, playing: bool) {
    // SAFETY: структура из чисел и указателей, нули для неё допустимы.
    let mut data: IconData = unsafe { std::mem::zeroed() };
    data.size = std::mem::size_of::<IconData>() as u32;
    data.window = window;
    data.id = 1;
    data.flags = 1 | 2 | 4; // сообщение, значок, подсказка
    data.callback = CALLBACK;
    data.icon = art::app_icon();
    let tip = if playing { "Stardust — игра идёт" } else { "Stardust" };
    for (slot, unit) in data.tip.iter_mut().zip(wide(tip)) {
        *slot = unit;
    }
    // SAFETY: data заполнена; значок оболочка копирует себе.
    unsafe {
        Shell_NotifyIconW(message, &data);
        DestroyIcon(data.icon);
    }
}

fn open(tray: &mut Tray) {
    let view = tray.supervisor.state_view();
    if !view.alive {
        if let Err(err) = tray.supervisor.launch(tray.last) {
            tracing::warn!(code = %err.code, "значок: лаунчер не запустился");
        }
        return;
    }
    for window in launcher_windows(view.pid) {
        // SAFETY: окно только что перечислено; 9 — SW_RESTORE.
        unsafe {
            if IsIconic(window) != 0 {
                ShowWindow(window, 9);
            }
            SetForegroundWindow(window);
        }
    }
}

fn dress(tray: &mut Tray, pid: i64) {
    for window in launcher_windows(pid) {
        if !tray.dressed.contains(&window) {
            // SAFETY: значок живёт всё время работы ядра. 0x80 — WM_SETICON.
            unsafe {
                PostMessageW(window, 0x80, 0, tray.app_icon as isize);
                PostMessageW(window, 0x80, 1, tray.app_icon as isize);
            }
            tray.dressed.push(window);
        }
    }
}

fn game() -> Option<std::rc::Rc<Game>> {
    TRAY.with_borrow(|t| t.as_ref().map(|t| t.game.clone()))
}

fn menu(window: Handle) {
    let Some(state) = game().map(|g| g.state()) else { return };
    let active = state.state.is_active();
    let caption = format!("Stardust {} · {}", env!("CARGO_PKG_VERSION"), if active { "игра идёт" } else { "готово" });
    let item = |id, glyph, text, enabled, separated| flyout::Item { id, glyph, text, enabled, separated };
    let items = vec![
        if active {
            item(STOP, "\u{E71A}", "Остановить игру", state.operation_id.is_some(), false)
        } else {
            item(PLAY, "\u{E768}", "Играть", true, false)
        },
        item(OPEN, "\u{E8A7}", "Открыть Stardust", true, false),
        item(QUIT, "\u{E7E8}", if active { "Выйти (после игры)" } else { "Выйти из Stardust" }, !active, true),
    ];
    flyout::show(window, caption, items);
}

fn chosen(window: Handle, id: usize) {
    match id {
        OPEN => TRAY.with_borrow_mut(|t| t.iter_mut().for_each(open)),
        PLAY => {
            let owner = window as usize;
            // Не вышло из меню — открыть лаунчер, он объяснит причину.
            game().iter().for_each(|g| g.play(move || flyout_sys::post(owner as Handle, flyout::CHOSEN, OPEN)));
        }
        STOP => {
            if let Some(game) = game() {
                game.state().operation_id.into_iter().for_each(|op| game.stop(op));
            }
        }
        QUIT => {
            TRAY.with_borrow(|t| {
                if let Some(view) = t.as_ref().map(|t| t.supervisor.state_view()).filter(|v| v.alive) {
                    for target in launcher_windows(view.pid) {
                        // SAFETY: обычная просьба окну закрыться.
                        unsafe { PostMessageW(target, WM_CLOSE, 0, 0) };
                    }
                }
            });
            notify(window, NIM_DELETE, false);
            std::process::exit(0);
        }
        _ => {}
    }
}

unsafe extern "system" fn handle(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    match message {
        CALLBACK if lparam as u32 == WM_LBUTTONUP => TRAY.with_borrow_mut(|t| t.iter_mut().for_each(open)),
        CALLBACK if lparam as u32 == WM_RBUTTONUP => menu(window),
        flyout::CHOSEN => chosen(window, wparam),
        WM_TIMER => {
            let changed = TRAY.with_borrow_mut(|t| {
                let tray = t.as_mut()?;
                let view = tray.supervisor.state_view();
                if let Some(variant) = view.variant {
                    tray.last = variant;
                }
                if view.alive {
                    dress(tray, view.pid);
                }
                let playing = tray.game.launch.is_running();
                (std::mem::replace(&mut tray.playing, playing) != playing).then_some(playing)
            });
            if let Some(playing) = changed {
                notify(window, NIM_MODIFY, playing);
            }
        }
        // Проводник перезапустился — значок надо добавить заново.
        other if TRAY.with_borrow(|t| t.as_ref().is_some_and(|t| t.taskbar_created == other)) => {
            notify(window, NIM_ADD, false);
        }
        // SAFETY: прочие сообщения уходят системе как есть.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

pub(super) fn run(supervisor: Arc<LauncherSupervisor>, game: Game) {
    flyout_sys::sharp_thread();
    let class_name = wide("StardustTray");
    // SAFETY: нули допустимы для неиспользуемых полей класса; строки живут
    // всё время работы потока.
    unsafe {
        let null = std::ptr::null_mut();
        let class = WndClass {
            style: 0,
            proc: handle,
            class_extra: 0,
            window_extra: 0,
            instance: null,
            icon: null,
            cursor: null,
            background: null,
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(0, class_name.as_ptr(), class_name.as_ptr(), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        if window.is_null() {
            return;
        }
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        TRAY.with_borrow_mut(|t| {
            *t = Some(Tray { supervisor, game: std::rc::Rc::new(game), taskbar_created, playing: false, last: LauncherVariantKind::Winui,
                app_icon: art::app_icon(), dressed: Vec::new() });
        });
        notify(window, NIM_ADD, false);
        SetTimer(window, 1, 2000, std::ptr::null_mut());
        let mut message: Message = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}
