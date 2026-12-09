//! Тонкий proto-адаптер логов: `LogHub` (ring + подписка) → server-stream
//! `LogEntry`. Ошибка компиляции фильтра возвращается `domain_to_status`
//! до начала стрима — никогда не пустой поток вместо ошибки.

use std::pin::Pin;
use std::sync::Arc;

use futures_util::Stream;
use tonic::{Request, Response, Status};

use crate::logs::{
    LogFilter as DomainLogFilter, LogHub, LogLevelDomain, LogRecord, LogSourceDomain,
};
use crate::proto::log_service_server::LogService;
use crate::proto::{
    LogEntry as LogEntryProto, LogFilter as LogFilterProto, LogLevel, LogSource,
    LogSubscribeRequest,
};
use crate::services::error_map::domain_to_status;

#[derive(Clone)]
pub struct LogServiceImpl {
    hub: Arc<LogHub>,
}

impl LogServiceImpl {
    pub fn new(hub: Arc<LogHub>) -> Self {
        Self { hub }
    }
}

fn level_to_proto(level: LogLevelDomain) -> i32 {
    let proto = match level {
        LogLevelDomain::Debug => LogLevel::Debug,
        LogLevelDomain::Info => LogLevel::Info,
        LogLevelDomain::Warn => LogLevel::Warn,
        LogLevelDomain::Error => LogLevel::Error,
    };
    proto as i32
}

fn level_from_proto(value: i32) -> Option<LogLevelDomain> {
    if value == LogLevel::Debug as i32 {
        Some(LogLevelDomain::Debug)
    } else if value == LogLevel::Info as i32 {
        Some(LogLevelDomain::Info)
    } else if value == LogLevel::Warn as i32 {
        Some(LogLevelDomain::Warn)
    } else if value == LogLevel::Error as i32 {
        Some(LogLevelDomain::Error)
    } else {
        None
    }
}

fn source_to_proto(source: LogSourceDomain) -> i32 {
    let proto = match source {
        LogSourceDomain::Core => LogSource::Core,
        LogSourceDomain::Game => LogSource::Game,
        LogSourceDomain::Installer => LogSource::Installer,
    };
    proto as i32
}

fn source_from_proto(value: i32) -> Option<LogSourceDomain> {
    if value == LogSource::Core as i32 {
        Some(LogSourceDomain::Core)
    } else if value == LogSource::Game as i32 {
        Some(LogSourceDomain::Game)
    } else if value == LogSource::Installer as i32 {
        Some(LogSourceDomain::Installer)
    } else {
        None
    }
}

pub fn record_to_proto(record: &LogRecord) -> LogEntryProto {
    LogEntryProto {
        timestamp_ms: record.timestamp_ms,
        level: level_to_proto(record.level),
        target: record.target.clone(),
        message: record.message.clone(),
        source: source_to_proto(record.source),
        operation_id: record.operation_id.clone(),
        instance_key: record.instance_key.clone(),
        session_id: record.session_id.clone(),
        seq: record.seq,
    }
}

fn to_domain_filter(filter: Option<LogFilterProto>) -> DomainLogFilter {
    match filter {
        Some(filter) => DomainLogFilter {
            min_level: filter.min_level.and_then(level_from_proto),
            source: filter.source.and_then(source_from_proto),
            query: filter.query,
            regex: filter.regex,
        },
        None => DomainLogFilter::default(),
    }
}

#[tonic::async_trait]
impl LogService for LogServiceImpl {
    type SubscribeLogsStream =
        Pin<Box<dyn Stream<Item = Result<LogEntryProto, Status>> + Send>>;

    async fn subscribe_logs(
        &self,
        request: Request<LogSubscribeRequest>,
    ) -> Result<Response<Self::SubscribeLogsStream>, Status> {
        let request = request.into_inner();
        let compiled = to_domain_filter(request.filter)
            .compile()
            .map_err(domain_to_status)?;
        let rx = self.hub.subscribe(compiled, request.cursor_seq);
        let stream = futures_util::stream::unfold(rx, |mut receiver| async move {
            receiver
                .recv()
                .await
                .map(|record| (Ok(record_to_proto(&record)), receiver))
        });
        Ok(Response::new(Box::pin(stream)))
    }
}

#[cfg(test)]
mod tests {
    use prost::Message as _;

    use super::*;
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::FakeFileSystem;
    use crate::ports::FileSystem;

    #[tokio::test]
    async fn invalid_regex_filter_is_typed_error_before_stream() {
        let fs: Arc<dyn FileSystem> = Arc::new(FakeFileSystem::new());
        let hub = Arc::new(LogHub::new(
            Arc::new(ManualClock::new(0)),
            fs,
            std::path::PathBuf::from("logs/core.log"),
        ));
        let service = LogServiceImpl::new(hub);
        let result = service
            .subscribe_logs(Request::new(LogSubscribeRequest {
                filter: Some(LogFilterProto {
                    query: Some("[".to_string()),
                    regex: true,
                    ..Default::default()
                }),
                cursor_seq: 0,
            }))
            .await;
        let status = match result {
            Ok(_) => panic!("невалидный regex обязан давать ошибку, а не стрим"),
            Err(status) => status,
        };
        assert_eq!(status.code(), tonic::Code::InvalidArgument);
        let info = crate::proto::ErrorInfo::decode(status.details()).unwrap();
        assert_eq!(info.code, "logs.invalid_filter");
    }
}
