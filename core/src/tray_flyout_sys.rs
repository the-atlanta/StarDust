//! Обёртки Win32 для меню значка: окно, акрил и тема панели задач.

use std::ffi::c_void;

use super::canvas::Canvas;

pub(super) type Handle = *mut c_void;
type WndProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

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
struct PaintData {
    dc: Handle,
    erase: i32,
    rect: [i32; 4],
    reserved: [i32; 2],
    bytes: [u8; 32],
}

/// TRACKMOUSEEVENT.
#[repr(C)]
struct TrackEvent {
    size: u32,
    flags: u32,
    window: Handle,
    hover: u32,
}

/// BITMAPINFOHEADER: 32 бита, сверху вниз.
#[repr(C)]
pub(super) struct BitmapInfo {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub bits: u16,
    pub rest: [u32; 6],
}

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: [i32; 4],
    work: [i32; 4],
    flags: u32,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(class: *const WndClass) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Handle, menu: Handle, instance: Handle, param: Handle) -> Handle;
    fn DefWindowProcW(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize;
    fn DestroyWindow(window: Handle) -> i32;
    fn FindWindowW(class: *const u16, name: *const u16) -> Handle;
    fn ShowWindow(window: Handle, command: i32) -> i32;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn PostMessageW(window: Handle, message: u32, wparam: usize, lparam: isize) -> i32;
    fn InvalidateRect(window: Handle, rect: *const [i32; 4], erase: i32) -> i32;
    fn BeginPaint(window: Handle, paint: *mut PaintData) -> Handle;
    fn EndPaint(window: Handle, paint: *const PaintData) -> i32;
    fn GetClientRect(window: Handle, rect: *mut [i32; 4]) -> i32;
    pub(super) fn DrawTextW(dc: Handle, text: *const u16, count: i32, rect: *mut [i32; 4], format: u32) -> i32;
    fn LoadCursorW(instance: Handle, name: usize) -> Handle;
    fn TrackMouseEvent(event: *mut TrackEvent) -> i32;
    fn GetCursorPos(point: *mut [i32; 2]) -> i32;
    fn MonitorFromPoint(point: u64, flags: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
    fn SetThreadDpiAwarenessContext(context: isize) -> isize;
    fn GetDpiForSystem() -> u32;
}

#[link(name = "gdi32")]
extern "system" {
    pub(super) fn CreateCompatibleDC(dc: Handle) -> Handle;
    pub(super) fn CreateDIBSection(dc: Handle, info: *const BitmapInfo, usage: u32, bits: *mut *mut u32, section: Handle, offset: u32) -> Handle;
    pub(super) fn DeleteDC(dc: Handle) -> i32;
    fn BitBlt(to: Handle, x: i32, y: i32, w: i32, h: i32, from: Handle, sx: i32, sy: i32, op: u32) -> i32;
    pub(super) fn GdiFlush() -> i32;
    pub(super) fn CreateFontW(h: i32, w: i32, esc: i32, orient: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, precision: u32, clip: u32, quality: u32, pitch: u32, face: *const u16) -> Handle;
    pub(super) fn SelectObject(dc: Handle, object: Handle) -> Handle;
    pub(super) fn DeleteObject(object: Handle) -> i32;
    pub(super) fn SetBkMode(dc: Handle, mode: i32) -> i32;
    pub(super) fn SetTextColor(dc: Handle, color: u32) -> u32;
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(window: Handle, attribute: u32, value: *const u32, size: u32) -> i32;
    fn DwmExtendFrameIntoClientArea(window: Handle, margins: *const [i32; 4]) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, kind: *mut u32, data: *mut u32, size: *mut u32) -> i32;
}

pub(super) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Без этого на масштабе выше 100% система растянет окно и размоет текст.
pub(super) fn sharp_thread() {
    // SAFETY: -4 — PER_MONITOR_AWARE_V2, касается только этого потока.
    unsafe { SetThreadDpiAwarenessContext(-4) };
}

/// Точка курсора, рабочая область его монитора и dpi.
pub(super) fn placement() -> ([i32; 2], [i32; 4], i32) {
    let mut at = [0, 0];
    let mut info = MonitorInfo { size: std::mem::size_of::<MonitorInfo>() as u32, monitor: [0; 4], work: [0; 4], flags: 0 };
    // SAFETY: структуры живут на стеке до конца вызовов; 2 — ближайший монитор.
    unsafe {
        GetCursorPos(&mut at);
        let point = (at[0] as u32 as u64) | ((at[1] as u32 as u64) << 32);
        GetMonitorInfoW(MonitorFromPoint(point, 2), &mut info);
        (at, info.work, GetDpiForSystem() as i32)
    }
}

/// Тема панели задач (не приложений): меню открывается над ней.
pub(super) fn taskbar_is_light() -> bool {
    let sub = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let (mut data, mut size) = (0u32, 4u32);
    // SAFETY: HKEY_CURRENT_USER, чтение DWORD (0x10) в локальные переменные.
    let status = unsafe {
        RegGetValueW(0x8000_0001u32 as i32 as isize, sub.as_ptr(), wide("SystemUsesLightTheme").as_ptr(), 0x10, std::ptr::null_mut(), &mut data, &mut size)
    };
    status == 0 && data == 1
}

pub(super) fn popup(handle: WndProc, [x, y, width, height]: [i32; 4]) -> Option<Handle> {
    let class_name = wide("StardustFlyout");
    // SAFETY: нули допустимы для пустых полей; строки живут дольше вызовов,
    // повторная регистрация класса просто отклоняется.
    unsafe {
        let null = std::ptr::null_mut();
        let class = WndClass {
            style: 0x0002_0000, // тень
            proc: handle,
            class_extra: 0,
            window_extra: 0,
            instance: null,
            icon: null,
            cursor: LoadCursorW(null, 32512),
            background: null,
            menu_name: std::ptr::null(),
            class_name: class_name.as_ptr(),
        };
        RegisterClassW(&class);
        // TOOLWINDOW | TOPMOST, WS_POPUP.
        let window = CreateWindowExW(0x88, class_name.as_ptr(), class_name.as_ptr(), 0x8000_0000, x, y, width, height, null, null, null, null);
        (!window.is_null()).then_some(window)
    }
}

/// Скруглённые углы и акрил всплывающих меню; `false` — система без него.
pub(super) fn material(window: Handle, light: bool) -> bool {
    let dark = u32::from(!light);
    // SAFETY: значения живут до конца вызовов.
    unsafe {
        DwmSetWindowAttribute(window, 20, &dark, 4); // тёмная тема рамки
        DwmSetWindowAttribute(window, 33, &2, 4); // скруглить углы
        let framed = DwmExtendFrameIntoClientArea(window, &[-1; 4]) == 0;
        // 38 — SYSTEMBACKDROP_TYPE, 3 — акрил временных окон.
        framed && DwmSetWindowAttribute(window, 38, &3, 4) == 0
    }
}

pub(super) fn present(window: Handle) {
    // SAFETY: окно создано этим потоком; 5 — SW_SHOW.
    unsafe {
        ShowWindow(window, 5);
        SetForegroundWindow(window);
    }
}

pub(super) fn paint(window: Handle, draw: impl FnOnce(&mut Canvas)) {
    // SAFETY: PaintData заполняет BeginPaint; пара с EndPaint соблюдена.
    unsafe {
        let mut data: PaintData = std::mem::zeroed();
        let dc = BeginPaint(window, &mut data);
        let mut client = [0; 4];
        GetClientRect(window, &mut client);
        if let Some(mut canvas) = Canvas::new(client[2], client[3]) {
            draw(&mut canvas);
            // SRCCOPY переносит и альфу.
            BitBlt(dc, 0, 0, canvas.width, canvas.height, canvas.dc[0], 0, 0, 0x00CC_0020);
        }
        EndPaint(window, &data);
    }
}

pub(super) fn repaint(window: Handle) {
    // SAFETY: весь клиент, без стирания.
    unsafe { InvalidateRect(window, std::ptr::null(), 0) };
}

/// Попросить WM_MOUSELEAVE, чтобы подсветка не оставалась после ухода мыши.
pub(super) fn track_leave(window: Handle) {
    // 2 — TME_LEAVE.
    let mut event = TrackEvent { size: std::mem::size_of::<TrackEvent>() as u32, flags: 2, window, hover: 0 };
    // SAFETY: структура повторяет TRACKMOUSEEVENT и живёт до конца вызова.
    unsafe { TrackMouseEvent(&mut event) };
}

pub(super) fn destroy(window: Handle) {
    // SAFETY: окно создано этим же потоком.
    unsafe { DestroyWindow(window) };
}

pub(super) fn find(class: &str) -> Option<Handle> {
    // SAFETY: строка живёт до конца вызова.
    let window = unsafe { FindWindowW(wide(class).as_ptr(), std::ptr::null()) };
    (!window.is_null()).then_some(window)
}

pub(super) fn post(window: Handle, message: u32, value: usize) {
    // SAFETY: обычное сообщение окну этого процесса.
    unsafe { PostMessageW(window, message, value, 0) };
}

pub(super) fn default(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    // SAFETY: необработанное сообщение уходит системе как есть.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
