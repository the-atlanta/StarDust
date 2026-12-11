//! Порт установщиков загрузчиков (решение владельца №1): крейт на загрузчик
//! позже, сейчас Fabric + NeoForge; остальное — честный
//! `UnsupportedLoader` до любых скачиваний (И-7).

pub mod fabric;
pub mod neoforge;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;

use crate::downloader::{DownloadPriority, DownloadSpec, Downloader, ExpectedHash};
use crate::error::{DomainError, ErrorKind, Result};
use crate::java::resolver::JavaRuntime;
use crate::modpack::manifest::LoaderKindDomain;
use crate::ports::file_system::FileSystem;
use crate::ports::process::ProcessRunner;

pub const FABRIC_MAIN_CLASS: &str = "net.fabricmc.loader.impl.launch.knot.KnotClient";
pub const NEOFORGE_MAIN_CLASS: &str = "cpw.mods.bootstraplauncher.BootstrapLauncher";

pub struct LoaderInstallInput {
    pub instance_dir: PathBuf,
    pub mc_version: String,
    pub loader_version: Option<String>,
    pub java: JavaRuntime,
    pub downloader: Arc<Downloader>,
    pub fs: Arc<dyn FileSystem>,
    pub runner: Arc<dyn ProcessRunner>,
}

pub struct LoaderInstallOutput {
    pub main_class: String,
    pub classpath: Vec<PathBuf>,
    pub version_id: String,
    pub jvm_args: Vec<String>,
}

#[async_trait]
pub trait LoaderInstaller: Send + Sync {
    fn kind(&self) -> LoaderKindDomain;
    async fn install(&self, input: &LoaderInstallInput) -> Result<LoaderInstallOutput>;
}

pub fn loader_installer(kind: &LoaderKindDomain) -> Result<Arc<dyn LoaderInstaller>> {
    match kind {
        LoaderKindDomain::Fabric => Ok(Arc::new(fabric::FabricLoaderInstaller)),
        LoaderKindDomain::NeoForge => Ok(Arc::new(neoforge::NeoForgeLoaderInstaller)),
        LoaderKindDomain::Other(_) => Err(DomainError::new(
            ErrorKind::UnsupportedLoader,
            "loader.unsupported",
            false,
        )),
    }
}

/// Скачивание с проверкой по `.sha1` sidecar'у Maven (sha1 — внешний
/// протокол/репозиторий, blake3 там не публикуется).
pub(crate) async fn download_with_sha1_sidecar(
    downloader: &Downloader,
    fs: &dyn FileSystem,
    url: &str,
    dest: &Path,
) -> Result<()> {
    if let Some(parent) = dest.parent() {
        let _ = fs.create_private_dir(parent).await;
    }
    let sha1_url = format!("{url}.sha1");
    let sha1_dest = PathBuf::from(format!("{}.sha1", dest.display()));
    downloader
        .download(
            DownloadSpec {
                url: sha1_url,
                dest_path: sha1_dest.clone(),
                expected: ExpectedHash::Sha256(String::new()),
                max_bytes: 4096,
            },
            DownloadPriority::Launch,
            &|_| {},
        )
        .await?;
    let sha1_text = String::from_utf8_lossy(&fs.read(&sha1_dest).await?).into_owned();
    let _ = fs.remove(&sha1_dest).await;
    let expected_sha1 = sha1_text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_lowercase();
    if expected_sha1.len() != 40 || !expected_sha1.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(DomainError::new(
            ErrorKind::IntegrityMismatch,
            "loader.bad_sha1_sidecar",
            false,
        ));
    }
    downloader
        .download(
            DownloadSpec {
                url: url.to_string(),
                dest_path: dest.to_path_buf(),
                expected: ExpectedHash::Sha1(expected_sha1),
                max_bytes: 512 * 1024 * 1024,
            },
            DownloadPriority::Launch,
            &|_| {},
        )
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{AllowlistPolicy, BackendClient};
    use crate::downloader::DownloadPool;
    use crate::java::resolver::{JavaRuntime, JavaSource};
    use crate::ports::clock::ManualClock;
    use crate::ports::fake::{FakeDnsResolver, FakeFileSystem, FakeHttpClient, FakeProcessRunner};
    use crate::ports::idgen::DeterministicIdGen;
    use sha1::{Digest, Sha1};
    use std::net::IpAddr;

    fn sha1_hex(bytes: &[u8]) -> String {
        Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn test_downloader(fake: FakeHttpClient, fs: Arc<FakeFileSystem>) -> Arc<Downloader> {
        let resolver = FakeDnsResolver::new();
        for host in ["maven.fabricmc.net", "meta.fabricmc.net", "maven.neoforged.net"] {
            resolver.add(host, vec!["93.184.216.34".parse::<IpAddr>().unwrap()]);
        }
        let backend = Arc::new(BackendClient::new(
            Arc::new(fake),
            AllowlistPolicy {
                allowed_hosts: vec![
                    "maven.fabricmc.net".to_string(),
                    "meta.fabricmc.net".to_string(),
                    "maven.neoforged.net".to_string(),
                ],
                allow_private_dev: false,
            },
            Arc::new(resolver),
        ));
        Arc::new(Downloader::new(
            backend,
            fs,
            Arc::new(ManualClock::new(0)),
            Arc::new(DeterministicIdGen::new(1)),
            Arc::new(DownloadPool::new(2)),
        ))
    }

    fn java() -> JavaRuntime {
        JavaRuntime {
            vendor: "temurin".to_string(),
            major: 21,
            version_string: "21.0.3".to_string(),
            java_bin: PathBuf::from("/fake/java/bin/java"),
            source: JavaSource::Managed,
            cve_warning: None,
        }
    }

    #[test]
    fn unsupported_loader_rejected_before_download() {
        let fake = FakeHttpClient::new();
        let err = match loader_installer(&LoaderKindDomain::Other("quilt".to_string())) {
            Ok(_) => panic!("quilt обязан отклоняться"),
            Err(err) => err,
        };
        assert_eq!(err.kind, ErrorKind::UnsupportedLoader);
        assert_eq!(err.code, "loader.unsupported");
        assert!(fake.requests().is_empty());
        let _ = Arc::new(FakeProcessRunner::new());
        let _ = test_downloader(fake.clone(), Arc::new(FakeFileSystem::new()));
        assert!(fake.requests().is_empty(), "до ошибки выбора загрузчика сеть не дёргается");
    }

    #[tokio::test]
    async fn fabric_install_on_fake() {
        let fake = FakeHttpClient::new();
        let jar = b"fabric-loader-jar";
        let asm = b"asm-jar";
        let profile = format!(
            r#"{{"mainClass":"{FABRIC_MAIN_CLASS}","arguments":{{"jvm":["-Dfabric=1"]}},"libraries":[
                {{"name":"org.ow2.asm:asm:9.0","url":"https://maven.fabricmc.net/","sha1":"{}"}},
                {{"name":"net.fabricmc:fabric-loader:0.16.9","url":"https://maven.fabricmc.net/"}}]}}"#,
            sha1_hex(asm)
        );
        fake.add_route(
            "GET",
            "https://meta.fabricmc.net/v2/versions/loader/1.21.1/0.16.9/profile/json",
            200,
            vec![],
            vec![profile.into_bytes()],
        );
        fake.add_route(
            "GET",
            "https://maven.fabricmc.net/org/ow2/asm/asm/9.0/asm-9.0.jar",
            200,
            vec![],
            vec![asm.to_vec()],
        );
        let url = "https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.16.9/fabric-loader-0.16.9.jar";
        fake.add_route("GET", &format!("{url}.sha1"), 200, vec![], vec![sha1_hex(jar).into_bytes()]);
        fake.add_route("GET", url, 200, vec![], vec![jar.to_vec()]);
        let fs = Arc::new(FakeFileSystem::new());
        let downloader = test_downloader(fake, fs.clone());
        let installer = loader_installer(&LoaderKindDomain::Fabric).unwrap();
        let output = installer
            .install(&LoaderInstallInput {
                instance_dir: PathBuf::from("instance"),
                mc_version: "1.21.1".to_string(),
                loader_version: None,
                java: java(),
                downloader,
                fs: fs.clone(),
                runner: Arc::new(FakeProcessRunner::new()),
            })
            .await
            .unwrap();
        assert_eq!(output.main_class, FABRIC_MAIN_CLASS);
        assert_eq!(output.classpath.len(), 2);
        for path in &output.classpath {
            assert!(fs.exists(path).await, "classpath {path:?} должен существовать");
        }
        assert!(output.version_id.contains("fabric-loader-0.16.9"));
        assert_eq!(output.jvm_args, vec!["-Dfabric=1".to_string()]);
    }

    #[tokio::test]
    async fn neoforge_install_invokes_jvm_with_installer_jar() {
        let fake = FakeHttpClient::new();
        let installer_jar = b"neoforge-installer-jar";
        let url = "https://maven.neoforged.net/releases/net/neoforged/neoforge/1.21.1-21.1.94/neoforge-1.21.1-21.1.94-installer.jar";
        fake.add_route(
            "GET",
            &format!("{url}.sha1"),
            200,
            vec![],
            vec![sha1_hex(installer_jar).into_bytes()],
        );
        fake.add_route("GET", url, 200, vec![], vec![installer_jar.to_vec()]);
        let fs = Arc::new(FakeFileSystem::new());
        let runner = FakeProcessRunner::new();
        runner.script_output("install-client", "installed ok");
        let downloader = test_downloader(fake, fs.clone());
        let installer = loader_installer(&LoaderKindDomain::NeoForge).unwrap();
        let output = installer
            .install(&LoaderInstallInput {
                instance_dir: PathBuf::from("instance"),
                mc_version: "1.21.1".to_string(),
                loader_version: Some("21.1.94".to_string()),
                java: java(),
                downloader,
                fs: fs.clone(),
                runner: Arc::new(runner.clone()),
            })
            .await
            .unwrap();
        assert_eq!(output.main_class, NEOFORGE_MAIN_CLASS);
        let log = runner.capture_log();
        assert!(
            log.iter().any(|line| line.contains("-jar") && line.contains("install-client")),
            "JVM должен запускаться с installer-jar: {log:?}"
        );
    }
}
