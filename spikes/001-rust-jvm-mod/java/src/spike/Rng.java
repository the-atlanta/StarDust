package spike;

/**
 * Deterministic 64-bit PRNG: xorshift64*.
 * Must produce an identical sequence in the Rust port.
 */
public final class Rng {
    private long s;

    public Rng(long seed) {
        this.s = seed;
    }

    /** Raw 64-bit output, wrapping multiplication like Rust's wrapping_mul. */
    public long nextU64() {
        s ^= (s >>> 12);
        s ^= (s << 25);
        s ^= (s >>> 27);
        return s * 0x2545F4914F6CDD1DL;
    }

    /** Non-negative 63-bit value. */
    public long nextPos() {
        return nextU64() >>> 1;
    }

    /** Uniform value in [0, n). n must be positive. */
    public long nextBelow(long n) {
        return nextPos() % n;
    }

    /** Uniform double in [0, 1), 53-bit precision. */
    public double nextF64() {
        return (nextU64() >>> 11) * (1.0 / 9007199254740992.0);
    }

    /** Uniform double in [lo, hi). */
    public double nextRange(double lo, double hi) {
        return lo + (hi - lo) * nextF64();
    }

    /** splitmix64-style bit mixer used for deterministic per-(tick,id) rolls. */
    public static long mix64(long x) {
        long z = x;
        z = (z ^ (z >>> 30)) * 0xBF58476D1CE4E5B9L;
        z = (z ^ (z >>> 27)) * 0x94D049BB133111EBL;
        z = z ^ (z >>> 31);
        return z;
    }
}
