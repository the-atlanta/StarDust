//! Windows: путь исполняемого файла по pid и завершение трекаемого лаунчера.

use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt as _;
use std::path::PathBuf;

const PROCESS_TERMINATE: u32 = 0x0001;
const SYNCHRONIZE: u32 = 0x0010_0000;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const STILL_ACTIVE: u32 = 259;

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn QueryFullProcessImageNameW(process: *mut c_void, flags: u32, name: *mut u16, size: *mut u32) -> i32;
    fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
    fn TerminateProcess(process: *mut c_void, code: u32) -> i32;
    fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

/// Дескриптор процесса, закрывающийся сам.
struct Process(*mut c_void);

impl Process {
    fn open(pid: i32, access: u32) -> Option<Self> {
        let pid = u32::try_from(pid).ok()?;
        // SAFETY: вызов без указателей; ноль означает отказ.
        let handle = unsafe { OpenProcess(access, 0, pid) };
        (!handle.is_null()).then_some(Self(handle))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: дескриптор получен от OpenProcess и закрывается один раз.
        unsafe { CloseHandle(self.0) };
    }
}

/// `None` — процесса нет, он уже завершился или чужой.
pub(super) fn executable_of(pid: i32) -> Option<PathBuf> {
    let process = Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut code = 0u32;
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: буфер и длина живут всё время вызова.
    let ok = unsafe {
        GetExitCodeProcess(process.0, &mut code) != 0
            && code == STILL_ACTIVE
            && QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut length) != 0
    };
    ok.then(|| std::ffi::OsString::from_wide(&buffer[..length as usize]).into())
}

/// Завершить процесс и дождаться выхода (до двух секунд).
pub(super) fn terminate(pid: i32) {
    if let Some(process) = Process::open(pid, PROCESS_TERMINATE | SYNCHRONIZE) {
        // SAFETY: дескриптор действителен до конца блока.
        unsafe {
            if TerminateProcess(process.0, 0) != 0 {
                WaitForSingleObject(process.0, 2_000);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_own_executable_and_rejects_a_missing_pid() {
        let own = executable_of(std::process::id() as i32).expect("свой процесс виден");
        let expected = std::env::current_exe().unwrap();
        assert_eq!(std::fs::canonicalize(own).unwrap(), std::fs::canonicalize(expected).unwrap());
        assert_eq!(executable_of(-1), None);
    }

    #[test]
    fn terminate_stops_a_child_we_started() {
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "ping -n 30 127.0.0.1 >NUL"])
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        assert!(executable_of(pid).is_some());

        terminate(pid);

        assert!(child.try_wait().unwrap().is_some());
    }
}
