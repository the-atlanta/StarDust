//! Windows probe (cfg windows, компилируется только в Windows CI):
//! `OpenProcess` + `GetProcessTimes` (creation) + `GetModuleFileNameExW`.
//! Ручной FFI без `windows`-крейта (kernel32/psapi).

use std::ffi::c_void;

use crate::ports::process::ProcessInfo;

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const PROCESS_VM_READ: u32 = 0x0010;
const EPOCH_DIFF_100NS: u64 = 116_444_736_000_000_000;

#[repr(C)]
#[derive(Default)]
struct FileTime {
    dw_low_date_time: u32,
    dw_high_date_time: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetProcessTimes(
        process: *mut c_void,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
}

#[link(name = "psapi")]
extern "system" {
    fn GetModuleFileNameExW(
        process: *mut c_void,
        module: *mut c_void,
        filename: *mut u16,
        size: u32,
    ) -> u32;
}

pub async fn probe_process(pid: u32) -> Option<ProcessInfo> {
    unsafe {
        let handle = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
            0,
            pid,
        );
        if handle.is_null() {
            return None;
        }
        let mut creation = FileTime::default();
        let ok = GetProcessTimes(
            handle,
            &mut creation,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if ok == 0 {
            CloseHandle(handle);
            return None;
        }
        let ft = ((creation.dw_high_date_time as u64) << 32) | creation.dw_low_date_time as u64;
        let start_time = ft.saturating_sub(EPOCH_DIFF_100NS) / 10_000_000;
        let mut buf = vec![0u16; 1024];
        let len = GetModuleFileNameExW(
            handle,
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
        );
        CloseHandle(handle);
        let exe_path = if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        };
        Some(ProcessInfo { pid, start_time, exe_path })
    }
}
