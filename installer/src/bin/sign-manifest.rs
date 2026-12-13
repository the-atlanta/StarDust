//! Подпись манифеста для релизного канала.
//!
//! Приватный ключ берётся из `STARDUST_SIGNING_SEED_HEX` (32 байта hex) или,
//! для проверки пайплайна, из тестового seed (32 байта `0x07`, как в тестах
//! ядра). Печатает готовый JSON на stdout.

use std::io::Read;

use ed25519_dalek::{Signer, SigningKey};
use stardust_update_sign::{canonical_string, UpdateManifestDto};

fn main() {
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("stdin");
    let mut dto: UpdateManifestDto = serde_json::from_str(&input).expect("манифест не читается");

    let seed = match std::env::var("STARDUST_SIGNING_SEED_HEX") {
        Ok(hex) => decode_seed(&hex).expect("seed: нужно 32 байта hex"),
        Err(_) => [7u8; 32],
    };
    if std::env::var("STARDUST_SIGNING_SEED_HEX").is_err() {
        eprintln!("ВНИМАНИЕ: тестовый ключ, не для релиза");
    }
    let key = SigningKey::from_bytes(&seed);
    let signature = key.sign(canonical_string(&dto).as_bytes());
    dto.signature_hex = signature.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
    println!("{}", serde_json::to_string_pretty(&dto).expect("json"));
}

fn decode_seed(hex: &str) -> Option<[u8; 32]> {
    let bytes: Vec<u8> = (0..hex.len() / 2)
        .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16))
        .collect::<Result<_, _>>()
        .ok()?;
    bytes.try_into().ok()
}
