//! Выбор источника Java из настроек (`java_provider`): auto — прежний
//! порядок resolved (managed → system → download), конкретный вендор —
//! managed этого вендора (или его скачивание по каталогу), system —
//! только системные пути, custom — явный путь пользователя.
//! Microsoft/Zulu в каталоге пока нет (как и в `catalog()`) — честная
//! ошибка `java.vendor_not_available`, а не выдуманный URL.

use super::*;

fn invalid(code: &'static str) -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, code, false)
}

impl JavaResolver {
    pub async fn resolve_with_provider(
        &self,
        required_major: u32,
        provider: &str,
        custom_path: Option<&str>,
    ) -> Result<JavaRuntime> {
        match provider {
            "auto" | "" => self.resolve(required_major).await,
            "temurin" => self.resolve_vendor(JavaVendor::Temurin, required_major).await,
            "corretto" => self.resolve_vendor(JavaVendor::Corretto, required_major).await,
            "microsoft" | "zulu" => Err(invalid("java.vendor_not_available")),
            "system" => self.resolve_system(required_major).await,
            "custom" => self.resolve_custom(required_major, custom_path).await,
            _ => Err(invalid("java.bad_provider")),
        }
    }

    async fn resolve_vendor(&self, vendor: JavaVendor, major: u32) -> Result<JavaRuntime> {
        if let Some(runtime) = self.managed_runtime(vendor, major).await? {
            return Ok(runtime);
        }
        let entry = self
            .entries
            .iter()
            .find(|e| e.vendor == vendor && e.major == major)
            .cloned();
        match entry {
            Some(entry) => self.download_managed(&entry).await,
            None => Err(invalid("java.no_catalog_entry")),
        }
    }

    async fn resolve_system(&self, required_major: u32) -> Result<JavaRuntime> {
        for bin in &self.system_paths {
            if !self.fs.exists(bin).await {
                continue;
            }
            if let Some((major, version, vendor)) = self.probe(bin).await {
                if major == required_major {
                    return Ok(JavaRuntime {
                        vendor,
                        major,
                        version_string: version,
                        java_bin: bin.clone(),
                        source: JavaSource::System,
                        cve_warning: None,
                    });
                }
            }
        }
        Err(invalid("java.system_not_found"))
    }

    async fn resolve_custom(
        &self,
        required_major: u32,
        custom_path: Option<&str>,
    ) -> Result<JavaRuntime> {
        let raw = custom_path.map(str::trim).filter(|p| !p.is_empty())
            .ok_or_else(|| invalid("java.custom_path_missing"))?;
        let bin = PathBuf::from(raw);
        if !self.fs.exists(&bin).await {
            return Err(invalid("java.custom_not_found"));
        }
        let (major, version, vendor) = self
            .probe(&bin)
            .await
            .ok_or_else(|| invalid("java.custom_not_found"))?;
        if major != required_major {
            return Err(DomainError::new(ErrorKind::IntegrityMismatch, "java.major_mismatch", false));
        }
        Ok(JavaRuntime {
            vendor,
            major,
            version_string: version,
            java_bin: bin,
            source: JavaSource::Custom { label: raw.to_string() },
            cve_warning: None,
        })
    }
}
