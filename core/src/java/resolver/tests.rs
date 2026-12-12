use super::*;
use crate::backend::{AllowlistPolicy, BackendClient};
use crate::downloader::DownloadPool;
use crate::ports::clock::ManualClock;
use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient, FakeProcessRunner};
use crate::ports::idgen::DeterministicIdGen;
use std::io::Write as _;

fn build_java_zip() -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(Cursor::new(&mut buf));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(format!("jdk-21/bin/java{}", std::env::consts::EXE_SUFFIX), options).unwrap();
        zip.write_all(b"fake-java-binary").unwrap();
        zip.finish().unwrap();
    }
    buf
}

fn harness(
    entries: Vec<JavaCatalogEntry>,
    system_paths: Vec<PathBuf>,
) -> (JavaResolver, FakeFileSystem, FakeProcessRunner, FakeHttpClient) {
    let fake = FakeHttpClient::new();
    let resolver_dns = FakeDnsResolver::new();
    resolver_dns.add("api.adoptium.net", vec!["93.184.216.34".parse().unwrap()]);
    let backend = Arc::new(BackendClient::new(
        Arc::new(fake.clone()),
        AllowlistPolicy {
            allowed_hosts: vec!["api.adoptium.net".to_string()],
            allow_private_dev: false,
        },
        Arc::new(resolver_dns),
    ));
    let fs = FakeFileSystem::new();
    let runner = FakeProcessRunner::new();
    let resolver = JavaResolver::with_catalog_entries(
        Arc::new(fs.clone()),
        Arc::new(Downloader::new(
            backend,
            Arc::new(fs.clone()),
            Arc::new(ManualClock::new(0)),
            Arc::new(DeterministicIdGen::new(2)),
            Arc::new(DownloadPool::new(2)),
        )),
        DataPaths::new(PathBuf::from("data")),
        Arc::new(runner.clone()),
        entries,
        system_paths,
    );
    (resolver, fs, runner, fake)
}

fn temurin_entry() -> JavaCatalogEntry {
    JavaCatalogEntry {
        vendor: JavaVendor::Temurin,
        major: 21,
        download_url: "https://api.adoptium.net/v3/binary/latest/21-ga/mac/x64/jdk/hotspot/normal/eclipse".to_string(),
        sha256: String::new(),
        known_bad_versions: Vec::new(),
    }
}

#[tokio::test]
async fn resolve_prefers_installed_managed() {
    let paths = DataPaths::new(PathBuf::from("data"));
    let managed_bin = java_bin_in(&paths.java_runtime_dir("temurin", 21));
    let system_bin = PathBuf::from("/opt/fake-system/bin/java");
    let (resolver, fs, runner, _fake) = harness(
        vec![temurin_entry()],
        vec![system_bin.clone()],
    );
    fs.seed_file(&managed_bin, b"bin".to_vec());
    fs.seed_file(&system_bin, b"bin".to_vec());
    runner.script_output("temurin/21/bin/java", "openjdk 21.0.3 Temurin");
    runner.script_output("fake-system", "openjdk 21.0.1");
    let runtime = resolver.resolve(21).await.unwrap();
    assert_eq!(runtime.source, JavaSource::Managed);
    assert_eq!(runtime.java_bin, managed_bin);
}

#[tokio::test]
async fn resolve_falls_back_to_system() {
    let system_bin = PathBuf::from("/opt/fake-system/bin/java");
    let (resolver, fs, runner, _fake) =
        harness(vec![temurin_entry()], vec![system_bin.clone()]);
    fs.seed_file(&system_bin, b"bin".to_vec());
    runner.script_output("fake-system", "openjdk 21.0.1");
    let runtime = resolver.resolve(21).await.unwrap();
    assert_eq!(runtime.source, JavaSource::System);
    assert_eq!(runtime.vendor, "openjdk");
}

#[tokio::test]
async fn resolve_downloads_managed_when_absent() {
    let (resolver, fs, runner, fake) = harness(vec![temurin_entry()], vec![]);
    fake.add_route(
        "GET",
        "https://api.adoptium.net/v3/binary/latest/21-ga",
        200,
        vec![],
        vec![build_java_zip()],
    );
    runner.script_output("bin/java", "openjdk 21.0.3 Temurin");
    let runtime = resolver.resolve(21).await.unwrap();
    assert_eq!(runtime.source, JavaSource::Managed);
    assert_eq!(runtime.major, 21);
    assert!(fs.exists(&runtime.java_bin).await);
    assert_eq!(fake.requests().len(), 1);
}

#[tokio::test]
async fn known_bad_version_sets_cve_warning() {
    let paths = DataPaths::new(PathBuf::from("data"));
    let managed_bin = java_bin_in(&paths.java_runtime_dir("temurin", 21));
    let mut entry = temurin_entry();
    entry.known_bad_versions = vec!["21.0.2".to_string()];
    let (resolver, fs, runner, _fake) = harness(vec![entry], vec![]);
    fs.seed_file(&managed_bin, b"bin".to_vec());
    runner.script_output("temurin/21/bin/java", "openjdk 21.0.2 Temurin");
    let runtime = resolver.resolve(21).await.unwrap();
    let warning = runtime.cve_warning.expect("CVE warning");
    assert!(warning.contains("21.0.2"), "{warning}");
}

#[tokio::test]
async fn no_catalog_entry_error() {
    let (resolver, _fs, _runner, _fake) = harness(vec![], vec![]);
    let err = resolver.resolve(21).await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::InvalidInput);
    assert_eq!(err.code, "java.no_catalog_entry");
}

#[test]
fn java_bin_in_prefers_macos_contents_layout() {
    #[cfg(not(target_os = "macos"))]
    return;
    #[cfg(target_os = "macos")]
    {
        let dir = std::env::temp_dir().join(format!(
            "stardust-java-bin-test-{}",
            std::process::id()
        ));
        let nested = dir.join("Contents").join("Home").join("bin").join("java");
        std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
        std::fs::write(&nested, b"x").unwrap();
        assert_eq!(java_bin_in(&dir), nested);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[tokio::test]
async fn resolve_finds_legacy_runtime_layout() {
    let paths = DataPaths::new(PathBuf::from("data"));
    let (resolver, fs, runner, _fake) = harness(vec![], vec![]);
    let legacy_bin = java_bin_in(&paths.legacy_java_runtime_dir("temurin", 21));
    fs.seed_file(&legacy_bin, b"bin".to_vec());
    runner.script_output("runtime/temurin/java-21", "openjdk 21.0.5 Temurin");
    let runtime = resolver.resolve(21).await.unwrap();
    assert_eq!(runtime.java_bin, legacy_bin);
    assert_eq!(runtime.source, JavaSource::Managed);
}

#[tokio::test]
async fn provider_system_skips_managed() {
    let paths = DataPaths::new(PathBuf::from("data"));
    let managed_bin = java_bin_in(&paths.java_runtime_dir("temurin", 21));
    let system_bin = PathBuf::from("/opt/fake-system/bin/java");
    let (resolver, fs, runner, _fake) =
        harness(vec![temurin_entry()], vec![system_bin.clone()]);
    fs.seed_file(&managed_bin, b"bin".to_vec());
    fs.seed_file(&system_bin, b"bin".to_vec());
    runner.script_output("temurin/21/bin/java", "openjdk 21.0.3 Temurin");
    runner.script_output("fake-system", "openjdk 21.0.1");
    let runtime = resolver.resolve_with_provider(21, "system", None).await.unwrap();
    assert_eq!(runtime.source, JavaSource::System);
    assert_eq!(runtime.java_bin, system_bin);
}

#[tokio::test]
async fn provider_custom_probes_given_path_and_checks_major() {
    let custom = PathBuf::from("/my/jvm/bin/java");
    let (resolver, fs, runner, _fake) = harness(vec![temurin_entry()], vec![]);
    fs.seed_file(&custom, b"bin".to_vec());
    runner.script_output("my/jvm", "openjdk 17.0.9");
    let err = resolver
        .resolve_with_provider(21, "custom", Some("/my/jvm/bin/java"))
        .await
        .unwrap_err();
    assert_eq!(err.code, "java.major_mismatch");
    // Второй сценарий — другой путь: script_output первого совпадения не перезаписывает.
    let custom21 = PathBuf::from("/other/jvm21/bin/java");
    fs.seed_file(&custom21, b"bin".to_vec());
    runner.script_output("jvm21", "openjdk 21.0.5");
    let runtime = resolver
        .resolve_with_provider(21, "custom", Some("/other/jvm21/bin/java"))
        .await
        .unwrap();
    assert_eq!(runtime.major, 21);
    assert_eq!(runtime.version_string, "21.0.5");
    assert!(matches!(runtime.source, JavaSource::Custom { .. }));
    let missing = resolver.resolve_with_provider(21, "custom", None).await.unwrap_err();
    assert_eq!(missing.code, "java.custom_path_missing");
}

#[tokio::test]
async fn provider_vendor_without_catalog_is_honest_error() {
    let (resolver, _fs, _runner, _fake) = harness(vec![temurin_entry()], vec![]);
    for provider in ["microsoft", "zulu"] {
        let err = resolver.resolve_with_provider(21, provider, None).await.unwrap_err();
        assert_eq!(err.code, "java.vendor_not_available", "{provider}");
    }
    let bad = resolver.resolve_with_provider(21, "oracle", None).await.unwrap_err();
    assert_eq!(bad.code, "java.bad_provider");
}

#[cfg(windows)]
#[test]
fn archive_entry_with_drive_letter_is_rejected() {
    assert!(super::search::validate_archive_entry("C:/evil.dll").is_err());
    assert!(super::search::validate_archive_entry("jdk/bin/java.exe").is_ok());
}
