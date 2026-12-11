//! Живой лог ядра (LogService.SubscribeLogs).

use std::sync::Arc;
use std::time::Duration;

use tonic::transport::Channel;

use super::proto::{self, *};
use super::*;

pub(crate) async fn follow(shared: Arc<Shared>, channel: Channel) {
    let mut cursor = 0;
    loop {
        if shared.snapshot().link == LinkStatus::Up {
            let mut client = log_service_client::LogServiceClient::new(channel.clone());
            let message = LogSubscribeRequest { filter: None, cursor_seq: cursor };
            if let Ok(response) = client.subscribe_logs(message).await {
                let mut stream = response.into_inner();
                while let Ok(Some(entry)) = stream.message().await {
                    cursor = entry.seq + 1;
                    shared.push_log(line(entry));
                }
            }
        } else {
            // Новый процесс ядра начинает нумерацию заново.
            cursor = 0;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

pub(crate) fn line(entry: proto::LogEntry) -> LogLine {
    let level = match entry.level() {
        LogLevel::Error => LineLevel::Error,
        LogLevel::Warn => LineLevel::Warn,
        LogLevel::Debug | LogLevel::Trace => LineLevel::Debug,
        LogLevel::Info | LogLevel::Unspecified => LineLevel::Info,
    };
    LogLine {
        timestamp_ms: entry.timestamp_ms,
        level,
        from_game: entry.source() == proto::LogSource::Game,
        target: entry.target,
        message: entry.message,
    }
}
