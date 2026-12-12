use super::*;

impl SyncExecutor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        downloader: Arc<Downloader>,
        fs: Arc<dyn FileSystem>,
        paths: DataPaths,
        sha_index: Arc<ShaIndexStore>,
        actor: GameDirActor,
        clock: Arc<dyn Clock>,
        logs: Option<Arc<LogHub>>,
        registry: Arc<OperationRegistry>,
    ) -> Self {
        Self { downloader, fs, paths, sha_index, actor, clock, logs, registry }
    }

    pub(super) fn log(&self, level: LogLevelDomain, message: String) {
        if let Some(hub) = &self.logs {
            hub.record(LogRecordInput {
                level,
                source: LogSourceDomain::Core,
                target: "stardust::sync".to_string(),
                message,
                operation_id: None,
                instance_key: None,
                session_id: None,
            });
        }
    }

    pub(crate) fn expected_hash(blake3: &Option<String>, sha1: &Option<String>) -> Result<ExpectedHash> {
        match (blake3, sha1) {
            (Some(b), Some(s)) => Ok(ExpectedHash::Blake3AndSha1 { blake3: b.clone(), sha1: s.clone() }),
            (Some(b), None) => Ok(ExpectedHash::Blake3(b.clone())),
            (None, Some(s)) => Ok(ExpectedHash::Sha1(s.clone())),
            (None, None) => Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "download.no_expected_hash",
                false,
            )),
        }
    }

    pub(super) async fn current_hashes(
        &self,
        instance_key: &str,
        rel_path: &str,
        full: &Path,
    ) -> Result<Option<(Option<String>, Option<String>)>> {
        let Some(meta) = self.fs.metadata(full).await? else {
            return Ok(None);
        };
        if let Some(entry) = self.sha_index.lookup(instance_key, rel_path).await? {
            if entry.size == meta.size && entry.mtime_ms == meta.mtime_ms {
                return Ok(Some((entry.blake3, entry.sha1)));
            }
        }
        let bytes = self.fs.read(full).await?;
        let blake3 = blake3::hash(&bytes).to_hex().to_string();
        let digest = Sha1::digest(&bytes);
        let sha1: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        Ok(Some((Some(blake3), Some(sha1))))
    }

    pub(super) async fn rename_entry(
        &self,
        instance_key: &InstanceKey,
        base: &Path,
        from: &str,
        to: &str,
        managed: &mut ManagedMap,
    ) -> Result<()> {
        let ik = instance_key.to_string();
        let indexed = self.sha_index.lookup(&ik, from).await?;
        self.fs.rename(&base.join(from), &base.join(to)).await?;
        if let Some(entry) = indexed {
            self.sha_index.remove(&ik, from).await?;
            self.sha_index
                .record(
                    &ik,
                    &ShaIndexEntry {
                        path: to.to_string(),
                        ..entry
                    },
                )
                .await?;
        }
        match managed.remove(from) {
            Some(mut entry) => {
                entry.applied_at_ms = self.clock.now_ms();
                managed.insert(to.to_string(), entry);
            }
            None => {
                // Файл был на диске, но не в managed (сид/старый инстанс):
                // после переименования он обязан попасть в реестр по sha-индексу.
                if let Some(entry) = self.sha_index.lookup(&ik, to).await? {
                    managed.insert(
                        to.to_string(),
                        ManagedEntry {
                            blake3: entry.blake3,
                            sha1: entry.sha1,
                            size: entry.size,
                            applied_at_ms: self.clock.now_ms(),
                        },
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) async fn audit_external(
        &self,
        instance_key: &InstanceKey,
        base: &Path,
        path: &str,
        policy: ExternalModPolicy,
        report: &mut SyncReport,
    ) -> Result<()> {
        let dest = base.join(path);
        match policy {
            ExternalModPolicy::AuditOnly => {
                self.log(
                    LogLevelDomain::Info,
                    format!("external mod audited (audit_only): {path}"),
                );
                report.audited_external.push(path.to_string());
            }
            ExternalModPolicy::Block => {
                let marker = base.join("external-blocked.json");
                let mut blocked: BlockedFile = match self.fs.read(&marker).await {
                    Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
                    Err(_) => BlockedFile::default(),
                };
                if !blocked.blocked.iter().any(|p| p == path) {
                    blocked.blocked.push(path.to_string());
                }
                let bytes = serde_json::to_vec(&blocked).expect("BlockedFile сериализуется");
                self.fs.write_atomic(&marker, &bytes, 0o600).await?;
                self.log(
                    LogLevelDomain::Warn,
                    format!("external mod blocked: {path}"),
                );
                let _ = instance_key;
                report.audited_external.push(path.to_string());
            }
            ExternalModPolicy::Purge => {
                let valid = validate_manifest_path(path).is_ok() && path.starts_with("mods/");
                if !valid {
                    self.log(
                        LogLevelDomain::Warn,
                        format!("external purge refused outside mods/: {path}"),
                    );
                    return Ok(());
                }
                match self.fs.metadata(&dest).await? {
                    Some(meta) if !meta.is_dir => {
                        self.fs.remove(&dest).await?;
                        self.log(
                            LogLevelDomain::Warn,
                            format!("external mod purged: {path}"),
                        );
                        report.audited_external.push(path.to_string());
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Фоновая предзагрузка отключённого optional-мода в `.dis`-форму.
    pub async fn preload_one(
        &self,
        instance_key: &InstanceKey,
        manifest: &Manifest,
        file: &ManifestFile,
        dis_path: &str,
    ) -> Result<crate::downloader::DownloadOutcome> {
        let base = self.paths.instance_dir(instance_key);
        let dest = base.join(dis_path);
        if let Some(parent) = dest.parent() {
            let _ = self.fs.create_private_dir(parent).await;
        }
        let max_bytes = if file.size > 0 { file.size } else { MAX_DOWNLOAD_BYTES };
        let spec = DownloadSpec {
            url: download_url(manifest, file),
            dest_path: dest.clone(),
            expected: Self::expected_hash(&file.blake3, &file.sha1)?,
            max_bytes,
        };
        let outcome = self
            .downloader
            .download(spec, DownloadPriority::Background, &|_| {})
            .await?;
        let ik = instance_key.to_string();
        let mtime = self
            .fs
            .metadata(&dest)
            .await
            .ok()
            .flatten()
            .map(|m| m.mtime_ms)
            .unwrap_or_else(|| self.clock.now_ms());
        self.sha_index
            .record(
                &ik,
                &ShaIndexEntry {
                    path: dis_path.to_string(),
                    size: outcome.bytes_written,
                    mtime_ms: mtime,
                    blake3: outcome.blake3.clone(),
                    sha1: outcome.sha1.clone(),
                },
            )
            .await?;
        let managed_path = self.paths.managed_files(instance_key);
        let mut managed = load_managed(&*self.fs, &managed_path).await?;
        managed.insert(
            dis_path.to_string(),
            ManagedEntry {
                blake3: outcome.blake3.clone(),
                sha1: outcome.sha1.clone(),
                size: outcome.bytes_written,
                applied_at_ms: self.clock.now_ms(),
            },
        );
        save_managed(&*self.fs, &managed_path, &managed).await?;
        Ok(outcome)
    }
}
