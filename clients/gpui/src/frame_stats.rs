//! Gated-инструментация времени кадра.
//!
//! `STARDUST_GPUI_FRAME_STATS=1` → каждые 5 секунд в stderr печатается
//! count/p50/p80/p99/max длительности `HomeView::render` в миллисекундах.
//! Первые 2 секунды после старта отбрасываются как прогрев.
//!
//! Когда переменная выключена, на кадр приходится одна загрузка
//! `OnceLock<bool>` и ветка - измеримой цены нет.

use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

static ENABLED: OnceLock<bool> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();
static SAMPLES: Mutex<Vec<f32>> = Mutex::new(Vec::new());
static LAST_FLUSH: Mutex<Option<Instant>> = Mutex::new(None);

/// Включена ли статистика (env читается один раз).
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| {
        crate::env_gate::var("STARDUST_GPUI_FRAME_STATS").as_deref() == Some("1")
    })
}

/// Записать длительность кадра; при выключенной статистике - no-op.
pub fn record(elapsed: Duration) {
    if !enabled() {
        return;
    }
    let start = START.get_or_init(Instant::now);
    if start.elapsed() < Duration::from_secs(2) {
        return; // прогрев
    }

    let mut samples = SAMPLES.lock().expect("frame stats poisoned");
    samples.push(elapsed.as_secs_f32() * 1000.);

    let mut last_flush = LAST_FLUSH.lock().expect("frame stats poisoned");
    let now = Instant::now();
    let due = last_flush
        .map(|last| now.duration_since(last) >= Duration::from_secs(5))
        .unwrap_or(true);
    if !due {
        return;
    }
    *last_flush = Some(now);

    let mut values = std::mem::take(&mut *samples);
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let percentile = |p: f32| values[((values.len() as f32 - 1.) * p) as usize];
    eprintln!(
        "[frame-stats] count={} p50={:.3}ms p80={:.3}ms p99={:.3}ms max={:.3}ms",
        values.len(),
        percentile(0.5),
        percentile(0.8),
        percentile(0.99),
        values.last().copied().unwrap_or(0.)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_are_off_without_env() {
        // В тестовом процессе STARDUST_GPUI_FRAME_STATS не задан.
        if std::env::var("STARDUST_GPUI_FRAME_STATS").is_err() {
            assert!(!enabled());
        }
    }
}
