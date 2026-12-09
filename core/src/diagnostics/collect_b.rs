use super::*;

impl CrashCollector {
    pub async fn drain_crashes(&self) -> Result<DrainReport> {
        let uplink = self.uplink()?;
        let token = self.uplink_token(uplink).await?;
        let mut report = DrainReport::default();
        for crash in self.queues.list_crashes().await? {
            if crash.state != PendingState::Queued {
                continue;
            }
            if crash.next_retry_at_ms > self.clock.now_ms() {
                continue;
            }
            let upload = match uplink.mode {
                DiagnosticsMode::New => {
                    let bytes = self.fs.read(&crash.bundle_path).await;
                    match bytes {
                        Ok(bytes) => Self::upload_crash_new(uplink, &crash, &token, bytes).await,
                        Err(err) => Err(err),
                    }
                }
                DiagnosticsMode::Legacy => self.upload_crash_legacy(uplink, &crash, &token).await,
            };
            match upload {
                Ok(()) => {
                    self.test_kill_point().await?;
                    self.queues.mark_delivered_crash(&crash.crash_id).await?;
                    report.crashes_sent += 1;
                }
                Err(err) if Self::is_permanent(&err) => {
                    self.queues.set_crash_state(&crash.crash_id, PendingState::Dropped).await?;
                    report.dropped += 1;
                    self.log(
                        LogLevelDomain::Warn,
                        format!("crash permanently rejected {}: {}", crash.crash_id, err.code),
                    );
                }
                Err(err) => {
                    let next_retry = self.clock.now_ms() + retry_backoff_ms(crash.attempts);
                    let state = self
                        .queues
                        .record_attempt(PendingKind::Crash, &crash.crash_id, next_retry)
                        .await?;
                    if state == PendingState::Dropped {
                        report.dropped += 1;
                    }
                    self.log(
                        LogLevelDomain::Warn,
                        format!("crash upload retryable failure {}: {}", crash.crash_id, err.code),
                    );
                }
            }
        }
        Ok(report)
    }

    pub async fn drain_sessions(&self) -> Result<DrainReport> {
        let uplink = self.uplink()?;
        let token = self.uplink_token(uplink).await?;
        let mut report = DrainReport::default();
        for session in self.queues.list_sessions().await? {
            if session.state != PendingState::Queued {
                continue;
            }
            let upload = match uplink.mode {
                DiagnosticsMode::Legacy => {
                    let launched_ms = session.ended_at_ms - (session.duration_s as i64) * 1000;
                    let body = serde_json::json!({
                        "durationSeconds": session.duration_s,
                        "launchedAt": iso8601_ms(launched_ms),
                    });
                    let bytes = bytes::Bytes::from(serde_json::to_vec(&body).expect("тело сериализуется"));
                    Self::execute_status(
                        &uplink.backend,
                        HttpRequest {
                            method: "POST".to_string(),
                            url: format!("{}/api/stats/session", uplink.base_url.trim_end_matches('/')),
                            headers: vec![
                                ("authorization".to_string(), format!("Bearer {token}")),
                                ("content-type".to_string(), "application/json".to_string()),
                            ],
                            body: Some(Box::pin(futures_util::stream::once(async move { Ok(bytes) }))),
                        },
                    )
                    .await
                }
                DiagnosticsMode::New => {
                    let body = serde_json::json!({
                        "session_id": session.session_id,
                        "profile_id": session.profile_id,
                        "duration_s": session.duration_s,
                        "ended_at_ms": session.ended_at_ms,
                        "server_id": session.server_id,
                    });
                    let bytes = bytes::Bytes::from(serde_json::to_vec(&body).expect("тело сериализуется"));
                    Self::execute_status(
                        &uplink.backend,
                        HttpRequest {
                            method: "POST".to_string(),
                            url: format!("{}/sessions", uplink.base_url.trim_end_matches('/')),
                            headers: vec![
                                ("authorization".to_string(), format!("Bearer {token}")),
                                ("content-type".to_string(), "application/json".to_string()),
                            ],
                            body: Some(Box::pin(futures_util::stream::once(async move { Ok(bytes) }))),
                        },
                    )
                    .await
                }
            };
            match upload {
                Ok(()) => {
                    self.test_kill_point().await?;
                    self.queues.mark_delivered_session(&session.session_id).await?;
                    report.sessions_sent += 1;
                }
                Err(err) if Self::is_permanent(&err) => {
                    self.queues.set_session_state(&session.session_id, PendingState::Dropped).await?;
                    report.dropped += 1;
                }
                Err(err) => {
                    let next_retry = self.clock.now_ms() + retry_backoff_ms(session.attempts);
                    let state = self
                        .queues
                        .record_attempt(PendingKind::Session, &session.session_id, next_retry)
                        .await?;
                    if state == PendingState::Dropped {
                        report.dropped += 1;
                    }
                    let _ = err;
                }
            }
        }
        Ok(report)
    }

    /// История AI-анализа крашей: Legacy — `GET /api/crash-history` (свои по
    /// аккаунту), New — `GET /crashes/analysis` с фильтром по своим crash_id.
    pub async fn crash_analysis_history(&self) -> Result<Vec<CrashAnalysisRecord>> {
        let uplink = self.uplink()?;
        let token = self.uplink_token(uplink).await?;
        match uplink.mode {
            DiagnosticsMode::Legacy => {
                let resp = uplink
                    .backend
                    .execute(HttpRequest {
                        method: "GET".to_string(),
                        url: format!("{}/api/crash-history", uplink.base_url.trim_end_matches('/')),
                        headers: vec![("authorization".to_string(), format!("Bearer {token}"))],
                        body: None,
                    })
                    .await?;
                let status = resp.status;
                let headers = resp.headers.clone();
                let bytes = crate::ports::http::collect_limited(resp, 1024 * 1024).await?;
                if !(200..300).contains(&status) {
                    return Err(classify_http_status(status, &headers));
                }
                let entries: Vec<serde_json::Value> = serde_json::from_slice(&bytes)
                    .map_err(|_| DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_history", false))?;
                Ok(entries
                    .iter()
                    .filter(|e| e.get("eventType").and_then(|v| v.as_str()) == Some("client_crash"))
                    .map(|e| CrashAnalysisRecord {
                        crash_id: e.get("id").map(|v| v.to_string()).unwrap_or_default(),
                        status: e
                            .get("aiStatus")
                            .and_then(|v| v.as_str())
                            .unwrap_or("unknown")
                            .to_string(),
                        text: match e.get("aiAnalysis") {
                            Some(serde_json::Value::String(s)) => s.clone(),
                            Some(other) => other.to_string(),
                            None => String::new(),
                        },
                    })
                    .collect())
            }
            DiagnosticsMode::New => {
                let own_ids: std::collections::HashSet<String> = self
                    .queues
                    .list_crashes()
                    .await?
                    .iter()
                    .map(|c| c.crash_id.clone())
                    .collect();
                let bytes = {
                    let resp = uplink
                        .backend
                        .execute(HttpRequest {
                            method: "GET".to_string(),
                            url: format!("{}/crashes/analysis", uplink.base_url.trim_end_matches('/')),
                            headers: vec![("authorization".to_string(), format!("Bearer {token}"))],
                            body: None,
                        })
                        .await?;
                    let status = resp.status;
                    let headers = resp.headers.clone();
                    let bytes = crate::ports::http::collect_limited(resp, 1024 * 1024).await?;
                    if !(200..300).contains(&status) {
                        return Err(classify_http_status(status, &headers));
                    }
                    bytes
                };
                #[derive(serde::Deserialize)]
                struct Wire { crash_id: String, status: String, #[serde(default)] text: String }
                let wire: Vec<Wire> = serde_json::from_slice(&bytes)
                    .map_err(|_| DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_history", false))?;
                Ok(wire
                    .into_iter()
                    .filter(|w| own_ids.contains(&w.crash_id))
                    .map(|w| CrashAnalysisRecord { crash_id: w.crash_id, status: w.status, text: w.text })
                    .collect())
            }
        }
    }
}
