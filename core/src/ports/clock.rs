//! Порт времени. Тесты не спят по-настоящему: `ManualClock` двигает
//! виртуальное время, `sleep` мгновенно продвигает `now_ms`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;

#[async_trait]
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
    async fn sleep(&self, d: Duration);
}

#[derive(Debug, Default)]
pub struct SystemClock;

#[async_trait]
impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_millis() as i64,
            Err(_) => 0,
        }
    }

    async fn sleep(&self, d: Duration) {
        tokio::time::sleep(d).await;
    }
}

#[derive(Debug, Clone)]
pub struct ManualClock {
    now: Arc<Mutex<i64>>,
}

impl ManualClock {
    pub fn new(start_ms: i64) -> Self {
        Self {
            now: Arc::new(Mutex::new(start_ms)),
        }
    }

    pub fn advance_ms(&self, delta_ms: i64) {
        let mut now = self.now.lock().expect("ManualClock mutex отравлен");
        *now += delta_ms;
    }

    pub fn advance_to(&self, ms: i64) {
        let mut now = self.now.lock().expect("ManualClock mutex отравлен");
        *now = ms;
    }
}

impl Default for ManualClock {
    fn default() -> Self {
        Self::new(0)
    }
}

#[async_trait]
impl Clock for ManualClock {
    fn now_ms(&self) -> i64 {
        *self.now.lock().expect("ManualClock mutex отравлен")
    }

    async fn sleep(&self, d: Duration) {
        self.advance_ms(d.as_millis() as i64);
        // Уступаем runtime: виртуальный сон не должен голодать другие задачи
        // на current-thread (polling-циклы иначе крутят миллион итераций).
        tokio::task::yield_now().await;
    }
}
