//! То, что в libc называется по-разному на Unix и Windows: местное время,
//! обратное преобразование UTC и объём памяти.

/// Местное время для секунд с эпохи; `None`, если система не смогла.
pub(crate) fn local_tm(epoch: i64) -> Option<libc::tm> {
    // SAFETY: tm заполняется системной функцией в локальную структуру.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        let time = epoch as libc::time_t;
        #[cfg(unix)]
        let ok = !libc::localtime_r(&time, &mut tm).is_null();
        #[cfg(windows)]
        let ok = libc::localtime_s(&mut tm, &time) == 0;
        ok.then_some(tm)
    }
}

/// Секунды с эпохи для разобранного времени UTC (`timegm`).
pub(crate) fn utc_epoch(tm: &mut libc::tm) -> i64 {
    #[cfg(unix)]
    // SAFETY: tm - валидная структура, функция только читает и нормализует её.
    unsafe {
        libc::timegm(tm) as i64
    }
    #[cfg(windows)]
    {
        extern "C" {
            fn _mkgmtime64(tm: *mut libc::tm) -> i64;
        }
        // SAFETY: тот же контракт, что у timegm, из CRT.
        unsafe { _mkgmtime64(tm) }
    }
}

pub(crate) fn total_memory_mb() -> u64 {
    #[cfg(unix)]
    {
        // SAFETY: sysconf без указателей.
        let pages = unsafe { libc::sysconf(libc::_SC_PHYS_PAGES) };
        // SAFETY: то же.
        let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        (pages.max(0) as u64 * size.max(0) as u64) >> 20
    }
    #[cfg(windows)]
    {
        #[repr(C)]
        struct MemoryStatus {
            length: u32,
            load: u32,
            total_physical: u64,
            rest: [u64; 6],
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
        }
        let mut status = MemoryStatus { length: 64, load: 0, total_physical: 0, rest: [0; 6] };
        // SAFETY: структура в 64 байта с выставленной длиной, как требует WinAPI.
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return 0;
        }
        status.total_physical >> 20
    }
}

/// Моноширинный шрифт системы: Menlo есть только на macOS.
pub(crate) const MONO: &str =
    if cfg!(target_os = "macos") { "Menlo" } else if cfg!(windows) { "Consolas" } else { "monospace" };
