// R1 — память: бенчи аллокаторов, раскладок данных, арен.
// RSS меряется самим процессом из /proc/self/statm на границах фаз.

use std::hint::black_box;
use std::time::Instant;

#[cfg(feature = "alloc_mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "alloc_jemalloc")]
#[global_allocator]
static GLOBAL: tikv_jemallocator::Jemalloc = tikv_jemallocator::Jemalloc;

// tikv-jemalloc с префиксом НЕ читает MALLOC_CONF (проверено: stats_print
// игнорируется). Конфиг — только через экспортируемый статик malloc_conf.
#[cfg(all(feature = "alloc_jemalloc", feature = "jem_tune"))]
#[export_name = "_rjem_malloc_conf"]
#[allow(non_upper_case_globals)]
pub static malloc_conf: &[u8] = b"background_thread:true,dirty_decay_ms:1000,muzzy_decay_ms:1000\0";

fn alloc_name() -> &'static str {
    #[cfg(feature = "alloc_mimalloc")]
    return "mimalloc";
    #[cfg(feature = "alloc_jemalloc")]
    return "jemalloc";
    #[cfg(all(not(feature = "alloc_mimalloc"), not(feature = "alloc_jemalloc")))]
    "system-glibc"
}

fn rss_kb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap();
    let resident_pages: u64 = s.split_whitespace().nth(1).unwrap().parse().unwrap();
    resident_pages * 4 // страница 4096 на x86_64
}

fn phase(label: &str, f: impl FnOnce()) {
    let t0 = Instant::now();
    let r0 = rss_kb();
    f();
    let dt = t0.elapsed();
    let r1 = rss_kb();
    println!("{label:<28} rss_start={r0:>7}K rss_end={r1:>7}K dt={dt:>8.1?}");
}

// Детерминированный xorshift — без rand.
struct Xor(u64);
impl Xor {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Реалистичный набор строк лаунчера: пути модов, версии, URL, sha1-hex,
/// имена игроков. Много дублей (как в манифесте/логах) — для интернирования.
fn gen_strings(n: usize, seed: u64) -> Vec<String> {
    let mut rng = Xor(seed);
    let mods = ["sodium", "lithium", "iris", "create", "farmers-delight", "jei",
        "terrablender", "waystones", "appleskin", "cloth-config", "architectury",
        "ferritecore", "entityculling", "immediatelyfast", "modernfix"];
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let kind = rng.below(10);
        let s = match kind {
            0..=3 => format!("mods/{}-{}.{}.jar",
                mods[rng.below(mods.len() as u64) as usize],
                rng.below(9), rng.below(40)),
            4..=5 => format!("/home/nika/.stardust/instances/main/libraries/com/google/guava/{:02}/guava-{:02}.jar", rng.below(33), rng.below(33)),
            6 => format!("{:040x}", rng.next()), // sha1
            7 => format!("https://cdn.stardust.example/artifacts/{:016x}", rng.next()),
            8 => format!("1.21.{}-neoforge-{}.{}.{}", rng.below(4), rng.below(21), rng.below(100), rng.below(10)),
            _ => format!("Player{:05}", rng.below(30)), // сильно дублировано
        };
        out.push(s);
    }
    out
}

fn workload_churn(trim: bool) {
    // Сценарий «лаунчер»: парсинг манифеста (много мелких строк, живут долго),
    // затем циклы качай-отпусти (кадры UI / план синка), затем пик загрузки.
    let mut live: Vec<String> = Vec::new();
    phase("churn:parse-manifest-50k", || {
        live.extend(gen_strings(50_000, 42));
        black_box(&live);
    });
    println!("live_strings_bytes={}", live.iter().map(|s| s.len()).sum::<usize>());

    // 200 раундов: аллоцируем 10k мелких объектов, половину роняем сразу,
    // остаток живёт до конца следующего раунда — классическая фрагментация.
    let mut carry: Vec<Vec<u8>> = Vec::new();
    let mut rng = Xor(7);
    phase("churn:200x10k-alloc-free", || {
        for _ in 0..200 {
            let mut v: Vec<Vec<u8>> = Vec::with_capacity(10_000);
            for _ in 0..10_000 {
                let sz = 16 + rng.below(112) as usize; // 16..128 B
                let mut b = Vec::with_capacity(sz);
                b.push(b'x');
                v.push(b);
            }
            carry.extend(v.drain(..5_000));
            drop(v);
            let old = std::mem::take(&mut carry);
            // старый carry умирает здесь — дырки среди новых аллокаций
            drop(old);
        }
        black_box(&carry);
    });

    phase("churn:spike-64MiB-free", || {
        let mut spike: Vec<Box<[u8; 64]>> = Vec::with_capacity(1 << 20);
        for _ in 0..(1 << 20) {
            spike.push(Box::new([7u8; 64]));
        }
        black_box(&spike);
        drop(spike);
    });

    phase("churn:idle-after", || {
        black_box(&live);
    });
    let live_bytes: usize = live.iter().map(|s| s.len() + 24).sum::<usize>()
        + carry.iter().map(|v| v.capacity() + 24).sum::<usize>();
    println!("churn:final rss={}K live_est={}K ratio={:.2}",
        rss_kb(), live_bytes / 1024, rss_kb() as f64 / (live_bytes as f64 / 1024.0));

    if trim {
        extern "C" { fn malloc_trim(pad: usize) -> i32; }
        // Только для glibc: форс-возврат страниц ОС. У mimalloc/jemalloc этот
        // символ резолвится в glibc и их арен не трогает — не меряем там.
        phase("churn:malloc_trim", || unsafe { malloc_trim(0); });
    }
}

fn workload_trim_test() {
    // Симметричный тест «явного» возврата памяти ОС для каждого аллокатора.
    phase("trim:spike-64MiB-free", || {
        let mut spike: Vec<Box<[u8; 64]>> = Vec::with_capacity(1 << 20);
        for _ in 0..(1 << 20) { spike.push(Box::new([7u8; 64])); }
        black_box(&spike);
        drop(spike);
    });
    #[cfg(all(not(feature = "alloc_mimalloc"), not(feature = "alloc_jemalloc")))]
    {
        extern "C" { fn malloc_trim(pad: usize) -> i32; }
        phase("trim:malloc_trim(0)", || unsafe { malloc_trim(0); });
    }
    #[cfg(feature = "alloc_mimalloc")]
    {
        extern "C" { fn mi_collect(force: bool); }
        phase("trim:mi_collect(true)", || unsafe { mi_collect(true); });
    }
    #[cfg(feature = "alloc_jemalloc")]
    {
        // tikv-jemalloc-sys собирает jemalloc с префиксом _rjem_;
        // mallctl — НЕ varargs: фиксированные 5 аргументов.
        extern "C" {
            fn _rjem_mallctl(name: *const std::ffi::c_char, oldp: *mut std::ffi::c_void,
                oldlenp: *mut usize, newp: *mut std::ffi::c_void, newlen: usize) -> i32;
        }
        phase("trim:mallctl(arena.4096.purge)", || unsafe {
            let mut buf = [0u8; 64]; let mut blen = 64usize;
            let rc3 = _rjem_mallctl(c"version".as_ptr(), buf.as_mut_ptr().cast(), &mut blen, std::ptr::null_mut(), 0);
            println!("version rc={rc3} v={:?}",
                std::ffi::CStr::from_bytes_until_nul(&buf).unwrap_or(c"?"));
            let rc = _rjem_mallctl(c"arena.4096.purge".as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0);
            println!("arena.4096.purge rc={rc}");
        });
    }
}

fn workload_settle(secs: u64) {
    // Пик → отпустили → спим без аллокаций → меряем, вернул ли аллокатор
    // страницы ОС «на простое» (критично для idle-бюджета лаунчера).
    phase("settle:spike-64MiB-free", || {
        let mut spike: Vec<Box<[u8; 64]>> = Vec::with_capacity(1 << 20);
        for _ in 0..(1 << 20) { spike.push(Box::new([7u8; 64])); }
        black_box(&spike);
        drop(spike);
    });
    println!("settle:sleeping {secs}s (0 allocs)...");
    std::thread::sleep(std::time::Duration::from_secs(secs));
    println!("settle:after-sleep rss={}K", rss_kb());
}

fn workload_spike() {
    // Чистый тест возврата памяти ОС: большой пик, отпустили, смотрим RSS.
    for mb in [16u64, 64, 128] {
        let n = (mb * 1024 / 64) * 1024 / 8; // Box<[u8;64]> ≈ 64B+8B служебных
        phase(&format!("spike:{mb}MiB"), || {
            let mut v: Vec<Box<[u8; 64]>> = Vec::with_capacity(n as usize);
            for _ in 0..n { v.push(Box::new([1u8; 64])); }
            black_box(&v);
            drop(v);
        });
    }
}

/// Замер delta-RSS, пока построенное значение ЖИВО (до drop).
fn meas<T>(label: &str, build: impl FnOnce() -> T) {
    let r0 = rss_kb();
    let t0 = Instant::now();
    let v = build();
    black_box(&v);
    println!("{label:<24} rss_delta={:>6}K dt={:>8.1?}", rss_kb().saturating_sub(r0), t0.elapsed());
    drop(v);
}

fn workload_strings(variant: &str) {
    const N: usize = 100_000;
    println!("sizes: String={} CompactString={} SmartString={} Symbol=4 Spur=4",
        std::mem::size_of::<String>(),
        std::mem::size_of::<compact_str::CompactString>(),
        std::mem::size_of::<smartstring::SmartString<smartstring::LazyCompact>>());
    // Каждый вариант — СВЕЖИЙ процесс (см. run.sh): src генерируется без замера,
    // delta варианта меряется поверх живого src, ничего не дропается между.
    if variant == "string" {
        meas("strings:String(100k)", || gen_strings(N, 99));
        return;
    }
    let src = gen_strings(N, 99);
    black_box(&src);
    println!("strings: n={N} src_rss={}K", rss_kb());
    match variant {
        "compact" => meas("strings:CompactString", || {
            src.iter().map(|s| s.as_str().into()).collect::<Vec<compact_str::CompactString>>()
        }),
        "smart" => meas("strings:SmartString", || {
            src.iter().map(|s| s.as_str().into()).collect::<Vec<smartstring::SmartString<smartstring::LazyCompact>>>()
        }),
        "interner" => meas("strings:interner(u32)+pool", || {
            let mut pool = string_interner::StringInterner::default();
            let v: Vec<string_interner::DefaultSymbol> = src.iter().map(|s| pool.get_or_intern(s)).collect();
            (pool, v)
        }),
        "lasso" => meas("strings:lasso-Rodeo+pool", || {
            let pool = lasso::ThreadedRodeo::default();
            let v: Vec<lasso::Spur> = src.iter().map(|s| pool.get_or_intern(s)).collect();
            (pool, v)
        }),
        other => eprintln!("unknown strings variant {other}"),
    }
}

fn workload_vecs(variant: &str) {
    const N: usize = 100_000;
    println!("sizes: Vec<u32>={} SmallVec[u32;8]={}",
        std::mem::size_of::<Vec<u32>>(),
        std::mem::size_of::<smallvec::SmallVec<[u32; 8]>>());
    // свежий процесс на вариант (run.sh)
    match variant {
        "vec" => meas("vecs:Vec(0..8-el)", || {
            let mut rng = Xor(5);
            let mut out = Vec::with_capacity(N);
            for _ in 0..N {
                let len = rng.below(9) as usize;
                let mut v = Vec::with_capacity(len);
                for i in 0..len { v.push(i as u32); }
                out.push(v);
            }
            out
        }),
        "smallvec" => meas("vecs:SmallVec[8]", || {
            let mut rng = Xor(5);
            let mut out = Vec::with_capacity(N);
            for _ in 0..N {
                let len = rng.below(9) as usize;
                let mut v = smallvec::SmallVec::<[u32; 8]>::new();
                for i in 0..len { v.push(i as u32); }
                out.push(v);
            }
            out
        }),
        other => eprintln!("unknown vecs variant {other}"),
    }
}

#[derive(Clone)]
struct ModRecAoS {
    name: u32,        // интернированное имя
    size: u64,
    sha1: [u8; 20],
    flags: u8,
    deps: smallvec::SmallVec<[u32; 4]>,
}

fn workload_soa(variant: &str) {
    const N: usize = 20_000;
    println!("sizes: ModRecAoS={}B", std::mem::size_of::<ModRecAoS>());
    // свежий процесс на вариант (run.sh)
    match variant {
        "aos" => meas("soa:AoS-Vec<ModRec>", || {
            let mut v: Vec<ModRecAoS> = Vec::with_capacity(N);
            let mut rng = Xor(11);
            for i in 0..N {
                let mut deps = smallvec::SmallVec::new();
                for _ in 0..rng.below(5) { deps.push(rng.next() as u32); }
                v.push(ModRecAoS { name: i as u32, size: rng.next(), sha1: [0; 20], flags: 0, deps });
            }
            v
        }),
        "soa" => meas("soa:SoA-5xVec", || {
            let mut rng = Xor(11);
            let mut names = Vec::with_capacity(N);
            let mut sizes = Vec::with_capacity(N);
            let mut sha1s = Vec::with_capacity(N);
            let mut flags = Vec::with_capacity(N);
            let mut deps: Vec<smallvec::SmallVec<[u32; 4]>> = Vec::with_capacity(N);
            for i in 0..N {
                names.push(i as u32);
                sizes.push(rng.next());
                sha1s.push([0u8; 20]);
                flags.push(0u8);
                let mut d = smallvec::SmallVec::new();
                for _ in 0..rng.below(5) { d.push(rng.next() as u32); }
                deps.push(d);
            }
            (names, sizes, sha1s, flags, deps)
        }),
        other => eprintln!("unknown soa variant {other}"),
    }
}

fn workload_arena(variant: &str) {
    // «Кадровые» аллокации UI: 50k кадров, в каждом — граф из ~200 узлов,
    // в конце кадра всё отпускается разом (reset).
    const FRAMES: usize = 50_000;
    const NODES: usize = 200;
    match variant {
        "bump" => {
            let mut arena = bumpalo::Bump::new();
            let r0 = rss_kb();
            let t0 = Instant::now();
            for _ in 0..FRAMES {
                let mut root = arena.alloc(0u64);
                for i in 1..NODES { root = arena.alloc(i as u64 + *root); }
                black_box(root);
                arena.reset();
            }
            println!("arena:bumpalo frames={FRAMES}x{NODES} rss_delta={}K dt={:.1?}", rss_kb() - r0, t0.elapsed());
        }
        "typed" => {
            let arena = typed_arena::Arena::<u64>::new();
            let r0 = rss_kb();
            let t0 = Instant::now();
            for _ in 0..FRAMES {
                let mut root = arena.alloc(0u64);
                for i in 1..NODES { root = arena.alloc(i as u64 + *root); }
                black_box(root);
                // typed-arena без reset: пул живёт до конца — меряем только скорость аллокации
            }
            println!("arena:typed(no-reset) frames={FRAMES}x{NODES} rss_delta={}K dt={:.1?}", rss_kb() - r0, t0.elapsed());
        }
        "boxed" => {
            let r0 = rss_kb();
            let t0 = Instant::now();
            for _ in 0..FRAMES {
                let mut root = Box::new(0u64);
                for i in 1..NODES { root = Box::new(i as u64 + *root); }
                black_box(root);
            }
            println!("arena:Box frames={FRAMES}x{NODES} rss_delta={}K dt={:.1?}", rss_kb() - r0, t0.elapsed());
        }
        other => eprintln!("unknown arena variant {other}"),
    }
}

fn workload_hold(mb: usize) {
    // Держим память и спим — для внешней кросс-проверки RSS через ps.
    let mut v = Vec::new();
    for i in 0..(mb * 1024) {
        v.push(vec![i as u8; 1024]); // mb MiB по килобайту
    }
    black_box(&v);
    println!("hold:allocated~{mb}MiB rss={}K pid={}", rss_kb(), std::process::id());
    std::thread::sleep(std::time::Duration::from_secs(8));
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let an = alloc_name();
    println!("allocator={an}");
    phase("baseline", || {});
    match args.get(1).map(String::as_str) {
        Some("churn") => workload_churn(args.get(2).map(String::as_str) == Some("--trim")),
        Some("settle") => workload_settle(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(12)),
        Some("trimtest") => workload_trim_test(),
        Some("spike") => workload_spike(),
        Some("strings") => workload_strings(args.get(2).map(String::as_str).unwrap_or("string")),
        Some("vecs") => workload_vecs(args.get(2).map(String::as_str).unwrap_or("vec")),
        Some("soa") => workload_soa(args.get(2).map(String::as_str).unwrap_or("aos")),
        Some("arena") => workload_arena(args.get(2).map(String::as_str).unwrap_or("bump")),
        Some("hold") => workload_hold(args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10)),
        other => eprintln!("usage: r1bench [churn|spike|strings V|vecs V|soa|arena V|hold MB], got {other:?}"),
    }
    println!("final_rss={}K", rss_kb());
}
