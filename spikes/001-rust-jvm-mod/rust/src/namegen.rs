//! Deterministic procedural mob-name generator. Consumes the shared RNG in a
//! fixed order (a, b, c, serial) so the Java port generates identical names.

use crate::rng::Rng;

pub const SYLLABLES: [&str; 16] = [
    "ka", "zu", "ri", "mo", "ta", "el", "in", "or", "va", "sh", "lu", "ne", "xa", "pi", "go",
    "ur",
];

pub const TAGS: [&str; 16] = [
    "undead", "beast", "spirit", "golem", "slime", "drake", "imp", "wisp", "orc", "elf", "dwarf",
    "pixie", "troll", "shade", "elemental", "construct",
];

pub fn generate(rng: &mut Rng) -> String {
    let a = rng.next_below(16) as usize;
    let b = rng.next_below(16) as usize;
    let c = rng.next_below(16) as usize;
    let serial = 100 + rng.next_below(900);
    let mut sb = String::with_capacity(16);
    let first = SYLLABLES[a];
    let bytes = first.as_bytes();
    sb.push((bytes[0] - 32) as char); // ASCII uppercase
    sb.push(bytes[1] as char);
    sb.push_str(SYLLABLES[b]);
    if c % 2 == 0 {
        sb.push_str(SYLLABLES[c]);
    }
    sb.push('-');
    sb.push_str(&serial.to_string());
    sb
}

/// Pick k (0..3) tags; duplicates allowed by design.
pub fn pick_tags(rng: &mut Rng) -> Vec<String> {
    let k = rng.next_below(4) as usize;
    let mut out = Vec::with_capacity(k);
    for _ in 0..k {
        out.push(TAGS[rng.next_below(16) as usize].to_string());
    }
    out
}
