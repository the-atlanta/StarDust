//! Манифест клиента: разбор и проверка подписи тем же кодом, что у ядра.

use stardust_update_sign::{verify_signature, UpdateManifestDto, UPDATE_PUBLIC_KEY_HEX};

use crate::{InstallError, Result};

/// Распарсить и проверить подписанный манифест. Чужой/битый манифест —
/// честный отказ до любой распаковки.
pub fn parse_and_verify(json: &[u8]) -> Result<UpdateManifestDto> {
    let dto: UpdateManifestDto = serde_json::from_slice(json)
        .map_err(|_| InstallError::new("installer.bad_manifest", "манифест не читается"))?;
    if dto.version.trim().is_empty() || dto.url.trim().is_empty() || dto.sha256.trim().is_empty() {
        return Err(InstallError::new(
            "installer.incomplete_manifest",
            "в манифесте нет версии, адреса или хэша",
        ));
    }
    verify_signature(UPDATE_PUBLIC_KEY_HEX, &dto).map_err(|_| {
        InstallError::new(
            "installer.bad_signature",
            "подпись манифеста не совпала — обновление отклонено",
        )
    })?;
    Ok(dto)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn signed_json(seed: u8) -> Vec<u8> {
        let mut dto = UpdateManifestDto {
            version: "0.2.0".to_string(),
            channel: "stable".to_string(),
            url: "https://star.mitsuki.cc/launcher/stable/client.zip".to_string(),
            sha256: "abc".to_string(),
            signature_hex: String::new(),
            min_protocol: "1".to_string(),
            rollout_percent: 100,
            mandatory: false,
        };
        let key = SigningKey::from_bytes(&[seed; 32]);
        let sig = key.sign(stardust_update_sign::canonical_string(&dto).as_bytes());
        dto.signature_hex = sig.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        serde_json::to_vec(&dto).unwrap()
    }

    #[test]
    fn accepts_only_signed_manifest() {
        let dto = parse_and_verify(&signed_json(7)).expect("подписанный манифест");
        assert_eq!(dto.version, "0.2.0");
    }

    #[test]
    fn rejects_foreign_signature_and_garbage() {
        let err = parse_and_verify(&signed_json(9)).unwrap_err();
        assert_eq!(err.code, "installer.bad_signature");
        let err = parse_and_verify(b"{oops").unwrap_err();
        assert_eq!(err.code, "installer.bad_manifest");
    }
}
