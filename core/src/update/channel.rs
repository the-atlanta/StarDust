//! Подписанный канал обновлений: проверка подписи/хэша в приватном
//! staging, smoke, install с rollback. Legacy-режим честно Unsupported.
//!
//! Общая проверка манифеста живёт в `crates/update-sign` (её же использует
//! установщик), здесь — только адаптация ошибки к домену ядра.

pub use stardust_update_sign::{
    canary_eligible, compare_versions, canonical_string, UpdateChannel, UpdateManifestDto,
    UPDATE_PUBLIC_KEY_HEX,
};

use crate::error::{DomainError, ErrorKind, Result};

pub fn verify_signature(public_key_hex: &str, dto: &UpdateManifestDto) -> Result<()> {
    stardust_update_sign::verify_signature(public_key_hex, dto).map_err(|_| {
        DomainError::new(ErrorKind::IntegrityMismatch, "update.bad_signature", false)
    })
}

#[cfg(test)]
mod tests;
