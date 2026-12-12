//! Windows: окно игры в одной группе панели задач с лаунчером.
//! Игра — чужой процесс, поэтому ID задаётся не ей, а её окну.

use std::collections::HashSet;
use std::ffi::c_void;
use std::time::Duration;

/// Тот же ID объявляют оба клиента (WinUI и GPUI).
const APP_ID: &str = "Stardust.Launcher";
const VT_LPWSTR: u16 = 31;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

#[repr(C)]
struct PropertyKey {
    format: Guid,
    id: u32,
}

#[repr(C)]
struct PropVariant {
    kind: u16,
    reserved: [u16; 3],
    value: *const u16,
    tail: usize,
}

/// Начало таблицы `IPropertyStore`: лишние методы объявлены заглушками.
#[repr(C)]
struct StoreVtable {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut Store) -> u32,
    get_count: usize,
    get_at: usize,
    get_value: usize,
    set_value: unsafe extern "system" fn(*mut Store, *const PropertyKey, *const PropVariant) -> i32,
    commit: unsafe extern "system" fn(*mut Store) -> i32,
}

#[repr(C)]
struct Store {
    vtable: *const StoreVtable,
}

#[link(name = "user32")]
extern "system" {
    fn EnumWindows(callback: unsafe extern "system" fn(*mut c_void, isize) -> i32, data: isize) -> i32;
    fn GetWindowThreadProcessId(window: *mut c_void, pid: *mut u32) -> u32;
    fn IsWindowVisible(window: *mut c_void) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn SHGetPropertyStoreForWindow(window: *mut c_void, iid: *const Guid, store: *mut *mut Store) -> i32;
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, model: u32) -> i32;
}

struct Search {
    pid: u32,
    found: Vec<*mut c_void>,
}

unsafe extern "system" fn collect(window: *mut c_void, data: isize) -> i32 {
    // SAFETY: data — указатель на Search, живущий до возврата из EnumWindows.
    let search = unsafe { &mut *(data as *mut Search) };
    let mut owner = 0;
    // SAFETY: дескриптор окна пришёл от EnumWindows.
    unsafe {
        GetWindowThreadProcessId(window, &mut owner);
        if owner == search.pid && IsWindowVisible(window) != 0 {
            search.found.push(window);
        }
    }
    1
}

fn windows_of(pid: u32) -> Vec<*mut c_void> {
    let mut search = Search { pid, found: Vec::new() };
    // SAFETY: колбэк не переживает вызов.
    unsafe { EnumWindows(collect, std::ptr::addr_of_mut!(search) as isize) };
    search.found
}

fn tag(window: *mut c_void) -> bool {
    let iid = Guid(0x886D_8EEB, 0x8CF2, 0x4446, [0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99]);
    // PKEY_AppUserModel_ID.
    let key = PropertyKey {
        format: Guid(0x9F4C_2855, 0x9F79, 0x4B39, [0xA8, 0xD0, 0xE1, 0xD4, 0x2D, 0xE1, 0xD5, 0xF3]),
        id: 5,
    };
    let text: Vec<u16> = APP_ID.encode_utf16().chain([0]).collect();
    let value = PropVariant { kind: VT_LPWSTR, reserved: [0; 3], value: text.as_ptr(), tail: 0 };
    let mut store: *mut Store = std::ptr::null_mut();
    // SAFETY: хранилище копирует значение; указатели живут до конца вызовов,
    // а полученный интерфейс освобождается ровно один раз.
    unsafe {
        if SHGetPropertyStoreForWindow(window, &iid, &mut store) < 0 || store.is_null() {
            return false;
        }
        let vtable = &*(*store).vtable;
        let done = (vtable.set_value)(store, &key, &value) >= 0 && (vtable.commit)(store) >= 0;
        (vtable.release)(store);
        done
    }
}

/// Пять минут метить появляющиеся окна процесса: игра открывает главное не сразу.
pub(super) fn join_group(pid: u32) {
    std::thread::spawn(move || {
        // SAFETY: инициализация COM для этого потока (STA).
        unsafe { CoInitializeEx(std::ptr::null_mut(), 2) };
        let mut tagged = HashSet::new();
        for _ in 0..600 {
            std::thread::sleep(Duration::from_millis(500));
            for window in windows_of(pid) {
                if !tagged.contains(&(window as usize)) && tag(window) {
                    tracing::info!(pid, "окно игры добавлено в группу лаунчера");
                    tagged.insert(window as usize);
                }
            }
        }
    });
}
