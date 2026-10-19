//! One registry entity: a mob-like record with physics state and metadata.

use crate::vec3::{round_half_up, Vec3};

#[derive(Clone)]
pub struct Entity {
    pub id: u64,
    pub name: String,
    pub pos: Vec3,
    pub vel: Vec3,
    pub hp: i32,
    pub active: bool,
    pub tags: Vec<String>,
    pub spawn_tick: u64,
    pub kills: i32,
}

impl Entity {
    pub fn new(
        id: u64,
        name: String,
        pos: Vec3,
        vel: Vec3,
        hp: i32,
        tags: Vec<String>,
        spawn_tick: u64,
    ) -> Self {
        Entity {
            id,
            name,
            pos,
            vel,
            hp,
            active: true,
            tags,
            spawn_tick,
            kills: 0,
        }
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        self.tags.iter().any(|t| t == tag)
    }

    /// Fixed-point scaled coordinate, used in strings/checksums.
    pub fn scaled_x(&self) -> i64 {
        round_half_up(self.pos.x * 1_000_000.0)
    }

    pub fn scaled_y(&self) -> i64 {
        round_half_up(self.pos.y * 1_000_000.0)
    }

    pub fn scaled_z(&self) -> i64 {
        round_half_up(self.pos.z * 1_000_000.0)
    }

    #[allow(dead_code)]
    pub fn short_desc(&self) -> String {
        let mut sb = String::with_capacity(64);
        sb.push('#');
        sb.push_str(&self.id.to_string());
        sb.push(' ');
        sb.push_str(&self.name);
        sb.push_str(" hp=");
        sb.push_str(&self.hp.to_string());
        sb.push_str(if self.active { " A" } else { " D" });
        sb
    }
}
