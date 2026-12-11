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
                    .map(legacy_history_entry)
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
                struct Wire {
                    crash_id: String,
                    status: String,
                    #[serde(default)] text: String,
                    #[serde(default)] recorded_at_ms: i64,
                    #[serde(default)] severity: String,
                    #[serde(default)] summary: String,
                }
                let wire: Vec<Wire> = serde_json::from_slice(&bytes)
                    .map_err(|_| DomainError::new(ErrorKind::IntegrityMismatch, "diagnostics.bad_history", false))?;
                Ok(wire
                    .into_iter()
                    .filter(|w| own_ids.contains(&w.crash_id))
                    .map(|w| CrashAnalysisRecord {
                        crash_id: w.crash_id,
                        status: w.status,
                        text: w.text,
                        recorded_at_ms: w.recorded_at_ms,
                        severity: w.severity,
                        summary: w.summary,
                        source: "server".to_string(),
                    })
                    .collect())
            }
        }
    }
}

/// Legacy-запись `/api/crash-history` (auth-server `ServerLogEntry`):
/// id/recordedAt/summary + aiStatus/aiAnalysis{summary,cause,suggestion,
/// severity,error}. Текст для UI собираем человекочитаемо вместо сырого
/// JSON (как было до аддитивных полей).
fn legacy_history_entry(e: &serde_json::Value) -> CrashAnalysisRecord {
    let text_of = |key: &str| e["aiAnalysis"][key].as_str().unwrap_or_default().to_string();
    let analysis = e.get("aiAnalysis");
    let severity_raw = text_of("severity").to_lowercase();
    let severity = ["low", "medium", "high", "critical"]
        .contains(&severity_raw.as_str())
        .then(|| severity_raw)
        .unwrap_or_default();
    let summary = e["summary"]
        .as_str()
        .map(str::to_string)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| text_of("summary"));
    let text = match analysis {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(obj) if obj.is_object() => {
            let mut parts = vec![text_of("summary"), text_of("cause"), text_of("suggestion")]
                .into_iter()
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>();
            if parts.is_empty() {
                let error = text_of("error");
                if !error.is_empty() {
                    parts.push(error);
                }
            }
            parts.join("\n")
        }
        _ => summary.clone(),
    };
    CrashAnalysisRecord {
        crash_id: e["id"].as_str().map(str::to_string).unwrap_or_else(|| e["id"].to_string()),
        status: e["aiStatus"].as_str().unwrap_or("pending").to_string(),
        text,
        recorded_at_ms: e["recordedAt"].as_str()
            .and_then(crate::diagnostics::history::parse_rfc3339_ms)
            .unwrap_or(0),
        severity,
        summary,
        source: "server".to_string(),
    }
}

#[cfg(test)]
mod history_tests {
    use super::legacy_history_entry;

    #[test]
    fn legacy_entry_extracts_date_severity_and_text() {
        let done: serde_json::Value = serde_json::from_str(
            r#"{"id":42,"eventType":"client_crash","recordedAt":"2026-12-08T14:20:00+03:00","summary":"Игра упала","aiStatus":"done","aiAnalysis":{"summary":"OOM","cause":"мало памяти","suggestion":"подними -Xmx","severity":"HIGH"}}"#,
        )
        .unwrap();
        let record = legacy_history_entry(&done);
        assert_eq!(record.crash_id, "42");
        assert_eq!(record.status, "done");
        assert_eq!(record.severity, "high");
        assert_eq!(record.summary, "Игра упала");
        assert_eq!(record.text, "OOM\nмало памяти\nподними -Xmx");
        let utc = crate::diagnostics::history::parse_rfc3339_ms("2026-12-08T11:20:00Z").unwrap();
        assert_eq!(record.recorded_at_ms, utc);
        assert_eq!(record.source, "server");

        let pending: serde_json::Value = serde_json::from_str(
            r#"{"id":"7","eventType":"client_crash","recordedAt":null,"summary":"Краш","aiStatus":null,"aiAnalysis":null}"#,
        )
        .unwrap();
        let record = legacy_history_entry(&pending);
        assert_eq!(record.status, "pending", "null-aiStatus = разбор ещё не готов");
        assert_eq!(record.severity, "");
        assert_eq!(record.recorded_at_ms, 0);
        assert_eq!(record.text, "Краш");
    }
}
