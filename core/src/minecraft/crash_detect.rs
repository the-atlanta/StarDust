//! Классификация исхода игры: краш = ненормальный выход И (fatal signal |
//! nonzero exit | маркер в логе | свежий crash-report). Fatal/маркер
//! перекрывают shutdown-эпилог `Stopping!`; артефакт старше
//! `started_at_ms - 5000` не засчитывается.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchOutcome {
    Normal,
    Crashed { reason: String },
}

#[derive(Debug, Clone)]
pub struct ExitInput {
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub log_tail: Vec<String>,
    pub fresh_crash_report_mtime_ms: Option<i64>,
    pub started_at_ms: i64,
}

const FATAL_SIGNALS: [i32; 3] = [11, 6, 7]; // SIGSEGV, SIGABRT, SIGBUS
const CRASH_MARKERS: [&str; 6] = [
    "EXCEPTION_ACCESS_VIOLATION",
    "SIGSEGV",
    "SIGABRT",
    "SIGBUS",
    "hs_err_pid",
    "A fatal error has been detected",
];

pub fn classify_exit(input: &ExitInput) -> LaunchOutcome {
    if let Some(signal) = input.signal {
        if FATAL_SIGNALS.contains(&signal) {
            return LaunchOutcome::Crashed {
                reason: format!("fatal signal {signal}"),
            };
        }
    }
    for line in &input.log_tail {
        if CRASH_MARKERS.iter().any(|marker| line.contains(marker)) {
            return LaunchOutcome::Crashed {
                reason: format!("crash marker in log: {}", line.trim()),
            };
        }
    }
    if let Some(mtime) = input.fresh_crash_report_mtime_ms {
        if mtime >= input.started_at_ms.saturating_sub(5_000) {
            return LaunchOutcome::Crashed {
                reason: format!("fresh crash report at {mtime}"),
            };
        }
    }
    if let Some(code) = input.exit_code {
        if code != 0 {
            return LaunchOutcome::Crashed {
                reason: format!("exit code {code}"),
            };
        }
    }
    if input.signal.is_some() {
        return LaunchOutcome::Crashed {
            reason: format!("terminated by signal {:?}", input.signal),
        };
    }
    LaunchOutcome::Normal
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(exit_code: Option<i32>, signal: Option<i32>, logs: &[&str]) -> ExitInput {
        ExitInput {
            exit_code,
            signal,
            log_tail: logs.iter().map(|s| s.to_string()).collect(),
            fresh_crash_report_mtime_ms: None,
            started_at_ms: 100_000,
        }
    }

    #[test]
    fn fatal_overrides_shutdown_epilog() {
        let outcome = classify_exit(&input(
            Some(1),
            Some(11),
            &["[main] Stopping!", "fatal error: SIGSEGV"],
        ));
        assert!(matches!(outcome, LaunchOutcome::Crashed { .. }), "{outcome:?}");
    }

    #[test]
    fn clean_shutdown_is_normal() {
        let outcome = classify_exit(&input(Some(0), None, &["[main] Stopping!", "done"]));
        assert_eq!(outcome, LaunchOutcome::Normal);
    }

    #[test]
    fn stale_crash_report_not_attributed() {
        let mut stale = input(Some(0), None, &["Stopping!"]);
        stale.fresh_crash_report_mtime_ms = Some(90_000); // started 100_000, окно 5 c
        assert_eq!(classify_exit(&stale), LaunchOutcome::Normal);

        let mut fresh = input(Some(0), None, &["Stopping!"]);
        fresh.fresh_crash_report_mtime_ms = Some(99_000);
        assert!(matches!(classify_exit(&fresh), LaunchOutcome::Crashed { .. }));
    }

    #[test]
    fn nonzero_exit_without_markers_is_crashed() {
        let outcome = classify_exit(&input(Some(3), None, &["something broke"]));
        assert!(matches!(outcome, LaunchOutcome::Crashed { .. }));
    }
}
