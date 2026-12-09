//! Порт генерации идентификаторов и случайности.

use std::sync::Mutex;
use std::time::SystemTime;

use async_trait::async_trait;

#[async_trait]
pub trait IdGen: Send + Sync {
    fn uuid(&self) -> String;
    fn jitter_ms(&self, max_ms: u64) -> u64;
    fn random_suffix(&self) -> String;
}

#[derive(Debug, Default)]
pub struct SystemIdGen;

impl SystemIdGen {
    fn nanos() -> u128 {
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    }
}

impl IdGen for SystemIdGen {
    fn uuid(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    fn jitter_ms(&self, max_ms: u64) -> u64 {
        if max_ms == 0 {
            return 0;
        }
        (Self::nanos() % max_ms as u128) as u64
    }

    fn random_suffix(&self) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        id[..8].to_string()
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
        let mut x = self.state.lock().expect("DeterministicIdGen mutex отравлен");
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
