//! Форвард `tracing`-событий (включая trace!) в LogHub: пробы
//! (backend/resolver/handshake) пишут `tracing::trace!`, записи
//! оседают в ring-buffer + файловый sink и уезжают в last-exit.json.
//! Секреты редуцируются тем же `redact`, что и клиентские логи.

use std::sync::{Arc, OnceLock};

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::Context;
use tracing_subscriber::Layer;

use super::{LogHub, LogLevelDomain, LogRecordInput, LogSourceDomain};

static GLOBAL_HUB: OnceLock<Arc<LogHub>> = OnceLock::new();

pub fn set_global_hub(hub: Arc<LogHub>) {
    let _ = GLOBAL_HUB.set(hub);
}

pub fn global_hub() -> Option<Arc<LogHub>> {
    GLOBAL_HUB.get().cloned()
}

pub struct HubForwardLayer {
    hub: Option<Arc<LogHub>>,
}

impl HubForwardLayer {
    /// Слой без зафиксированного хаба: берёт глобальный (ставит serve).
    pub fn global() -> Self {
        Self { hub: None }
    }

    pub fn with_hub(hub: Arc<LogHub>) -> Self {
        Self { hub: Some(hub) }
    }
}

#[derive(Default)]
struct MsgVisitor {
    message: String,
    extra: Vec<String>,
}

impl tracing::field::Visit for MsgVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.extra.push(format!("{}={value:?}", field.name()));
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.extra.push(format!("{}={value}", field.name()));
        }
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.extra.push(format!("{}={value}", field.name()));
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.extra.push(format!("{}={value}", field.name()));
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.extra.push(format!("{}={value}", field.name()));
    }

    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        self.extra.push(format!("{}={value}", field.name()));
    }
}

fn level_of(level: &Level) -> LogLevelDomain {
    match *level {
        Level::TRACE => LogLevelDomain::Trace,
        Level::DEBUG => LogLevelDomain::Debug,
        Level::INFO => LogLevelDomain::Info,
        Level::WARN => LogLevelDomain::Warn,
        Level::ERROR => LogLevelDomain::Error,
    }
}

impl<S: Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>> Layer<S>
    for HubForwardLayer
{
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let Some(hub) = self.hub.clone().or_else(global_hub) else {
            return;
        };
        let meta = event.metadata();
        let mut visitor = MsgVisitor::default();
        event.record(&mut visitor);
        let message = if visitor.extra.is_empty() {
            visitor.message
        } else {
            format!("{} [{}]", visitor.message, visitor.extra.join(" "))
        };
        hub.record(LogRecordInput {
            level: level_of(meta.level()),
            source: LogSourceDomain::Core,
            target: meta.target().to_string(),
            message: super::redact(&message),
            operation_id: None,
            instance_key: None,
            session_id: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logs::{LogFilter, LogLevelDomain as Level};
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::FakeFileSystem;
    use std::path::PathBuf;

    #[test]
    fn trace_events_land_in_hub_and_filter_honors_order() {
        let hub = Arc::new(LogHub::new(
            Arc::new(ManualClock::new(0)),
            Arc::new(FakeFileSystem::new()),
            PathBuf::from("core.log"),
        ));
        use tracing_subscriber::prelude::*;
        let subscriber = tracing_subscriber::registry()
            .with(tracing_subscriber::filter::LevelFilter::TRACE)
            .with(HubForwardLayer::with_hub(hub.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::trace!("probe trace message");
            tracing::info!("plain info");
        });
        let all = hub.snapshot(&LogFilter::default().compile().unwrap(), 10);
        assert!(
            all.iter().any(|r| r.level == Level::Trace && r.message.contains("probe trace message")),
            "trace-запись в Hub: {all:?}"
        );
        let debug_up = hub.snapshot(
            &LogFilter { min_level: Some(Level::Debug), ..Default::default() }.compile().unwrap(),
            10,
        );
        assert!(
            debug_up.iter().all(|r| r.level != Level::Trace),
            "фильтр min=debug исключает trace: {debug_up:?}"
        );
        assert!(debug_up.iter().any(|r| r.level == Level::Info));
    }
}
