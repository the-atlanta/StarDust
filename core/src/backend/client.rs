use super::*;

pub struct BackendClient {
    transport: Arc<dyn HttpClient>,
    policy: AllowlistPolicy,
    resolver: Arc<dyn DnsResolver>,
}

impl BackendClient {
    pub fn new(
        transport: Arc<dyn HttpClient>,
        policy: AllowlistPolicy,
        resolver: Arc<dyn DnsResolver>,
    ) -> Self {
        Self {
            transport,
            policy,
            resolver,
        }
    }

    pub fn policy(&self) -> &AllowlistPolicy {
        &self.policy
    }

    /// Клон с расширенным allowlist (Task 3b: `manifest.cdn_hosts`
    /// добавляются на каждую загрузку, базовая политика не мутируется).
    /// Клон с полностью заменённым allowlist хостов (тот же транспорт и
    /// резолвер; `allow_private_dev` сохраняется). Нужен прокси карты:
    /// апстрим-хост известен только из настроек в рантайме.
    pub fn with_hosts_replaced(&self, hosts: Vec<String>) -> Arc<Self> {
        Arc::new(Self::new(
            self.transport.clone(),
            AllowlistPolicy {
                allowed_hosts: hosts,
                allow_private_dev: self.policy.allow_private_dev,
            },
            self.resolver.clone(),
        ))
    }

    pub fn with_extra_hosts(&self, hosts: &[String]) -> Arc<Self> {
        Arc::new(Self::new(
            self.transport.clone(),
            self.policy.with_extra_hosts(hosts),
            self.resolver.clone(),
        ))
    }

    /// До 5 редиректов; на каждом hop — DNS-резолв, запрет private после
    /// резолва и валидация URL. 301/302/303 переводят запрос в GET без тела;
    /// тела стримятся одноразово, поэтому 307/308 после body-запроса тело
    /// не повторяют (метод сохраняется, тело пусто).
    pub async fn execute(&self, mut req: HttpRequest) -> Result<HttpResponse> {
        let mut redirects_done = 0usize;
        loop {
            let parsed = url::Url::parse(&req.url).map_err(|_| invalid_url())?;
            let host = parsed.host_str().ok_or_else(invalid_url)?.to_string();
            let ips = match self.resolver.resolve(&host).await {
                Ok(ips) => ips,
                Err(err) => {
                    tracing::trace!(host = %host, code = %err.code, "backend hop: resolve failed");
                    return Err(err);
                }
            };
            tracing::trace!(
                host = %host,
                path = %parsed.path(),
                ips = ips.len(),
                redirect_hop = redirects_done,
                "backend hop: resolved"
            );
            if let Err(err) = check_resolved_not_private(&ips, self.policy.allow_private_dev).await {
                tracing::trace!(host = %host, code = %err.code, decision = "reject private resolved address", "backend hop: blocked");
                return Err(err);
            }
            if let Err(err) = self.policy.validate_url(&req.url) {
                tracing::trace!(host = %host, code = %err.code, decision = "reject by allowlist", "backend hop: blocked");
                return Err(err);
            }

            let prev_method = req.method.clone();
            let prev_headers = req.headers.clone();
            let resp = match self.transport.execute_once(req).await {
                Ok(resp) => resp,
                Err(err) => {
                    tracing::trace!(host = %host, code = %err.code, "backend hop: transport failed");
                    return Err(err);
                }
            };

            tracing::trace!(host = %host, status = resp.status, "backend hop: response");
            let is_redirect = matches!(resp.status, 301 | 302 | 303 | 307 | 308);
            if !is_redirect {
                return Ok(resp);
            }
            let location = resp
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value.clone());
            let Some(location) = location else {
                return Ok(resp);
            };
            tracing::trace!(host = %host, status = resp.status, redirect_hop = redirects_done + 1, decision = "follow redirect", "backend hop: redirect");
            if redirects_done >= 5 {
                return Err(DomainError::new(
                    ErrorKind::NetworkPermanent,
                    "net.too_many_redirects",
                    false,
                ));
            }
            redirects_done += 1;

            let new_url = parsed.join(&location).map_err(|_| {
                DomainError::new(ErrorKind::NetworkPermanent, "net.bad_redirect", false)
            })?;
            // При смене хоста чувствительные заголовки не утекают на чужой hop.
            let host_changed = new_url.host_str() != parsed.host_str();
            let headers = if host_changed {
                prev_headers
                    .into_iter()
                    .filter(|(name, _)| {
                        !name.eq_ignore_ascii_case("authorization")
                            && !name.eq_ignore_ascii_case("cookie")
                    })
                    .collect()
            } else {
                prev_headers
            };
            let method = if matches!(resp.status, 301 | 302 | 303) {
                "GET".to_string()
            } else {
                prev_method
            };
            req = HttpRequest {
                method,
                url: new_url.to_string(),
                headers,
                body: None,
            };
        }
    }

    pub async fn execute_json<T: serde::de::DeserializeOwned>(
        &self,
        req: HttpRequest,
        max_bytes: u64,
    ) -> Result<T> {
        let resp = self.execute(req).await?;
        let status = resp.status;
        let headers = resp.headers.clone();
        let bytes = collect_limited(resp, max_bytes).await?;
        if !(200..300).contains(&status) {
            return Err(classify_http_status(status, &headers));
        }
        serde_json::from_slice(&bytes).map_err(|_| {
            DomainError::new(ErrorKind::IntegrityMismatch, "http.bad_json", false)
        })
    }
}

