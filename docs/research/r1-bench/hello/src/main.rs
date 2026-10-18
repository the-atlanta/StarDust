#[cfg(feature = "alloc_mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "alloc_jemalloc")]
#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

fn main() {
    println!("hello");
    // --sleep N: держим процесс для замера RSS извне (ps) и изнутри.
    if let Some(pos) = std::env::args().position(|a| a == "--sleep") {
        let secs: u64 = std::env::args().nth(pos + 1).and_then(|s| s.parse().ok()).unwrap_or(3);
        let statm = std::fs::read_to_string("/proc/self/statm").unwrap();
        let pages: u64 = statm.split_whitespace().nth(1).unwrap().parse().unwrap();
        println!("self_rss={}K pid={}", pages * 4, std::process::id());
        std::thread::sleep(std::time::Duration::from_secs(secs));
    }
}
