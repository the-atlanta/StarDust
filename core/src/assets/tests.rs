use super::*;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::paths::DataPaths;
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;

fn b64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(ALPHABET[(b[0] >> 2) as usize] as char);
        out.push(ALPHABET[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}

fn test_backend(fake: FakeHttpClient) -> Arc<BackendClient> {
    let resolver = FakeDnsResolver::new();
    for host in ["api.minecraftservices.com", "sessionserver.mojang.com", "textures.minecraft.net", "auth.example.org"] {
        resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
    }
    Arc::new(BackendClient::new(
        Arc::new(fake),
        AllowlistPolicy {
            allowed_hosts: vec!["api.minecraftservices.com".to_string()],
            allow_private_dev: false,
        },
        Arc::new(resolver),
    ))
}

#[tokio::test]
async fn markup_is_served_only_when_valid() {
    let fs = Arc::new(FakeFileSystem::new());
    let paths = DataPaths::new(PathBuf::from("data"));
    let file = |name: &str| paths.root.join("skin-markup").join(format!("{name}.skinmarkup.json"));
    use crate::ports::file_system::FileSystem as _;
    fs.write_atomic(&file("nikki"), br#"{"version":1,"fingers":true}"#, 0o644).await.unwrap();
    fs.write_atomic(&file("bad"), br#"{"version":2}"#, 0o644).await.unwrap();
    let assets = LiveAssets::new(test_backend(FakeHttpClient::new()), paths.clone(), fs.clone());
    assert!(assets.skin_markup("nikki").await.is_some());
    assert!(assets.skin_markup("bad").await.is_none());
    assert!(assets.skin_markup("../x").await.is_none());
}

fn skin_png() -> Vec<u8> {
    png::encode_rgba(64, 64, &vec![120u8; 64 * 64 * 4])
}

#[tokio::test]
async fn live_skin_resolves_caches_and_crops_head() {
    let skin = skin_png();
    let cape = png::encode_rgba(8, 8, &vec![200u8; 8 * 8 * 4]);
    let profile_json = serde_json::json!({
        "textures": {
            "SKIN": {"url": "http://textures.minecraft.net/texture/deadbeefcafe", "metadata": {"model": "slim"}},
            "CAPE": {"url": "http://textures.minecraft.net/texture/c0ffee1234"}
        }
    });
    let fake = FakeHttpClient::new();
    fake.add_route(
        "GET",
        "https://api.minecraftservices.com/minecraft/profile/lookup/name/Steve",
        200,
        vec![("content-type".to_string(), "application/json".to_string())],
        vec![br#"{"id":"069a79f444e94726a5befca90e38aaf5","name":"Steve"}"#.to_vec()],
    );
    fake.add_route(
        "GET",
        "https://sessionserver.mojang.com/session/minecraft/profile/069a79f444e94726a5befca90e38aaf5",
        200,
        vec![("content-type".to_string(), "application/json".to_string())],
        vec![serde_json::json!({"properties":[{"name":"textures","value": b64_encode(profile_json.to_string().as_bytes())}]}).to_string().into_bytes()],
    );
    fake.add_route("GET", "https://textures.minecraft.net/texture/deadbeefcafe", 200, vec![], vec![skin.clone()]);
    fake.add_route("GET", "https://textures.minecraft.net/texture/c0ffee1234", 200, vec![], vec![cape.clone()]);
    let backend = test_backend(fake.clone());
    let fs = Arc::new(FakeFileSystem::new());
    let assets = LiveAssets::new(backend, DataPaths::new(PathBuf::from("data")), fs.clone());

    let first = assets.player_skin(Some("Steve"), None, false).await.unwrap();
    assert_eq!(first.png, skin);
    assert_eq!(first.model, SkinModel::Slim);
    assert_eq!(first.cape_png.as_deref(), Some(cape.as_slice()));
    assert_eq!(first.source, AssetSource::Network);

    let second = assets.player_skin(Some("Steve"), None, false).await.unwrap();
    assert_eq!(second.source, AssetSource::Cache);
    let texture_requests = fake
        .requests()
        .iter()
        .filter(|r| r.url.contains("textures.minecraft.net/texture/deadbeefcafe"))
        .count();
    assert_eq!(texture_requests, 1, "кэш по хэшу: текстура тянется один раз");

    let head = assets.player_skin(None, Some("069a79f4-44e9-4726-a5be-fca90e38aaf5"), true).await.unwrap();
    assert_eq!(png::png_dimensions(&head.png), Some((8, 8)));
}

#[test]
fn texture_url_validation_rejects_foreign_hosts() {
    assert_eq!(
        texture_hash_from_url(Some("http://textures.minecraft.net/texture/abc123")).unwrap(),
        "abc123"
    );
    assert!(texture_hash_from_url(Some("https://evil.example/texture/abc123")).is_err());
    assert!(texture_hash_from_url(Some("http://textures.minecraft.net/other/abc123")).is_err());
    assert!(texture_hash_from_url(Some("http://textures.minecraft.net/texture/")).is_err());
    assert!(texture_hash_from_url(Some("http://textures.minecraft.net/texture/not-hex!")).is_err());
    assert!(texture_hash_from_url(None).is_err());
}

#[tokio::test]
async fn item_icon_from_assets_index_and_placeholder() {
    let fs = FakeFileSystem::new();
    let base = PathBuf::from("data/instances/demo/minecraft/assets");
    fs.seed_file(
        base.join("indexes/1.21.1.json"),
        br#"{"objects":{"minecraft:textures/item/diamond_sword.png":{"hash":"ab12cd34","size":4}}}"#.to_vec(),
    );
    fs.seed_file(base.join("objects/ab/ab12cd34"), b"ICON".to_vec());
    let assets = LiveAssets::new(
        test_backend(FakeHttpClient::new()),
        DataPaths::new(PathBuf::from("data")),
        Arc::new(fs),
    );

    let found = assets.item_icon("1.21.1", "minecraft:diamond_sword").await.unwrap();
    assert_eq!(found.png.as_deref(), Some(b"ICON".as_slice()));
    assert_eq!(found.placeholder, None);

    let missing = assets.item_icon("1.21.1", "minecraft:totally_made_up_item").await.unwrap();
    assert_eq!(missing.png, None);
    assert_eq!(missing.placeholder.as_deref(), Some("not_found"));

    assert!(assets.item_icon("1.21.1", "../escape").await.is_err());
}

#[tokio::test]
async fn own_account_skin_comes_from_auth_server() {
    let fake = FakeHttpClient::new();
    let id = "2dffffc1a3834f18aeefee0c6e8f5414";
    fake.add_route(
        "GET",
        &format!("https://auth.example.org/api/skin/{id}"),
        200,
        vec![("x-skin-model".to_string(), "slim".to_string())],
        vec![skin_png()],
    );
    fake.add_route("GET", &format!("https://auth.example.org/api/cape/{id}"), 404, vec![], vec![]);
    let assets = LiveAssets::new(
        test_backend(fake),
        DataPaths::new(PathBuf::from("data")),
        Arc::new(FakeFileSystem::new()),
    );
    let out = assets.account_skin("https://auth.example.org/", id, false).await.unwrap();
    assert_eq!(out.png, skin_png());
    assert_eq!(out.model, SkinModel::Slim);
    assert!(out.cape_png.is_none());
}
