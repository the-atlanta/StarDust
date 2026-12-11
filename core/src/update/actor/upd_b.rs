use super::*;

impl UpdateActor {
    pub(super) async fn run_update(&self, op_id: String) {
        let deps = &self.deps;
        let registry = &deps.registry;
        self.set_state(UpdateState::Checking, registry, &op_id, "update.checking", 0.1).await;
        let dto = match self.eligible_dto().await {
            Ok(Some(dto)) => dto,
            Ok(None) => {
                // Нет доступного обновления: операция завершается успешно в idle.
                registry.set_phase(&op_id, "update.checking", 1.0);
                registry.finish(&op_id, "succeeded", None);
                let mut guard = self.inner.lock().await;
                guard.state = UpdateState::Idle;
                guard.active_op = None;
                return;
            }
            Err(err) => {
                self.finish_failed(&op_id, err).await;
                return;
            }
        };
        self.inner.lock().await.pending_dto = Some(dto.clone());

        // Downloading в приватный staging.
        self.set_state(UpdateState::Downloading, registry, &op_id, "update.downloading", 0.3).await;
        let staging = match SecureStagingDir::create(deps.fs.clone(), &deps.paths.updates_dir(), &deps.idgen).await {
            Ok(s) => s,
            Err(err) => {
                self.finish_failed(&op_id, err).await;
                return;
            }
        };
        let archive_path = match staging.create_file(&deps.fs, "stardust-core.archive", 0o600).await {
            Ok(p) => p,
            Err(err) => {
                self.finish_failed(&op_id, err).await;
                return;
            }
        };
        let download_hosts = {
            let mut hosts = Vec::new();
            if let Ok(parsed) = url::Url::parse(&dto.url) {
                if let Some(host) = parsed.host_str() {
                    hosts.push(host.to_string());
                }
            }
            hosts
        };
        let downloader = Downloader::new(
            deps.backend.with_extra_hosts(&download_hosts),
            deps.fs.clone(),
            deps.clock.clone(),
            deps.idgen.clone(),
            deps.pool.clone(),
        );
        if let Err(err) = downloader
            .download(
                DownloadSpec {
                    url: dto.url.clone(),
                    dest_path: archive_path.clone(),
                    expected: ExpectedHash::Sha256(dto.sha256.clone()),
                    max_bytes: MAX_UPDATE_BYTES,
                },
                DownloadPriority::Background,
                &|_| {},
            )
            .await
        {
            self.finish_failed(&op_id, err).await;
            return;
        }

        // Verifying по открытому файлу внутри staging.
        self.set_state(UpdateState::Verifying, registry, &op_id, "update.verifying", 0.55).await;
        if let Err(err) = staging.verify_opened(&deps.fs, &archive_path, &dto.sha256).await {
            self.finish_failed(&op_id, err).await;
            return;
        }

        #[cfg(test)]
        if self.inner.lock().await.fail_before_install {
            self.finish_failed(
                &op_id,
                DomainError::new(ErrorKind::Unspecified, "test.kill_before_install", false),
            )
            .await;
            return;
        }

        // StagingInstall: распаковать и smoke staged-бинаря.
        self.set_state(UpdateState::StagingInstall, registry, &op_id, "update.staging_install", 0.7).await;
        let new_dir = staging.path.join("new");
        let _ = deps.fs.create_private_dir(&new_dir).await;
        let staged_binary = match self.extract_and_find(&staging, &archive_path, &new_dir).await {
            Ok(path) => path,
            Err(err) => {
                self.finish_failed(&op_id, err).await;
                return;
            }
        };
        let smoke = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            deps.runner.capture(SpawnSpec {
            output: None,
                argv: vec![
                    staged_binary.to_string_lossy().into_owned(),
                    "--version".to_string(),
                ],
                env: Vec::new(),
                cwd: new_dir.clone(),
            }),
        )
        .await;
        match smoke {
            Ok(Ok((status, _out))) if status.code == Some(0) => {}
            _ => {
                self.finish_failed(
                    &op_id,
                    DomainError::new(ErrorKind::Unspecified, "update.smoke_failed", false),
                    )
                    .await;
                return;
            }
        }

        // Installing: .prev с записанным sha256, затем атомарная замена.
        self.set_state(UpdateState::Installing, registry, &op_id, "update.installing", 0.85).await;
        if let Err(err) = self.install_binary(&staged_binary).await {
            self.finish_failed(&op_id, err).await;
            return;
        }
        let _ = remove_recursive(&*deps.fs, &staging.path).await;

        self.set_state(UpdateState::Restarting, registry, &op_id, "update.restarting", 1.0).await;
        {
            let mut guard = self.inner.lock().await;
            guard.restart_requested = true;
            guard.active_op = None;
            guard.state = UpdateState::Restarting;
        }
        registry.finish(&op_id, "succeeded", None);
        tracing::warn!(
            "update installed (version {}): требуется рестарт ядра супервизором, сам процесс не завершаем в срезе 6",
            dto.version
        );
    }

    async fn extract_and_find(
        &self,
        staging: &SecureStagingDir,
        archive_path: &Path,
        new_dir: &Path,
    ) -> Result<PathBuf> {
        let bytes = self.deps.fs.read(archive_path).await?;
        if bytes.starts_with(&[0x1f, 0x8b]) {
            extract_tar_gz_bytes(&*self.deps.fs, &bytes, new_dir).await?;
        } else {
            extract_zip_bytes(&*self.deps.fs, &bytes, new_dir).await?;
        }
        fn find_binary<'a>(
            fs: &'a dyn FileSystem,
            dir: &'a Path,
            depth: usize,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<PathBuf>>> + Send + 'a>> {
            Box::pin(async move {
                if depth == 0 {
                    return Ok(None);
                }
                let names = match fs.read_dir(dir).await {
                    Ok(n) => n,
                    Err(_) => return Ok(None),
                };
                for name in &names {
                    if name == "stardust-core" || name == "stardust-core.exe" {
                        return Ok(Some(dir.join(name)));
                    }
                }
                for name in &names {
                    let child = dir.join(name);
                    if let Ok(Some(meta)) = fs.metadata(&child).await {
                        if meta.is_dir {
                            if let Some(found) = find_binary(fs, &child, depth - 1).await? {
                                return Ok(Some(found));
                            }
                        }
                    }
                }
                Ok(None)
            })
        }
        let _ = staging;
        find_binary(&*self.deps.fs, new_dir, 4)
            .await?
            .ok_or_else(|| DomainError::new(ErrorKind::IntegrityMismatch, "update.no_binary_in_archive", false))
    }

    async fn install_binary(&self, staged_binary: &Path) -> Result<()> {
        let deps = &self.deps;
        let new_bytes = deps.fs.read(staged_binary).await?;
        if deps.fs.exists(&deps.binary_path).await {
            let current = deps.fs.read(&deps.binary_path).await?;
            let current_sha: String = {
                use sha2::{Digest as _, Sha256};
                Sha256::digest(&current).iter().map(|b| format!("{b:02x}")).collect()
            };
            deps.fs.write_atomic(&self.prev_path(), &current, 0o755).await?;
            deps.fs
                .write_atomic(&self.prev_sha_path(), current_sha.as_bytes(), 0o600)
                .await?;
        }
        if let Some(parent) = deps.binary_path.parent() {
            let _ = deps.fs.create_private_dir(parent).await;
        }
        deps.fs.write_atomic(&deps.binary_path, &new_bytes, 0o755).await
    }

    pub async fn rollback(&self) -> Result<()> {
        if self.inner.lock().await.active_op.is_some() {
            return Err(DomainError::new(ErrorKind::Busy, "update.busy", true));
        }
        let prev_path = self.prev_path();
        if !self.deps.fs.exists(&prev_path).await {
            return Err(DomainError::new(ErrorKind::NotFound, "update.no_previous", false));
        }
        let recorded = String::from_utf8_lossy(
            &self
                .deps
                .fs
                .read(&self.prev_sha_path())
                .await
                .map_err(|_| DomainError::new(ErrorKind::CorruptState, "update.prev_sha_missing", false))?,
        )
        .trim()
        .to_string();
        let prev_bytes = self.deps.fs.read(&prev_path).await?;
        let actual: String = {
            use sha2::{Digest as _, Sha256};
            Sha256::digest(&prev_bytes).iter().map(|b| format!("{b:02x}")).collect()
        };
        if actual != recorded {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "update.prev_corrupt",
                false,
            ));
        }
        self.deps.fs.write_atomic(&self.deps.binary_path, &prev_bytes, 0o755).await?;
        self.inner.lock().await.state = UpdateState::RolledBack;
        Ok(())
    }

    /// Sweep старых staging-каталогов (вызывается при старте ядра и после kill посреди установки).
    pub async fn sweep_staging(&self) -> Result<()> {
        let updates_dir = self.deps.paths.updates_dir();
        let names = match self.deps.fs.read_dir(&updates_dir).await {
            Ok(names) => names,
            Err(err) if err.kind == ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(err),
        };
        for name in names {
            if name.starts_with("staging-") {
                remove_recursive(&*self.deps.fs, &updates_dir.join(name)).await?;
            }
        }
        Ok(())
    }
}
