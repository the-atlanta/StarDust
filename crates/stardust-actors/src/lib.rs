//! stardust-actors — каркас акторной модели (SPEC §2.3).
//!
//! Подсистемы — акторы со своим mailbox; ноль shared mutable state;
//! крах одного актора не роняет лаунчер (panic=unwind + супервизия
//! JoinError — ревью №6). Рантайм: tokio current_thread.
//!
//! M0: каркас (Actor, Address, Supervisor). Конкретные акторы
//! (Auth/Sync/Java/Game/Update/Skin/Net/Ui) — в stardust-core по этапам M2+.

#![forbid(unsafe_code)]

use std::fmt;
use std::panic::AssertUnwindSafe;

use futures_lite::future::FutureExt;
use tokio::sync::mpsc;

/// Сообщение в mailbox актора. Box — чтобы разнородные сообщения
/// не раздували enum команд (полнота типов — на уровне акторов).
pub type Envelope<A> = <A as Actor>::Message;

/// Актор: состояние + обработчик сообщений.
pub trait Actor: Sized + Send + 'static {
    /// Тип сообщений mailbox'а.
    type Message: Send + 'static;
    /// Контекст (зависимости актора: seams, журнал, адреса соседей).
    type Context: Send;

    /// Обработать одно сообщение. Ошибка — актор останавливается,
    /// супервизор решает судьбу (лог/перезапуск); процесс живёт.
    fn handle(
        &mut self,
        msg: Self::Message,
        ctx: &mut Self::Context,
    ) -> impl std::future::Future<Output = Result<(), ActorError>> + Send;

    /// Вызывается супервизором при остановке (штатной или по панике).
    fn on_stop(&mut self, _ctx: &mut Self::Context) {}
}

/// Ошибка обработчика актора.
#[derive(Debug)]
pub struct ActorError {
    pub message: String,
}

impl fmt::Display for ActorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ActorError {}

impl ActorError {
    pub fn msg(message: impl Into<String>) -> Self {
        ActorError { message: message.into() }
    }
}

/// Адрес актора: клон дёшев, шлёт в mailbox.
pub struct Address<A: Actor> {
    tx: mpsc::UnboundedSender<Envelope<A>>,
}

// Клонирование руками: derive(Clone) потребовал бы A: Clone, что ложно.
impl<A: Actor> Clone for Address<A> {
    fn clone(&self) -> Self {
        Address { tx: self.tx.clone() }
    }
}

impl<A: Actor> Address<A> {
    /// Отправить сообщение. Ошибка = актора нет (mailbox закрыт).
    pub fn send(&self, msg: Envelope<A>) -> Result<(), ActorError> {
        self.tx.send(msg).map_err(|_| ActorError::msg("актор остановлен"))
    }
}

/// Ручка запущенного актора: адрес + JoinHandle для супервизора.
pub struct ActorHandle<A: Actor> {
    pub address: Address<A>,
    join: tokio::task::JoinHandle<ActorStop>,
}

/// Причина остановки актора.
#[derive(Debug)]
pub enum ActorStop {
    /// Mailbox закрыт, очередь вычерпана — штатное завершение.
    MailboxClosed,
    /// Обработчик вернул ошибку.
    Failed(ActorError),
    /// Паника в обработчике (unwind пойман супервизором; процесс живёт —
    /// ревью №6, SPEC §2.3).
    Panicked(String),
}

impl fmt::Display for ActorStop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActorStop::MailboxClosed => write!(f, "mailbox закрыт"),
            ActorStop::Failed(e) => write!(f, "ошибка обработчика: {e}"),
            ActorStop::Panicked(p) => write!(f, "паника: {p}"),
        }
    }
}

/// Супервизор: запускает акторов, следит за остановками.
/// Крах актора не роняет лаунчер — ловим JoinError/панику здесь.
pub struct Supervisor {
    name: &'static str,
}

impl Supervisor {
    pub fn new(name: &'static str) -> Self {
        Supervisor { name }
    }

    /// Запустить актора в current_thread-рантайме (tokio::task::spawn_local
    /// требует LocalSet — вызывающий обязан быть внутри LocalSet).
    pub fn spawn<A: Actor>(
        &self,
        mut actor: A,
        mut ctx: A::Context,
    ) -> ActorHandle<A> {
        let (tx, mut rx) = mpsc::unbounded_channel::<Envelope<A>>();
        let supervisor_name = self.name;
        let join = tokio::task::spawn_local(async move {
            loop {
                let msg = match rx.recv().await {
                    Some(m) => m,
                    None => return ActorStop::MailboxClosed,
                };
                // Паника обработчика ловится здесь: процесс не падает,
                // супервизор получает ActorStop::Panicked.
                let result = futures_util_catch_unwind(&mut actor, &mut ctx, msg).await;
                match result {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        actor.on_stop(&mut ctx);
                        return ActorStop::Failed(e);
                    }
                    Err(panic_msg) => {
                        actor.on_stop(&mut ctx);
                        return ActorStop::Panicked(panic_msg);
                    }
                }
            }
        });
        let _ = supervisor_name; // имя пригодится в телеметрии остановок (M8)
        ActorHandle { address: Address { tx }, join }
    }

    /// Ждать завершения актора; JoinError (cancel/паника таски вне
    /// обработчика) разворачивается в ActorStop. Из цикла супервизии.
    pub async fn join<A: Actor>(handle: ActorHandle<A>) -> ActorStop {
        match handle.join.await {
            Ok(stop) => stop,
            Err(join_err) => ActorStop::Panicked(format!("таск актора: {join_err}")),
        }
    }
}

/// Обёртка catch_unwind вокруг async handle: паника актора -> строка.
async fn futures_util_catch_unwind<A: Actor>(
    actor: &mut A,
    ctx: &mut A::Context,
    msg: Envelope<A>,
) -> Result<Result<(), ActorError>, String> {
    let fut = actor.handle(msg, ctx);
    // AssertUnwindSafe: актор — наш код; нарушение инвариантов после паники
    // обрабатывается остановкой актора, а не продолжением работы.
    AssertUnwindSafe(fut).catch_unwind().await.map_err(panic_to_string)
}

fn panic_to_string(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "неизвестная паника".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    struct Counter {
        count: Arc<AtomicU64>,
    }

    enum CounterMsg {
        Add(u64),
        Boom,
    }

    impl Actor for Counter {
        type Message = CounterMsg;
        type Context = ();

        async fn handle(&mut self, msg: CounterMsg, _ctx: &mut ()) -> Result<(), ActorError> {
            match msg {
                CounterMsg::Add(n) => {
                    self.count.fetch_add(n, Ordering::SeqCst);
                    Ok(())
                }
                CounterMsg::Boom => panic!("тестовая паника актора"),
            }
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn actor_processes_messages_and_panic_does_not_kill_process() {
        let local = tokio::task::LocalSet::new();
        local
            .run_until(async {
                let count = Arc::new(AtomicU64::new(0));
                let sup = Supervisor::new("test");
                let handle = sup.spawn(Counter { count: count.clone() }, ());
                handle.address.send(CounterMsg::Add(2)).expect("send");
                handle.address.send(CounterMsg::Add(3)).expect("send");
                handle.address.send(CounterMsg::Boom).expect("send");

                let stop = Supervisor::join(handle).await;
                match stop {
                    ActorStop::Panicked(msg) => assert!(msg.contains("тестовая паника")),
                    other => panic!("ожидалась паника, получено {other}"),
                }
                // Процесс жив, актор обработал то, что успел до паники.
                assert_eq!(count.load(Ordering::SeqCst), 5);
            })
            .await;
    }
}
