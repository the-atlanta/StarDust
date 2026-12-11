//! Fabric: состав библиотек и main class берутся из официального профиля
//! meta.fabricmc.net (для разных версий MC он разный: intermediary есть не
//! везде, ASM и Mixin обязательны всегда).

use std::path::Path;

use async_trait::async_trait;
use serde::Deserialize;

use crate::downloader::{DownloadPriority, DownloadSpec, ExpectedHash};
use crate::error::{DomainError, ErrorKind, Result};
use crate::loaders::{
    download_with_sha1_sidecar, LoaderInstallInput, LoaderInstallOutput, LoaderInstaller,
};
use crate::modpack::manifest::LoaderKindDomain;

pub const DEFAULT_FABRIC_LOADER_VERSION: &str = "0.16.9";
const MAX_PROFILE_BYTES: u64 = 1024 * 1024;
const MAX_LIBRARY_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    main_class: String,
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    arguments: Arguments,
}

#[derive(Default, Deserialize)]
struct Arguments {
    #[serde(default)]
    jvm: Vec<String>,
}

#[derive(Deserialize)]
struct Library {
    name: String,
    url: String,
    #[serde(default)]
    sha1: Option<String>,
}

/// `group:artifact:version` -> путь в Maven; всё подозрительное отклоняется.
fn maven_path(name: &str) -> Result<String> {
    let parts: Vec<&str> = name.split(':').collect();
    let safe = |p: &&str| !p.is_empty() && !p.contains(['/', '\\']) && !p.contains("..");
    if parts.len() != 3 || !parts.iter().all(safe) {
        return Err(DomainError::new(ErrorKind::InvalidInput, "loader.bad_profile", false));
    }
    let (group, artifact, version) = (parts[0].replace('.', "/"), parts[1], parts[2]);
    Ok(format!("{group}/{artifact}/{version}/{artifact}-{version}.jar"))
}

pub struct FabricLoaderInstaller;

impl FabricLoaderInstaller {
    async fn fetch(
        input: &LoaderInstallInput,
        url: String,
        dest: &Path,
        expected: ExpectedHash,
        max_bytes: u64,
    ) -> Result<()> {
        if let Some(parent) = dest.parent() {
            let _ = input.fs.create_private_dir(parent).await;
        }
        input
            .downloader
            .download(
                DownloadSpec { url, dest_path: dest.to_path_buf(), expected, max_bytes },
                DownloadPriority::Launch,
                &|_| {},
            )
            .await?;
        Ok(())
    }
}

#[async_trait]
impl LoaderInstaller for FabricLoaderInstaller {
    fn kind(&self) -> LoaderKindDomain {
        LoaderKindDomain::Fabric
    }

    async fn install(&self, input: &LoaderInstallInput) -> Result<LoaderInstallOutput> {
        let loader_version = input
            .loader_version
            .clone()
            .unwrap_or_else(|| DEFAULT_FABRIC_LOADER_VERSION.to_string());
        let mc = &input.mc_version;
        let version_id = format!("fabric-loader-{loader_version}-{mc}");
        let profile_path = input
            .instance_dir
            .join("versions")
            .join(&version_id)
            .join(format!("{version_id}.json"));
        if !input.fs.exists(&profile_path).await {
            let url = format!(
                "https://meta.fabricmc.net/v2/versions/loader/{mc}/{loader_version}/profile/json"
            );
            let hash = ExpectedHash::Sha256(String::new());
            Self::fetch(input, url, &profile_path, hash, MAX_PROFILE_BYTES).await?;
        }
        let profile: Profile = serde_json::from_slice(&input.fs.read(&profile_path).await?)
            .map_err(|_| {
                DomainError::new(ErrorKind::InvalidInput, "loader.bad_profile", false)
            })?;

        let mut classpath = Vec::new();
        for lib in &profile.libraries {
            let rel = maven_path(&lib.name)?;
            let dest = input.instance_dir.join("libraries").join(&rel);
            let url = format!("{}/{rel}", lib.url.trim_end_matches('/'));
            // Файл попадает на место только после проверки хеша.
            if !input.fs.exists(&dest).await {
                match &lib.sha1 {
                    Some(sha1) => {
                        let hash = ExpectedHash::Sha1(sha1.clone());
                        Self::fetch(input, url, &dest, hash, MAX_LIBRARY_BYTES).await?;
                    }
                    None => {
                        download_with_sha1_sidecar(&input.downloader, &*input.fs, &url, &dest)
                            .await?;
                    }
                }
            }
            classpath.push(dest);
        }

        Ok(LoaderInstallOutput {
            main_class: profile.main_class,
            classpath,
            version_id,
            jvm_args: profile.arguments.jvm,
        })
    }
}
