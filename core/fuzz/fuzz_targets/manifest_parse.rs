#![no_main]

use libfuzzer_sys::fuzz_target;
use stardust_core::modpack::manifest::{parse_legacy_manifest, parse_manifest};
use stardust_core::paths::InstanceKey;

fuzz_target!(|data: &[u8]| {
    let _ = parse_manifest(data);
    let key = InstanceKey {
        server_id: "s1".to_string(),
        build_key: "b1".to_string(),
        loader: "fabric".to_string(),
    };
    let _ = parse_legacy_manifest(data, &key, "stable");
    let _ = stardust_core::modpack::manifest::validate_manifest_path(
        &String::from_utf8_lossy(data),
    );
});
