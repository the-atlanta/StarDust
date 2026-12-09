use super::*;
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

use super::tests::*;
use super::tests2::launch_harness;

fn launch_key(loader: &str) -> InstanceKey {
    InstanceKey {
        server_id: "srv1".to_string(),
        build_key: "buildA".to_string(),
        loader: loader.to_string(),
    }
}

async fn wait_state(actor: &LaunchActor, want: LaunchState) -> LaunchSnapshot {
    for _ in 0..600 {
        let snap = actor.state().await;
        if snap.state == want {
            return snap;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    panic!("состояние не стало {want:?}, последнее: {:?}", actor.state().await)
}

fn happy_manifest() -> crate::modpack::manifest::Manifest {
    launch_manifest(
        LoaderKindDomain::Fabric,
        vec![
            mod_file("moda", "mods/a.jar", b"content-a", false, true),
            mod_file("optmod", "mods/opt.jar", b"content-opt", true, false),
        ],
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_happy_path_running_then_normal_exit() {
    let manifest = happy_manifest();
    let contents: [(&str, &[u8]); 2] = [("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")];
    let h = launch_harness(manifest, &contents, false, None).await;
    let op = h
        .actor
        .launch(LaunchRequestDomain {
            instance_key: launch_key("fabric"),
            channel: "stable".to_string(),
        })
        .await
        .unwrap();
    assert!(!op.is_empty());
    let snap = wait_state(&h.actor, LaunchState::Running).await;
    let pid = snap.pid.expect("pid запущен");
    let spawns = h.runner.spawn_log();
    assert_eq!(spawns.len(), 1);
    let argv = &spawns[0].argv;
    assert!(argv.iter().any(|a| a == "--accessToken"), "токен только в argv: {argv:?}");
    assert!(argv.iter().any(|a| a == "YGG-TOKEN"));
    // Preload выключен по умолчанию: opt.jar не должен скачиваться.
    let base = h.paths.instance_dir(&launch_key("fabric"));
    assert!(!h.fs.exists(&base.join("mods/opt.jar.dis")).await);
    assert!(!h.fs.exists(&base.join("mods/opt.jar")).await);

    h.runner
        .complete(pid, crate::ports::process::ExitStatus { code: Some(0), signal: None });
    let exited = wait_state(&h.actor, LaunchState::ExitedNormal).await;
    assert_eq!(exited.pid, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_gates_block_before_downloads() {
    // Конфликт включённых.
    let mut a = mod_file("alpha", "mods/a.jar", b"content-a", false, true);
    a.conflicts_with = vec!["beta".to_string()];
    let b = mod_file("beta", "mods/b.jar", b"content-b", false, true);
    let manifest = launch_manifest(LoaderKindDomain::Fabric, vec![a, b]);
    let contents: [(&str, &[u8]); 2] = [("mods/a.jar", b"content-a"), ("mods/b.jar", b"content-b")];
    let h = launch_harness(manifest, &contents, false, None).await;
    // Конфликт — предупреждение, не отказ: запуск продолжается до Running,
    // причины лежат в snapshot.warnings и в логе.
    let _op = h
        .actor
        .launch(LaunchRequestDomain {
            instance_key: launch_key("fabric"),
            channel: "stable".to_string(),
        })
        .await
        .expect("launch с конфликтом обязан продолжаться");
    let snap = wait_state(&h.actor, LaunchState::Running).await;
    assert!(
        snap.warnings.iter().any(|w| w.contains("alpha") && w.contains("beta")),
        "warnings должны именовать обоих участников: {:?}",
        snap.warnings
    );
    assert!(
        h.fake.requests().iter().any(|r| r.url.contains("cdn.example")),
        "файлы обязаны скачиваться несмотря на предупреждение"
    );
    let log_filter = crate::logs::LogFilter::default().compile().unwrap();
    let hub_text: String = h
        .hub
        .snapshot(&log_filter, 0)
        .iter()
        .map(|r| r.message.clone())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        hub_text.contains("alpha") && hub_text.contains("beta") && hub_text.contains("warning"),
        "предупреждение обязано быть в LogHub: {hub_text}"
    );
    let pid = snap.pid.expect("pid игры");
    h.runner.complete(
        pid,
        crate::ports::process::ExitStatus { code: Some(0), signal: None },
    );
    let _ = wait_state(&h.actor, LaunchState::ExitedNormal).await;

    // Забаненный профиль.
    let h = launch_harness(happy_manifest(), &[("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")], true, None).await;
    let err = h
        .actor
        .launch(LaunchRequestDomain {
            instance_key: launch_key("fabric"),
            channel: "stable".to_string(),
        })
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Banned);
    assert_eq!(err.code, "launch.banned");

    // External-blocked маркер.
    let h = launch_harness(happy_manifest(), &[("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")], false, None).await;
    let base = h.paths.instance_dir(&launch_key("fabric"));
    h.fs.seed_file(base.join("external-blocked.json"), b"{\"blocked\":[\"mods/x.jar\"]}".to_vec());
    let err = h
        .actor
        .launch(LaunchRequestDomain {
            instance_key: launch_key("fabric"),
            channel: "stable".to_string(),
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, "launch.external_blocked");

    // Неподдерживаемый загрузчик.
    let quilt = launch_manifest(
        LoaderKindDomain::Other("quilt".to_string()),
        vec![mod_file("moda", "mods/a.jar", b"content-a", false, true)],
    );
    let h = launch_harness(quilt, &[("mods/a.jar", b"content-a")], false, None).await;
    let err = h
        .actor
        .launch(LaunchRequestDomain {
            instance_key: launch_key("quilt"),
            channel: "stable".to_string(),
        })
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::UnsupportedLoader);
    assert_eq!(
        h.fake.requests().iter().filter(|r| r.url.contains("cdn.example")).count(),
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_voxy_distant_horizons_warns_but_runs() {
    let mut voxy = mod_file("voxy", "mods/voxy.jar", b"voxy-bytes", false, true);
    voxy.conflicts_with = vec!["distant_horizons".to_string()];
    let dh = mod_file("distant_horizons", "mods/distant_horizons.jar", b"dh-bytes", false, true);
    let manifest = launch_manifest(LoaderKindDomain::Fabric, vec![voxy, dh]);
    let contents: [(&str, &[u8]); 2] = [
        ("mods/voxy.jar", b"voxy-bytes"),
        ("mods/distant_horizons.jar", b"dh-bytes"),
    ];
    let h = launch_harness(manifest, &contents, false, None).await;
    h.actor
        .launch(LaunchRequestDomain {
            instance_key: launch_key("fabric"),
            channel: "stable".to_string(),
        })
        .await
        .expect("Voxy + Distant Horizons обязаны запускаться с предупреждением");
    let snap = wait_state(&h.actor, LaunchState::Running).await;
    assert_eq!(snap.state, LaunchState::Running);
    assert!(
        snap.warnings
            .iter()
            .any(|w| w.contains("voxy") && w.contains("distant_horizons")),
        "warning с именами обоих модов: {:?}",
        snap.warnings
    );
    let pid = snap.pid.expect("pid");
    h.runner.complete(
        pid,
        crate::ports::process::ExitStatus { code: Some(0), signal: None },
    );
    let _ = wait_state(&h.actor, LaunchState::ExitedNormal).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn launch_offline_stale_over_7_days_rejected() {
    let eight_days_ms = 8 * 24 * 3600 * 1000i64;
    let h = launch_harness(
        happy_manifest(),
        &[("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")],
        false,
        Some(eight_days_ms),
    )
    .await;
    let err = h
        .actor
        .launch(LaunchRequestDomain {
            instance_key: launch_key("fabric"),
            channel: "stable".to_string(),
        })
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::OfflineStaleCache);
    assert_eq!(err.code, "launch.offline_cache_expired");
    let _ = FetchSource::Cached;
}

#[tokio::test(flavor = "multi_thread")]
async fn second_launch_while_running_is_busy_and_preload_works() {
    let contents: [(&str, &[u8]); 2] = [("mods/a.jar", b"content-a"), ("mods/opt.jar", b"content-opt")];
    let h = launch_harness(happy_manifest(), &contents, false, None).await;
    h.settings
        .patch(crate::settings::SettingsPatchDomain {
            preload_disabled_mods: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();
    let _op = h
        .actor
        .launch(LaunchRequestDomain {
            instance_key: launch_key("fabric"),
            channel: "stable".to_string(),
        })
        .await
        .unwrap();
    let snap = wait_state(&h.actor, LaunchState::Running).await;
    let pid = snap.pid.unwrap();

    let err = h
        .actor
        .launch(LaunchRequestDomain {
            instance_key: launch_key("fabric"),
            channel: "stable".to_string(),
        })
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Busy);

    // Preload докачал отключённый optional в .dis.
    let base = h.paths.instance_dir(&launch_key("fabric"));
    for _ in 0..200 {
        if h.fs.exists(&base.join("mods/opt.jar.dis")).await {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(h.fs.file_bytes(&base.join("mods/opt.jar.dis")).unwrap(), b"content-opt");

    h.runner
        .complete(pid, crate::ports::process::ExitStatus { code: Some(0), signal: None });
    let _ = wait_state(&h.actor, LaunchState::ExitedNormal).await;
}
