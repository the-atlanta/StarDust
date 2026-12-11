use super::*;

impl GameDirActor {
    pub(super) async fn cleanup_sync(&self, key: &InstanceKey, op_id: &str) {
        let mut guard = self.state.lock().await;
        guard.sync_active.remove(&key.to_string());
        guard.cancels.remove(op_id);
    }

    /// Сканирует инстанс: индекс (build_index_view), present-множество и
    /// внешние файлы в `mods/` (не из манифеста/индекса/managed).
    pub(super) async fn scan_instance(
        &self,
        deps: &SyncDeps,
        key: &InstanceKey,
        manifest: &Manifest,
    ) -> Result<(IndexView, BTreeSet<String>, Vec<String>)> {
        let base = self.paths.instance_dir(key);
        let ik = key.to_string();
        let mut candidates: BTreeSet<String> = BTreeSet::new();
        for file in &manifest.files {
            candidates.insert(file.path.clone());
            candidates.insert(dis_path(&file.path));
        }
        for entry in deps.sha_index.entries(&ik).await? {
            candidates.insert(entry.path.clone());
        }
        let managed = load_managed(&*self.fs, &self.paths.managed_files(key)).await?;
        for path in managed.keys() {
            candidates.insert(path.clone());
        }
        let index = build_index_view(&deps.sha_index, &*self.fs, &base, &ik, &candidates).await?;
        let mut present = BTreeSet::new();
        for candidate in &candidates {
            if self.fs.exists(&base.join(candidate)).await {
                present.insert(candidate.clone());
            }
        }
        let mut externals = Vec::new();
        if let Ok(names) = self.fs.read_dir(&base.join("mods")).await {
            for name in names {
                let rel = format!("mods/{name}");
                let full = base.join(&rel);
                match self.fs.metadata(&full).await {
                    // Только jar — моды; `.DS_Store` и `.dis` игра не грузит.
                    Ok(Some(meta)) if !meta.is_dir && name.ends_with(".jar") => {}
                    _ => continue,
                }
                if manifest.files.iter().any(|f| f.path == rel)
                    || index.contains_key(&rel)
                    || managed.contains_key(&rel)
                {
                    continue;
                }
                externals.push(rel);
            }
        }
        externals.sort();
        Ok((index, present, externals))
    }

    pub(super) async fn plan_actions_for(
        &self,
        deps: &SyncDeps,
        key: &InstanceKey,
        manifest: &Manifest,
    ) -> Result<(Manifest, Vec<PlanAction>, ModChoices, BTreeSet<String>)> {
        let selected = self.selected_profile(key).await?;
        let filtered = filter_manifest_for_profile(manifest, selected.as_deref());
        let choices = self.get_choices(key, manifest).await?;
        let (index, present, externals) = self.scan_instance(deps, key, &filtered).await?;
        let mut actions = plan(&filtered, &choices, &index, &present, true)?;
        actions.extend(crate::modpack::planner::resolve_conflicts(&filtered, &choices));
        // Маркер пересчитывается каждым синком: удалённый мод не должен
        // блокировать запуск вечно.
        let marker = self.paths.instance_dir(key).join("external-blocked.json");
        if self.fs.exists(&marker).await {
            self.fs.remove(&marker).await?;
        }
        for external in externals {
            // Удаление и отчёт — только при запуске (launch::external).
            let policy = ExternalModPolicy::AuditOnly;
            actions.push(PlanAction::AuditExternal { path: external, policy });
        }
        Ok((filtered, actions, choices, present))
    }

    pub async fn sync_now(&self, key: InstanceKey, channel: String) -> Result<String> {
        validate_key(&key)?;
        let deps = self.sync_deps.clone().ok_or_else(|| {
            DomainError::new(ErrorKind::Unspecified, "modpack.sync_unconfigured", false)
        })?;
        let op_id = deps.registry.register("sync");
        {
            let mut guard = self.state.lock().await;
            if guard.sync_active.contains(&key.to_string()) {
                return Err(DomainError::new(ErrorKind::Busy, "sync.already_running", true));
            }
            guard.sync_active.insert(key.to_string());
            guard
                .cancels
                .insert(op_id.clone(), Arc::new(AtomicBool::new(false)));
        }
        let actor = self.clone();
        let op_for_task = op_id.clone();
        tokio::spawn(async move {
            run_sync(actor, deps, op_for_task, key, channel).await;
        });
        Ok(op_id)
    }

    pub(super) async fn sweep_temps(&self, key: &InstanceKey, manifest: Option<&Manifest>) {
        let base = self.paths.instance_dir(key);
        let mut dirs: BTreeSet<std::path::PathBuf> = BTreeSet::new();
        dirs.insert(base.clone());
        dirs.insert(base.join("mods"));
        if let Some(manifest) = manifest {
            for file in &manifest.files {
                if let Some(parent) = std::path::Path::new(&file.path).parent() {
                    if !parent.as_os_str().is_empty() {
                        dirs.insert(base.join(parent));
                    }
                }
            }
        }
        for dir in dirs {
            if let Ok(names) = self.fs.read_dir(&dir).await {
                for name in names {
                    if name.contains(".download-") {
                        let _ = self.fs.remove(&dir.join(name)).await;
                    }
                }
            }
        }
    }

    /// Replay незакоммиченных журналов: перепланирование от фактического
    /// диска, sweep старых `*.download-*`, без дублей закачек применённого.
    pub async fn replay_on_start(&self) -> Result<()> {
        let deps = match &self.sync_deps {
            Some(deps) => deps.clone(),
            None => return Ok(()),
        };
        let journals = SyncJournal::list_open(&deps.journal_store).await?;
        let mut first_err: Option<DomainError> = None;
        for record in journals {
            let Some(key) = parse_instance_key_string(&record.instance_key) else {
                continue;
            };
            let journal =
                SyncJournal::new(deps.journal_store.clone(), &key, &record.operation_id);
            if record.state == "committed" {
                let _ = journal.clear().await;
                continue;
            }
            let cached = deps.fetcher.state(&key).await.ok().flatten();
            let Some(info) = cached else {
                tracing::warn!(
                    instance = %record.instance_key,
                    "replay: нет кэша манифеста, журнал оставлен"
                );
                continue;
            };
            self.sweep_temps(&key, Some(&info.manifest)).await;
            let executor = SyncExecutor::new(
                extended_downloader(&deps, self.fs.clone(), &info.manifest),
                self.fs.clone(),
                self.paths.clone(),
                deps.sha_index.clone(),
                self.clone(),
                deps.clock.clone(),
                deps.logs.clone(),
                deps.registry.clone(),
            );
            let step = async {
                let (filtered, actions, _choices, _present) =
                    self.plan_actions_for(&deps, &key, &info.manifest).await?;
                executor.apply(&key, &filtered, &actions, &journal).await
            }
            .await;
            if let Err(err) = step {
                tracing::warn!(code = %err.code, instance = %record.instance_key, "replay: apply не удался");
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
        match first_err {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }
}
