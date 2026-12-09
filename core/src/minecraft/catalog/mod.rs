//! Каталог Mojang: version.json, libraries, assets, natives.
//! Все загрузки — Downloader с ExpectedHash::Sha1 (внешний протокол Mojang,
//! решение владельца №2). Zip-записи natives валидируются от traversal
//! до распаковки (Review Focus п.4).

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha1::{Digest, Sha1};

use crate::backend::{classify_http_status, BackendClient};
use crate::downloader::{DownloadPriority, DownloadSpec, Downloader, ExpectedHash};
use crate::error::{DomainError, ErrorKind, Result};
use crate::java::resolver::validate_archive_entry;
use crate::ports::file_system::FileSystem;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryEntry {
    pub name: String,
    pub sha1: String,
    pub size: u64,
    pub url: String,
    pub natives: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionJson {
    pub id: String,
    pub main_class: String,
    pub libraries: Vec<LibraryEntry>,
    pub assets_index_url: String,
}

#[derive(Debug, serde::Deserialize)]
struct RawArtifact {
    url: Option<String>,
    sha1: Option<String>,
    size: Option<u64>,
}

#[derive(Debug, serde::Deserialize)]
struct RawDownloads {
    artifact: Option<RawArtifact>,
}

#[derive(Debug, serde::Deserialize)]
struct RawLibrary {
    name: String,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    natives: Option<BTreeMap<String, String>>,
    #[serde(default)]
    downloads: Option<RawDownloads>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum RawAssetIndex {
    Url(String),
    Object { url: Option<String> },
}

#[derive(Debug, serde::Deserialize)]
struct RawVersionJson {
    #[serde(default)]
    id: String,
    #[serde(default, rename = "mainClass")]
    main_class: String,
    #[serde(default)]
    libraries: Vec<RawLibrary>,
    #[serde(default, rename = "assetIndex")]
    asset_index: Option<RawAssetIndex>,
}

pub fn parse_version_json(bytes: &[u8]) -> Result<VersionJson> {
    let raw: RawVersionJson = serde_json::from_slice(bytes).map_err(|_| {
        DomainError::new(ErrorKind::InvalidInput, "catalog.bad_version_json", false)
    })?;
    let libraries = raw
        .libraries
        .into_iter()
        .map(|lib| {
            let artifact = lib.downloads.and_then(|d| d.artifact);
            LibraryEntry {
                name: lib.name,
                sha1: lib
                    .sha1
                    .or_else(|| artifact.as_ref().and_then(|a| a.sha1.clone()))
                    .unwrap_or_default(),
                size: lib
                    .size
                    .or_else(|| artifact.as_ref().and_then(|a| a.size))
                    .unwrap_or(0),
                url: lib
                    .url
                    .or_else(|| artifact.and_then(|a| a.url))
                    .unwrap_or_default(),
                natives: lib.natives,
            }
        })
        .collect();
    let assets_index_url = match raw.asset_index {
        Some(RawAssetIndex::Url(url)) => url,
        Some(RawAssetIndex::Object { url }) => url.unwrap_or_default(),
        None => String::new(),
    };
    Ok(VersionJson {
        id: raw.id,
        main_class: raw.main_class,
        libraries,
        assets_index_url,
    })
}


mod client;
mod paths;

pub use client::MinecraftCatalog;

use self::paths::sha1_hex;

#[cfg(test)]
mod tests;
