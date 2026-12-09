//! Fabric: loader-jar + intermediary с maven.fabricmc.net (sha1 sidecar).

use async_trait::async_trait;

use crate::error::Result;
use crate::loaders::{
    download_with_sha1_sidecar, LoaderInstallInput, LoaderInstallOutput, LoaderInstaller,
    FABRIC_MAIN_CLASS,
};
use crate::modpack::manifest::LoaderKindDomain;

pub const DEFAULT_FABRIC_LOADER_VERSION: &str = "0.16.9";

pub struct FabricLoaderInstaller;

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
        let libraries = input.instance_dir.join("libraries");

        let loader_dest = libraries
            .join("net/fabricmc/fabric-loader")
            .join(&loader_version)
            .join(format!("fabric-loader-{loader_version}.jar"));
        download_with_sha1_sidecar(
            &input.downloader,
            &*input.fs,
            &format!(
                "https://maven.fabricmc.net/net/fabricmc/fabric-loader/{loader_version}/fabric-loader-{loader_version}.jar"
            ),
            &loader_dest,
        )
        .await?;

        let intermediary_dest = libraries
            .join("net/fabricmc/intermediary")
            .join(&input.mc_version)
            .join(format!("intermediary-{}.jar", input.mc_version));
        download_with_sha1_sidecar(
            &input.downloader,
            &*input.fs,
            &format!(
                "https://maven.fabricmc.net/net/fabricmc/intermediary/{}/intermediary-{}.jar",
                input.mc_version, input.mc_version
            ),
            &intermediary_dest,
        )
        .await?;

        Ok(LoaderInstallOutput {
            main_class: FABRIC_MAIN_CLASS.to_string(),
            classpath: vec![loader_dest, intermediary_dest],
            version_id: format!("fabric-loader-{loader_version}-{}", input.mc_version),
        })
    }
}

