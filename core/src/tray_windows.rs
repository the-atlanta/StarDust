//! Поиск видимых окон запущенного лаунчера.

use super::Handle;

#[link(name = "user32")]
extern "system" {
    fn IsWindowVisible(window: Handle) -> i32;
    fn EnumWindows(callback: unsafe extern "system" fn(Handle, isize) -> i32, data: isize) -> i32;
    fn GetWindowThreadProcessId(window: Handle, pid: *mut u32) -> u32;
}

struct Search {
    pid: u32,
    found: Vec<Handle>,
}

unsafe extern "system" fn collect(window: Handle, data: isize) -> i32 {
    // SAFETY: data — Search, живущий до возврата из EnumWindows.
    let search = unsafe { &mut *(data as *mut Search) };
    let mut owner = 0;
    // SAFETY: дескриптор пришёл от EnumWindows.
    unsafe {
        GetWindowThreadProcessId(window, &mut owner);
        if owner == search.pid && IsWindowVisible(window) != 0 {
            search.found.push(window);
        }
    }
    1
}

pub(super) fn launcher_windows(pid: i64) -> Vec<Handle> {
    let mut search = Search { pid: pid as u32, found: Vec::new() };
    // SAFETY: колбэк не переживает вызов.
    unsafe { EnumWindows(collect, std::ptr::addr_of_mut!(search) as isize) };
    search.found
}
