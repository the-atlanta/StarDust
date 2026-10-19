//! Deterministic 64-bit PRNG: xorshift64*.
//! Must produce an identical sequence to the Java port.

pub struct Rng {
    s: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng { s: seed }
    }

    /// Raw 64-bit output, wrapping multiplication like Java longs.
    pub fn next_u64(&mut self) -> u64 {
        self.s ^= self.s >> 12;
        self.s ^= self.s << 25;
        self.s ^= self.s >> 27;
        self.s.wrapping_mul(0x2545F4914F6CDD1D)
    }

    /// Non-negative 63-bit value.
    pub fn next_pos(&mut self) -> u64 {
        self.next_u64() >> 1
    }

    /// Uniform value in [0, n). n must be positive.
    pub fn next_below(&mut self, n: u64) -> u64 {
        self.next_pos() % n
    }

    /// Uniform double in [0, 1), 53-bit precision.
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9007199254740992.0)
    }

    /// Uniform double in [lo, hi).
    pub fn next_range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }

    /// splitmix64-style bit mixer used for deterministic per-(tick,id) rolls.
    pub fn mix64(x: u64) -> u64 {
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
}
