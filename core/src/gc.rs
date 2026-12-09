//! Локальный GC (mark-sweep по времени, без графа ссылок): темпы загрузок,
//! протухшие staging, инстансы старше retention (метаданные + managed-файлы;
//! `game/` и пользовательские файлы вне managed не трогаются никогда),
//! orphan-runtime'ы major'ов, не упомянутых ни в одном кэше манифестов,
//! LRU-эвикция кэша скинов.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::Result;
use crate::java::catalog::JavaVendor;
use crate::java::resolver::remove_recursive;
use crate::minecraft::launch::required_java_major;
use crate::modpack::sha_index::load_managed;
use crate::paths::{DataPaths, InstanceKey};
use crate::ports::clock::Clock;
use crate::ports::file_system::FileSystem;
use crate::ports::local_store::LocalStore;

pub const INSTANCE_RETENTION_MS: i64 = 30 * 24 * 3600 * 1000;
pub const SKIN_CACHE_MAX_BYTES: u64 = 256 * 1024 * 1024;
pub const STAGING_TTL_MS: i64 = 24 * 3600 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GcReport {
    pub removed_temps: u64,
    pub removed_staging: u64,
    pub removed_instances: Vec<String>,
    pub removed_runtimes: Vec<String>,
    pub evicted_cache_bytes: u64,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct GcLimits {
    retention_ms: i64,
    staging_ttl_ms: i64,
    skins_max_bytes: u64,
}

impl Default for GcLimits {
    fn default() -> Self {
        Self {
            retention_ms: INSTANCE_RETENTION_MS,
            staging_ttl_ms: STAGING_TTL_MS,
            skins_max_bytes: SKIN_CACHE_MAX_BYTES,
        }
    }
}

struct CachePeek {
    fetched_at_ms: i64,
    mc_version: String,
}

async fn read_cache_peek(fs: &dyn FileSystem, instance_dir: &Path) -> Option<CachePeek> {
    let bytes = fs.read(&instance_dir.join("manifest-cache.json")).await.ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let fetched_at_ms = value.get("fetched_at_ms")?.as_i64()?;
    let mc_version = value
        .get("manifest")
        .and_then(|m| m.get("mc_version"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    Some(CachePeek { fetched_at_ms, mc_version })
}

/// (rel_path от base, size, mtime_ms) всех файлов под каталогом (рекурсивно).
async fn walk_files(
    fs: &dyn FileSystem,
    base: &Path,
    rel: &Path,
    depth: usize,
    out: &mut Vec<(PathBuf, u64, i64)>,
) {
    if depth == 0 {
        return;
    }
    let dir = base.join(rel);
    let Ok(names) = fs.read_dir(&dir).await else {
        return;
    };
    for name in names {
        let child_rel = rel.join(&name);
        let full = base.join(&child_rel);
        match fs.metadata(&full).await {
            Ok(Some(meta)) if meta.is_dir => {
                Box::pin(walk_files(fs, base, &child_rel, depth - 1, out)).await;
            }
            Ok(Some(meta)) => out.push((child_rel, meta.size, meta.mtime_ms)),
            _ => {}
        }
    }
}

async fn enumerate_instances(fs: &dyn FileSystem, paths: &DataPaths) -> Vec<InstanceKey> {
    let mut out = Vec::new();
    let root = paths.instances_dir();
    let Ok(servers) = fs.read_dir(&root).await else {
        return out;
    };
    for server in servers {
        let Ok(builds) = fs.read_dir(&root.join(&server)).await else {
            continue;
        };
        for build in builds {
            let Ok(loaders) = fs.read_dir(&root.join(&server).join(&build)).await else {
                continue;
            };
            for loader in loaders {
                let key = InstanceKey {
                    server_id: server.clone(),
                    build_key: build.clone(),
                    loader: loader.clone(),
                };
                if InstanceKey::validate_segment(&key.server_id).is_ok()
                    && InstanceKey::validate_segment(&key.build_key).is_ok()
                    && InstanceKey::validate_segment(&key.loader).is_ok()
                {
                    out.push(key);
                }
            }
        }
    }
    out
}

pub async fn run_local_gc(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    store: &dyn LocalStore,
    clock: &dyn Clock,
) -> Result<GcReport> {
    let _ = store; // GC работает по файлам; стор для будущих mark-источников.
    run_local_gc_with_limits(fs, paths, clock, GcLimits::default()).await
}

pub(crate) async fn run_local_gc_with_limits(
    fs: Arc<dyn FileSystem>,
    paths: &DataPaths,
    clock: &dyn Clock,
    limits: GcLimits,
) -> Result<GcReport> {
    let now = clock.now_ms();
    let mut report = GcReport {
        removed_temps: 0,
        removed_staging: 0,
        removed_instances: Vec::new(),
        removed_runtimes: Vec::new(),
        evicted_cache_bytes: 0,
    };

    let instances = enumerate_instances(&*fs, paths).await;

    // Required majors собираем ДО удалений инстансов (упоминание в любом кэше).
    let mut required_majors: BTreeSet<u32> = BTreeSet::new();
    let mut caches: Vec<(InstanceKey, Option<CachePeek>)> = Vec::new();
    for key in &instances {
        let peek = read_cache_peek(&*fs, &paths.instance_dir(key)).await;
        if let Some(peek) = &peek {
            if !peek.mc_version.is_empty() {
                required_majors.insert(required_java_major(&peek.mc_version));
            }
        }
        caches.push((key.clone(), peek));
    }

    // 1) Темпы загрузок любого возраста во всех инстансах.
    for key in &instances {
        let base = paths.instance_dir(key);
        let mut files = Vec::new();
        walk_files(&*fs, &base, Path::new(""), 6, &mut files).await;
        for (rel, _size, _mtime) in files {
            let is_temp = rel
                .file_name()
                .map(|n| n.to_string_lossy().contains(".download-"))
                .unwrap_or(false);
            if is_temp && fs.remove(&base.join(&rel)).await.is_ok() {
                report.removed_temps += 1;
            }
        }
    }

    // 2) Протухшие инстансы: метаданные + managed-файлы; game/ и user-файлы целы.
    for (key, peek) in &caches {
        let Some(peek) = peek else { continue };
        if now - peek.fetched_at_ms <= limits.retention_ms {
            continue;
        }
        let base = paths.instance_dir(key);
        let managed = load_managed(&*fs, &paths.managed_files(key)).await.unwrap_or_default();
        for rel in managed.keys() {
            let _ = fs.remove(&base.join(rel)).await;
        }
        for metadata_file in [
            "manifest-cache.json",
            "mod-choices.json",
            "selected-profile.json",
            "managed-files.json",
            "session.json",
            "external-blocked.json",
        ] {
            let _ = fs.remove(&base.join(metadata_file)).await;
        }
        let _ = remove_recursive(&*fs, &base.join("libraries")).await;
        report.removed_instances.push(key.to_string());
    }

    // 3) Протухшие staging-каталоги обновлений.
    let updates_dir = paths.updates_dir();
    if let Ok(names) = fs.read_dir(&updates_dir).await {
        for name in names {
            if !name.starts_with("staging-") {
                continue;
            }
            let dir = updates_dir.join(&name);
            let mtime = fs
                .metadata(&dir)
                .await
                .ok()
                .flatten()
                .map(|m| m.mtime_ms)
                .unwrap_or(0);
            if now - mtime > limits.staging_ttl_ms
                && remove_recursive(&*fs, &dir).await.is_ok()
            {
                report.removed_staging += 1;
            }
        }
    }

    // 4) Orphan-runtime'ы: major не требуется ни одним кэшем манифестов.
    let java_root = paths.root.join("java");
    if let Ok(vendors) = fs.read_dir(&java_root).await {
        for vendor_name in vendors {
            let Some(vendor) = JavaVendor::from_dir_name(&vendor_name) else {
                continue;
            };
            let vendor_dir = java_root.join(&vendor_name);
            if let Ok(majors) = fs.read_dir(&vendor_dir).await {
                for major_name in majors {
                    let Ok(major) = major_name.parse::<u32>() else {
                        continue;
                    };
                    if !required_majors.contains(&major)
                        && remove_recursive(&*fs, &vendor_dir.join(&major_name)).await.is_ok()
                    {
                        report
                            .removed_runtimes
                            .push(format!("{}/{}", vendor.dir_name(), major));
                    }
                }
            }
        }
    }

    // 5) LRU-эвикция кэша скинов по mtime.
    let skins_dir = paths.skins_cache_dir();
    let mut skin_files = Vec::new();
    walk_files(&*fs, &skins_dir, Path::new(""), 4, &mut skin_files).await;
    let mut total: u64 = skin_files.iter().map(|(_, size, _)| *size).sum();
    if total > limits.skins_max_bytes {
        skin_files.sort_by_key(|(_, _, mtime)| *mtime);
        for (rel, size, _mtime) in skin_files {
            if total <= limits.skins_max_bytes {
                break;
            }
            if fs.remove(&skins_dir.join(&rel)).await.is_ok() {
                total -= size;
                report.evicted_cache_bytes += size;
            }
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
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
}
