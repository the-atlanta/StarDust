//! Лента новостей из NewsService.

use tonic::transport::Channel;

use super::poll::{error_text, request};
use super::proto::*;
use super::*;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Post {
    pub id: i64,
    pub title: String,
    pub markdown: String,
    pub author: String,
    pub pinned: bool,
    /// RFC 3339.
    pub created_at: String,
}

pub(crate) async fn poll(shared: &Shared, channel: &Channel) {
    let mut client = news_service_client::NewsServiceClient::new(channel.clone())
        .max_decoding_message_size(4 << 20);
    match client.list_news(request(Empty {}, 20)).await {
        Ok(value) => {
            let posts = value
                .into_inner()
                .posts
                .into_iter()
                .map(|p| Post {
                    id: p.id,
                    title: p.title,
                    markdown: p.markdown,
                    author: p.author,
                    pinned: p.pinned,
                    created_at: p.created_at,
                })
                .collect();
            shared.update(|s| {
                s.news = Some(posts);
                s.news_error = None;
            });
        }
        Err(status) => shared.update(|s| s.news_error = Some(error_text(&status))),
    }
}
