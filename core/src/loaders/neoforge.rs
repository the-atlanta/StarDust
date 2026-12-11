//! NeoForge: installer-jar скачивается с maven.neoforged.net и запускается
//! JVM-ом (`-jar installer install-client <instance>`) через ProcessRunner.

use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::error::{DomainError, ErrorKind, Result};
use crate::loaders::{
    download_with_sha1_sidecar, LoaderInstallInput, LoaderInstallOutput, LoaderInstaller,
    NEOFORGE_MAIN_CLASS,
};
use crate::modpack::manifest::LoaderKindDomain;
use crate::ports::file_system::FileSystem;
use crate::ports::process::SpawnSpec;

pub struct NeoForgeLoaderInstaller;

async fn collect_jars(fs: &dyn FileSystem, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(names) = fs.read_dir(dir).await else {
        return;
    };
    for name in names {
        let child = dir.join(&name);
        match fs.metadata(&child).await {
            Ok(Some(meta)) if meta.is_dir => {
                Box::pin(collect_jars(fs, &child, depth - 1, out)).await;
            }
            Ok(Some(_)) => {
                if name.ends_with(".jar") {
                    out.push(child);
                }
            }
            _ => {}
        }
    }
}

#[async_trait]
impl LoaderInstaller for NeoForgeLoaderInstaller {
    fn kind(&self) -> LoaderKindDomain {
        LoaderKindDomain::NeoForge
    }

    async fn install(&self, input: &LoaderInstallInput) -> Result<LoaderInstallOutput> {
        let loader_version = input.loader_version.clone().ok_or_else(|| {
            DomainError::new(ErrorKind::InvalidInput, "loader.version_required", false)
        })?;
        let version_str = if loader_version.starts_with(&format!("{}-", input.mc_version)) {
            loader_version.clone()
        } else {
            format!("{}-{loader_version}", input.mc_version)
        };
        let installer_dest = input
            .instance_dir
            .join("libraries/net/neoforged/neoforge")
            .join(&version_str)
            .join(format!("neoforge-{version_str}-installer.jar"));
        download_with_sha1_sidecar(
            &input.downloader,
            &*input.fs,
            &format!(
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/{version_str}/neoforge-{version_str}-installer.jar"
            ),
            &installer_dest,
        )
        .await?;

        let spec = SpawnSpec {
            output: None,
            argv: vec![
                input.java.java_bin.to_string_lossy().into_owned(),
                "-jar".to_string(),
                installer_dest.to_string_lossy().into_owned(),
                "install-client".to_string(),
                input.instance_dir.to_string_lossy().into_owned(),
            ],
            env: Vec::new(),
            cwd: input.instance_dir.clone(),
        };
        let (status, _output) = input.runner.capture(spec).await?;
        if status.code != Some(0) {
            return Err(DomainError::new(
                ErrorKind::Unspecified,
                "loader.install_failed",
                false,
            ));
        }

        let libraries_dir = input.instance_dir.join("libraries");
        let mut classpath = Vec::new();
        collect_jars(&*input.fs, &libraries_dir, 5, &mut classpath).await;
        classpath.sort();
        if classpath.is_empty() {
            classpath.push(libraries_dir);
        }
        Ok(LoaderInstallOutput {
            main_class: NEOFORGE_MAIN_CLASS.to_string(),
            classpath,
            version_id: format!("neoforge-{version_str}"),
            jvm_args: Vec::new(),
        })
    }
}
