use super::*;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::downloader::DownloadPool;
use crate::ports::clock::ManualClock;
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};
use crate::ports::idgen::DeterministicIdGen;
use std::io::Write as _;
use std::net::IpAddr;

fn harness(fake: FakeHttpClient, fs: Arc<FakeFileSystem>) -> MinecraftCatalog {
    let resolver = FakeDnsResolver::new();
    for host in [
        "piston-meta.mojang.com",
        "libraries.minecraft.net",
        "resources.download.minecraft.net",
        "piston-data.mojang.com",
    ] {
        resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
    }
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake.clone()),
        AllowlistPolicy {
            allowed_hosts: vec![
                "piston-meta.mojang.com".to_string(),
                "libraries.minecraft.net".to_string(),
                "resources.download.minecraft.net".to_string(),
                "piston-data.mojang.com".to_string(),
            ],
            allow_private_dev: false,
        },
        Arc::new(resolver),
    ));
    let downloader = Arc::new(Downloader::new(
        backend.clone(),
        fs.clone(),
        Arc::new(ManualClock::new(0)),
        Arc::new(DeterministicIdGen::new(1)),
        Arc::new(DownloadPool::new(2)),
    ));
    MinecraftCatalog::new(backend, downloader, fs)
}

fn build_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(Cursor::new(&mut buf));
        let options = zip::write::SimpleFileOptions::default();
        for (name, content) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(content).unwrap();
        }
        zip.finish().unwrap();
    }
    buf
}

#[test]
fn parse_mojang_downloads_shape() {
    let v = parse_version_json(
        br#"{"id":"1.21.1","mainClass":"net.minecraft.client.main.Main","assetIndex":{"url":"https://piston-data.mojang.com/index.json"},"libraries":[{"name":"net.fabricmc:yarn:1.21.1","downloads":{"artifact":{"url":"https://libraries.minecraft.net/yarn.jar","sha1":"abc","size":10}}}]}"#,
    )
    .unwrap();
    assert_eq!(v.id, "1.21.1");
    assert_eq!(v.assets_index_url, "https://piston-data.mojang.com/index.json");
    assert_eq!(v.libraries[0].sha1, "abc");
    assert_eq!(v.libraries[0].url, "https://libraries.minecraft.net/yarn.jar");
}

#[tokio::test]
async fn sha1_mismatch_library_fails_without_continuing() {
    let content = b"expected-content";
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar",
        200,
        vec![],
        vec![b"wrong-bytes".to_vec()],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let catalog = harness(fake, fs.clone());
    let v = VersionJson {
        id: "1.21.1".to_string(),
        main_class: "Main".to_string(),
        libraries: vec![LibraryEntry {
            name: "org.example:liba:1.0".to_string(),
            sha1: sha1_hex(content),
            size: content.len() as u64,
            url: "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar".to_string(),
            natives: None,
        }],
        assets_index_url: String::new(),
        ..Default::default()
    };
    let err = catalog
        .ensure_libraries(&v, Path::new("instance"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
    assert!(
        fs.file_bytes(Path::new("instance/libraries/org/example/liba/1.0/liba-1.0.jar")).is_none(),
        "битый артефакт не должен лежать в libraries"
    );
}

#[tokio::test]
async fn natives_zip_traversal_rejected_before_extract() {
    let zip_bytes = build_zip(&[("../evil.dll", b"evil"), ("good.dll", b"good")]);
    let fs = Arc::new(FakeFileSystem::new());
    let jar_dest = Path::new("instance/libraries/org/example/libn/1.0/libn-1.0-natives-linux.jar");
    fs.seed_file(jar_dest, zip_bytes);
    let catalog = harness(FakeHttpClient::new(), fs.clone());
    let mut natives = BTreeMap::new();
    natives.insert("linux".to_string(), "natives-linux".to_string());
    natives.insert("windows".to_string(), "natives-linux".to_string());
    if cfg!(target_os = "macos") {
        natives.insert("osx".to_string(), "natives-linux".to_string());
    }
    let v = VersionJson {
        id: "1.21.1".to_string(),
        main_class: "Main".to_string(),
        libraries: vec![LibraryEntry {
            name: "org.example:libn:1.0".to_string(),
            sha1: String::new(),
            size: 0,
            url: String::new(),
            natives: Some(natives),
        }],
        assets_index_url: String::new(),
        ..Default::default()
    };
    let err = catalog
        .extract_natives(&v, Path::new("instance"), Path::new("instance/natives"))
        .await
        .unwrap_err();
    assert_eq!(err.code, "catalog.zip_traversal");
    assert!(
        !fs.keys().iter().any(|k| k.to_string_lossy().contains("evil")),
        "файл за пределами natives не должен создаваться: {:?}",
        fs.keys()
    );
}

#[tokio::test]
async fn ensure_libraries_second_time_downloads_nothing() {
    let content = b"library-bytes";
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar",
        200,
        vec![],
        vec![content.to_vec()],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let catalog = harness(fake.clone(), fs);
    let v = VersionJson {
        id: "1.21.1".to_string(),
        main_class: "Main".to_string(),
        libraries: vec![LibraryEntry {
            name: "org.example:liba:1.0".to_string(),
            sha1: sha1_hex(content),
            size: content.len() as u64,
            url: "https://libraries.minecraft.net/org/example/liba/1.0/liba-1.0.jar".to_string(),
            natives: None,
        }],
        assets_index_url: String::new(),
        ..Default::default()
    };
    let cp1 = catalog.ensure_libraries(&v, Path::new("instance")).await.unwrap();
    assert_eq!(cp1.len(), 1);
    let count1 = fake.requests().len();
    let cp2 = catalog.ensure_libraries(&v, Path::new("instance")).await.unwrap();
    assert_eq!(cp2, cp1);
    assert_eq!(fake.requests().len(), count1, "повторное обеспечение не качает");
}

#[tokio::test]
async fn version_json_fetches_manifest_then_caches() {
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
        200,
        vec![],
        vec![br#"{"versions":[{"id":"1.21.1","url":"https://piston-meta.mojang.com/v/1.21.1.json"}]}"#.to_vec()],
    );
    fake.add_route(
        "GET",
        "https://piston-meta.mojang.com/v/1.21.1.json",
        200,
        vec![],
        vec![br#"{"id":"1.21.1","mainClass":"Main","libraries":[],"assetIndex":{"url":"https://piston-data.mojang.com/assets/1.json"}}"#.to_vec()],
    );
    let fs = Arc::new(FakeFileSystem::new());
    let catalog = harness(fake.clone(), fs);
    let v = catalog.version_json("1.21.1", Path::new("instance")).await.unwrap();
    assert_eq!(v.id, "1.21.1");
    let count = fake.requests().len();
    let v2 = catalog.version_json("1.21.1", Path::new("instance")).await.unwrap();
    assert_eq!(v2, v);
    assert_eq!(fake.requests().len(), count, "второй вызов — из кэша");
}

#[test]
fn classifier_in_name_gets_own_path() {
    let lib = |name: &str| LibraryEntry {
        name: name.to_string(),
        sha1: String::new(),
        size: 0,
        url: String::new(),
        natives: None,
    };
    let main = super::paths::library_rel_path(&lib("org.lwjgl:lwjgl-glfw:3.4.1"), None);
    let native =
        super::paths::library_rel_path(&lib("org.lwjgl:lwjgl-glfw:3.4.1:natives-macos"), None);
    assert_eq!(main, "org/lwjgl/lwjgl-glfw/3.4.1/lwjgl-glfw-3.4.1.jar");
    assert_eq!(native, "org/lwjgl/lwjgl-glfw/3.4.1/lwjgl-glfw-3.4.1-natives-macos.jar");
}
