//! Паритет с оригинальным лаунчером по сторонним модам; dev-флаг.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use super::external::ExternalMods;
use super::tests::{launch_manifest, mod_file};
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::modpack::manifest::{BlockRule, LoaderKindDomain, ManifestTokenSource};
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};
use crate::ports::file_system::FileSystem as _;

struct Token;
#[async_trait::async_trait]
impl ManifestTokenSource for Token {
    async fn launcher_token(&self) -> crate::error::Result<Option<String>> {
        Ok(Some("t".to_string()))
    }
}

fn jar(id: &str) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(format!(r#"{{"id":"{id}"}}"#).as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

/// Прогон enforce+report; возвращает (диск, запросы).
async fn run(purge: bool) -> (Arc<FakeFileSystem>, Vec<String>) {
    let http = FakeHttpClient::new();
    let auth = "http://127.0.0.1:8080";
    http.add_route("GET", &format!("{auth}/api/external-policy"), 200, vec![], vec![
        format!(r#"{{"purgeExternal":{purge}}}"#).into_bytes(),
    ]);
    http.add_route("POST", &format!("{auth}/api/report-external-mods"), 200, vec![], vec![]);
    let http = Arc::new(http);
    let fs = Arc::new(FakeFileSystem::new());
    fs.seed_file("i/mods/a.jar", jar("a"));
    fs.seed_file("i/mods/mine.jar", jar("mine"));
    // Правило должно ловить и по modId, не только по имени файла.
    fs.seed_file("i/mods/renamed.jar", jar("tweakeroo"));
    fs.seed_file("i/mods/off.jar.dis", jar("off"));
    fs.seed_file("i/resourcepacks/xray.zip", b"pack".to_vec());
    let external = ExternalMods {
        backend: Arc::new(BackendClient::new(
            http.clone(),
            AllowlistPolicy { allowed_hosts: vec!["127.0.0.1".into()], allow_private_dev: true },
            Arc::new(FakeDnsResolver::new()),
        )),
        auth_url: auth.to_string(),
        token: Arc::new(Token),
        fs: fs.clone(),
        data_dir: "data".into(),
    };
    let mut manifest = launch_manifest(
        LoaderKindDomain::Fabric,
        vec![mod_file("a", "mods/a.jar", b"x", false, true)],
    );
    manifest.block_rules = vec![BlockRule { name_substring: Some("Tweakeroo".into()), sha256: None }];
    external.enforce(&PathBuf::from("i"), &manifest).await.unwrap();
    external.report(&PathBuf::from("i"), &manifest).await;
    let seen = http.requests().iter().map(|r| r.url.clone()).collect();
    (fs, seen)
}

async fn present(fs: &FakeFileSystem, path: &str) -> bool {
    fs.exists(&PathBuf::from(path)).await
}

#[tokio::test]
async fn original_behaviour() {
    {
        let skipped = false;
        for purge in [false, true] {
            let (fs, seen) = run(purge).await;
            assert!(present(&fs, "i/mods/a.jar").await);
            assert_eq!(present(&fs, "i/mods/renamed.jar").await, skipped);
            assert_eq!(present(&fs, "i/removed-mods/mods/renamed.jar").await, !skipped);
            assert_eq!(present(&fs, "i/mods/mine.jar").await, skipped || !purge);
            assert_eq!(present(&fs, "i/mods/off.jar.dis").await, skipped || !purge);
            assert_eq!(present(&fs, "i/resourcepacks/xray.zip").await, skipped || !purge);
            // Убранное не удаляется, а лежит в removed-mods/.
            assert_eq!(present(&fs, "i/removed-mods/resourcepacks/xray.zip").await, !skipped && purge);
            if skipped {
                assert!(seen.is_empty(), "при пропуске никаких запросов: {seen:?}");
            } else {
                let reported = seen.iter().any(|u| u.ends_with("report-external-mods"));
                assert_eq!(reported, !purge, "{seen:?}");
            }
        }
    }
}

#[tokio::test]
async fn crash_artifacts_include_game_logs() {
    {
        let skipped = false;
        let manifest = launch_manifest(LoaderKindDomain::Fabric, Vec::new());
        let h = super::tests2::launch_harness(manifest.clone(), &[], false, None).await;
        let key = crate::paths::InstanceKey {
            server_id: "srv1".to_string(),
            build_key: "buildA".to_string(),
            loader: "fabric".to_string(),
        };
        let dir = h.paths.instance_dir(&key);
        h.fs.seed_file(dir.join("mods/tweakeroo.jar"), b"jar".to_vec());
        h.fs.seed_file(dir.join("logs/latest.log"), b"- tweakeroo 0.1".to_vec());
        h.fs.seed_file(dir.join("logs/debug.log"), b"tweakeroo".to_vec());
        h.fs.seed_file(dir.join("crash-reports/crash-1.txt"), b"tweakeroo".to_vec());
        h.fs.seed_file(dir.join("hs_err_pid1.log"), b"tweakeroo".to_vec());
        let a = h.actor.build_crash_artifacts(&key, &manifest, "25", &dir).await;
        assert_eq!(a.latest_log_tail.is_empty(), skipped);
        assert_eq!(a.crash_reports.is_empty(), skipped);
        assert_eq!(a.debug_log.is_none(), skipped);
        assert_eq!(a.hs_err.is_empty(), skipped);
        assert_eq!(a.env.mods.contains(&"tweakeroo.jar".to_string()), !skipped);
    }
}
