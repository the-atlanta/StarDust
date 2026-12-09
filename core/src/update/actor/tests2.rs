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
use super::tests::*;

#[tokio::test]
async fn check_canary_rollout_zero_returns_none() {
    let archive = build_archive_zip();
    let mut dto = dto_for("canary", "2.0.0", &archive);
    dto.rollout_percent = 0;
    dto.signature_hex = sign(&dto);
    let h = harness(UpdateMode::New, Some(dto), archive, false);
    h.settings
        .patch(crate::settings::SettingsPatchDomain {
            update_channel: Some("canary".to_string()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(h.actor.check().await.unwrap().is_none());
}

#[tokio::test]
async fn start_installs_and_rollback_restores() {
    let archive = build_archive_zip();
    let dto = dto_for("stable", "2.0.0", &archive);
    let h = harness(UpdateMode::New, Some(dto), archive, false);
    let info = h.actor.check().await.unwrap().expect("доступно обновление");
    assert_eq!(info.version, "2.0.0");
    let _op = h.actor.start().await.unwrap();
    wait_state(&h.actor, UpdateState::Restarting).await;
    assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"new-binary-v2");
    let prev_path = PathBuf::from(format!("{}.prev", h.binary_path.display()));
    assert_eq!(h.fs.file_bytes(&prev_path).unwrap(), b"old-binary-v1");
    let prev_sha = h
        .fs
        .file_bytes(&PathBuf::from(format!("{}.prev.sha256", h.binary_path.display())))
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&prev_sha).trim(),
        sha256_hex(b"old-binary-v1")
    );
    assert!(h.actor.restart_requested().await);

    h.actor.rollback().await.unwrap();
    assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"old-binary-v1");
    assert_eq!(h.actor.state().await, UpdateState::RolledBack);
}

#[tokio::test]
async fn rollback_rejects_corrupt_prev_without_replacing() {
    let archive = build_archive_zip();
    let dto = dto_for("stable", "2.0.0", &archive);
    let h = harness(UpdateMode::New, Some(dto), archive, false);
    let _ = h.actor.start().await.unwrap();
    wait_state(&h.actor, UpdateState::Restarting).await;
    let prev_path = PathBuf::from(format!("{}.prev", h.binary_path.display()));
    h.fs.seed_file(&prev_path, b"corrupted-prev".to_vec());
    let err = h.actor.rollback().await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
    assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"new-binary-v2", "бинарь не заменён битым prev");
}

#[tokio::test]
async fn second_start_while_busy_is_busy_error() {
    let archive = build_archive_zip();
    let dto = dto_for("stable", "2.0.0", &archive);
    let h = harness(UpdateMode::New, Some(dto), archive, false);
    // Детерминированно удерживаем синк на download (pool limit 2: оба слота заняты).
    let _p1 = h.pool.acquire(crate::downloader::DownloadPriority::Background).await;
    let _p2 = h.pool.acquire(crate::downloader::DownloadPriority::Background).await;
    let _op = h.actor.start().await.unwrap();
    let err = h.actor.start().await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::Busy);
    drop(_p1);
    drop(_p2);
    wait_state(&h.actor, UpdateState::Restarting).await;
}

#[tokio::test]
async fn kill_mid_install_keeps_previous_and_sweeps_staging() {
    let archive = build_archive_zip();
    let dto = dto_for("stable", "2.0.0", &archive);
    let h = harness(UpdateMode::New, Some(dto), archive, false);
    h.actor.set_fail_before_install_for_test(true).await;
    let _op = h.actor.start().await.unwrap();
    wait_state(&h.actor, UpdateState::Failed).await;
    assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"old-binary-v1", "текущий бинарь прежний");
    // «Перезапуск»: новый актор на тех же хранилищах + sweep.
    let restarted = {
        let _ = &h;
        // Переиспользуем тот же актор: sweep не зависит от in-memory состояния.
        h.actor.clone()
    };
    restarted.sweep_staging().await.unwrap();
    let updates_dir = h.paths.updates_dir();
    let leftovers = h
        .fs
        .keys()
        .iter()
        .filter(|k| k.to_string_lossy().contains("staging-"))
        .count();
    let _ = updates_dir;
    assert_eq!(leftovers, 0, "staging sweep должен убрать каталоги");
    // Текущий бинарь проходит smoke.
    let (_status, out) = h
        .runner
        .clone()
        .capture(SpawnSpec {
            argv: vec![
                h.binary_path.to_string_lossy().into_owned(),
                "--version".to_string(),
            ],
            env: Vec::new(),
            cwd: PathBuf::from("/"),
        })
        .await
        .unwrap();
    assert!(out.contains("stardust-core"));
}

#[tokio::test]
async fn truncated_archive_resumes_with_range() {
    let archive = build_archive_zip();
    let dto = dto_for("stable", "2.0.0", &archive);
    let h = harness(UpdateMode::New, Some(dto), archive.clone(), true);
    let _op = h.actor.start().await.unwrap();
    wait_state(&h.actor, UpdateState::Restarting).await;
    assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"new-binary-v2");
    let ranges: Vec<String> = h
        .fake
        .requests()
        .iter()
        .filter_map(|r| {
            r.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("range"))
                .map(|(_, v)| v.clone())
        })
        .collect();
    assert!(!ranges.is_empty(), "resume по Range обязан случиться: {:?}", h.fake.requests());
}

#[tokio::test]
async fn bad_signature_blocks_install_without_downloads() {
    let archive = build_archive_zip();
    let mut dto = dto_for("stable", "2.0.0", &archive);
    dto.sha256 = "00".repeat(32); // подмена после подписи
    let h = harness(UpdateMode::New, Some(dto), archive, false);
    let err = h.actor.check().await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
    assert_eq!(h.fs.file_bytes(&h.binary_path).unwrap(), b"old-binary-v1");
    assert_eq!(
        h.fake.requests().iter().filter(|r| r.url.contains("cdn.example")).count(),
        0,
        "архив не должен качаться при битой подписи"
    );
}
