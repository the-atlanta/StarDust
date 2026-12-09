//! macOS probe: exe-путь — `proc_pidpath` (libproc), start_time —
//! `ps -o lstart=` с конвертацией в epoch-секунды (layout `kinfo_proc`
//! в libc-крейте недоступен, sysctl-структура не таскается вручную).

use std::ffi::c_void;

use crate::ports::process::ProcessInfo;

extern "C" {
    fn proc_pidpath(pid: i32, buffer: *mut c_void, buffersize: u32) -> i32;
}

fn exe_path_of(pid: u32) -> String {
    let mut buf = vec![0u8; 4096];
    let len = unsafe {
        proc_pidpath(
            pid as i32,
            buf.as_mut_ptr() as *mut c_void,
            buf.len() as u32,
        )
    };
    if len <= 0 {
        return String::new();
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    // Howard Hinnant, days_from_civil
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = (y_adj - era * 400) as u32;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u32;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

fn parse_lstart(text: &str) -> u64 {
    // Формат ps lstart: "Wed Dec  9 17:00:00 2025"
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.len() < 5 {
        return 0;
    }
    let month = months.iter().position(|m| *m == parts[1]).map(|i| i as u32 + 1).unwrap_or(0);
    if month == 0 {
        return 0;
    }
    let day: u32 = parts[2].parse().unwrap_or(0);
    let time: Vec<u32> = parts[3].split(':').filter_map(|s| s.parse().ok()).collect();
    let year: i64 = parts[4].parse().unwrap_or(0);
    if time.len() < 3 || day == 0 || year == 0 {
        return 0;
    }
    let days = days_from_civil(year, month, day);
    (days * 86_400 + (time[0] * 3600 + time[1] * 60 + time[2]) as i64) as u64
}

pub async fn probe_process(pid: u32) -> Option<ProcessInfo> {
    let exe_path = exe_path_of(pid);
    let out = tokio::process::Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let start_time = parse_lstart(text.trim());
    if start_time == 0 && exe_path.is_empty() {
        return None;
    }
    Some(ProcessInfo { pid, start_time, exe_path })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn probe_returns_triple_or_none_for_self() {
        let pid = std::process::id();
        let info = probe_process(pid).await.expect("свой процесс обязан пробиться");
        assert_eq!(info.pid, pid);
        assert!(info.start_time > 0, "start_time обязан быть ненулевым: {info:?}");
        assert!(!info.exe_path.is_empty(), "exe_path непуст: {info:?}");
    }

    #[test]
    fn lstart_parsing() {
        assert_eq!(parse_lstart("Wed Dec  9 17:00:00 2025"), 1_765_299_600);
        assert_eq!(parse_lstart("garbage"), 0);
    }
}
