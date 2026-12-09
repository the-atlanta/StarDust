use super::*;

struct TempGuard {
    fs: Arc<dyn FileSystem>,
    path: PathBuf,
    committed: bool,
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let fs = self.fs.clone();
            let path = self.path.clone();
            handle.spawn(async move {
                let _ = fs.remove(&path).await;
            });
        }
    }
}

fn temp_path_for(dest: &std::path::Path, suffix: &str) -> PathBuf {
    let file_name = dest
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let temp_name = format!("{file_name}.download-{suffix}");
    match dest.parent() {
        Some(parent) => parent.join(temp_name),
        None => PathBuf::from(temp_name),
    }
}

pub struct Downloader {
    http: Arc<BackendClient>,
    fs: Arc<dyn FileSystem>,
    clock: Arc<dyn Clock>,
    idgen: Arc<dyn IdGen>,
    pool: Arc<DownloadPool>,
}

impl Downloader {
    pub fn new(
        http: Arc<BackendClient>,
        fs: Arc<dyn FileSystem>,
        clock: Arc<dyn Clock>,
        idgen: Arc<dyn IdGen>,
        pool: Arc<DownloadPool>,
    ) -> Self {
        Self { http, fs, clock, idgen, pool }
    }

    pub async fn download(
        &self,
        spec: DownloadSpec,
        priority: DownloadPriority,
        progress: &(dyn Fn(u64) + Send + Sync),
    ) -> Result<DownloadOutcome> {
        self.download_with_token(spec, priority, progress, None).await
    }

    async fn backoff(&self, attempt: u32, retry_after_secs: Option<u64>) {
        let delay = match retry_after_secs {
            Some(secs) => Duration::from_secs(secs.min(30)),
            None => {
                let base = Duration::from_millis(500u64 * (1u64 << (attempt.saturating_sub(1))));
                base + Duration::from_millis(self.idgen.jitter_ms(250))
            }
        };
        self.clock.sleep(delay).await;
    }

    pub async fn download_with_token(
        &self,
        spec: DownloadSpec,
        priority: DownloadPriority,
        progress: &(dyn Fn(u64) + Send + Sync),
        token: Option<CancelToken>,
    ) -> Result<DownloadOutcome> {
        use futures_util::StreamExt as _;

        let _permit = self.pool.acquire(priority).await;
        let cancelled = || token.as_ref().map(|t| t.is_cancelled()).unwrap_or(false);
        if cancelled() {
            return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
        }
        if let Some(parent) = spec.dest_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = self.fs.create_private_dir(parent).await;
            }
        }
        let suffix = self.idgen.random_suffix();
        let temp_path = temp_path_for(&spec.dest_path, &suffix);
        let mut guard = TempGuard {
            fs: self.fs.clone(),
            path: temp_path.clone(),
            committed: false,
        };
        self.fs.create_new_file_nofollow(&temp_path, 0o600).await?;

        let mut have: u64 = 0;
        let mut attempts: u32 = 0;
        let mut resumed = false;
        let mut stream_aborts: u32 = 0;
        let mut blake_hasher = blake3::Hasher::new();
        let mut sha_hasher = Sha1::new();
        let mut sha256_hasher = Sha256::new();
        let mut sha512_hasher = Sha512::new();
        let mut last_err: Option<DomainError> = None;

        while attempts < DOWNLOAD_MAX_ATTEMPTS {
            attempts += 1;
            if cancelled() {
                return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
            }
            let mut headers = vec![("accept".to_string(), "*/*".to_string())];
            if have > 0 {
                headers.push(("range".to_string(), format!("bytes={have}-")));
            }
            let req = HttpRequest {
                method: "GET".to_string(),
                url: spec.url.clone(),
                headers,
                body: None,
            };
            let resp = match self.http.execute(req).await {
                Ok(resp) => resp,
                Err(err) => {
                    let retryable = err.retryable || err.kind == ErrorKind::NetworkTransient;
                    last_err = Some(err.clone());
                    if !retryable || attempts >= DOWNLOAD_MAX_ATTEMPTS {
                        return Err(err);
                    }
                    self.backoff(attempts, None).await;
                    continue;
                }
            };
            let status = resp.status;
            let resp_headers = resp.headers.clone();
            match status {
                206 if have > 0 => {
                    resumed = true;
                }
                200..=299 => {
                    if have > 0 {
                        // Сервер проигнорировал Range: начинаем сначала.
                        self.fs.remove(&temp_path).await?;
                        self.fs.create_new_file_nofollow(&temp_path, 0o600).await?;
                        blake_hasher = blake3::Hasher::new();
                        sha_hasher = Sha1::new();
                        sha256_hasher = Sha256::new();
                        sha512_hasher = Sha512::new();
                        have = 0;
                    }
                }
                404 => {
                    return Err(DomainError::new(
                        ErrorKind::NetworkPermanent,
                        "download.not_found",
                        false,
                    ));
                }
                429 | 408 | 500..=599 => {
                    let err = classify_http_status(status, &resp_headers);
                    let retry_after = resp_headers
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
                        .and_then(|(_, v)| v.trim().parse::<u64>().ok());
                    last_err = Some(err.clone());
                    if attempts >= DOWNLOAD_MAX_ATTEMPTS {
                        return Err(err);
                    }
                    self.backoff(attempts, retry_after).await;
                    continue;
                }
                _ => return Err(classify_http_status(status, &resp_headers)),
            }

            let mut body = resp.body;
            let mut stream_err: Option<DomainError> = None;
            while let Some(item) = body.next().await {
                if cancelled() {
                    return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
                }
                let chunk = match item {
                    Ok(chunk) => chunk,
                    Err(err) => {
                        stream_err = Some(err);
                        break;
                    }
                };
                if have + chunk.len() as u64 > spec.max_bytes {
                    return Err(DomainError::new(
                        ErrorKind::NetworkPermanent,
                        "download.too_large",
                        false,
                    ));
                }
                self.fs.append(&temp_path, &chunk).await?;
                blake_hasher.update(&chunk);
                sha_hasher.update(&chunk);
                sha256_hasher.update(&chunk);
                sha512_hasher.update(&chunk);
                have += chunk.len() as u64;
                progress(have);
                if cancelled() {
                    return Err(DomainError::new(ErrorKind::Cancelled, "download.cancelled", false));
                }
            }
            if let Some(err) = stream_err {
                stream_aborts += 1;
                last_err = Some(err.clone());
                if stream_aborts > DOWNLOAD_READ_CHUNK_LIMIT_RETRIES
                    || attempts >= DOWNLOAD_MAX_ATTEMPTS
                {
                    return Err(err);
                }
                self.backoff(attempts, None).await;
                continue;
            }

            let blake_hex = blake_hasher.finalize().to_hex().to_string();
            let sha_hex = {
                let digest = sha_hasher.clone().finalize();
                digest.iter().map(|b| format!("{b:02x}")).collect::<String>()
            };
            let sha256_hex = {
                let digest = sha256_hasher.clone().finalize();
                digest.iter().map(|b| format!("{b:02x}")).collect::<String>()
            };
            let sha512_hex = {
                let digest = sha512_hasher.clone().finalize();
                digest.iter().map(|b| format!("{b:02x}")).collect::<String>()
            };
            if !spec.expected.matches(&blake_hex, &sha_hex, &sha256_hex, &sha512_hex) {
                last_err = Some(DomainError::new(
                    ErrorKind::IntegrityMismatch,
                    "download.hash_mismatch",
                    false,
                ));
                // Битый temp не.resume'им: пересоздаём с нуля на ретрае.
                let _ = self.fs.remove(&temp_path).await;
                self.fs.create_new_file_nofollow(&temp_path, 0o600).await?;
                blake_hasher = blake3::Hasher::new();
                sha_hasher = Sha1::new();
                sha256_hasher = Sha256::new();
                sha512_hasher = Sha512::new();
                have = 0;
                resumed = false;
                if attempts >= DOWNLOAD_MAX_ATTEMPTS {
                    return Err(last_err.unwrap());
                }
                self.backoff(attempts, None).await;
                continue;
            }

            self.fs.rename(&temp_path, &spec.dest_path).await?;
            guard.committed = true;
            return Ok(DownloadOutcome {
                bytes_written: have,
                blake3: Some(blake_hex),
                sha1: Some(sha_hex),
                sha256: Some(sha256_hex),
                sha512: Some(sha512_hex),
                resumed,
                attempts,
            });
        }
        Err(last_err.unwrap_or_else(|| {
            DomainError::new(ErrorKind::NetworkTransient, "download.failed", true)
        }))
    }
}
