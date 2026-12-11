use super::*;
use std::path::Path;

impl LaunchActor {
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn start_process(
        &self,
        op_id: &str,
        instance_key: &InstanceKey,
        manifest: &crate::modpack::manifest::Manifest,
        java: &crate::java::resolver::JavaRuntime,
        libraries_cp: Vec<PathBuf>,
        loader_out: crate::loaders::LoaderInstallOutput,
        natives_dir: PathBuf,
        (extra_jvm, asset_index): (Vec<String>, String),
        instance_dir: &Path,
        started_at_ms: i64,
        weighted: &mut WeightedProgress,
    ) -> Option<u32> {
        let deps = &self.deps;
        let registry = &deps.registry;
        // StartingProcess.
        self.update_snapshot(|snap| {
            snap.state = LaunchState::StartingProcess;
            snap.phase = "launch.starting_process".to_string();
        })
        .await;
        Self::phase(
            registry,
            &op_id,
            "launch.starting_process",
            weighted.advance_to(3),
        );
        let profile = deps.session.get_session().await.ok().flatten();
        let Some(profile) = profile else {
            self.fail(
                &op_id,
                DomainError::new(ErrorKind::Unauthorized, "launch.no_session", false),
                "launch.failed",
            )
            .await;
            return None;
        };
        let ygg_token = match deps.session.access_token("ygg").await {
            Ok(Some(token)) => token,
            _ => {
                self.fail(
                    &op_id,
                    DomainError::new(ErrorKind::Unauthorized, "launch.no_ygg_token", false),
                    "launch.failed",
                )
                .await;
                return None;
            }
        };
        let settings = deps.settings.get().await.unwrap_or_default();
        let collector = GcCollector::from_setting(&settings.jvm_collector);
        let preset = JvmPreset::from_setting(&settings.jvm_preset);
        let server_policy: Option<JvmArgPolicy> = manifest
            .jvm_policy
            .as_ref()
            .and_then(|v| serde_json::from_value(v.clone()).ok());
        let merged_policy = merge_policy(server_policy.as_ref());
        let mut classpath = libraries_cp.clone();
        for entry in &loader_out.classpath {
            if !classpath.contains(entry) {
                classpath.push(entry.clone());
            }
        }
        let game_args: Vec<String> = vec![
            "--username".to_string(),
            profile.username.clone(),
            "--uuid".to_string(),
            profile.profile_id.clone(),
            "--accessToken".to_string(),
            ygg_token,
            "--version".to_string(),
            manifest.mc_version.clone(),
            "--gameDirectory".to_string(),
            instance_dir.to_string_lossy().into_owned(),
            "--assetsDir".to_string(),
            instance_dir.join("assets").to_string_lossy().into_owned(),
            "--assetIndex".to_string(),
            asset_index,
            "--versionType".to_string(),
            "release".to_string(),
        ];
        let jvm_args = match build_jvm_args(&BuildArgsInput {
            major: java.major,
            collector,
            preset,
            memory_mb: settings.memory_mb,
            proxy_type: &settings.proxy_type,
            custom_args: &settings.jvm_custom_args,
            policy: &merged_policy,
            classpath,
            natives_path: natives_dir,
            extra_jvm: &extra_jvm,
            authlib_injector: None,
            main_class: loader_out.main_class.clone(),
            game_args: &game_args,
        }) {
            Ok(args) => args,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return None;
            }
        };
        let mut argv = vec![java.java_bin.to_string_lossy().into_owned()];
        argv.extend(jvm_args);
        let pid = match deps
            .runner
            .spawn(SpawnSpec {
                output: Some(instance_dir.join(super::game_log::PROCESS_OUTPUT)),
                argv,
                env: Vec::new(),
                cwd: instance_dir.to_path_buf(),
            })
            .await
        {
            Ok(pid) => pid,
            Err(err) => {
                self.fail(&op_id, err, "launch.failed").await;
                return None;
            }
        };
        let proc_info = match deps.runner.probe(pid).await {
            Ok(Some(info)) => info,
            _ => {
                self.fail(
                    &op_id,
                    DomainError::new(ErrorKind::Unspecified, "launch.probe_failed", false),
                    "launch.failed",
                )
                .await;
                return None;
            }
        };
        if let Err(err) = deps
            .guard
            .record_launch_with_instance(
                pid,
                proc_info.start_time,
                &proc_info.exe_path,
                &instance_key.to_string(),
                &op_id,
                started_at_ms,
            )
            .await
        {
            self.fail(&op_id, err, "launch.failed").await;
            return None;
        }
        self.update_snapshot(|snap| {
            snap.state = LaunchState::Running;
            snap.phase = "launch.running".to_string();
            snap.pid = Some(pid);
            snap.progress = weighted.advance_to(4);
        })
        .await;
        Self::phase(registry, &op_id, "launch.running", 1.0);
        registry.finish(&op_id, "succeeded", None);
        Some(pid)
    }
}
