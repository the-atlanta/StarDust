//! Значение со сроком годности: не чаще одного получения за срок.

use std::future::Future;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

use super::CheapClone;

pub struct TtlCache<T> {
    slot: Mutex<Option<(Instant, T)>>,
}

impl<T> Default for TtlCache<T> {
    fn default() -> Self {
        Self { slot: Mutex::new(None) }
    }
}

impl<T: Clone> TtlCache<T> {
    /// Свежее значение из кэша или результат `fetch`. Параллельные вызовы
    /// ждут один и тот же запрос.
    pub async fn get<F, Fut>(&self, ttl: Duration, fetch: F) -> T
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = T>,
    {
        let mut slot = self.slot.lock().await;
        if let Some((at, value)) = &*slot {
            if at.elapsed() < ttl {
                return value.cheap_clone();
            }
        }
        let value = fetch().await;
        *slot = Some((Instant::now(), value.cheap_clone()));
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn fetches_once_per_period() {
        let cache = TtlCache::default();
        let long = Duration::from_secs(60);
        assert_eq!(cache.get(long, || async { 1 }).await, 1);
        assert_eq!(cache.get(long, || async { 2 }).await, 1);
        assert_eq!(cache.get(Duration::ZERO, || async { 3 }).await, 3);
    }
}
