//! Строки лога из ядра.

use super::*;
use crate::core_link::{LineLevel, LogLine};

impl LogsView {
    /// `lines` - буфер связи, `received` - сколько строк принято всего.
    /// «Stop» замораживает список, «Clear» прячет всё принятое до нажатия.
    pub(crate) fn set_data(
        &mut self,
        lines: &[LogLine],
        received: u64,
        path: String,
        cx: &mut Context<Self>,
    ) {
        if self.log_path.as_ref() != path {
            self.log_path = path.into();
            cx.notify();
        }
        if self.paused || received == self.received {
            return;
        }
        // Ядро перезапустилось: счётчики начались заново.
        if received < self.received {
            self.cleared_at = 0;
        }
        self.received = received;
        let visible = (received - self.cleared_at).min(lines.len() as u64) as usize;
        self.entries = lines[lines.len() - visible..].iter().map(entry).collect();
        cx.notify();
    }

    pub(crate) fn clear(&mut self) {
        self.cleared_at = self.received;
        self.entries.clear();
    }
}

fn entry(line: &LogLine) -> LogEntry {
    let seconds = line.timestamp_ms.div_euclid(1000);
    let (hour, minute) = local_time(seconds);
    LogEntry {
        time: format!(
            "{hour:02}:{minute:02}:{:02}.{:03}",
            seconds.rem_euclid(60),
            line.timestamp_ms.rem_euclid(1000)
        )
        .into(),
        level: match line.level {
            LineLevel::Error => Level::Error,
            LineLevel::Warn => Level::Warn,
            LineLevel::Info => Level::Info,
            LineLevel::Debug => Level::Debug,
        },
        source: if line.from_game { LogSource::Game } else { LogSource::Launcher },
        module: line.target.clone().into(),
        message: line.message.clone().into(),
    }
}

/// Локальные (час, минута).
fn local_time(epoch: i64) -> (i32, i32) {
    crate::platform::local_tm(epoch).map_or((0, 0), |tm| (tm.tm_hour, tm.tm_min))
}
