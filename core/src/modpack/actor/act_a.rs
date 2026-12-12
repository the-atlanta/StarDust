use super::*;

impl GameDirActor {
    pub fn spawn(fs: Arc<dyn FileSystem>, paths: DataPaths) -> Self {
        Self {
            fs,
            paths,
            state: Arc::new(AsyncMutex::new(ActorState::default())),
            sync_deps: None,
        }
    }

    pub fn spawn_with_sync(fs: Arc<dyn FileSystem>, paths: DataPaths, deps: SyncDeps) -> Self {
        Self {
            fs,
            paths,
            state: Arc::new(AsyncMutex::new(ActorState::default())),
            sync_deps: Some(deps),
        }
    }

    pub(super) async fn load_persisted(&self, key: &InstanceKey) -> Result<Option<ModChoices>> {
        match self.fs.read(&self.paths.mod_choices(key)).await {
            Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|_| {
                DomainError::new(ErrorKind::CorruptState, "modpack.choices_corrupt", false)
            }),
            Err(err) if err.kind == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub(super) fn merge_defaults(persisted: Option<ModChoices>, manifest: Option<&Manifest>) -> ModChoices {
        let mut choices = persisted.unwrap_or_default();
        if let Some(manifest) = manifest {
            choices.enabled.retain(|mod_id, _| {
                manifest.files.iter().any(|f| &f.mod_id == mod_id)
            });
            for file in &manifest.files {
                choices.enabled.entry(file.mod_id.clone()).or_insert_with(|| {
                    file.platform_enabled_by_default.unwrap_or(file.enabled_by_default)
                });
            }
        }
        choices
    }

    pub(super) async fn persist_choices(&self, key: &InstanceKey, choices: &ModChoices) -> Result<()> {
        let bytes = serde_json::to_vec(choices).expect("ModChoices сериализуется");
        self.fs
            .write_atomic(&self.paths.mod_choices(key), &bytes, 0o600)
            .await
    }

    pub async fn get_choices(&self, key: &InstanceKey, manifest: &Manifest) -> Result<ModChoices> {
        validate_key(key)?;
        {
            let mut state = self.state.lock().await;
            state
                .manifests
                .insert(key.to_string(), manifest.clone());
        }
        let persisted = self.load_persisted(key).await?;
        Ok(Self::merge_defaults(persisted, Some(manifest)))
    }

    pub async fn set_enabled(
        &self,
        key: &InstanceKey,
        mod_id: String,
        enabled: bool,
    ) -> Result<ModChoices> {
        self.set_enabled_inner(key, mod_id, enabled, false).await
    }

    pub(super) async fn set_enabled_inner(
        &self,
        key: &InstanceKey,
        mod_id: String,
        enabled: bool,
        force: bool,
    ) -> Result<ModChoices> {
        validate_key(key)?;
        let mut guard = self.state.lock().await;
        let cached_manifest = guard.manifests.get(&key.to_string()).cloned();
        let persisted = self.load_persisted(key).await?;
        let known = match &cached_manifest {
            Some(manifest) => manifest.files.iter().any(|f| f.mod_id == mod_id),
            None => persisted
                .as_ref()
                .map(|c| c.enabled.contains_key(&mod_id))
                .unwrap_or(false),
        };
        if !known {
            return Err(DomainError::new(ErrorKind::NotFound, "modpack.unknown_mod", false));
        }
        let mut choices = Self::merge_defaults(persisted, cached_manifest.as_ref());
        if !force && guard.sync_active.contains(&key.to_string()) {
            // Синк активен: toggle в очередь, применится после синка
            // с перепланированием (generation вырастет при применении).
            guard
                .queued_toggles
                .push((key.clone(), mod_id, enabled));
            return Ok(choices);
        }
        choices.enabled.insert(mod_id, enabled);
        choices.generation += 1;
        self.persist_choices(key, &choices).await?;
        Ok(choices)
    }

    pub async fn choices_generation(&self, key: &InstanceKey) -> Result<u64> {
        validate_key(key)?;
        Ok(self.load_persisted(key).await?.map(|c| c.generation).unwrap_or(0))
    }

    pub async fn is_sync_active(&self, key: &InstanceKey) -> bool {
        self.state
            .lock()
            .await
            .sync_active
            .contains(&key.to_string())
    }

    pub(crate) async fn cancel_flag(&self, op_id: &str) -> Option<Arc<AtomicBool>> {
        self.state
            .lock()
            .await
            .cancels
            .get(op_id)
            .cloned()
    }

    pub async fn cancel_sync(&self, operation_id: &str) -> Result<()> {
        let flag = self.cancel_flag(operation_id).await;
        match flag {
            Some(flag) => {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
            None => {
                let known = match &self.sync_deps {
                    Some(deps) => deps.registry.snapshot(operation_id).is_some(),
                    None => false,
                };
                if known {
                    Ok(())
                } else {
                    Err(DomainError::new(
                        ErrorKind::NotFound,
                        "modpack.operation_not_found",
                        false,
                    ))
                }
            }
        }
    }

    pub(super) async fn drain_queued(&self, key: &InstanceKey) -> usize {
        let queued: Vec<(InstanceKey, String, bool)> = {
            let mut guard = self.state.lock().await;
            let mut mine = Vec::new();
            let mut rest = Vec::new();
            for item in guard.queued_toggles.drain(..) {
                if item.0 == *key {
                    mine.push(item)
                } else {
                    rest.push(item)
                }
            }
            guard.queued_toggles = rest;
            mine
        };
        let mut applied = 0;
        for (queued_key, mod_id, enabled) in queued {
            match self.set_enabled_inner(&queued_key, mod_id, enabled, true).await {
                Ok(_) => applied += 1,
                Err(err) => {
                    tracing::warn!(code = %err.code, "queued toggle не применён после синка");
                }
            }
        }
        applied
    }

    pub async fn select_profile(&self, key: &InstanceKey, profile_id: String) -> Result<()> {
        validate_key(key)?;
        let guard = self.state.lock().await;
        let known = guard
            .manifests
            .get(&key.to_string())
            .map(|manifest| {
                manifest
                    .profiles
                    .iter()
                    .any(|p| p.profile_id == profile_id)
            })
            .unwrap_or(false);
        if !known {
            return Err(DomainError::new(
                ErrorKind::NotFound,
                "modpack.unknown_profile",
                false,
            ));
        }
        drop(guard);
        let file = SelectedProfileFile { profile_id };
        let bytes = serde_json::to_vec(&file).expect("SelectedProfileFile сериализуется");
        self.fs
            .write_atomic(&self.paths.selected_profile(key), &bytes, 0o600)
            .await
    }

    pub async fn selected_profile(&self, key: &InstanceKey) -> Result<Option<String>> {
        validate_key(key)?;
        match self.fs.read(&self.paths.selected_profile(key)).await {
            Ok(bytes) => {
                let parsed: SelectedProfileFile = serde_json::from_slice(&bytes).map_err(|_| {
                    DomainError::new(ErrorKind::CorruptState, "modpack.profile_corrupt", false)
                })?;
                Ok(Some(parsed.profile_id))
            }
            Err(err) if err.kind == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Название и версия из jar на диске (включённого или отключённого).
    pub async fn jar_meta(&self, key: &InstanceKey, path: &str) -> Option<(String, String)> {
        self.jar_meta_full(key, path).await.map(|meta| (meta.name, meta.version))
    }

    /// Полные метаданные jar (с описанием) с диска инстанса.
    pub async fn jar_meta_full(
        &self,
        key: &InstanceKey,
        path: &str,
    ) -> Option<crate::modpack::jar_meta::JarMeta> {
        let base = self.paths.instance_dir(key);
        for form in [base.join(path), base.join(dis_path(path))] {
            if let Ok(bytes) = self.fs.read(&form).await {
                return crate::modpack::jar_meta::read_meta(&bytes);
            }
        }
        None
    }

    /// Фактический размер файла на диске (enabled- или disabled-форма).
    pub async fn disk_size(&self, key: &InstanceKey, path: &str) -> Option<u64> {
        let base = self.paths.instance_dir(key);
        for form in [base.join(path), base.join(dis_path(path))] {
            if let Ok(Some(meta)) = self.fs.metadata(&form).await {
                if !meta.is_dir {
                    return Some(meta.size);
                }
            }
        }
        None
    }

    pub async fn is_present(&self, key: &InstanceKey, path: &str) -> Result<bool> {
        let base = self.paths.instance_dir(key);
        let enabled_form = base.join(path);
        let dis_form = base.join(dis_path(path));
        Ok(self.fs.exists(&enabled_form).await || self.fs.exists(&dis_form).await)
    }

    /// Файлы shaderpacks//resourcepacks/ на диске инстанса (включая
    /// поставленные вручную/через Modrinth вне манифеста).
    /// Значок пака (`<путь>.icon.png`); пусто, если его нет.
    pub async fn pack_icon(&self, key: &InstanceKey, path: &str) -> Vec<u8> {
        let icon = self.paths.instance_dir(key).join(format!("{path}.icon.png"));
        self.fs.read(&icon).await.unwrap_or_default()
    }

    pub async fn list_pack_files_on_disk(&self, key: &InstanceKey) -> Vec<PackFileOnDisk> {
        let base = self.paths.instance_dir(key);
        let mut out = Vec::new();
        for dir in ["shaderpacks", "resourcepacks"] {
            let Ok(names) = self.fs.read_dir(&base.join(dir)).await else {
                continue;
            };
            for name in names {
                // Значки, настройки Iris и недокачанное — не паки.
                let lower = name.to_ascii_lowercase();
                if name.starts_with('.') || [".icon.png", ".txt", ".download-"].iter().any(|s| lower.ends_with(s)) {
                    continue;
                }
                let full = base.join(dir).join(&name);
                if let Ok(Some(meta)) = self.fs.metadata(&full).await {
                    if !meta.is_dir {
                        out.push(PackFileOnDisk {
                            kind: dir.to_string(),
                            path: format!("{dir}/{name}"),
                            size_bytes: meta.size,
                        });
                    }
                }
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }
}
