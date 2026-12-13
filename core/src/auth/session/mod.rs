//! Актор сессии: login/register/passwordless/reset как операции реестра,
//! scoped-токены только в SecretStore, профиль — в JSON-кэше (0600).
//!
//! Рассинхрон пары «токен+профиль» (нет `session:current` при живом кэше
//! или generation в кэше ≠ generation в SecretStore) — явный
//! `CorruptState/auth.session_desync` + событие лога, не `None`.
//! Токены наружу не возвращаются никем: только `operation_id` и профиль.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex as AsyncMutex;

use crate::auth::api::{
    AuthApi, ChallengeDto, ConfirmResetDto, ProfileDto, TokenBundle, ALL_SCOPES,
    PURPOSE_LOGIN_2FA, PURPOSE_PASSWORDLESS, PURPOSE_PASSWORD_RESET,
};
use crate::error::{DomainError, ErrorKind, Result};
use crate::logs::{LogHub, LogLevelDomain, LogRecordInput, LogSourceDomain};
use crate::operations::OperationRegistry;
use crate::paths::DataPaths;
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::fake::InMemoryLocalStore;
use crate::ports::idgen::{IdGen, SystemIdGen};
use crate::ports::local_store::LocalStore;
use crate::ports::secret::SecretStore;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub profile_id: String,
    pub username: String,
    pub banned: bool,
    pub generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlowKind {
    Login,
    Register,
    Passwordless,
    PasswordReset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpectedPurpose {
    Login,
    Passwordless,
    Reset,
}

enum PollOutcome {
    Approved(TokenBundle),
    ApprovedNoTokens,
    Denied,
    Expired,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CurrentIndex {
    profile_id: String,
    generation: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheFile {
    profile_id: String,
    generation: u64,
    profile: ProfileDto,
    #[serde(default)]
    access_expires_at_ms: BTreeMap<String, i64>,
}

struct LoadedSession {
    profile: Profile,
    expires: BTreeMap<String, i64>,
}

struct PendingCode {
    challenge_id: String,
    /// Токены, полученные по введённому коду; забирает поллинг.
    redeemed: Option<TokenBundle>,
}

pub struct SessionInner {
    secret: Arc<dyn SecretStore>,
    api: AuthApi,
    fs: Arc<dyn FileSystem>,
    paths: DataPaths,
    clock: Arc<dyn Clock>,
    registry: Arc<OperationRegistry>,
    store: Arc<dyn LocalStore>,
    idgen: Arc<dyn IdGen>,
    logs: Option<Arc<LogHub>>,
    op_lock: AsyncMutex<()>,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    challenges: Mutex<HashMap<String, String>>,
    device_cache: Mutex<Option<String>>,
    /// Идущие 2FA-ожидания по operation_id (см. `link`).
    codes: Mutex<HashMap<String, PendingCode>>,
    diagnostics: Mutex<Option<Arc<crate::diagnostics::CrashCollector>>>,
}

#[derive(Clone)]
pub struct SessionActor {
    inner: Arc<SessionInner>,
}

fn validate_username(username: &str) -> Result<()> {
    let valid = (3..=16).contains(&username.len())
        && username
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid {
        return Err(DomainError::new(ErrorKind::InvalidInput, "auth.invalid_username", false));
    }
    Ok(())
}

fn validate_password(password: &str) -> Result<()> {
    if !(6..=512).contains(&password.len()) {
        return Err(DomainError::new(ErrorKind::InvalidInput, "auth.invalid_password", false));
    }
    Ok(())
}


mod actor;
mod flow;
mod inner_a;
mod inner_b;
mod legacy_import;
mod link;


#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests2;
#[cfg(test)]
mod tests_import;
#[cfg(test)]
mod tests_link;
