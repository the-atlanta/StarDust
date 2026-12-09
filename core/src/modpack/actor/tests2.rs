use super::*;
use crate::modpack::manifest::{
    FileSide, LoaderKindDomain, ManifestDependency, ManifestFile, ManifestProfile,
};
use crate::ports::fake::{FakeFileSystem, FakeHttpClient};
use std::path::PathBuf;
use super::tests::*;

#[tokio::test]
async fn kill_mid_sync_recovers_by_replanning() {
    use crate::modpack::executor::SyncJournal;
    use crate::modpack::sha_index::{save_managed, ManagedEntry, ManagedMap, ShaIndexEntry};

    let contents: [(&str, &[u8]); 3] = [("a", b"content-a"), ("b", b"content-b"), ("c", b"content-c")];
    let manifest = sync_manifest(&contents);
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/manifest",
        200,
        vec![],
        vec![manifest_route_json(&manifest)],
    );
    for (name, bytes) in &contents {
        fake.add_route(
            "GET",
            &format!("https://cdn.example/mods/{name}.jar"),
            200,
            vec![],
            vec![bytes.to_vec()],
        );
    }
    let fs = Arc::new(FakeFileSystem::new());
    let h = sync_harness(fake.clone(), fs.clone(), &manifest);
    let key = test_key();
    let paths = DataPaths::new(PathBuf::from("data"));
    let base = paths.instance_dir(&key);

    // Праймим актор и «применяем» файл A до убийства остального синка.
    let _ = h.actor.get_choices(&key, &manifest).await.unwrap();
    fs.seed_file(base.join("mods/a.jar"), b"content-a".to_vec());
    let meta_a = fs.metadata(&base.join("mods/a.jar")).await.unwrap().unwrap();
    h.sha
        .record(
            "s1/b1/fabric",
            &ShaIndexEntry {
                path: "mods/a.jar".to_string(),
                size: meta_a.size,
                mtime_ms: meta_a.mtime_ms,
                blake3: Some(blake3::hash(b"content-a").to_hex().to_string()),
                sha1: None,
            },
        )
        .await
        .unwrap();
    let mut managed = ManagedMap::new();
    managed.insert(
        "mods/a.jar".to_string(),
        ManagedEntry {
            blake3: Some(blake3::hash(b"content-a").to_hex().to_string()),
            sha1: None,
            size: meta_a.size,
            applied_at_ms: 1,
        },
    );
    save_managed(&*fs, &paths.managed_files(&key), &managed).await.unwrap();
    // Остаток убийства: temp-файл загрузки B.
    fs.seed_file(base.join("mods/b.jar.download-deadbeef"), b"partial".to_vec());
    // Журнал intent от «убитой» операции.
    let journal = SyncJournal::new(h.journal_store.clone(), &key, "op-killed");
    journal.write_state("intent", 0, "deadbeef").await.unwrap();
    // Кэш манифеста для replay: fetch через fetcher первого актора.
    let deps_fetcher = {
        // fetcher внутри deps недоступен снаружи — повторяем fetch отдельным
        // актором через sync_now нельзя (убьёт); пишем кэш напрямую.
        let cache = crate::modpack::manifest::ManifestCache {
            fetched_at_ms: 1_000,
            etag: None,
            server_id: "s1".to_string(),
            manifest: manifest.clone(),
        };
        let bytes = serde_json::to_vec(&cache).unwrap();
        fs.write_atomic(&paths.manifest_cache(&key), &bytes, 0o600).await.unwrap();
        ()
    };
    let _ = deps_fetcher;

    // «Рестарт»: новый актор на тех же хранилищах.
    let restarted = {
        // Пересоздаём harness-актор с тем же fs/store через sync_harness-путь:
        // journal/sha stores общие через h, поэтому берём h.actor как есть —
        // replay_on_start не зависит от in-memory состояния манифестов.
        h.actor.clone()
    };
    restarted.replay_on_start().await.unwrap();

    assert_eq!(fs.file_bytes(&base.join("mods/a.jar")).unwrap(), b"content-a");
    assert_eq!(fs.file_bytes(&base.join("mods/b.jar")).unwrap(), b"content-b");
    assert_eq!(fs.file_bytes(&base.join("mods/c.jar")).unwrap(), b"content-c");
    assert!(
        !fs.keys().iter().any(|k| k.to_string_lossy().contains(".download-")),
        "temp не убран sweep'ом: {:?}",
        fs.keys()
    );
    let downloads_a = fake
        .requests()
        .iter()
        .filter(|r| r.url.contains("mods/a.jar"))
        .count();
    assert_eq!(downloads_a, 0, "применённое не должно качаться повторно");
    assert!(journal.read().await.unwrap().is_none(), "журнал должен быть очищен после commit");
}

#[tokio::test]
async fn toggle_during_sync_is_queued_and_generation_replans() {
    let contents: [(&str, &[u8]); 2] = [("a", b"content-a"), ("b", b"content-b")];
    let manifest = sync_manifest(&contents);
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/manifest",
        200,
        vec![],
        vec![manifest_route_json(&manifest)],
    );
    for (name, bytes) in &contents {
        fake.add_route(
            "GET",
            &format!("https://cdn.example/mods/{name}.jar"),
            200,
            vec![],
            vec![bytes.to_vec()],
        );
    }
    let fs = Arc::new(FakeFileSystem::new());
    let h = sync_harness(fake, fs.clone(), &manifest);
    let key = test_key();
    let paths = DataPaths::new(PathBuf::from("data"));
    let base = paths.instance_dir(&key);
    let _ = h.actor.get_choices(&key, &manifest).await.unwrap();

    // Удерживаем единственный слот пула: синк встанет на download.
    let permit = h.pool.acquire(crate::downloader::DownloadPriority::Sync).await;
    let op = h.actor.sync_now(key.clone(), "stable".to_string()).await.unwrap();
    // Дожидаемся intent-журнала (apply стартовал и упёрся в пул).
    for _ in 0..600 {
        let journal = crate::modpack::executor::SyncJournal::new(
            h.journal_store.clone(),
            &key,
            &op,
        );
        if journal.read().await.unwrap().is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(
        h.actor.is_sync_active(&key).await,
        "синк уже не активен, snapshot={:?}",
        h.registry.snapshot(&op)
    );
    let queued_choices = h
        .actor
        .set_enabled(&key, "mod0".to_string(), false)
        .await
        .unwrap();
    assert_eq!(queued_choices.enabled.get("mod0"), Some(&true), "toggle в очереди ещё не применён");
    assert_eq!(queued_choices.generation, 0);

    drop(permit);
    let snap = wait_op(&h.registry, &op).await;
    assert_eq!(snap.state, "succeeded", "snapshot: {snap:?}");
    assert_eq!(snap.phase, "sync.done");

    // После синка toggle применён перепланированием: mod0 уехал в .dis.
    assert!(!fs.exists(&base.join("mods/a.jar")).await);
    assert_eq!(fs.file_bytes(&base.join("mods/a.jar.dis")).unwrap(), b"content-a");
    let choices = h.actor.get_choices(&key, &manifest).await.unwrap();
    assert_eq!(choices.enabled.get("mod0"), Some(&false));
    assert_eq!(choices.generation, 1);
}

#[test]
fn profile_filter_keeps_common_and_own_files() {
    let mut common = test_file("common", true, None);
    common.profiles = Vec::new();
    let mut perf = test_file("perfmod", true, None);
    perf.profiles = vec!["perf".to_string()];
    let mut quality = test_file("qualmod", true, None);
    quality.profiles = vec!["quality".to_string()];
    let mut manifest = test_manifest();
    manifest.files = vec![common, perf, quality];

    let filtered = filter_manifest_for_profile(&manifest, Some("perf"));
    let ids: Vec<&str> = filtered.files.iter().map(|f| f.mod_id.as_str()).collect();
    assert_eq!(ids, vec!["common", "perfmod"]);
    assert_eq!(
        filter_manifest_for_profile(&manifest, None).files.len(),
        3
    );
}
