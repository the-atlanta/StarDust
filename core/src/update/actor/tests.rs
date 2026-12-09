use super::*;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::downloader::DownloadPool;
use crate::ports::clock::ManualClock;
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient, FakeProcessRunner, InMemoryLocalStore};
use crate::ports::idgen::DeterministicIdGen;
use crate::settings::SettingsActor;
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest as _, Sha256};
use std::io::Write as _;
use std::net::IpAddr;
use std::path::PathBuf;

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn sign(dto: &UpdateManifestDto) -> String {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    key.sign(crate::update::channel::canonical_string(dto).as_bytes())
        .to_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(super) fn build_archive_zip() -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("stardust-core", options).unwrap();
        zip.write_all(b"new-binary-v2").unwrap();
        zip.finish().unwrap();
    }
    buf
}

pub(super) fn dto_for(channel: &str, version: &str, archive: &[u8]) -> UpdateManifestDto {
    let mut dto = UpdateManifestDto {
        version: version.to_string(),
        channel: channel.to_string(),
        url: "https://cdn.example/stardust-core.zip".to_string(),
        sha256: sha256_hex(archive),
        signature_hex: String::new(),
        min_protocol: "1".to_string(),
        rollout_percent: 100,
        mandatory: false,
    };
    dto.signature_hex = sign(&dto);
    dto
}

pub(super) struct Harness {
    pub(super) actor: UpdateActor,
    pub(super) pool: Arc<DownloadPool>,
    pub(super) fs: Arc<FakeFileSystem>,
    pub(super) paths: DataPaths,
    pub(super) runner: Arc<FakeProcessRunner>,
    pub(super) fake: FakeHttpClient,
    pub(super) settings: SettingsActor,
    pub(super) binary_path: PathBuf,
}

pub(super) fn harness(
    mode: UpdateMode,
    dto: Option<UpdateManifestDto>,
    archive: Vec<u8>,
    archive_route_fail_first: bool,
) -> Harness {
    let fake = FakeHttpClient::new();
    if let Some(dto) = &dto {
        fake.add_route(
            "GET",
            &format!("http://127.0.0.1:8080/updates/{}", dto.channel),
            200,
            vec![("content-type".to_string(), "application/json".to_string())],
            vec![serde_json::to_vec(dto).unwrap()],
        );
    }
    if archive_route_fail_first {
        let cut = archive.len() * 9 / 10;
        fake.add_route_sequence_failing(
            "GET",
            "https://cdn.example/stardust-core.zip",
            vec![
                (200, vec![], vec![archive[..cut].to_vec(), archive[cut..].to_vec()], Some(1)),
                (206, vec![], vec![archive[cut..].to_vec()], None),
            ],
        );
    } else {
        fake.add_route(
            "GET",
            "https://cdn.example/stardust-core.zip",
            200,
            vec![],
            vec![archive],
        );
    }
    let resolver = FakeDnsResolver::new();
    for host in ["cdn.example"] {
        resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
    }
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake.clone()),
        AllowlistPolicy {
            allowed_hosts: vec!["127.0.0.1".to_string(), "cdn.example".to_string()],
            allow_private_dev: true,
        },
        Arc::new(resolver),
    ));
    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let binary_path = paths.updates_dir().join("stardust-core");
    fs.seed_file(&binary_path, b"old-binary-v1".to_vec());
    let runner = Arc::new(FakeProcessRunner::new());
    runner.script_output("--version", "stardust-core 2.0.0");
    let settings = SettingsActor::spawn(fs.clone(), paths.settings());
    let pool = Arc::new(DownloadPool::new(2));
    let actor = UpdateActor::spawn(UpdateDeps {
        backend,
        fs: fs.clone(),
        paths: paths.clone(),
        runner: runner.clone(),
        registry: Arc::new(crate::operations::OperationRegistry::new(Arc::new(
            DeterministicIdGen::new(51),
        ))),
        clock: Arc::new(ManualClock::new(0)),
        idgen: Arc::new(DeterministicIdGen::new(52)),
        pool: pool.clone(),
        store: Arc::new(InMemoryLocalStore::new()),
        settings: settings.clone(),
        binary_path: binary_path.clone(),
        current_version: "1.0.0".to_string(),
        base_url: "http://127.0.0.1:8080".to_string(),
        mode,
        logs: None,
    });
    Harness { actor, pool, fs, paths, runner, fake, settings, binary_path }
}

pub(super) async fn wait_state(actor: &UpdateActor, want: UpdateState) {
    for _ in 0..600 {
        if actor.state().await == want {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("состояние не стало {want:?}, последнее: {:?}", actor.state().await);
}

#[tokio::test]
async fn check_legacy_mode_is_unsupported_without_network() {
    let archive = build_archive_zip();
    let h = harness(UpdateMode::Legacy, Some(dto_for("stable", "2.0.0", &archive)), archive, false);
    let err = h.actor.check().await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::UnsupportedLoader);
    assert_eq!(err.code, "update.legacy_unsupported");
    assert!(h.fake.requests().is_empty(), "legacy check не ходит в сеть: {:?}", h.fake.requests());
    let err = h.actor.start().await.unwrap_err();
    assert_eq!(err.code, "update.legacy_unsupported");
}
