//! Weighted loot tables with deterministic rolls derived from (tick, entityId)
//! through Rng.mix64 — no shared RNG state consumed, so rolls stay identical
//! across ports regardless of call scheduling.

use crate::queries::NearHit;
use crate::rng::Rng;

pub struct LootEntry {
    pub name: &'static str,
    pub weight: i32,
    pub min_qty: i32,
    pub max_qty: i32,
}

pub const TABLE: [LootEntry; 9] = [
    LootEntry { name: "bone", weight: 30, min_qty: 1, max_qty: 3 },
    LootEntry { name: "rotten_flesh", weight: 25, min_qty: 1, max_qty: 4 },
    LootEntry { name: "slime_ball", weight: 12, min_qty: 1, max_qty: 2 },
    LootEntry { name: "ender_pearl", weight: 4, min_qty: 1, max_qty: 1 },
    LootEntry { name: "gunpowder", weight: 10, min_qty: 1, max_qty: 2 },
    LootEntry { name: "string", weight: 8, min_qty: 1, max_qty: 3 },
    LootEntry { name: "iron_nugget", weight: 6, min_qty: 1, max_qty: 2 },
    LootEntry { name: "star_shard", weight: 3, min_qty: 1, max_qty: 1 },
    LootEntry { name: "ancient_scale", weight: 2, min_qty: 1, max_qty: 1 },
];

fn total_weight() -> i64 {
    let mut w: i64 = 0;
    for e in TABLE.iter() {
        w += e.weight as i64;
    }
    w
}

/// Deterministic weighted pick for (tick, entityId).
pub fn roll(tick: u64, entity_id: u64) -> &'static LootEntry {
    let h = Rng::mix64(tick.wrapping_mul(0x9E3779B97F4A7C15) ^ entity_id);
    let slot = ((h >> 1) % (total_weight() as u64)) as i64;
    let mut acc: i64 = 0;
    for e in TABLE.iter() {
        acc += e.weight as i64;
        if slot < acc {
            return e;
        }
    }
    &TABLE[0]
}

/// Deterministic quantity for (tick, entityId).
pub fn quantity(entry: &LootEntry, tick: u64, entity_id: u64) -> i32 {
    let h = Rng::mix64(entity_id.wrapping_mul(0x2545F4914F6CDD1D) ^ tick);
    let span = (entry.max_qty - entry.min_qty + 1) as u64;
    entry.min_qty + ((h >> 1) % span) as i32
}

/// "LOOT:name xN" line for the nearest entity of the tick, if any.
pub fn loot_line(tick: u64, hit: Option<&NearHit>) -> String {
    match hit {
        None => "LOOT:none".to_string(),
        Some(h) => {
            let id = h.entity.id;
            let entry = roll(tick, id);
            let qty = quantity(entry, tick, id);
            format!("LOOT:{} x{}", entry.name, qty)
        }
    }
}
