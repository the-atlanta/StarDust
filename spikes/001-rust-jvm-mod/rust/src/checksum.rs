//! Rolling FNV-1a 64-bit checksum over byte streams and little-endian longs.

const OFFSET: u64 = 0xcbf29ce484222325;
const PRIME: u64 = 0x100000001b3;

pub struct Checksum {
    h: u64,
    total_bytes: u64,
}

impl Checksum {
    pub fn new() -> Self {
        Checksum {
            h: OFFSET,
            total_bytes: 0,
        }
    }

    pub fn feed_byte(&mut self, b: u8) {
        self.h ^= b as u64;
        self.h = self.h.wrapping_mul(PRIME);
        self.total_bytes += 1;
    }

    pub fn feed_bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.h ^= b as u64;
            self.h = self.h.wrapping_mul(PRIME);
        }
        self.total_bytes += data.len() as u64;
    }

    pub fn feed_string(&mut self, s: &str) {
        // All workload strings are pure ASCII.
        self.feed_bytes(s.as_bytes());
    }

    /// Feed a long as 8 little-endian bytes.
    pub fn feed_long(&mut self, v: i64) {
        let b = v.to_le_bytes();
        self.feed_bytes(&b);
    }

    pub fn value(&self) -> u64 {
        self.h
    }

    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    pub fn hex(&self) -> String {
        format!("{:016x}", self.h)
    }
}
