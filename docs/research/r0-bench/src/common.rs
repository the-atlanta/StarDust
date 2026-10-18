// Общие хелперы, инклюдятся в каждый бинарь: RSS и число потоков из /proc/self.

pub fn rss_kb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap();
    let pages: u64 = s.split_whitespace().nth(1).unwrap().parse().unwrap();
    pages * 4 // page = 4096 на x86_64 (проверено getconf PAGESIZE)
}

pub fn vmsize_kb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap();
    let pages: u64 = s.split_whitespace().next().unwrap().parse().unwrap();
    pages * 4
}

pub fn threads_n() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    s.lines()
        .find(|l| l.starts_with("Threads:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

pub fn print_stats(tag: &str) {
    println!(
        "[{tag}] RSS_KB={} VM_KB={} THREADS={}",
        rss_kb(),
        vmsize_kb(),
        threads_n()
    );
    use std::io::Write;
    std::io::stdout().flush().unwrap();
}

pub fn report(name: &str, v: &mut Vec<u64>) {
    v.sort_unstable();
    let avg = v.iter().sum::<u64>() / v.len() as u64;
    let p50 = v[v.len() / 2];
    let p99 = v[v.len() * 99 / 100];
    println!("{name}: avg={avg}ns p50={p50}ns p99={p99}ns n={}", v.len());
    use std::io::Write;
    std::io::stdout().flush().unwrap();
}

pub fn idle_phase() {
    if let Ok(s) = std::env::var("IDLE_SECS") {
        let secs: u64 = s.parse().unwrap();
        println!("IDLE_START");
        use std::io::Write;
        std::io::stdout().flush().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(secs));
        println!("IDLE_END");
    }
}
