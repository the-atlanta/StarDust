//! Связь с ядром Stardust (gRPC, loopback).
//!
//! Все данные экрана берутся отсюда. Демо-данных нет: если ядро
//! недоступно или работает в демо-режиме, это видно в CoreState::link,
//! а поля остаются пустыми. Свой tokio-поток; UI опрашивает
//! CoreLink::generation и забирает снимок.

use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};

pub(crate) mod account;
pub(crate) mod build_data;
pub(crate) mod extras;
pub(crate) mod logs;
pub(crate) mod news;
pub(crate) mod profile;
pub(crate) mod ops;
pub(crate) mod poll;
pub(crate) mod state;
pub(crate) mod worker;
#[cfg(test)]
mod tests;
pub(crate) use state::*;

#[allow(clippy::all, dead_code)]
pub(crate) mod proto {
    tonic::include_proto!("stardust.core.v1");
}

/// Действия пользователя, исполняемые ядром.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Установить сборку (если не установлена) или запустить игру.
    Play,
    Stop,
    Logout,
    SetMod { id: String, enabled: bool },
    Login { username: String, password: String },
    Register { username: String, password: String },
    Passwordless { username: String },
    SubmitCode { operation_id: String, code: String },
    CancelAuth { operation_id: String },
    SetAnimations(bool),
    /// Память для Minecraft (МБ): пишется в настройки ядра и применяется
    /// при запуске (см. set_memory в ops).
    SetMemory(u32),
    /// Источник Java: "auto"|"temurin"|"corretto"|"microsoft"|"zulu"|"system"|"custom".
    SetJavaProvider(String),
    /// Путь к java при провайдере "custom".
    SetJavaCustomPath(String),
    /// Прокси JVM игры: "none"|"system"|"builtin"|"builtin_socks".
    SetProxy(String),
    /// Смена дизайна через ядро: ядро (супервизор) безопасно остановит
    /// этот лаунчер и detached запустит нативный macOS-вариант.
    SwitchDesign { force: bool },
    Account(profile::AccountAction),
    /// Перечитать из ядра медленные данные: моды, список Java и прочее.
    Refresh,
    /// Настройки ядра - к значениям по умолчанию.
    ResetSettings,
    /// Спросить ядро, есть ли обновление.
    CheckUpdate,
}

#[derive(Default)]
pub(crate) struct Shared {
    pub state: Mutex<CoreState>,
    pub logs: Mutex<LogBuffer>,
    pub generation: AtomicU64,
}

impl Shared {
    /// Изменить состояние; поколение растёт только при реальном изменении.
    pub fn update(&self, change: impl FnOnce(&mut CoreState)) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let before = state.clone();
        change(&mut state);
        if *state != before {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
    }

    pub fn snapshot(&self) -> CoreState {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn push_log(&self, line: LogLine) {
        let mut logs = self.logs.lock().unwrap_or_else(|e| e.into_inner());
        logs.push(line);
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

/// Кольцевой буфер строк лога ядра.
#[derive(Default)]
pub(crate) struct LogBuffer {
    pub lines: VecDeque<LogLine>,
    /// Сколько строк принято всего (для «Очистить»).
    pub total: u64,
}

impl LogBuffer {
    pub const CAPACITY: usize = 2000;

    pub fn push(&mut self, line: LogLine) {
        if self.lines.len() == Self::CAPACITY {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
        self.total += 1;
    }
}

pub struct CoreLink {
    shared: Arc<Shared>,
    commands: tokio::sync::mpsc::UnboundedSender<Command>,
}

impl CoreLink {
    pub fn start() -> Self {
        let shared = Arc::new(Shared::default());
        // В режиме фикстуры ядра нет: команды принимаются и никуда не уходят.
        let commands = if crate::home::fixture::enabled() {
            crate::home::fixture::listen();
            tokio::sync::mpsc::unbounded_channel().0
        } else {
            worker::spawn(shared.clone(), core_address())
        };
        Self { shared, commands }
    }

    pub fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::SeqCst)
    }

    pub fn state(&self) -> CoreState {
        self.shared.snapshot()
    }

    pub fn logs(&self) -> (Vec<LogLine>, u64) {
        let logs = self.shared.logs.lock().unwrap_or_else(|e| e.into_inner());
        (logs.lines.iter().cloned().collect(), logs.total)
    }

    pub fn send(&self, command: Command) {
        // Поток связи живёт столько же, сколько приложение.
        let _ = self.commands.send(command);
    }
}

/// Адрес ядра; переопределение - только debug (см. env_gate).
pub(crate) fn core_address() -> String {
    crate::env_gate::var("STARDUST_GRPC_ADDR").unwrap_or_else(|| "127.0.0.1:47627".to_string())
}
