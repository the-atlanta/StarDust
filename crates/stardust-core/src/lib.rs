//! stardust-core — логика акторов Auth/Sync/Java/Game/Update без UI
//! (docs/repos.md §1).
//!
//! M0: пустой каркас. Типстейты переходов, newtype-доказательства
//! (`SessionToken`, `Sha1`, `ManagedPath`, `FreeSpace` — SPEC §2.19 №6),
//! тела акторов — по этапам M2–M7.

#![forbid(unsafe_code)]
