//! Чистый планировщик синка: манифест + выборы + индекс/наличие на диске →
//! действия. Без сети и без ФС: тестируется property-тестами на генераторах.
//! Исполнитель применяет действия в Task 3b; `BlockConflict` сюда не входит —
//! его отдаёт `resolve_conflicts` отдельно (вызывающий комбинирует).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, ErrorKind, Result};
use crate::modpack::manifest::{ExternalModPolicy, Manifest, ManifestFile};


mod conflicts;
mod planning;
mod types;
mod version_range;

pub use conflicts::resolve_conflicts;
pub use planning::plan;
pub use types::*;
pub use version_range::eval_version_range;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests2;
