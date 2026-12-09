use super::*;

impl ManifestFetcher {
    pub fn new(
        backend: Arc<BackendClient>,
        fs: Arc<dyn FileSystem>,
        paths: DataPaths,
        clock: Arc<dyn Clock>,
        base_url: String,
        token_source: Arc<dyn ManifestTokenSource>,
        mode: ManifestApiMode,
    ) -> Self {
        Self {
            backend,
            fs,
            paths,
            clock,
            base_url,
            token_source,
            mode,
        }
    }

    fn validate_key(key: &InstanceKey) -> Result<()> {
        InstanceKey::validate_segment(&key.server_id)?;
        InstanceKey::validate_segment(&key.build_key)?;
        InstanceKey::validate_segment(&key.loader)?;
        Ok(())
    }

    async fn read_cache(&self, key: &InstanceKey) -> Option<ManifestCache> {
        let bytes = self.fs.read(&self.paths.manifest_cache(key)).await.ok()?;
        // Битый кэш — регенерируем сеть: nullopt, а не тихий полу-результат.
        serde_json::from_slice::<ManifestCache>(&bytes).ok()
    }

    fn state_info(&self, source: ManifestSource, cache: &ManifestCache) -> ManifestStateInfo {
        let age = (self.clock.now_ms() - cache.fetched_at_ms).max(0) as u64;
        ManifestStateInfo {
            source,
            fetched_at_ms: cache.fetched_at_ms,
            cache_age_ms: age,
            manifest: cache.manifest.clone(),
        }
    }

    async fn write_cache(&self, key: &InstanceKey, cache: &ManifestCache) -> Result<()> {
        let bytes = serde_json::to_vec(cache).expect("ManifestCache сериализуется");
        self.fs
            .write_atomic(&self.paths.manifest_cache(key), &bytes, 0o600)
            .await
    }

    pub async fn state(&self, key: &InstanceKey) -> Result<Option<ManifestStateInfo>> {
        Self::validate_key(key)?;
        Ok(match self.read_cache(key).await {
            Some(cache) => Some(self.state_info(ManifestSource::Cached, &cache)),
            None => None,
        })
    }

    pub async fn fetch(&self, key: &InstanceKey, channel: &str) -> Result<ManifestStateInfo> {
        Self::validate_key(key)?;
        let cached = self.read_cache(key).await;
        let cached_for_channel = cached
            .as_ref()
            .filter(|c| c.manifest.channel == channel && c.server_id == key.server_id);

        // Legacy-манифест публичен: токен не требуется и не отправляется.
        let token: Option<String> = if self.mode == ManifestApiMode::New {
            match self.token_source.launcher_token().await {
                Ok(token) => match token {
                    Some(token) => Some(token),
                    None => {
                        return match cached_for_channel {
                            Some(cache) => Ok(self.state_info(ManifestSource::Cached, &cache)),
                            None => Err(DomainError::new(
                                ErrorKind::Unauthorized,
                                "modpack.no_token",
                                false,
                            )),
                        }
                    }
                },
                Err(err) => {
                    return match cached_for_channel {
                        Some(cache) => Ok(self.state_info(ManifestSource::Cached, &cache)),
                        None => Err(err),
                    }
                }
            }
        } else {
            None
        };

        let (url, headers) = match self.mode {
            ManifestApiMode::New => {
                let query = url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("server_id", &key.server_id)
                    .append_pair("channel", channel)
                    .finish();
                let mut headers = vec![(
                    "authorization".to_string(),
                    format!("Bearer {}", token.clone().unwrap_or_default()),
                )];
                if let Some(etag) =
                    cached_for_channel.as_ref().and_then(|c| c.etag.clone())
                {
                    headers.push(("if-none-match".to_string(), etag));
                }
                (
                    format!("{}/manifest?{query}", self.base_url.trim_end_matches('/')),
                    headers,
                )
            }
            ManifestApiMode::Legacy => {
                let mut headers = vec![];
                if let Some(etag) =
                    cached_for_channel.as_ref().and_then(|c| c.etag.clone())
                {
                    headers.push(("if-none-match".to_string(), etag));
                }
                (
                    format!("{}/manifest", self.base_url.trim_end_matches('/')),
                    headers,
                )
            }
        };

        let req = HttpRequest {
            method: "GET".to_string(),
            url,
            headers,
            body: None,
        };
        let resp = match self.backend.execute(req).await {
            Ok(resp) => resp,
            Err(err) => {
                return match cached_for_channel {
                    Some(cache) => Ok(self.state_info(ManifestSource::Cached, &cache)),
                    None => Err(err),
                }
            }
        };
        let status = resp.status;
        let resp_headers = resp.headers.clone();
        if status == 304 {
            return match cached_for_channel {
                Some(cache_ref) => {
                    let mut cache = cache_ref.clone();
                    cache.fetched_at_ms = self.clock.now_ms();
                    self.write_cache(key, &cache).await?;
                    Ok(self.state_info(ManifestSource::Fresh, &cache))
                }
                None => Err(classify_http_status(status, &resp_headers)),
            };
        }
        if !(200..300).contains(&status) {
            let err = classify_http_status(status, &resp_headers);
            // Сеть/5xx с кэшем — честный Cached; прочие статусы пробрасываем.
            if err.kind == ErrorKind::NetworkTransient {
                if let Some(cache) = cached_for_channel {
                    return Ok(self.state_info(ManifestSource::Cached, &cache));
                }
            }
            return Err(err);
        }
        let bytes = collect_limited(resp, MAX_MANIFEST_BYTES).await;
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(err) => {
                return match cached_for_channel {
                    Some(cache) => Ok(self.state_info(ManifestSource::Cached, &cache)),
                    None => Err(err),
                }
            }
        };
        let manifest = match self.mode {
            ManifestApiMode::New => parse_manifest(&bytes)?,
            ManifestApiMode::Legacy => parse_legacy_manifest(&bytes, key, channel)?,
        };
        if self.mode == ManifestApiMode::New {
            if !manifest.server_id.is_empty() && manifest.server_id != key.server_id {
                return Err(DomainError::new(
                    ErrorKind::IntegrityMismatch,
                    "manifest.server_mismatch",
                    false,
                ));
            }
            if !manifest.channel.is_empty() && manifest.channel != channel {
                return Err(DomainError::new(
                    ErrorKind::IntegrityMismatch,
                    "manifest.server_mismatch",
                    false,
                ));
            }
        }
        let etag = resp_headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("etag"))
            .map(|(_, value)| value.clone());
        // Нормализуем server_id/channel в хранимом манифесте (legacy их не шлёт).
        let mut manifest = manifest;
        if manifest.server_id.is_empty() {
            manifest.server_id = key.server_id.clone();
        }
        if manifest.channel.is_empty() {
            manifest.channel = channel.to_string();
        }
        let cache = ManifestCache {
            fetched_at_ms: self.clock.now_ms(),
            etag,
            server_id: key.server_id.clone(),
            manifest,
        };
        self.write_cache(key, &cache).await?;
        Ok(self.state_info(ManifestSource::Fresh, &cache))
    }
}
