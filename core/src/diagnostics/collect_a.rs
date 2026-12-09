use super::*;

impl CrashCollector {
    pub fn new(
        queues: Arc<PendingQueues>,
        fs: Arc<dyn FileSystem>,
        paths: DataPaths,
        telemetry: Arc<TelemetryUploader>,
    ) -> Self {
        Self {
            queues,
            fs,
            paths,
            telemetry,
            clock: Arc::new(SystemClock),
            logs: None,
            uplink: None,
            #[cfg(test)]
            fail_before_mark: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    pub fn with_logs(mut self, hub: Arc<LogHub>) -> Self {
        self.logs = Some(hub);
        self
    }

    pub fn with_uplink(
        mut self,
        backend: Arc<BackendClient>,
        base_url: String,
        mode: DiagnosticsMode,
        token_source: Arc<dyn ManifestTokenSource>,
    ) -> Self {
        self.uplink = Some(Uplink { backend, base_url, mode, token_source });
        self
    }

    pub fn queues(&self) -> &Arc<PendingQueues> {
        &self.queues
    }

    pub fn telemetry(&self) -> &Arc<TelemetryUploader> {
        &self.telemetry
    }

    #[cfg(test)]
    pub fn set_fail_before_mark(&self, value: bool) {
        self.fail_before_mark.store(value, Ordering::SeqCst);
    }

    pub(super) async fn test_kill_point(&self) -> Result<()> {
        #[cfg(test)]
        if self.fail_before_mark.load(Ordering::SeqCst) {
            return Err(DomainError::new(ErrorKind::Unspecified, "test.kill_before_mark", false));
        }
        Ok(())
    }

    pub(super) fn log(&self, level: LogLevelDomain, message: String) {
        if let Some(hub) = &self.logs {
            hub.record(LogRecordInput {
                level,
                source: LogSourceDomain::Core,
                target: "stardust::diagnostics".to_string(),
                message,
                operation_id: None,
                instance_key: None,
                session_id: None,
            });
        }
    }

    pub async fn maybe_collect(
        &self,
        session_id: &str,
        instance_key: &crate::paths::InstanceKey,
        exit: &ExitInput,
        mut artifacts: CrashArtifacts,
    ) -> Result<Option<PendingCrash>> {
        match classify_exit(exit) {
            LaunchOutcome::Normal => Ok(None),
            LaunchOutcome::Crashed { reason } => {
                artifacts.env.exit_code = exit.exit_code;
                let fingerprint = crash_fingerprint(&artifacts.latest_log_tail, &artifacts.env.mods);
                let created_at_ms = self.clock.now_ms();
                let short = &fingerprint[..fingerprint.len().min(12)];
                let crash_id = format!("crash-{session_id}-{short}");
                let bundle_path = self
                    .paths
                    .diagnostics_dir()
                    .join("crashes")
                    .join(format!("{crash_id}.zip"));
                let base_record = PendingCrash {
                    crash_id: crash_id.clone(),
                    fingerprint: fingerprint.clone(),
                    instance_key: instance_key.to_string(),
                    created_at_ms,
                    attempts: 0,
                    next_retry_at_ms: created_at_ms,
                    state: PendingState::Queued,
                    bundle_path: bundle_path.clone(),
                    server_id: artifacts.env.server_id.clone(),
                };
                match build_crash_bundle(self.fs.clone(), &artifacts, &bundle_path).await {
                    Ok(()) => {
                        self.queues.enqueue_crash(base_record.clone()).await?;
                        self.log(
                            LogLevelDomain::Warn,
                            format!("crash collected: {crash_id} ({reason})"),
                        );
                        Ok(Some(base_record))
                    }
                    Err(err) if err.code == "diagnostics.bundle_too_large" => {
                        let mut dropped = base_record;
                        dropped.state = PendingState::Dropped;
                        dropped.attempts = PENDING_MAX_ATTEMPTS;
                        self.queues.enqueue_crash(dropped.clone()).await?;
                        self.log(
                            LogLevelDomain::Warn,
                            format!("crash bundle too large, marked dropped: {crash_id}"),
                        );
                        Ok(Some(dropped))
                    }
                    Err(err) => Err(err),
                }
            }
        }
    }

    pub(super) fn uplink(&self) -> Result<&Uplink> {
        self.uplink.as_ref().ok_or_else(|| {
            DomainError::new(ErrorKind::Unspecified, "diagnostics.uplink_unconfigured", false)
        })
    }

    pub(super) async fn uplink_token(&self, uplink: &Uplink) -> Result<String> {
        match uplink.token_source.launcher_token().await? {
            Some(token) => Ok(token),
            None => Err(DomainError::new(ErrorKind::Unauthorized, "diagnostics.no_token", false)),
        }
    }

    pub(super) async fn execute_status(
        backend: &BackendClient,
        req: HttpRequest,
    ) -> Result<()> {
        let resp = backend.execute(req).await?;
        let status = resp.status;
        let headers = resp.headers.clone();
        let _ = crate::ports::http::collect_limited(resp, 1024 * 1024).await;
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(classify_http_status(status, &headers))
        }
    }

    pub(super) fn is_permanent(err: &DomainError) -> bool {
        matches!(
            err.kind,
            ErrorKind::InvalidInput
                | ErrorKind::NotFound
                | ErrorKind::PermissionDenied
                | ErrorKind::IntegrityMismatch
        )
    }

    pub(super) async fn upload_crash_new(
        uplink: &Uplink,
        crash: &PendingCrash,
        token: &str,
        bundle_bytes: Vec<u8>,
    ) -> Result<()> {
        let body = bytes::Bytes::from(bundle_bytes);
        let req = HttpRequest {
            method: "POST".to_string(),
            url: format!("{}/crashes", uplink.base_url.trim_end_matches('/')),
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("x-server-id".to_string(), crash.server_id.clone()),
                ("x-fingerprint".to_string(), crash.fingerprint.clone()),
                ("x-crash-id".to_string(), crash.crash_id.clone()),
                ("content-type".to_string(), "application/zip".to_string()),
            ],
            body: Some(Box::pin(futures_util::stream::once(async move { Ok(body) }))),
        };
        Self::execute_status(&uplink.backend, req).await
    }

    pub(super) async fn upload_crash_legacy(
        &self,
        uplink: &Uplink,
        crash: &PendingCrash,
        token: &str,
    ) -> Result<()> {
        use std::io::Read as _;
        let zip_bytes = self.fs.read(&crash.bundle_path).await?;
        let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).map_err(|_| {
            DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_bundle_zip", false)
        })?;
        let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_bundle_zip", false)
            })?;
            let name = entry.name().to_string();
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_bundle_zip", false)
            })?;
            entries.insert(name, buf);
        }
        let text_of = |name: &str| -> String {
            entries
                .get(name)
                .map(|b| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default()
        };
        let env: serde_json::Value = entries
            .get("env.json")
            .and_then(|b| serde_json::from_slice(b).ok())
            .unwrap_or(serde_json::Value::Null);
        let crash_report = entries
            .iter()
            .filter(|(name, _)| name.starts_with("crash-reports/"))
            .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
            .next();
        let jvm_log = entries
            .iter()
            .filter(|(name, _)| name.starts_with("hs_err/"))
            .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
            .collect::<Vec<_>>()
            .join("\n");
        let manifest_sha = env
            .get("manifest_cache_blake3")
            .and_then(|v| v.as_str())
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        let player_choices: Vec<String> = env
            .get("choices")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let pair = item.as_array()?;
                        let name = pair.first()?.as_str()?;
                        let on = pair.get(1)?.as_bool().unwrap_or(false);
                        Some(format!("{name}: {}", if on { "on" } else { "off" }))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let body = serde_json::json!({
            "exitCode": env.get("exit_code"),
            "log": text_of("latest.log"),
            "crashReport": crash_report,
            "debugLog": entries.get("debug.log").map(|b| String::from_utf8_lossy(b).into_owned()),
            "jvmLog": if jvm_log.is_empty() { serde_json::Value::Null } else { serde_json::json!(jvm_log) },
            "launcherVersion": crate::CORE_VERSION,
            "manifestSha": manifest_sha,
            "playerChoices": player_choices,
            "environment": env,
            "mods": env.get("mods"),
        });
        let bytes = bytes::Bytes::from(serde_json::to_vec(&body).expect("тело сериализуется"));
        let req = HttpRequest {
            method: "POST".to_string(),
            url: format!("{}/api/report-crash", uplink.base_url.trim_end_matches('/')),
            headers: vec![
                ("authorization".to_string(), format!("Bearer {token}")),
                ("content-type".to_string(), "application/json".to_string()),
            ],
            body: Some(Box::pin(futures_util::stream::once(async move { Ok(bytes) }))),
        };
        Self::execute_status(&uplink.backend, req).await
    }
}
