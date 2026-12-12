//! NewsService: лента из Admin API (`/news/all`) и картинки постов.

use std::sync::Arc;
use std::time::Duration;

use tonic::{Request, Response, Status};

use crate::backend::{classify_http_status, BackendClient};
use crate::diagnostics::swr::Swr;
use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::http::{collect_limited, HttpRequest};
use crate::proto::news_service_server::NewsService;
use crate::proto::{Empty, NewsImage, NewsImageRequest, NewsList, NewsPost};
use crate::services::error_map::domain_to_status;

const FEED_TTL: Duration = Duration::from_secs(60);
const FEED_KEEP: Duration = Duration::from_secs(24 * 3600);
const MAX_FEED_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 3 * 1024 * 1024;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct WirePost {
    id: i64,
    title: String,
    markdown: String,
    #[serde(default)]
    author_name: String,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    created_at: String,
}

pub struct NewsServiceImpl {
    backend: Arc<BackendClient>,
    server_url: String,
    feed: Arc<Swr<Vec<NewsPost>>>,
}

impl NewsServiceImpl {
    pub fn new(backend: Arc<BackendClient>, server_url: String) -> Self {
        Self { backend, server_url, feed: Arc::default() }
    }

    async fn get(backend: &BackendClient, url: String, max: u64) -> Result<Vec<u8>> {
        let response = backend
            .execute(HttpRequest { method: "GET".to_string(), url, headers: vec![], body: None })
            .await?;
        if response.status != 200 {
            return Err(classify_http_status(response.status, &response.headers));
        }
        collect_limited(response, max).await
    }

    pub async fn posts(&self) -> Result<Vec<NewsPost>> {
        let url = format!("{}/news/all", self.server_url.trim_end_matches('/'));
        let backend = self.backend.clone();
        self.feed
            .get(FEED_TTL, FEED_KEEP, move || async move {
                parse(&Self::get(&backend, url, MAX_FEED_BYTES).await?)
            })
            .await
    }

    /// Хост картинки берётся из самой ссылки: приватные адреса и не-https
    /// отсекает `BackendClient`.
    async fn image(&self, url: String) -> Result<Vec<u8>> {
        let host = url::Url::parse(&url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .ok_or_else(|| DomainError::new(ErrorKind::InvalidInput, "news.bad_image_url", false))?;
        Self::get(&self.backend.with_hosts_replaced(vec![host]), url, MAX_IMAGE_BYTES).await
    }
}

fn parse(bytes: &[u8]) -> Result<Vec<NewsPost>> {
    let posts: Vec<WirePost> = serde_json::from_slice(bytes)
        .map_err(|_| DomainError::new(ErrorKind::InvalidInput, "news.parse", false))?;
    Ok(posts
        .into_iter()
        .map(|p| NewsPost {
            id: p.id,
            title: p.title,
            markdown: p.markdown,
            author: p.author_name,
            pinned: p.pinned,
            created_at: p.created_at,
        })
        .collect())
}

#[tonic::async_trait]
impl NewsService for NewsServiceImpl {
    async fn list_news(
        &self,
        _request: Request<Empty>,
    ) -> std::result::Result<Response<NewsList>, Status> {
        let posts = self.posts().await.map_err(domain_to_status)?;
        Ok(Response::new(NewsList { posts }))
    }

    async fn get_news_image(
        &self,
        request: Request<NewsImageRequest>,
    ) -> std::result::Result<Response<NewsImage>, Status> {
        let data = self.image(request.into_inner().url).await.map_err(domain_to_status)?;
        Ok(Response::new(NewsImage { data }))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_the_admin_feed() {
        let feed = br#"[{"id":1,"title":"T","markdown":"**m**","authorName":"Z","pinned":true,"createdAt":"2026-07-24T01:35:32Z","updatedAt":"x"}]"#;
        let posts = super::parse(feed).unwrap();
        assert_eq!((posts[0].id, posts[0].author.as_str(), posts[0].pinned), (1, "Z", true));
        assert!(super::parse(b"{}").is_err());
    }
}
