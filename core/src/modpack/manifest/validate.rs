use super::*;

fn invalid_path() -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, "manifest.invalid_path", false)
}

/// Валидация пути файла сборки: запрещены пустой, абсолютный (ведущий
/// `/`/`\` или `X:`), сегменты `..`, ведущий сегмент `.`, пустые сегменты,
/// NUL и обратный слеш. Нормализация не выполняется — только отказ.
pub fn validate_manifest_path(path: &str) -> Result<()> {
    if path.is_empty() || path.contains('\0') || path.contains('\\') {
        return Err(invalid_path());
    }
    let bytes = path.as_bytes();
    if bytes[0] == b'/' || bytes[0] == b'\\' {
        return Err(invalid_path());
    }
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(invalid_path());
    }
    for (index, segment) in path.split('/').enumerate() {
        if segment.is_empty() || segment == ".." {
            return Err(invalid_path());
        }
        if index == 0 && segment == "." {
            return Err(invalid_path());
        }
    }
    Ok(())
}

pub(super) fn check_file_hashes(manifest: &Manifest) -> Result<()> {
    for file in &manifest.files {
        let blake3 = file.blake3.as_deref().filter(|s| !s.is_empty());
        let sha1 = file.sha1.as_deref().filter(|s| !s.is_empty());
        if blake3.is_none() && sha1.is_none() {
            return Err(DomainError::new(
                ErrorKind::InvalidInput,
                "manifest.missing_hash",
                false,
            ));
        }
    }
    Ok(())
}

pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest> {
    let mut manifest: Manifest = serde_json::from_slice(bytes).map_err(|_| {
        DomainError::new(ErrorKind::InvalidInput, "manifest.parse", false)
    })?;
    for file in &mut manifest.files {
        if file.blake3.as_deref() == Some("") {
            file.blake3 = None;
        }
        if file.sha1.as_deref() == Some("") {
            file.sha1 = None;
        }
    }
    check_file_hashes(&manifest)?;
    Ok(manifest)
}

// ---------- Legacy-схема Admin API (old_source/crates/protocol) ----------

pub(super) fn default_true() -> bool {
    true
}

