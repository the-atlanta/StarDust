//! Bounded event queue and dispatch used by the manager while no backend
//! has been selected yet (cap 256, oldest dropped).

use std::cell::Cell;
use std::collections::VecDeque;
use std::error::Error;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::config::LogLevel;
use crate::reporter::Reporter;
use crate::ActiveBackend;

/// Maximum queued events held while no backend is selected.
pub(crate) const QUEUE_CAPACITY: usize = 256;

thread_local! {
    static IN_DISPATCH: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn in_dispatch() -> bool {
    IN_DISPATCH.with(|cell| cell.get())
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Owned error rebuilt from a queued event at dispatch time. Its `Debug`
/// output is just the type name so reporters derive `exception.type`
/// (Debug first line) exactly as for a live error.
pub(crate) struct StoredError {
    pub message: String,
    pub ty: String,
}

impl fmt::Display for StoredError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl fmt::Debug for StoredError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.ty)
    }
}

impl Error for StoredError {}

#[derive(Clone)]
pub(crate) enum QueuedEvent {
    Error {
        message: String,
        ty: String,
        context: String,
    },
    Message {
        level: LogLevel,
        target: String,
        message: String,
    },
}

pub(crate) struct State {
    pub current: ActiveBackend,
    pub queue: VecDeque<QueuedEvent>,
}

pub(crate) fn push_queue(queue: &mut VecDeque<QueuedEvent>, event: QueuedEvent) {
    if queue.len() >= QUEUE_CAPACITY {
        queue.pop_front();
    }
    queue.push_back(event);
}

struct DispatchGuard;

impl DispatchGuard {
    fn enter() -> Self {
        IN_DISPATCH.with(|cell| cell.set(true));
        Self
    }
}

impl Drop for DispatchGuard {
    fn drop(&mut self) {
        IN_DISPATCH.with(|cell| cell.set(false));
    }
}

pub(crate) fn dispatch_event(reporter: &Arc<dyn Reporter>, event: &QueuedEvent) {
    let _guard = DispatchGuard::enter();
    match event {
        QueuedEvent::Error {
            message,
            ty,
            context,
        } => {
            let error = StoredError {
                message: message.clone(),
                ty: ty.clone(),
            };
            reporter.capture_error(&error, context);
        }
        QueuedEvent::Message {
            level,
            target,
            message,
        } => {
            reporter.capture_message(*level, target, message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_drops_oldest_at_capacity() {
        let mut queue = VecDeque::new();
        for i in 0..(QUEUE_CAPACITY + 5) {
            push_queue(
                &mut queue,
                QueuedEvent::Message {
                    level: LogLevel::Warn,
                    target: "t".to_string(),
                    message: i.to_string(),
                },
            );
        }
        assert_eq!(queue.len(), QUEUE_CAPACITY);
        match queue.front() {
            Some(QueuedEvent::Message { message, .. }) => assert_eq!(message, "5"),
            _ => panic!("expected oldest retained message"),
        }
    }
}
