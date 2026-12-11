//! Поток связи: циклы опроса и исполнение команд.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use tonic::transport::{Channel, Endpoint};

use super::{logs, ops, poll, Command, LinkStatus, Shared};

const FAST: Duration = Duration::from_secs(1);
const SLOW: Duration = Duration::from_secs(10);

pub(crate) fn spawn(shared: Arc<Shared>, address: String) -> mpsc::UnboundedSender<Command> {
    let (sender, receiver) = mpsc::unbounded_channel();
    let thread_shared = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("core-link".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            match runtime {
                Ok(runtime) => runtime.block_on(run(thread_shared, address, receiver)),
                Err(error) => thread_shared.update(|s| {
                    s.link = LinkStatus::Down(format!("Не запустить связь с ядром: {error}"));
                }),
            }
        });
    if let Err(error) = spawned {
        shared.update(|s| s.link = LinkStatus::Down(format!("Не запустить связь с ядром: {error}")));
    }
    sender
}

pub(crate) fn channel(address: &str) -> Result<Channel, tonic::transport::Error> {
    Ok(Endpoint::from_shared(format!("http://{address}"))?
        .connect_timeout(Duration::from_secs(2))
        .connect_lazy())
}

async fn run(shared: Arc<Shared>, address: String, mut commands: mpsc::UnboundedReceiver<Command>) {
    let channel = match channel(&address) {
        Ok(channel) => channel,
        Err(error) => {
            shared.update(|s| s.link = LinkStatus::Down(format!("Неверный адрес ядра: {error}")));
            return;
        }
    };
    let refresh = Arc::new(tokio::sync::Notify::new());
    tokio::spawn(slow_loop(shared.clone(), channel.clone(), refresh.clone()));
    tokio::spawn(logs::follow(shared.clone(), channel.clone()));
    let mut tick = tokio::time::interval(FAST);
    let mut registered = false;
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let was_up = shared.snapshot().link == LinkStatus::Up;
                poll::fast(&shared, &channel, &address).await;
                let now_up = shared.snapshot().link == LinkStatus::Up;
                if !was_up && now_up {
                    refresh.notify_one();
                    if !registered {
                        registered = true;
                        // Регистрируем себя в супервизоре ядра (один раз
                        // на соединение): иначе switch не сможет
                        // безопасно остановить именно этот процесс.
                        let channel = channel.clone();
                        tokio::spawn(async move { ops::register_self(&channel).await });
                    }
                } else if !now_up {
                    registered = false;
                }
            }
            command = commands.recv() => {
                let Some(command) = command else { return };
                let (shared, channel, refresh) = (shared.clone(), channel.clone(), refresh.clone());
                tokio::spawn(async move {
                    ops::run(&shared, &channel, command).await;
                    refresh.notify_one();
                });
            }
        }
    }
}

async fn slow_loop(shared: Arc<Shared>, channel: Channel, refresh: Arc<tokio::sync::Notify>) {
    loop {
        if shared.snapshot().link == LinkStatus::Up {
            poll::slow(&shared, &channel).await;
        }
        tokio::select! {
            _ = tokio::time::sleep(SLOW) => {}
            _ = refresh.notified() => {}
        }
    }
}
