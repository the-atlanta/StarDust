//! Spatial and metadata queries over the registry, always fully sorted.

use crate::entity::Entity;
use crate::registry::Registry;
use crate::vec3::Vec3;

/// (distanceSq, entity snapshot) pair used by the nearest-neighbour query.
pub struct NearHit {
    pub dist_sq: f64,
    pub entity: Entity,
}

fn clone_entity(e: &Entity) -> Entity {
    e.clone()
}

/// Active entities within radius of the hub, sorted by (distSq, id),
/// truncated to limit.
pub fn nearest(reg: &Registry, hub: &Entity, radius_sq: f64, limit: usize) -> Vec<NearHit> {
    let mut hits: Vec<NearHit> = Vec::new();
    for id in reg.sorted_ids() {
        let e = match reg.get(id) {
            Some(e) => e,
            None => continue,
        };
        if !e.active {
            continue;
        }
        let dsq = e.pos.distance_sq(&hub.pos);
        if dsq <= radius_sq {
            hits.push(NearHit {
                dist_sq: dsq,
                entity: clone_entity(e),
            });
        }
    }
    hits.sort_by(|a, b| {
        a.dist_sq
            .partial_cmp(&b.dist_sq)
            .unwrap()
            .then(a.entity.id.cmp(&b.entity.id))
    });
    hits.truncate(limit);
    hits
}

/// Active entities inside an axis-aligned box, sorted by id, truncated.
pub fn box_query(reg: &Registry, min: &Vec3, max: &Vec3, limit: usize) -> Vec<Entity> {
    let mut out: Vec<Entity> = Vec::new();
    for id in reg.sorted_ids() {
        let e = match reg.get(id) {
            Some(e) => e,
            None => continue,
        };
        if !e.active {
            continue;
        }
        let p = &e.pos;
        if p.x >= min.x && p.x <= max.x && p.y >= min.y && p.y <= max.y && p.z >= min.z
            && p.z <= max.z
        {
            out.push(clone_entity(e));
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

/// Active entities with a tag, sorted by (hp desc, id asc), truncated.
pub fn by_tag(reg: &Registry, tag: &str, limit: usize) -> Vec<Entity> {
    let mut out: Vec<Entity> = Vec::new();
    for id in reg.sorted_ids() {
        if let Some(e) = reg.get(id) {
            if e.active && e.has_tag(tag) {
                out.push(clone_entity(e));
            }
        }
    }
    out.sort_by(|a, b| b.hp.cmp(&a.hp).then(a.id.cmp(&b.id)));
    out.truncate(limit);
    out
}

/// Longest name among active entities (aggregate; order independent).
pub fn longest_name(reg: &Registry) -> String {
    let mut best = String::new();
    let mut best_len: i64 = -1;
    for id in reg.sorted_ids() {
        if let Some(e) = reg.get(id) {
            if e.active && (e.name.len() as i64) > best_len {
                best_len = e.name.len() as i64;
                best = e.name.clone();
            }
        }
    }
    best
}
