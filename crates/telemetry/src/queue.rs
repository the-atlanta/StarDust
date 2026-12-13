//! Bounded event queue, shared state, and dispatch used by the manager.
//! The dispatcher thread (see `threads`) pops batches under a short lock
//! and dispatches outside it; submitters only enqueue (cap 256, oldest
//! dropped) so caller threads never touch the network.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::error::Error;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::config::LogLevel;
use crate::reporter::{ErrorInfo, Reporter};
use crate::ActiveBackend;

/// Maximum queued events (drop-oldest beyond this).
pub(crate) const QUEUE_CAPACITY: usize = 256;

thread_local! {
    /// Counting reentrancy guard: >0 while this thread is inside reporter
    /// dispatch. Restored to the previous value on guard drop.
    static DISPATCH_DEPTH: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn in_dispatch() -> bool {
    DISPATCH_DEPTH.with(|cell| cell.get() > 0)
}

thread_local! {
    /// Backtrace captured at the original capture call site, handed to
    /// the reporter for exactly one queued dispatch on this thread
    /// (the dispatcher thread). `dyn Error + Send + Sync` has no
    /// downcast, so the linked `StoredError` chain carries type/message
    /// via `source()` and the backtrace travels through this slot.
    static PENDING_BACKTRACE: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub(crate) fn set_pending_backtrace(backtrace: String) {
    PENDING_BACKTRACE.with(|slot| *slot.borrow_mut() = Some(backtrace));
}

pub(crate) fn take_pending_backtrace() -> Option<String> {
    PENDING_BACKTRACE.with(|slot| slot.borrow_mut().take())
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Owned error rebuilt from a queued event at dispatch time: a linked
/// list mirroring the original `source()` chain (head = newest error),
/// built from the chain captured at the original call site. Walking it
/// with `reporter::error_chain` reproduces the stored type/message list
/// exactly (Debug renders just the type token, Display the message).
pub(crate) struct StoredError {
    ty: String,
    message: String,
    source: Option<Box<StoredError>>,
}

impl StoredError {
    /// Build from a chain ordered oldest→newest.
    pub(crate) fn from_chain(chain: Vec<ErrorInfo>) -> Self {
        let mut head: Option<Box<StoredError>> = None;
        for info in chain {
            head = Some(Box::new(StoredError {
                ty: info.ty,
                message: info.message,
                source: head,
            }));
        }
        head.map(|boxed| *boxed).unwrap_or_else(|| StoredError {
            ty: "Error".to_string(),
            message: "Error".to_string(),
            source: None,
        })
    }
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

impl Error for StoredError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source
            .as_deref()
            .map(|inner| inner as &(dyn Error + 'static))
    }
}

#[derive(Clone)]
pub(crate) enum QueuedEvent {
    Error {
        chain: Vec<ErrorInfo>,
        backtrace: String,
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
    /// True while the dispatcher thread is sending a popped batch.
    pub in_flight: bool,
}

pub(crate) fn push_queue(queue: &mut VecDeque<QueuedEvent>, event: QueuedEvent) {
    if queue.len() >= QUEUE_CAPACITY {
        queue.pop_front();
    }
    queue.push_back(event);
}

/// Counting guard: remembers the previous depth and restores it on drop.
pub(crate) struct DispatchGuard {
    previous: usize,
}

impl DispatchGuard {
    pub(crate) fn enter() -> Self {
        let previous = DISPATCH_DEPTH.with(|cell| {
            let prev = cell.get();
            cell.set(prev + 1);
            prev
        });
        Self { previous }
    }
}

impl Drop for DispatchGuard {
    fn drop(&mut self) {
        let previous = self.previous;
        DISPATCH_DEPTH.with(|cell| cell.set(previous));
    }
}

pub(crate) fn dispatch_event(reporter: &Arc<dyn Reporter>, event: &QueuedEvent) {
    let _guard = DispatchGuard::enter();
    match event {
        QueuedEvent::Error {
            chain,
            backtrace,
            context,
        } => {
            let error = StoredError::from_chain(chain.clone());
            set_pending_backtrace(backtrace.clone());
            reporter.capture_error(&error, context);
            // Clear in case the reporter did not consume the slot.
            let _ = take_pending_backtrace();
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

    #[test]
    fn dispatch_guard_restores_previous_depth() {
        assert!(!in_dispatch());
        {
            let _outer = DispatchGuard::enter();
            assert!(in_dispatch());
            {
                let _inner = DispatchGuard::enter();
                assert!(in_dispatch());
            }
            assert!(in_dispatch(), "outer guard still active after inner drop");
        }
        assert!(!in_dispatch());
    }
}
