//! Snapshot persistence: serialize registry, write file, read back, RLE it.

use crate::json;
use crate::registry::Registry;
use crate::rle;

pub struct SnapshotStat {
    pub bytes_written: u64,
    pub bytes_read: u64,
    pub rle_length: usize,
    pub rle_ok: bool,
    pub parsed_entities: usize,
}

/// Write the full registry snapshot, read it back, RLE the first 4 KiB,
/// re-parse the JSON, and report everything for the checksum feed.
pub fn write_and_verify(reg: &Registry, work_dir: &str) -> SnapshotStat {
    let text = json::registry_to_json(reg);
    let data = text.into_bytes();
    let path = format!("{}/snapshot.json", work_dir);
    std::fs::write(&path, &data).expect("snapshot write failed");
    let bytes_written = data.len() as u64;
    let back = std::fs::read(&path).expect("snapshot read failed");
    let bytes_read = back.len() as u64;

    let head_len = std::cmp::min(4096, back.len());
    let head = &back[..head_len];
    let rle_ok = rle::round_trip_ok(head);
    let rle_length = rle::encode(head).len();

    let text_back = String::from_utf8(back).expect("snapshot not utf8");
    let v = json::parse(&text_back).expect("snapshot parse failed");
    let parsed_entities = json::count_entities_in_snapshot(&v);

    SnapshotStat {
        bytes_written,
        bytes_read,
        rle_length,
        rle_ok,
        parsed_entities,
    }
}
