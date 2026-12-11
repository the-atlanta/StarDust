use super::*;

impl SyncExecutor {
    pub async fn apply(
        &self,
        instance_key: &InstanceKey,
        manifest: &Manifest,
        actions: &[PlanAction],
        journal: &SyncJournal,
    ) -> Result<SyncReport> {
        let op_id = journal.operation_id().to_string();
        let _ik = instance_key.to_string();
        let base = self.paths.instance_dir(instance_key);
        let start_generation = self.actor.choices_generation(instance_key).await?;
        let plan_bytes = serde_json::to_vec(actions).expect("actions сериализуются");
        let plan_hash = blake3::hash(&plan_bytes).to_hex().to_string();
        journal.write_state("intent", start_generation, &plan_hash).await?;

        let mut managed = load_managed(&*self.fs, &self.paths.managed_files(instance_key)).await?;
        self.fs.create_private_dir(&base).await?;

        let token = self.actor.cancel_flag(&op_id).await.map(CancelToken::from_flag);
        let total_bytes: u64 = actions
            .iter()
            .map(|a| match a {
                PlanAction::Download { size, .. } => *size,
                _ => 0,
            })
            .sum();
        let downloaded_bytes = Arc::new(AtomicU64::new(0));
        let mut report = SyncReport::default();

        for (index, action) in actions.iter().enumerate() {
            let cur_generation = match self.actor.choices_generation(instance_key).await {
                Ok(g) => g,
                Err(err) => {
                    let _ = save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await;
                    return Err(err);
                }
            };
            if cur_generation != start_generation {
                let _ = save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await;
                return Err(DomainError::new(
                    ErrorKind::Conflict,
                    "sync.generation_changed",
                    false,
                ));
            }
            if token.as_ref().map(|t| t.is_cancelled()).unwrap_or(false) {
                let _ = save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await;
                return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
            }
            let step = self
                .execute_action(
                    instance_key,
                    manifest,
                    action,
                    &base,
                    &mut managed,
                    &mut report,
                    token.clone(),
                    total_bytes,
                    downloaded_bytes.clone(),
                    index,
                    actions.len(),
                    &op_id,
                )
                .await;
            if let Err(err) = step {
                let _ = save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await;
                return Err(err);
            }
        }

        self.registry.set_phase(&op_id, "sync.verifying", 0.95);
        save_managed(&*self.fs, &self.paths.managed_files(instance_key), &managed).await?;
        journal.write_state("applied", start_generation, &plan_hash).await?;
        journal.write_state("committed", start_generation, &plan_hash).await?;
        journal.clear().await?;
        Ok(report)
    }

    #[allow(clippy::too_many_arguments)]
    async fn execute_action(
        &self,
        instance_key: &InstanceKey,
        manifest: &Manifest,
        action: &PlanAction,
        base: &Path,
        managed: &mut ManagedMap,
        report: &mut SyncReport,
        token: Option<CancelToken>,
        total_bytes: u64,
        downloaded_bytes: Arc<AtomicU64>,
        action_index: usize,
        actions_len: usize,
        op_id: &str,
    ) -> Result<()> {
        let ik = instance_key.to_string();
        match action {
            PlanAction::Keep { path } => {
                if let Some(entry) = self.sha_index.lookup(&ik, path).await? {
                    managed.entry(path.clone()).or_insert(ManagedEntry {
                        blake3: entry.blake3,
                        sha1: entry.sha1,
                        size: entry.size,
                        applied_at_ms: self.clock.now_ms(),
                    });
                }
                Ok(())
            }
            PlanAction::Download { path, url, size, blake3, sha1, .. } => {
                self.registry.set_phase(op_id, "sync.downloading", 0.2);
                let file = manifest.files.iter().find(|f| &f.path == path);
                let max_bytes = match file {
                    Some(f) if f.size > 0 => f.size,
                    _ if *size > 0 => *size,
                    _ => MAX_DOWNLOAD_BYTES,
                };
                let dest = base.join(path);
                if let Some(parent) = dest.parent() {
                    let _ = self.fs.create_private_dir(parent).await;
                }
                let registry = self.registry.clone();
                let op_for_progress = op_id.to_string();
                let downloaded_for_progress = downloaded_bytes.clone();
                let progress = move |written: u64| {
                    let done = downloaded_for_progress.load(Ordering::SeqCst) + written;
                    let frac = if total_bytes > 0 {
                        (done as f64 / total_bytes as f64).min(1.0)
                    } else {
                        1.0
                    };
                    registry.set_progress(
                        &op_for_progress,
                        "sync.downloading",
                        0.2 + 0.45 * frac,
                        Some(done.min(total_bytes.max(done))),
                        (total_bytes > 0).then_some(total_bytes),
                    );
                };
                let spec = DownloadSpec {
                    url: url.clone(),
                    dest_path: dest.clone(),
                    expected: Self::expected_hash(blake3, sha1)?,
                    max_bytes,
                };
                let outcome = self
                    .downloader
                    .download_with_token(spec, DownloadPriority::Sync, &progress, token)
                    .await?;
                downloaded_bytes.fetch_add(outcome.bytes_written, Ordering::SeqCst);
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
                            path: path.clone(),
                            size: outcome.bytes_written,
                            mtime_ms: mtime,
                            blake3: outcome.blake3.clone(),
                            sha1: outcome.sha1.clone(),
                        },
                    )
                    .await?;
                managed.insert(
                    path.clone(),
                    ManagedEntry {
                        blake3: outcome.blake3.clone(),
                        sha1: outcome.sha1.clone(),
                        size: outcome.bytes_written,
                        applied_at_ms: self.clock.now_ms(),
                    },
                );
                report.downloaded += 1;
                Ok(())
            }
            PlanAction::RenameDis { from, to } => {
                self.registry.set_phase(
                    op_id,
                    "sync.applying",
                    0.7 + 0.2 * (action_index as f64 / actions_len.max(1) as f64),
                );
                self.rename_entry(instance_key, base, from, to, managed).await?;
                report.renamed_dis += 1;
                Ok(())
            }
            PlanAction::RenameEnable { from, to } => {
                self.registry.set_phase(
                    op_id,
                    "sync.applying",
                    0.7 + 0.2 * (action_index as f64 / actions_len.max(1) as f64),
                );
                self.rename_entry(instance_key, base, from, to, managed).await?;
                report.renamed_enable += 1;
                Ok(())
            }
            PlanAction::DeleteManaged { path, expect_blake3, expect_sha1 } => {
                let dest: PathBuf = base.join(path);
                match self.current_hashes(&ik, path, &dest).await? {
                    Some((cur_b3, cur_sha1)) => {
                        let exp_ok = |expected: &Option<String>, current: &Option<String>| {
                            expected.is_none() || expected == current
                        };
                        if exp_ok(expect_blake3, &cur_b3) && exp_ok(expect_sha1, &cur_sha1) {
                            self.fs.remove(&dest).await?;
                            self.sha_index.remove(&ik, path).await?;
                            managed.remove(path);
                            report.deleted_managed += 1;
                        } else {
                            report.skipped_user += 1;
                        }
                    }
                    None => {
                        managed.remove(path);
                    }
                }
                Ok(())
            }
            PlanAction::SkipUserFile { .. } => {
                report.skipped_user += 1;
                Ok(())
            }
            PlanAction::BlockConflict { mod_id, reason } => {
                self.log(
                    LogLevelDomain::Warn,
                    format!("sync blocked conflict: {mod_id}: {reason}"),
                );
                Ok(())
            }
            PlanAction::AuditExternal { path, policy } => {
                self.audit_external(instance_key, base, path, *policy, report).await
            }
        }
    }
}
