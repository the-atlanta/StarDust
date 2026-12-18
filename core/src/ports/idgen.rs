//! Порт генерации идентификаторов и случайности.

use std::sync::nonpoison::Mutex;

use async_trait::async_trait;

#[async_trait]
pub trait IdGen: Send + Sync {
    fn uuid(&self) -> String;
    fn jitter_ms(&self, max_ms: u64) -> u64;
    fn random_suffix(&self) -> String;
}

#[derive(Debug, Default)]
pub struct SystemIdGen;

impl IdGen for SystemIdGen {
    fn uuid(&self) -> String {
        let bits: u128 = std::random::random(..);
        let g1 = (bits >> 96) as u32;
        let g2 = (bits >> 80) as u16;
        let g3 = (0x4000 | ((bits >> 64) & 0x0fff)) as u16;
        let g4 = (0x8000 | ((bits >> 48) & 0x3fff)) as u16;
        let g5 = bits & 0xffff_ffff_ffff;
        format!("{g1:08x}-{g2:04x}-{g3:04x}-{g4:04x}-{g5:012x}")
    }

    fn jitter_ms(&self, max_ms: u64) -> u64 {
        if max_ms == 0 {
            return 0;
        }
        std::random::random(std::range::RangeInclusive::from(0..=max_ms - 1))
    }

    fn random_suffix(&self) -> String {
        let bits: u64 = std::random::random(..);
        format!("{:08x}", bits as u32)
    }
}

/// Детерминированный генератор для тестов: xorshift64*, воспроизводим по seed.
pub struct DeterministicIdGen {
    state: Mutex<u64>,
}

impl DeterministicIdGen {
    pub fn new(seed: u64) -> Self {
        Self {
            state: Mutex::new(if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed }),
        }
    }

    fn next_u64(&self) -> u64 {
        let mut x = self.state.lock();
        let mut v = *x;
        v ^= v >> 12;
        v ^= v << 25;
        v ^= v >> 27;
        *x = v;
        v.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

impl IdGen for DeterministicIdGen {
    fn uuid(&self) -> String {
        let a = self.next_u64();
        let b = self.next_u64();
        format!(
            "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
            (a >> 32) as u32,
            (a >> 16) & 0xffff,
            a & 0x0fff,
            ((b >> 48) & 0x3fff) | 0x8000,
            b & 0xffff_ffff_ffff
        )
    }

    fn jitter_ms(&self, max_ms: u64) -> u64 {
        if max_ms == 0 {
            return 0;
        }
        self.next_u64() % max_ms
    }

    fn random_suffix(&self) -> String {
        format!("{:08x}", self.next_u64() as u32)
    }
}
