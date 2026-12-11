use super::*;
use super::search::{extract_tar_gz_bytes, extract_zip_bytes, find_java_bin, remove_recursive, system_search_paths};

impl JavaResolver {
    pub fn new(
        fs: Arc<dyn FileSystem>,
        downloader: Arc<Downloader>,
        paths: DataPaths,
        runner: Arc<dyn ProcessRunner>,
    ) -> Self {
        let (os, arch) = current_os_arch();
        Self::with_catalog_entries(
            fs,
            downloader,
            paths,
            runner,
            catalog(os, arch),
            system_search_paths(),
        )
    }

    pub fn with_catalog_entries(
        fs: Arc<dyn FileSystem>,
        downloader: Arc<Downloader>,
        paths: DataPaths,
        runner: Arc<dyn ProcessRunner>,
        entries: Vec<JavaCatalogEntry>,
        system_paths: Vec<PathBuf>,
    ) -> Self {
        Self { fs, downloader, paths, runner, entries, system_paths }
    }

    pub(super) async fn probe(&self, java_bin: &Path) -> Option<(u32, String, String)> {
        let spec = SpawnSpec {
            output: None,
            argv: vec![java_bin.to_string_lossy().into_owned(), "--version".to_string()],
            env: Vec::new(),
            cwd: PathBuf::from("/"),
        };
        let captured = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            self.runner.capture(spec),
        )
        .await
        .ok()?
        .ok()?;
        if captured.0.code != Some(0) {
            return None;
        }
        parse_version_text_with_vendor(&captured.1)
    }

    fn cve_warning(&self, vendor: JavaVendor, major: u32, version: &str) -> Option<String> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.vendor == vendor && e.major == major)?;
        if entry
            .known_bad_versions
            .iter()
            .any(|bad| version == bad || version.starts_with(bad.as_str()))
        {
            Some(format!("known vulnerable java version: {version}"))
        } else {
            None
        }
    }

    pub(super) async fn managed_runtime(&self, vendor: JavaVendor, major: u32) -> Result<Option<JavaRuntime>> {
        // New layout first, then the legacy launcher's runtime layout.
        let bin = java_bin_in(&self.paths.java_runtime_dir(vendor.dir_name(), major));
        let bin = if self.fs.exists(&bin).await {
            bin
        } else {
            java_bin_in(&self.paths.legacy_java_runtime_dir(vendor.dir_name(), major))
        };
        if !self.fs.exists(&bin).await {
            return Ok(None);
        }
        let Some((actual_major, version, _vendor_hint)) = self.probe(&bin).await else {
            return Ok(None);
        };
        if actual_major != major {
            return Ok(None);
        }
        Ok(Some(JavaRuntime {
            vendor: vendor.dir_name().to_string(),
            major,
            version_string: version.clone(),
            java_bin: bin,
            source: JavaSource::Managed,
            cve_warning: self.cve_warning(vendor, major, &version),
        }))
    }

    pub(super) async fn download_managed(&self, entry: &JavaCatalogEntry) -> Result<JavaRuntime> {
        let dest_dir = self
            .paths
            .java_runtime_dir(entry.vendor.dir_name(), entry.major);
        let staging_dir = dest_dir.with_extension("staging");
        let archive_path = dest_dir.with_extension("archive-download");
        if let Some(parent) = archive_path.parent() {
            let _ = self.fs.create_private_dir(parent).await;
        }
        let valid_entry = self
            .downloader
            .download(
                DownloadSpec {
                    url: entry.download_url.clone(),
                    dest_path: archive_path.clone(),
                    expected: ExpectedHash::Sha256(entry.sha256.clone()),
                    max_bytes: JAVA_DOWNLOAD_MAX_BYTES,
                },
                DownloadPriority::Launch,
                &|_| {},
            )
            .await?;
        let _ = valid_entry;
        let bytes = self.fs.read(&archive_path).await?;
        let is_tar_gz = bytes.starts_with(&[0x1f, 0x8b]);
        if self.fs.exists(&staging_dir).await {
            remove_recursive(&*self.fs, &staging_dir).await?;
        }
        let _ = self.fs.create_private_dir(&staging_dir).await;
        let extract_result = if is_tar_gz {
            extract_tar_gz_bytes(&*self.fs, &bytes, &staging_dir).await
        } else {
            extract_zip_bytes(&*self.fs, &bytes, &staging_dir).await
        };
        let _ = self.fs.remove(&archive_path).await;
        extract_result?;
        let Some(staged_bin) = find_java_bin(&*self.fs, &staging_dir, 5).await? else {
            remove_recursive(&*self.fs, &staging_dir).await?;
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "java.extract_no_java_bin",
                false,
            ));
        };
        // java_home = родитель bin/
        let java_home = staged_bin
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| staging_dir.clone());
        if self.fs.exists(&dest_dir).await {
            remove_recursive(&*self.fs, &dest_dir).await?;
        }
        if let Some(parent) = dest_dir.parent() {
            let _ = self.fs.create_private_dir(parent).await;
        }
        self.fs.rename(&java_home, &dest_dir).await?;
        let _ = remove_recursive(&*self.fs, &staging_dir).await;
        let bin = java_bin_in(&dest_dir);
        let (actual_major, version, _vendor_hint) = self.probe(&bin).await.ok_or_else(|| {
            DomainError::new(ErrorKind::IntegrityMismatch, "java.probe_failed", false)
        })?;
        if actual_major != entry.major {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "java.major_mismatch",
                false,
            ));
        }
        Ok(JavaRuntime {
            vendor: entry.vendor.dir_name().to_string(),
            major: entry.major,
            version_string: version.clone(),
            java_bin: bin,
            source: JavaSource::Managed,
            cve_warning: self.cve_warning(entry.vendor, entry.major, &version),
        })
    }

    pub async fn resolve(&self, required_major: u32) -> Result<JavaRuntime> {
        for vendor in MANAGED_VENDORS {
            if let Some(runtime) = self.managed_runtime(vendor, required_major).await? {
                return Ok(runtime);
            }
        }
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
        let entry = self
            .entries
            .iter()
            .find(|e| e.major == required_major && MANAGED_VENDORS.contains(&e.vendor))
            .cloned();
        match entry {
            Some(entry) => self.download_managed(&entry).await,
            None => Err(DomainError::new(
                ErrorKind::InvalidInput,
                "java.no_catalog_entry",
                false,
            )),
        }
    }

    pub async fn list_runtimes(&self) -> Result<Vec<JavaRuntime>> {
        let mut out: Vec<JavaRuntime> = Vec::new();
        let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
        for vendor in MANAGED_VENDORS {
            for major in [8u32, 17, 21, 25] {
                if let Some(runtime) = self.managed_runtime(vendor, major).await? {
                    if seen.insert(runtime.java_bin.clone()) {
                        out.push(runtime);
                    }
                }
            }
        }
        for bin in &self.system_paths {
            if seen.contains(bin) || !self.fs.exists(bin).await {
                continue;
            }
            if let Some((major, version, vendor)) = self.probe(bin).await {
                seen.insert(bin.clone());
                out.push(JavaRuntime {
                    vendor,
                    major,
                    version_string: version,
                    java_bin: bin.clone(),
                    source: JavaSource::System,
                    cve_warning: None,
                });
            }
        }
        Ok(out)
    }
}
