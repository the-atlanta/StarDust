use super::*;
use crate::ports::fake::FakeFileSystem;
use crate::ports::fake::InMemoryLocalStore;
use std::path::PathBuf;

const NOW: i64 = 100_000_000_000;

fn key(server: &str, build: &str, loader: &str) -> InstanceKey {
    InstanceKey {
        server_id: server.to_string(),
        build_key: build.to_string(),
        loader: loader.to_string(),
    }
}

fn seed_cache(fs: &FakeFileSystem, paths: &DataPaths, key: &InstanceKey, fetched_at_ms: i64, mc: &str) {
    let cache = serde_json::json!({
        "fetched_at_ms": fetched_at_ms,
        "etag": null,
        "server_id": key.server_id,
        "manifest": {"mc_version": mc},
    });
    fs.seed_file(
        &paths.instance_dir(key).join("manifest-cache.json"),
        serde_json::to_vec(&cache).unwrap(),
    );
}

#[tokio::test]
async fn old_staging_removed_fresh_kept() {
    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let updates = paths.updates_dir();
    fs.set_dir_mtime(&updates.join("staging-old"), NOW - STAGING_TTL_MS - 1);
    fs.seed_file(&updates.join("staging-old/partial.bin"), b"x".to_vec());
    fs.set_dir_mtime(&updates.join("staging-old"), NOW - STAGING_TTL_MS - 1);
    fs.set_dir_mtime(&updates.join("staging-new"), NOW - 3_600_000);
    fs.seed_file(&updates.join("staging-new/partial.bin"), b"x".to_vec());
    fs.set_dir_mtime(&updates.join("staging-new"), NOW - 3_600_000);

    let clock = crate::ports::clock::ManualClock::new(NOW);
    let report = run_local_gc(fs.clone(), &paths, &InMemoryLocalStore::new(), &clock)
        .await
        .unwrap();
    assert_eq!(report.removed_staging, 1);
    assert!(!fs.exists(&updates.join("staging-old")).await);
    assert!(fs.exists(&updates.join("staging-new")).await);
}

#[tokio::test]
async fn instance_retention_boundary_and_game_preserved() {
    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let fresh_key = key("s-fresh", "b1", "fabric");
    let stale_key = key("s-stale", "b1", "fabric");
    seed_cache(&fs, &paths, &fresh_key, NOW - INSTANCE_RETENTION_MS, "1.21.1");
    seed_cache(&fs, &paths, &stale_key, NOW - INSTANCE_RETENTION_MS - 1, "1.21.1");
    // Managed-файл и пользовательский файл в старом инстансе + game/.
    let stale_base = paths.instance_dir(&stale_key);
    fs.seed_file(&stale_base.join("mods/managed.jar"), b"managed".to_vec());
    fs.seed_file(&stale_base.join("mods/user.jar"), b"user".to_vec());
    fs.seed_file(&stale_base.join("game/worlds/save.dat"), b"save".to_vec());
    let managed_json = serde_json::json!({
        "mods/managed.jar": {"blake3": "x", "size": 7, "applied_at_ms": 1}
    });
    fs.seed_file(
        &stale_base.join("managed-files.json"),
        serde_json::to_vec(&managed_json).unwrap(),
    );

    let clock = crate::ports::clock::ManualClock::new(NOW);
    let report = run_local_gc(fs.clone(), &paths, &InMemoryLocalStore::new(), &clock)
        .await
        .unwrap();
    assert_eq!(report.removed_instances, vec![stale_key.to_string()]);
    assert!(
        fs.exists(&paths.instance_dir(&fresh_key).join("manifest-cache.json")).await,
        "граница ровно retention — инстанс жив"
    );
    assert!(
        !fs.exists(&stale_base.join("manifest-cache.json")).await,
        "метаданные старого инстанса удалены"
    );
    assert!(!fs.exists(&stale_base.join("mods/managed.jar")).await, "managed удалён");
    assert!(fs.exists(&stale_base.join("mods/user.jar")).await, "user-файл вне managed цел");
    assert_eq!(
        fs.file_bytes(&stale_base.join("game/worlds/save.dat")).unwrap(),
        b"save",
        "game/ никогда не трогается"
    );
}

#[tokio::test]
async fn temps_swept_and_user_files_untouched() {
    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let k = key("s1", "b1", "fabric");
    let base = paths.instance_dir(&k);
    seed_cache(&fs, &paths, &k, NOW, "1.21.1");
    fs.seed_file(&base.join("mods/a.jar.download-abc123"), b"partial".to_vec());
    fs.seed_file(&base.join("mods/user.txt"), b"mine".to_vec());
    let clock = crate::ports::clock::ManualClock::new(NOW);
    let report = run_local_gc(fs.clone(), &paths, &InMemoryLocalStore::new(), &clock)
        .await
        .unwrap();
    assert_eq!(report.removed_temps, 1);
    assert!(!fs.exists(&base.join("mods/a.jar.download-abc123")).await);
    assert_eq!(fs.file_bytes(&base.join("mods/user.txt")).unwrap(), b"mine");
}

#[tokio::test]
async fn orphan_runtime_removed_mentioned_kept() {
    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let k = key("s1", "b1", "fabric");
    seed_cache(&fs, &paths, &k, NOW, "1.21.1"); // требует major 21
    fs.seed_file(&paths.java_runtime_dir("temurin", 21).join("bin/java"), b"j".to_vec());
    fs.seed_file(&paths.java_runtime_dir("corretto", 17).join("bin/java"), b"j".to_vec());
    let clock = crate::ports::clock::ManualClock::new(NOW);
    let report = run_local_gc(fs.clone(), &paths, &InMemoryLocalStore::new(), &clock)
        .await
        .unwrap();
    assert_eq!(report.removed_runtimes, vec!["corretto/17".to_string()]);
    assert!(fs.exists(&paths.java_runtime_dir("temurin", 21).join("bin/java")).await);
}

#[tokio::test]
async fn skins_lru_evicts_oldest_until_cap() {
    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let skins = paths.skins_cache_dir();
    fs.seed_file(&skins.join("old.png"), vec![b'o'; 60]);
    fs.seed_file(&skins.join("mid.png"), vec![b'm'; 60]);
    fs.seed_file(&skins.join("new.png"), vec![b'n'; 60]);
    let limits = GcLimits { skins_max_bytes: 100, ..Default::default() };
    let clock = crate::ports::clock::ManualClock::new(NOW);
    let report = run_local_gc_with_limits(fs.clone(), &paths, &clock, limits)
        .await
        .unwrap();
    assert_eq!(report.evicted_cache_bytes, 120);
    assert!(!fs.exists(&skins.join("old.png")).await);
    assert!(!fs.exists(&skins.join("mid.png")).await);
    assert!(fs.exists(&skins.join("new.png")).await, "свежий файл сохранён");
}
