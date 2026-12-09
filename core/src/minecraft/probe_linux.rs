//! Linux probe: `/proc/<pid>/stat` поле 22 (starttime после comm с пробелами)
//! + readlink `/proc/<pid>/exe`. Парсер — чистая функция, тестируется
//! на фикстурах на любом хосте; сам probe доступен только под Linux.

use crate::ports::process::ProcessInfo;

pub fn parse_proc_stat(text: &str, exe_path: &str) -> Option<ProcessInfo> {
    let first_space = text.find(' ')?;
    let pid: u32 = text[..first_space].parse().ok()?;
    let after_comm = text.rsplit(')').next()?;
    let fields: Vec<&str> = after_comm.split_whitespace().collect();
    // Поля после comm: state(3-е общее) - индекс 0 среза; starttime(22) - индекс 19.
    let start_time: u64 = fields.get(19)?.parse().ok()?;
    Some(ProcessInfo {
        pid,
        start_time,
        exe_path: exe_path.to_string(),
    })
}

#[cfg(target_os = "linux")]
pub async fn probe_process(pid: u32) -> Option<ProcessInfo> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    parse_proc_stat(&stat, &exe)
}

#[cfg(not(target_os = "linux"))]
pub async fn probe_process(_pid: u32) -> Option<ProcessInfo> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stat_with_spaces_in_comm() {
        // comm содержит пробелы и скобки — режем по последней ')'.
        let stat = "4242 (Web Content (plugin)) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 99887766 19 20";
        let info = parse_proc_stat(stat, "/usr/bin/java").unwrap();
        assert_eq!(info.pid, 4242);
        assert_eq!(info.start_time, 99887766);
        assert_eq!(info.exe_path, "/usr/bin/java");
    }

    #[test]
    fn rejects_garbage_stat() {
        assert!(parse_proc_stat("not a stat line", "").is_none());
        assert!(parse_proc_stat("123 (x) S 1 2", "").is_none());
    }
}
