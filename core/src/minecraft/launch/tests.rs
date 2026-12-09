use super::*;

#[test]
pub(super) fn required_major_mapping() {
    assert_eq!(required_java_major("1.20.4"), 17);
    assert_eq!(required_java_major("1.20.5"), 21);
    assert_eq!(required_java_major("1.21.1"), 21);
    assert_eq!(required_java_major("1.22"), 25);
    assert_eq!(required_java_major("1.16.5"), 17);
}

#[test]
pub(super) fn snapshot_default_is_idle() {
    let snap = LaunchSnapshot::default();
    assert_eq!(snap.state, LaunchState::Idle);
    assert!(!snap.state.is_active());
    assert!(LaunchState::Running.is_active());
}

#[test]
pub(super) fn _unused_types_linked() {
    let _ = std::collections::HashMap::<String, String>::new();
}

// ---- Гейты и happy-path на фейках (Step 7) ----

use crate::auth::session::SessionActor;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::downloader::{DownloadPool, Downloader};
use crate::java::catalog::JavaCatalogEntry;
use crate::java::resolver::JavaResolver;
use crate::java::JavaVendor;
use crate::modpack::actor::{GameDirActor, SyncDeps};
use crate::modpack::manifest::{
    FileSide, LoaderKindDomain, ManifestFetcher, ManifestFile, ManifestSource as FetchSource,
};
use crate::modpack::sha_index::ShaIndexStore;
use crate::modpack::ModpackCore;
use crate::ports::clock::ManualClock;
use crate::ports::fake::{
    FakeDnsResolver, FakeFileSystem, FakeHttpClient, FakeProcessRunner, InMemoryLocalStore,
    InMemorySecretStore,
};
use crate::ports::idgen::DeterministicIdGen;
use crate::ports::secret::SecretStore as _;
use sha1::{Digest as _, Sha1};
use std::net::IpAddr;
use std::path::PathBuf;

pub(super) fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn launch_manifest(loader: LoaderKindDomain, files: Vec<ManifestFile>) -> crate::modpack::manifest::Manifest {
    crate::modpack::manifest::Manifest {
        server_id: "srv1".to_string(),
        channel: "stable".to_string(),
        build_key: "buildA".to_string(),
        build_name: "Pack".to_string(),
        mc_version: "1.21.1".to_string(),
        loader,
        files,
        profiles: Vec::new(),
        cdn_hosts: vec!["cdn.example".to_string()],
        external_mod_policy: crate::modpack::manifest::ExternalModPolicy::AuditOnly,
        jvm_policy: None,
    }
}

pub(super) fn mod_file(mod_id: &str, path: &str, content: &[u8], optional: bool, enabled_by_default: bool) -> ManifestFile {
    ManifestFile {
        mod_id: mod_id.to_string(),
        path: path.to_string(),
        url: format!("https://cdn.example/{path}"),
        size: content.len() as u64,
        blake3: Some(blake3::hash(content).to_hex().to_string()),
        sha1: None,
        side: FileSide::Both,
        optional,
        enabled_by_default,
        platform_enabled_by_default: None,
        overwrite: true,
        conflicts_with: Vec::new(),
        dependencies: Vec::new(),
        profiles: Vec::new(),
    }
}

pub(super) struct LaunchHarness {
    pub(super) actor: LaunchActor,
    pub(super) hub: Arc<crate::logs::LogHub>,
    pub(super) runner: Arc<FakeProcessRunner>,
    pub(super) fake: FakeHttpClient,
    pub(super) fs: Arc<FakeFileSystem>,
    pub(super) paths: DataPaths,
    pub(super) clock: ManualClock,
    pub(super) settings: crate::settings::SettingsActor,
}
