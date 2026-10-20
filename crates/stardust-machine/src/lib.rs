//! stardust-machine — рантайм типстейт-машины + intent-first журнал + replay
//! (SPEC §2.6), clock/entropy seams (§2.10), телеметрия (§2.13).
//!
//! Ядро корректности лаунчера (docs/repos.md §1). `#![forbid(unsafe_code)]`
//! вне boundary-крейтов — это не boundary (§2.19 №8).

#![forbid(unsafe_code)]

pub mod clock;
pub mod crc32;
pub mod journal;
pub mod runtime;
pub mod telemetry;

pub use clock::{Clock, Entropy, SystemClock, SystemEntropy};
pub use journal::{Entry, EntryKind, Journal, JournalError, Replay};
pub use runtime::{Boot, Machine, MachineError, Transition};
