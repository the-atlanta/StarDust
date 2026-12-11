use super::*;

impl LaunchActor {
    pub(super) async fn run_launch(&self, op_id: String, req: LaunchRequestDomain, flag: Arc<AtomicBool>) {
        let deps = &self.deps;
        let registry = &deps.registry;
        let mut weighted = WeightedProgress::new(&[5, 25, 35, 5, 30]);
        let cancelled = || flag.load(Ordering::SeqCst);

        // CheckingEnv: java + loader-совместимость (гейт уже был, перепроверка дёшева).
        Self::phase(registry, &op_id, "launch.checking_env", weighted.advance_to(0));
        let info = match self.load_manifest(&req).await {
            Ok(info) => info,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        let manifest = info.manifest.clone();
        let required_major = required_java_major(&manifest.mc_version);
        let launch_settings = deps.settings.get().await.unwrap_or_default();
        let java = match deps
            .java
            .resolve_with_provider(
                required_major,
                &launch_settings.java_provider,
                launch_settings.java_custom_path.as_deref(),
            )
            .await
        {
            Ok(java) => java,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        let installer = match loader_installer(&manifest.loader) {
            Ok(inst) => inst,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        if cancelled() {
            self.finish_cancelled(&op_id).await;
            return;
        }

        // Syncing.
        self.update_snapshot(|snap| {
            snap.state = LaunchState::Syncing;
            snap.phase = "launch.syncing".to_string();
        })
        .await;
        Self::phase(registry, &op_id, "launch.syncing", weighted.advance_to(1));
        let sync_op = match deps.sync.sync_now(req.instance_key.clone(), req.channel.clone()).await {
            Ok(op) => op,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        {
            let mut guard = self.inner.lock().await;
            guard.current_sync_op = Some(sync_op.clone());
        }
        loop {
            if cancelled() {
                let _ = deps.sync.cancel_sync(&sync_op).await;
                self.finish_cancelled(&op_id).await;
                return;
            }
            match registry.snapshot(&sync_op) {
                Some(snap) if snap.state == "succeeded" => break,
                Some(snap) if snap.state == "cancelled" => {
                    self.finish_cancelled(&op_id).await;
                    return;
                }
                Some(snap) if snap.state != "running" => {
                    let err = snap.error.clone().unwrap_or_else(|| {
                        DomainError::new(ErrorKind::Unspecified, "launch.sync_failed", false)
                    });
                    self.fail(&op_id, err, "launch.failed").await;
                    return;
                }
                _ => {}
            }
            deps.clock.sleep(std::time::Duration::from_millis(100)).await;
        }
        {
            let mut guard = self.inner.lock().await;
            guard.current_sync_op = None;
        }
        if cancelled() {
            self.finish_cancelled(&op_id).await;
            return;
        }

        // Перепроверка гейтов по фактическому состоянию после синка.
        let info2 = match self.load_manifest(&req).await {
            Ok(info) => info,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        };
        let manifest = info2.manifest.clone();
        if let Ok(conflicts) = self.gate_conflicts(&req, &manifest).await {
            if !conflicts.is_empty() {
                let reasons: Vec<String> =
                    conflicts.into_iter().map(|(_, reason)| reason).collect();
                self.warn_conflicts(&reasons);
                registry.set_warnings(&op_id, reasons.clone());
                self.update_snapshot(|snap| {
                    snap.warnings = reasons;
                })
                .await;
            }
        }

        if let Some(external) = &deps.external {
            let instance_dir = deps.paths.instance_dir(&req.instance_key);
            if let Err(err) = external.enforce(&instance_dir, &manifest).await {
                self.fail(&op_id, err, "launch.failed").await;
                return;
            }
        }

        // PreparingRuntime.
        self.update_snapshot(|snap| {
            snap.state = LaunchState::PreparingRuntime;
            snap.phase = "launch.preparing_runtime".to_string();
        })
        .await;
        Self::phase(
            registry,
            &op_id,
            "launch.preparing_runtime",
            weighted.advance_to(2),
        );
        let instance_dir = deps.paths.instance_dir(&req.instance_key);
        let started_at_ms = deps.clock.now_ms();
        let prepared = async {
            let vjson = deps.catalog.version_json(&manifest.mc_version, &instance_dir).await?;
            let mut libraries_cp = deps.catalog.ensure_libraries(&vjson, &instance_dir).await?;
            libraries_cp.extend(deps.catalog.ensure_client(&vjson, &instance_dir).await?);
            deps.catalog.ensure_assets(&vjson, &instance_dir).await?;
            let natives_dir = instance_dir.join("natives");
            deps.catalog
                .extract_natives(&vjson, &instance_dir, &natives_dir)
                .await?;
            let loader_version = manifest
                .jvm_policy
                .as_ref()
                .and_then(|v| v.get("loader_version"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
            let loader_out = installer
                .install(&crate::loaders::LoaderInstallInput {
                    instance_dir: instance_dir.clone(),
                    mc_version: manifest.mc_version.clone(),
                    loader_version,
                    java: java.clone(),
                    downloader: deps.downloader.clone(),
                    fs: deps.fs.clone(),
                    runner: deps.runner.clone(),
                })
                .await?;
            let natives = natives_dir.to_string_lossy();
            let mut jvm_args: Vec<String> = vjson
                .jvm_args
                .iter()
                .filter(|a| *a != "-cp" && *a != "${classpath}")
                .map(|a| {
                    a.replace("${natives_directory}", &natives)
                        .replace("${launcher_name}", "StardustLauncher")
                        .replace("${launcher_version}", env!("CARGO_PKG_VERSION"))
                })
                .filter(|a| !a.contains("${"))
                .collect();
            jvm_args.extend(loader_out.jvm_args.iter().cloned());
            if let Some(agent) = &deps.agent {
                jvm_args.extend(agent.jvm_args().await?);
            }
            let asset_index = if vjson.asset_index_id.is_empty() {
                manifest.mc_version.clone()
            } else {
                vjson.asset_index_id.clone()
            };
            Ok::<_, DomainError>((jvm_args, asset_index, libraries_cp, loader_out, natives_dir))
        }
        .await;
        let (jvm_args, asset_index, libraries_cp, loader_out, natives_dir) = match prepared {
            Ok(parts) => parts,
            Err(err) => {
                if cancelled() {
                    self.finish_cancelled(&op_id).await;
                } else {
                    self.fail(&op_id, err, "launch.failed").await;
                }
                return;
            }
        };
        if cancelled() {
            self.finish_cancelled(&op_id).await;
            return;
        }


        let Some(pid) = self
            .start_process(
                &op_id,
                &req.instance_key,
                &manifest,
                &java,
                libraries_cp,
                loader_out,
                natives_dir,
                (jvm_args, asset_index),
                &instance_dir,
                started_at_ms,
                &mut weighted,
            )
            .await
        else {
            return;
        };

        if let Some(external) = deps.external.clone() {
            let (instance_dir, manifest) = (instance_dir.clone(), manifest.clone());
            tokio::spawn(async move { external.report(&instance_dir, &manifest).await });
        }

        // Watchdog.
        let actor = self.clone();
        let watch_key = req.instance_key.clone();
        let watch_java_version = java.version_string.clone();
        let watch_manifest = manifest.clone();
        tokio::spawn(async move {
            actor
                .watch(
                    op_id,
                    pid,
                    instance_dir,
                    started_at_ms,
                    flag,
                    watch_key,
                    watch_java_version,
                    watch_manifest,
                )
                .await;
        });
    }
}
