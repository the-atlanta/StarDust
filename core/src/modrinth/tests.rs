use super::*;
use crate::backend::AllowlistPolicy;
use crate::downloader::DownloadPool;
use crate::ports::clock::ManualClock;
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};
use crate::ports::idgen::DeterministicIdGen;
use sha1::{Digest as _, Sha1};
use sha2::{Digest as _, Sha512};
use std::net::IpAddr;

fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn sha512_hex(bytes: &[u8]) -> String {
    Sha512::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn setup(fake: FakeHttpClient, mode: ModrinthMode, base: &str) -> (ModrinthClient, Arc<Downloader>, FakeFileSystem) {
    let resolver = FakeDnsResolver::new();
    for host in ["127.0.0.1", "cdn.modrinth.com", "api.modrinth.com"] {
        resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
    }
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec![
                "127.0.0.1".to_string(),
                "cdn.modrinth.com".to_string(),
                "api.modrinth.com".to_string(),
            ],
            allow_private_dev: true,
        },
        Arc::new(resolver),
    ));
    let fs = FakeFileSystem::new();
    let downloader = Arc::new(Downloader::new(
        backend.clone(),
        Arc::new(fs.clone()),
        Arc::new(ManualClock::new(0)),
        Arc::new(DeterministicIdGen::new(1)),
        Arc::new(DownloadPool::new(2)),
    ));
    (
        ModrinthClient::new(backend, base.to_string(), mode),
        downloader,
        fs,
    )
}

fn pack_file(url: &str, content: &[u8], with_sha1: bool) -> PackFile {
    PackFile {
        url: url.to_string(),
        filename: "pack.zip".to_string(),
        size: content.len() as u64,
        primary: true,
        hashes: PackHashes {
            sha1: with_sha1.then(|| sha1_hex(content)),
            sha512: Some(sha512_hex(content)),
        },
    }
}

#[tokio::test]
async fn legacy_proxy_search_versions_download_with_sha1() {
    let content = b"shader-pack-bytes";
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/public/shaders/search",
        200,
        vec![],
        vec![br#"{"hits":[{"project_id":"abc12345","slug":"fancy-shaders","title":"Fancy Shaders","description":"nice","icon_url":null,"downloads":123,"follows":4}]}"#.to_vec()],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/public/shaders/versions",
        200,
        vec![],
        vec![format!(
            r#"[{{"id":"v1","version_number":"1.0","name":"Fancy 1.0","game_versions":["1.21.1"],"loaders":["fabric"],"files":[{{"url":"https://cdn.modrinth.com/data/abc/pack.zip","filename":"pack.zip","size":{},"primary":true,"hashes":{{"sha1":"{}"}}}}]}}]"#,
            content.len(),
            sha1_hex(content)
        )
        .into_bytes()],
    );
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/public/shaders/download",
        200,
        vec![],
        vec![content.to_vec()],
    );
    let (client, downloader, fs) = setup(fake.clone(), ModrinthMode::Legacy, "http://127.0.0.1:8080");

    let hits = client.search(PackKind::Shader, Some("fancy")).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].project_id, "abc12345");

    let versions = client.versions(PackKind::Shader, "abc12345").await.unwrap();
    assert_eq!(versions.len(), 1);
    let file = versions[0].primary_file().expect("primary file").clone();
    assert_eq!(file.url, "https://cdn.modrinth.com/data/abc/pack.zip");

    let dest = PathBuf::from("shaderpacks/pack.zip");
    let outcome = client
        .download_pack(PackKind::Shader, &file, dest.clone(), &downloader)
        .await
        .unwrap();
    assert_eq!(outcome.bytes_written, content.len() as u64);
    assert_eq!(fs.file_bytes(&dest).unwrap(), content);
    let all_requests = fake.requests();
    let download_req = all_requests
        .iter()
        .find(|r| r.url.contains("/public/shaders/download"))
        .expect("прокси-запрос загрузки");
    assert!(
        download_req.url.contains("cdn.modrinth.com"),
        "оригинальный CDN URL в query прокси: {}",
        download_req.url
    );
}

#[tokio::test]
async fn download_rejects_non_cdn_host_without_network() {
    let fake = FakeHttpClient::new();
    let (client, downloader, _fs) =
        setup(fake.clone(), ModrinthMode::Legacy, "http://127.0.0.1:8080");
    let file = pack_file("https://evil.example/x.zip", b"x", true);
    let err = client
        .download_pack(PackKind::Shader, &file, PathBuf::from("shaderpacks/x.zip"), &downloader)
        .await
        .unwrap_err();
    assert_eq!(err.code, "modrinth.host_not_allowed");
    assert!(fake.requests().is_empty(), "сеть не должна дёргаться");
}

#[tokio::test]
async fn download_sha512_only_and_tamper_fails() {
    let content = b"resource-pack-bytes";
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "http://127.0.0.1:8080/public/resourcepacks/download",
        200,
        vec![],
        vec![content.to_vec()],
    );
    let (client, downloader, fs) =
        setup(fake.clone(), ModrinthMode::Legacy, "http://127.0.0.1:8080");
    let file = PackFile {
        url: "https://cdn.modrinth.com/data/rp/pack.zip".to_string(),
        filename: "pack.zip".to_string(),
        size: content.len() as u64,
        primary: true,
        hashes: PackHashes { sha1: None, sha512: Some(sha512_hex(content)) },
    };
    let dest = PathBuf::from("resourcepacks/pack.zip");
    client
        .download_pack(PackKind::ResourcePack, &file, dest.clone(), &downloader)
        .await
        .unwrap();
    assert_eq!(fs.file_bytes(&dest).unwrap(), content);

    let mut tampered_file = pack_file("https://cdn.modrinth.com/data/rp/pack.zip", content, false);
    tampered_file.hashes.sha512 = Some(sha512_hex(b"other-bytes!!!"));
    let dest2 = PathBuf::from("resourcepacks/pack2.zip");
    let err = client
        .download_pack(PackKind::ResourcePack, &tampered_file, dest2.clone(), &downloader)
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::IntegrityMismatch);
    assert!(fs.file_bytes(&dest2).is_none());
}

#[tokio::test]
async fn new_mode_direct_api_paths() {
    let content = b"direct-bytes";
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "https://api.modrinth.com/v2/search",
        200,
        vec![],
        vec![br#"{"hits":[]}"#.to_vec()],
    );
    fake.add_route(
        "GET",
        "https://cdn.modrinth.com/data/direct.zip",
        200,
        vec![],
        vec![content.to_vec()],
    );
    let (client, downloader, fs) =
        setup(fake.clone(), ModrinthMode::New, "https://api.modrinth.com/v2");
    let hits = client.search(PackKind::Shader, None).await.unwrap();
    assert!(hits.is_empty());
    let file = pack_file("https://cdn.modrinth.com/data/direct.zip", content, true);
    let dest = PathBuf::from("shaderpacks/direct.zip");
    client
        .download_pack(PackKind::Shader, &file, dest.clone(), &downloader)
        .await
        .unwrap();
    assert_eq!(fs.file_bytes(&dest).unwrap(), content);
    assert!(
        fake.requests().iter().any(|r| r.url.starts_with("https://api.modrinth.com/v2/search")),
        "New ходит в прямой API: {:?}",
        fake.requests()
    );
}
