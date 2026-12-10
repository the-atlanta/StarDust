//! Demo LogService: пачка фикстурных записей в начале стрима, дальше — тишина.

use std::pin::Pin;

use futures_util::{Stream, StreamExt as _};
use tonic::{Request, Response, Status};

use super::DEMO_TIMESTAMP_MS;
use crate::proto::log_service_server::LogService;
use crate::proto::{LogEntry, LogLevel, LogSource, LogSubscribeRequest};

#[derive(Clone, Default)]
pub struct DemoLogService;

fn entry(seq: u64, message: &str) -> LogEntry {
    LogEntry {
        timestamp_ms: DEMO_TIMESTAMP_MS + seq as i64,
        level: LogLevel::Info as i32,
        target: "stardust::demo".to_string(),
        message: message.to_string(),
        source: LogSource::Core as i32,
        operation_id: None,
        instance_key: None,
        session_id: None,
        seq,
    }
}

#[tonic::async_trait]
impl LogService for DemoLogService {
    type SubscribeLogsStream = Pin<Box<dyn Stream<Item = Result<LogEntry, Status>> + Send>>;

    async fn subscribe_logs(
        &self,
        _request: Request<LogSubscribeRequest>,
    ) -> Result<Response<Self::SubscribeLogsStream>, Status> {
        let fixtures = futures_util::stream::iter([
            Ok(entry(1, "stardust-core starting (demo mode)")),
            Ok(entry(2, "demo manifest ready")),
            Ok(entry(3, "demo sync succeeded")),
        ]);
        let stream = fixtures.chain(futures_util::stream::pending());
        Ok(Response::new(Box::pin(stream)))
    }
}
