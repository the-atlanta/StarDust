//! Подписанный канал обновлений: Ed25519 по канонической строке
//! `"{version}\n{channel}\n{sha256}"`, canary по детерминированному ключу
//! устройства (без секретов: только device_id + version).

use std::cmp::Ordering;

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::Deserialize;

use crate::error::{DomainError, ErrorKind, Result};

/// Публичный ключ релизного канала. Сейчас — ТЕСТОВЫЙ ключ (seed только
/// в `#[cfg(test)]` ниже); релизное значение ставит владелец релизного
/// процесса, приватный ключ в репозиторий не попадает никогда.
pub const UPDATE_PUBLIC_KEY_HEX: &str =
    "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateChannel {
    Stable,
    Beta,
    Canary,
}

impl UpdateChannel {
    pub fn from_setting(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "beta" => UpdateChannel::Beta,
            "canary" => UpdateChannel::Canary,
            "stable" => UpdateChannel::Stable,
            other => {
                tracing::warn!(setting = %other, "неизвестный канал обновлений, Stable по умолчанию");
                UpdateChannel::Stable
            }
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            UpdateChannel::Stable => "stable",
            UpdateChannel::Beta => "beta",
            UpdateChannel::Canary => "canary",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UpdateManifestDto {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub signature_hex: String,
    #[serde(default)]
    pub min_protocol: String,
    #[serde(default)]
    pub rollout_percent: u32,
    #[serde(default)]
    pub mandatory: bool,
}

fn bad_signature() -> DomainError {
    DomainError::new(ErrorKind::IntegrityMismatch, "update.bad_signature", false)
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    Some(out)
}

pub fn canonical_string(dto: &UpdateManifestDto) -> String {
    format!("{}\n{}\n{}", dto.version, dto.channel, dto.sha256)
}

pub fn verify_signature(public_key_hex: &str, dto: &UpdateManifestDto) -> Result<()> {
    let key_bytes = decode_hex(public_key_hex).ok_or_else(bad_signature)?;
    let key_array: [u8; 32] = key_bytes.as_slice().try_into().map_err(|_| bad_signature())?;
    let verifying = VerifyingKey::from_bytes(&key_array).map_err(|_| bad_signature())?;
    let sig_bytes = decode_hex(&dto.signature_hex).ok_or_else(bad_signature)?;
    let sig_array: [u8; 64] = sig_bytes.as_slice().try_into().map_err(|_| bad_signature())?;
    let signature = Signature::from_bytes(&sig_array);
    verifying
        .verify(canonical_string(dto).as_bytes(), &signature)
        .map_err(|_| bad_signature())
}

pub fn canary_eligible(device_id: &str, version: &str, rollout_percent: u32) -> bool {
    if rollout_percent == 0 {
        return false;
    }
    if rollout_percent >= 100 {
        return true;
    }
    let digest = blake3::hash(format!("{device_id}:{version}").as_bytes());
    let mut buf = [0u8; 8];
    buf.copy_from_slice(&digest.as_bytes()[..8]);
    (u64::from_le_bytes(buf) % 100) < rollout_percent as u64
}

/// Числовое сравнение версий по сегментам (отсутствующие = 0).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.trim()
            .trim_start_matches('v')
            .split('.')
            .map(|seg| {
                let digits: String = seg.chars().take_while(|c| c.is_ascii_digit()).collect();
                digits.parse().unwrap_or(0)
            })
            .collect()
    };
    let av = parse(a);
    let bv = parse(b);
    let len = av.len().max(bv.len());
    for i in 0..len {
        match av.get(i).copied().unwrap_or(0).cmp(&bv.get(i).copied().unwrap_or(0)) {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    Ordering::Equal
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct _Unused;

#[cfg(test)]
mod tests {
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
}
