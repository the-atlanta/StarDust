//! Fake-адаптеры портов для тестов (docs/TESTING.md): один раз на границу,
//! дальше комбинируют генераторы property/model-тестов.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::StreamExt;

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::file_system::{FileMetadata, FileSystem};
use crate::ports::http::{ByteStream, HttpClient, HttpRequest, HttpResponse};
use crate::ports::local_store::LocalStore;
use crate::ports::process::{ExitStatus, ProcessInfo, ProcessRunner, SpawnSpec};
use crate::ports::secret::{SecretStore, SecretStoreStrength};

pub use crate::ports::clock::ManualClock;

mod dns;
mod fs;
mod fs_trait;
mod http;
mod process;
mod stores;

pub use dns::FakeDnsResolver;
pub use fs::FakeFileSystem;
pub use http::{FakeHttpClient, RecordedRequest};
pub use process::FakeProcessRunner;
pub use stores::{InMemoryLocalStore, InMemorySecretStore};


#[cfg(test)]
mod tests;
