#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let redacted = stardust_core::logs::redact(&text);
    // Редакция обязана вырезать все зарегистрированные секреты-маркеры.
    assert!(!redacted.contains("Bearer abc"), "Bearer не отредактирован: {redacted}");
    let _ = stardust_core::diagnostics::bundle::crash_fingerprint(data, &["mod".to_string()]);
});
