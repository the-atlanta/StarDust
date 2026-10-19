//! Entity registry: the HashMap heart of the workload. All iteration that
//! affects results goes through sorted_ids() so behavior is deterministic
//! regardless of hash order (and identical to the Java port).

use crate::entity::Entity;
use crate::namegen;
use crate::rng::Rng;
use crate::vec3::Vec3;
use std::collections::HashMap;

pub const DT: f64 = 0.05;
pub const DAMP: f64 = 0.99;
pub const BOUND: f64 = 512.0;

pub struct Registry {
    map: HashMap<u64, Entity>,
    next_id: u64,
}

impl Registry {
    pub fn new() -> Self {
        Registry {
            map: HashMap::new(),
            next_id: 0,
        }
    }

    pub fn size(&self) -> usize {
        self.map.len()
    }

    pub fn get(&self, id: u64) -> Option<&Entity> {
        self.map.get(&id)
    }

    /// Deterministically create and insert one entity.
    pub fn spawn(&mut self, rng: &mut Rng, tick: u64) {
        let id = self.next_id;
        self.next_id += 1;
        let name = namegen::generate(rng);
        let pos = Vec3::new(
            rng.next_range(-256.0, 256.0),
            rng.next_range(-256.0, 256.0),
            rng.next_range(-256.0, 256.0),
        );
        let vel = Vec3::new(
            rng.next_range(-4.0, 4.0),
            rng.next_range(-4.0, 4.0),
            rng.next_range(-4.0, 4.0),
        );
        let hp = 60 + rng.next_below(40) as i32;
        let tags = namegen::pick_tags(rng);
        let e = Entity::new(id, name, pos, vel, hp, tags, tick);
        self.map.insert(id, e);
    }

    pub fn spawn_initial(&mut self, rng: &mut Rng, count: usize) {
        for _ in 0..count {
            self.spawn(rng, 0);
        }
    }

    /// All ids, ascending. The only iteration order the workload relies on.
    pub fn sorted_ids(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self.map.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Entity with the smallest id, or None when empty.
    pub fn hub(&self) -> Option<&Entity> {
        self.map.values().min_by_key(|e| e.id)
    }

    /// Physics integration pass in sorted-id order:
    /// damping, Euler integration, axis bounce, periodic decay.
    pub fn physics_tick(&mut self, t: u64) {
        let ids = self.sorted_ids();
        for id in ids {
            let e = match self.map.get_mut(&id) {
                Some(e) => e,
                None => continue,
            };
            e.vel.scale_assign(DAMP);
            e.pos.add_scaled_assign(&e.vel, DT);

            let mut pos_arr = [e.pos.x, e.pos.y, e.pos.z];
            let mut vel_arr = [e.vel.x, e.vel.y, e.vel.z];
            for axis in 0..3 {
                Vec3::bounce_axis(&mut pos_arr, &mut vel_arr, axis, BOUND);
            }
            e.pos.x = pos_arr[0];
            e.pos.y = pos_arr[1];
            e.pos.z = pos_arr[2];
            e.vel.x = vel_arr[0];
            e.vel.y = vel_arr[1];
            e.vel.z = vel_arr[2];

            if (t + (e.id % 97)) % 13 == 0 {
                e.hp -= 1;
                if e.hp <= 0 {
                    e.hp = 0;
                    e.active = false;
                }
            }
        }
    }

    /// Heal aura: every 20 ticks all living entities recover a little.
    pub fn heal_aura(&mut self, t: u64) {
        if t % 20 != 0 {
            return;
        }
        let ids = self.sorted_ids();
        for id in ids {
            if let Some(e) = self.map.get_mut(&id) {
                if e.hp > 0 && e.hp < 100 {
                    e.hp = std::cmp::min(100, e.hp + 2);
                    if e.hp > 0 {
                        e.active = true;
                    }
                }
            }
        }
    }

    /// Remove inactive entities every 7th tick; returns removed ids sorted.
    pub fn despawn(&mut self, t: u64) -> Vec<u64> {
        let mut removed: Vec<u64> = Vec::new();
        if t % 7 != 0 {
            return removed;
        }
        let ids = self.sorted_ids();
        for id in ids {
            if let Some(e) = self.map.get(&id) {
                if !e.active {
                    removed.push(id);
                }
            }
        }
        for id in &removed {
            self.map.remove(id);
        }
        removed
    }

    /// Total hitpoints across the registry (aggregate stat).
    pub fn total_hp(&self) -> i64 {
        let mut sum: i64 = 0;
        for e in self.map.values() {
            sum += e.hp as i64;
        }
        sum
    }

    /// Count entities carrying a given tag.
    #[allow(dead_code)]
    pub fn count_tag(&self, tag: &str) -> usize {
        self.map.values().filter(|e| e.has_tag(tag)).count()
    }

    /// Remove every entity (used between scenario phases if needed).
    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.map.clear();
    }
}
