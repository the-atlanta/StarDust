//! Clock/entropy seams (SPEC §2.10): единственное место, где машина
//! касается системного времени и случайности. `Instant::now`/`thread_rng`
//! запрещены линтом вне seam-крейта — вот он.
//!
//! Трейты объектно-безопасные: в рантайме машина держит
//! `Arc<dyn Clock>`/`Arc<dyn Entropy>`, в тестах — детерминированные
//! реализации из [`test_seams`].

use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Источник времени. Продакшн — системные часы; тесты — детерминированные.
pub trait Clock: Send + Sync {
    /// Миллисекунды с Unix-эпохи (wall-clock; журнал, retry-дедлайны §2.9).
    fn now_ms(&self) -> u64;
}

/// Системные часы.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            // Отрицательного duration_since на часах после эпохи не бывает;
            // переполнение u64 мс — через ~584 млн лет.
            .unwrap_or(Duration::ZERO)
            .as_millis() as u64
    }
}

/// Источник случайности (uuid v4 для записей журнала).
pub trait Entropy: Send + Sync {
    /// 16 байт случайности.
    fn fill_16(&self) -> [u8; 16];
}

/// Системная случайность: /dev/urandom (getrandom под капотом std).
pub struct SystemEntropy;

impl Entropy for SystemEntropy {
    fn fill_16(&self) -> [u8; 16] {
        let mut buf = [0u8; 16];
        fill_random(&mut buf);
        buf
    }
}

/// Заполнить буфер системной случайностью. std не экспортирует rand;
/// читаем /dev/urandom напрямую (Linux-порядок платформ, SPEC §2.25).
/// seam сгорает с появлением полноценного rng в M2+.
fn fill_random(buf: &mut [u8]) {
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(buf).is_ok() {
            return;
        }
    }
    // Фоллбэк — не криптография: монотонный счётчик процесса + время +
    // адрес. Для uuid-меток журнала достаточно; секреты через это не
    // генерируются никогда (§2.15 — токены приходят от бэкенда).
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .subsec_nanos() as u64;
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let addr = &buf as *const _ as usize as u64;
    let mut x = nanos ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ addr;
    for b in buf.iter_mut() {
        // xorshift64* — лучше, чем повтор одной константы.
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        *b = x.wrapping_mul(0x2545_F491_4F6C_DD1D) as u8;
    }
}

/// Детерминированные реализации для тестов (и интеграционных, и юнит).
pub mod test_seams {
    use super::*;

    /// Часы, идущие только когда их явно двигают.
    pub struct TestClock {
        now: AtomicU64,
    }

    impl TestClock {
        pub fn at(now_ms: u64) -> Self {
            TestClock { now: AtomicU64::new(now_ms) }
        }
        pub fn advance(&self, ms: u64) {
            self.now.fetch_add(ms, Ordering::SeqCst);
        }
    }

    impl Clock for TestClock {
        fn now_ms(&self) -> u64 {
            self.now.load(Ordering::SeqCst)
        }
    }

    /// Детерминированная «случайность»: счётчик -> байты.
    pub struct TestEntropy {
        counter: AtomicU64,
    }

    impl TestEntropy {
        pub fn new() -> Self {
            TestEntropy { counter: AtomicU64::new(0) }
        }
    }

    impl Default for TestEntropy {
        fn default() -> Self {
            Self::new()
        }
    }

    impl Entropy for TestEntropy {
        fn fill_16(&self) -> [u8; 16] {
            let n = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
            let mut buf = [0u8; 16];
            buf[..8].copy_from_slice(&n.to_le_bytes());
            buf[8..].copy_from_slice(&n.to_be_bytes());
            buf
        }
    }
}
