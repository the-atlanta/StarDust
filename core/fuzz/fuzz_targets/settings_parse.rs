#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = stardust_core::settings::parse_settings_bytes(data);
    let _ = serde_json::from_slice::<stardust_core::settings::Settings>(data);
    let _ = serde_json::from_slice::<stardust_core::settings::SettingsFile>(data);
});
