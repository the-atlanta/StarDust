use super::*;
use ed25519_dalek::{Signer, SigningKey};
use proptest::prelude::*;

fn test_dto() -> UpdateManifestDto {
    UpdateManifestDto {
        version: "1.2.3".to_string(),
        channel: "stable".to_string(),
        url: "https://cdn.example/core.zip".to_string(),
        sha256: "abc123".to_string(),
        signature_hex: String::new(),
        min_protocol: "1".to_string(),
        rollout_percent: 100,
        mandatory: false,
    }
}

fn sign_with(seed_byte: u8, dto: &UpdateManifestDto) -> String {
    let key = SigningKey::from_bytes(&[seed_byte; 32]);
    let signature = key.sign(canonical_string(dto).as_bytes());
    signature.to_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn valid_signature_passes_and_tamper_fails() {
    let mut dto = test_dto();
    dto.signature_hex = sign_with(7, &dto);
    verify_signature(UPDATE_PUBLIC_KEY_HEX, &dto).expect("валидная подпись");
    // Подмена sha256 после подписи.
    let mut tampered = dto.clone();
    tampered.sha256 = "deadbeef".to_string();
    let err = verify_signature(UPDATE_PUBLIC_KEY_HEX, &tampered).unwrap_err();
    assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
    // Подпись чужим ключом.
    let mut foreign = test_dto();
    foreign.signature_hex = sign_with(9, &foreign);
    assert!(verify_signature(UPDATE_PUBLIC_KEY_HEX, &foreign).is_err());
}

proptest! {
    #[test]
    fn canary_deterministic_and_monotonic(
        device in "[A-Za-z0-9-]{1,20}",
        version in "[0-9]+\\.[0-9]+\\.[0-9]+",
        pct in 0u32..=100,
    ) {
        let e1 = canary_eligible(&device, &version, pct);
        let e2 = canary_eligible(&device, &version, pct);
        prop_assert_eq!(e1, e2, "детерминированность");
        if pct < 100 {
            let higher = canary_eligible(&device, &version, pct + 1);
            prop_assert!(!e1 || higher, "монотонность по rollout_percent");
        }
        if pct == 0 {
            prop_assert!(!e1);
        }
    }
}
