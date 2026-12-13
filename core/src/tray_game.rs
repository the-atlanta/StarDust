//! Игра из меню значка: запуск и остановка теми же вызовами, что у клиентов.

use std::path::{Path, PathBuf};

use crate::minecraft::launch::{LaunchActor, LaunchRequestDomain, LaunchSnapshot};
use crate::paths::InstanceKey;

/// Ключ последнего запуска: его выбрал клиент по манифесту, меню повторяет.
const FILE: &str = "last-launch.tsv";

pub(crate) fn remember(root: &Path, req: &LaunchRequestDomain) {
    let k = &req.instance_key;
    let line = format!("{}\t{}\t{}\t{}", k.server_id, k.build_key, k.loader, req.channel);
    if let Err(err) = std::fs::write(root.join(FILE), line) {
        tracing::warn!(%err, "значок: ключ запуска не сохранён");
    }
}

fn parse(line: &str) -> Option<LaunchRequestDomain> {
    let mut parts = line.trim_end().split('\t').map(str::to_string);
    let instance_key = InstanceKey { server_id: parts.next()?, build_key: parts.next()?, loader: parts.next()? };
    Some(LaunchRequestDomain { instance_key, channel: parts.next()? })
}

pub(crate) struct Game {
    pub launch: LaunchActor,
    pub runtime: tokio::runtime::Handle,
    pub root: PathBuf,
}

impl Game {
    pub(crate) fn state(&self) -> LaunchSnapshot {
        self.runtime.block_on(self.launch.state())
    }

    /// Запуск в фоне. `failed` зовётся, когда игру из меню поднять нельзя:
    /// ещё ни разу не запускали или запуск отклонён — пусть покажет лаунчер.
    pub(crate) fn play(&self, failed: impl FnOnce() + Send + 'static) {
        let saved = std::fs::read_to_string(self.root.join(FILE)).ok();
        let Some(req) = saved.as_deref().and_then(parse) else {
            return failed();
        };
        let launch = self.launch.clone();
        self.runtime.spawn(async move {
            if let Err(err) = launch.launch(req).await {
                tracing::warn!(code = %err.code, "значок: игра не запустилась");
                failed();
            }
        });
    }

    pub(crate) fn stop(&self, operation_id: String) {
        let launch = self.launch.clone();
        self.runtime.spawn(async move {
            if let Err(err) = launch.cancel(&operation_id).await {
                tracing::warn!(code = %err.code, "значок: игра не остановлена");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn saved_key_round_trips() {
        let req = super::parse("stardust\tmain\tfabric\tstable\n").expect("ключ");
        assert_eq!((req.instance_key.loader.as_str(), req.channel.as_str()), ("fabric", "stable"));
        assert!(super::parse("stardust\tmain").is_none());
    }
}
