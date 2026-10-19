//! Entry point. Deterministic tick loop over an entity registry, emulating a
//! Minecraft-mod-style workload: HashMap churn, spatial queries, chat/log
//! string assembly, manual JSON ser/de, vector math, file IO, RLE, A*.
//!
//! Usage: spike-rust [ticks] [workdir]
//! Prints START first (for startup-time measurement), then runs the loop and
//! prints the final checksum lines.

mod chatlog;
mod checksum;
mod entity;
mod events;
mod gridpath;
mod json;
mod loot;
mod namegen;
mod queries;
mod registry;
mod rle;
mod rng;
mod snapshot;
mod vec3;

use checksum::Checksum;
use registry::Registry;
use rng::Rng;
use std::io::Write;
use vec3::{round_half_up, Vec3};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut ticks: u64 = 200;
    let mut work_dir = ".".to_string();
    if args.len() >= 2 {
        ticks = args[1].parse().expect("ticks must be a number");
    }
    if args.len() >= 3 {
        work_dir = args[2].clone();
    }

    println!("START ticks={}", ticks);
    std::io::stdout().flush().unwrap();

    let mut ck = Checksum::new();
    let mut rng = Rng::new(0x9E3779B97F4A7C15);
    let mut reg = Registry::new();
    let mut events = events::EventBus::new();

    let motd = chatlog::motd(ticks, 4096);
    ck.feed_string(&motd);

    reg.spawn_initial(&mut rng, 4096);

    let mut bytes_written: u64 = 0;
    let mut json_roundtrips: u64 = 0;

    for t in 0..ticks {
        // 1. spawns
        if t % 10 == 0 {
            for _ in 0..8 {
                reg.spawn(&mut rng, t);
            }
        }

        // 2. physics, 3. aura, 4. despawns
        reg.physics_tick(t);
        reg.heal_aura(t);
        let removed = reg.despawn(t);

        // 5. spatial query around the hub entity
        let hub = reg.hub().cloned();
        let near = match &hub {
            Some(h) => queries::nearest(&reg, h, 128.0 * 128.0, 16),
            None => Vec::new(),
        };

        // 6. tick log line
        let first_name = if near.is_empty() {
            "-".to_string()
        } else {
            near[0].entity.name.clone()
        };
        let first_dsq: i64 = if near.is_empty() {
            -1
        } else {
            near[0].dist_sq as i64
        };
        let log_line = chatlog::tick_log(t, hub.as_ref(), near.len(), &first_name, first_dsq);
        ck.feed_string(&log_line);

        // 7. chat segment + wrapped variant
        let chat = chatlog::chat_segment(&near);
        ck.feed_string(&chat);
        let wrapped = chatlog::word_wrap(&chat, 48);
        ck.feed_string(&wrapped);

        // 8. events
        events.schedule_tick(t, reg.size());
        let ev_line = events.drain_summary();
        ck.feed_string(&ev_line);

        // 9. loot roll for the nearest entity
        let loot = loot::loot_line(t, near.first());
        ck.feed_string(&loot);

        // 10. JSON ser/de round trip of the query result
        let hub_id: i64 = match &hub {
            Some(h) => h.id as i64,
            None => -1,
        };
        let near_json = json::near_to_json(t, hub_id, &near);
        ck.feed_string(&near_json);
        let parsed = json::parse(&near_json).expect("near json parse failed");
        let re = parsed.serialize();
        if re != near_json {
            println!("JSON-ROUNDTRIP-FAIL tick={}", t);
            std::process::exit(1);
        }
        json_roundtrips += 1;

        // 11. secondary queries
        let box_hits = queries::box_query(
            &reg,
            &Vec3::new(-100.0, -100.0, -100.0),
            &Vec3::new(100.0, 100.0, 100.0),
            8,
        );
        let box_line = chatlog::box_line(&box_hits);
        ck.feed_string(&box_line);
        let tag = namegen::TAGS[(t % 16) as usize];
        let tag_hits = queries::by_tag(&reg, tag, 8);
        let tag_line = chatlog::tag_line(tag, &tag_hits);
        ck.feed_string(&tag_line);

        // 12. hub heading (normalized velocity), scaled to longs
        if let Some(h) = &hub {
            let dir = h.vel.normalized();
            ck.feed_long(round_half_up(dir.x * 1_000_000.0));
            ck.feed_long(round_half_up(dir.y * 1_000_000.0));
            ck.feed_long(round_half_up(dir.z * 1_000_000.0));
        }

        // 13. every 25 ticks: pathfinding + full snapshot
        if t % 25 == 0 {
            let path_len = gridpath::path_length(t);
            ck.feed_long(path_len);
            let wps = gridpath::path_waypoints(t, 8);
            let mut wp_line = String::with_capacity(64);
            wp_line.push_str("WP:");
            wp_line.push_str(&wps.len().to_string());
            wp_line.push(':');
            for w in &wps {
                wp_line.push_str(w);
                wp_line.push(';');
            }
            ck.feed_string(&wp_line);

            let st = snapshot::write_and_verify(&reg, &work_dir);
            ck.feed_long(st.bytes_written as i64);
            ck.feed_long(st.bytes_read as i64);
            ck.feed_long(st.rle_length as i64);
            ck.feed_long(if st.rle_ok { 1 } else { 0 });
            ck.feed_long(st.parsed_entities as i64);
            bytes_written += st.bytes_written;
        }

        // 14. despawn record + population count
        ck.feed_long(removed.len() as i64);
        ck.feed_long(reg.size() as i64);
        ck.feed_long(reg.total_hp());
        let longest = queries::longest_name(&reg);
        ck.feed_string(&longest);
    }

    println!("checksum={}", ck.hex());
    println!("entities={}", reg.size());
    println!("bytes_written={}", bytes_written);
    println!("json_roundtrips={}", json_roundtrips);
    println!("checksum_bytes={}", ck.total_bytes());
    std::io::stdout().flush().unwrap();
}
