//! «Отдай прошлое сразу, обнови в фоне»: экран клиента не ждёт сервер, если
//! ответ уже когда-то приходил. Ошибка обновления старое значение не стирает.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

use super::CheapClone;

pub struct Swr<T> {
    slot: Mutex<Option<(Instant, T)>>,
    refreshing: AtomicBool,
    failed: AtomicBool,
}

impl<T> Default for Swr<T> {
    fn default() -> Self {
        Self { slot: Mutex::new(None), refreshing: AtomicBool::new(false), failed: AtomicBool::new(false) }
    }
}

impl<T: Clone + Send + 'static> Swr<T> {
    /// Последнее обновление не удалось: отданное значение устарело.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// Моложе `ttl` — из кэша; старше, но моложе `keep` — из кэша и обновление
    /// в фоне; иначе ждём запрос. Параллельные первые вызовы ждут один запрос.
    pub async fn get<F, Fut, E>(self: &Arc<Self>, ttl: Duration, keep: Duration, fetch: F) -> Result<T, E>
    where
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<T, E>> + Send,
        E: Send,
    {
        let mut slot = self.slot.lock().await;
        if let Some((at, value)) = slot.as_ref().map(|(at, value)| (*at, value.cheap_clone())) {
            if at.elapsed() < ttl {
                return Ok(value);
            }
            if at.elapsed() < keep {
                drop(slot);
                if !self.refreshing.swap(true, Ordering::SeqCst) {
                    let cache = self.clone();
                    tokio::spawn(async move {
                        match fetch().await {
                            Ok(fresh) => {
                                *cache.slot.lock().await = Some((Instant::now(), fresh));
                                cache.failed.store(false, Ordering::Relaxed);
                            }
                            Err(_) => cache.failed.store(true, Ordering::Relaxed),
                        }
                        cache.refreshing.store(false, Ordering::SeqCst);
                    });
                }
                return Ok(value);
            }
        }
        let value = fetch().await?;
        *slot = Some((Instant::now(), value.cheap_clone()));
        self.failed.store(false, Ordering::Relaxed);
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn serves_old_value_and_refreshes_behind() {
        let cache: Arc<Swr<u32>> = Arc::default();
        let long = Duration::from_secs(60);
        let now = Duration::ZERO;
        assert_eq!(cache.get(now, long, || async { Ok::<_, ()>(1) }).await, Ok(1));
        assert_eq!(cache.get(now, long, || async { Ok::<_, ()>(2) }).await, Ok(1));
        tokio::task::yield_now().await;
        assert_eq!(cache.get(long, long, || async { Ok::<_, ()>(3) }).await, Ok(2));
        assert_eq!(cache.get(now, long, || async { Err(()) }).await, Ok(2));
        tokio::task::yield_now().await;
        assert!(cache.failed());
    }
}
