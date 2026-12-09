//! Порты (гексагональная граница домена): домен зависит только от трейтов
//! отсюда, конкретика (`std::fs`, redb, keychain…) — адаптеры.
//!
//! Решение владельца №16 (design §13), зафиксировано на слайсе 0
//! только документально: у ядра будет порт `ServerApi` с двумя адаптерами —
//! `Legacy` (существующий Admin API; включается первым, это единственный
//! доступный сейчас путь тестировать лаунчер на реальной игре) и `New`
//! (новое серверное API, когда Рома выдаст доступ). Выбор режима —
//! конфигурация; proto-контракт ядра от режима не зависит. В слайсе 0
//! трейта/адаптера `ServerApi` ещё нет — он появится в слайсах auth/modpack
//! строго по плану, поверх портов ниже.

pub mod clock;
pub mod fake;
pub mod file_system;
pub mod http;
pub mod idgen;
pub mod local_store;
pub mod process;
pub mod secret;

pub use clock::{Clock, SystemClock};
pub use fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient, FakeProcessRunner, InMemoryLocalStore, InMemorySecretStore, ManualClock, RecordedRequest};
pub use file_system::{FileMetadata, FileSystem, RealFileSystem};
pub use http::{collect_limited, ByteStream, HttpClient, HttpRequest, HttpResponse};
pub use idgen::{DeterministicIdGen, IdGen, SystemIdGen};
pub use local_store::{LocalStore, RedbLocalStore};
pub use process::{ExitStatus, ProcessInfo, ProcessRunner, SpawnSpec};
pub use secret::{DegradedFileSecretStore, SecretStore, SecretStoreStrength};
