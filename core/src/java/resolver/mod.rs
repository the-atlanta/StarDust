//! Resolver Java: установленный managed → system-скан → скачивание managed.
//! Версия определяется пробой `--version` через ProcessRunner::capture
//! (managed тоже пробуется — нужен version_string для CVE-проверки).

use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::downloader::{DownloadPriority, DownloadSpec, Downloader, ExpectedHash};
use crate::error::{DomainError, ErrorKind, Result};
use crate::java::catalog::{catalog, current_os_arch, JavaCatalogEntry, JavaVendor, MANAGED_VENDORS};
use crate::paths::DataPaths;
use crate::ports::file_system::FileSystem;
use crate::ports::process::{ProcessRunner, SpawnSpec};

pub const JAVA_DOWNLOAD_MAX_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JavaSource {
    Managed,
    System,
    Custom { label: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaRuntime {
    pub vendor: String,
    pub major: u32,
    pub version_string: String,
    pub java_bin: PathBuf,
    pub source: JavaSource,
    pub cve_warning: Option<String>,
}

pub struct JavaResolver {
    fs: Arc<dyn FileSystem>,
    downloader: Arc<Downloader>,
    paths: DataPaths,
    runner: Arc<dyn ProcessRunner>,
    entries: Vec<JavaCatalogEntry>,
    system_paths: Vec<PathBuf>,
}

fn java_bin_in(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join("bin").join("java.exe")
    } else if cfg!(target_os = "macos") {
        // Managed installs keep the archive layout (Contents/Home/bin),
        // while JAVA_HOME-style roots already point at Contents/Home
        // (bin/java). Prefer the nested layout when it exists.
        let nested = dir.join("Contents").join("Home").join("bin").join("java");
        if nested.exists() {
            nested
        } else {
            dir.join("bin").join("java")
        }
    } else {
        dir.join("bin").join("java")
    }
}

fn parse_version_text_with_vendor(text: &str) -> Option<(u32, String, String)> {
    let vendor = text
        .split_whitespace()
        .next()
        .unwrap_or("system")
        .trim_matches(|c| c == '"' || c == '\'')
        .to_lowercase();
    for token in text.split_whitespace() {
        let cleaned = token.trim_matches(|c| c == '"' || c == '\'' || c == ',' || c == ';');
        if cleaned.is_empty() || !cleaned.as_bytes()[0].is_ascii_digit() || !cleaned.contains('.') {
            continue;
        }
        let segments: Vec<&str> = cleaned.split('.').collect();
        let first: u32 = segments.first()?.parse().ok()?;
        let major = if first == 1 && segments.len() > 1 {
            segments[1].split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()?
        } else {
            first
        };
        return Some((major, cleaned.to_string(), vendor));
    }
    None
}


mod resolve;
mod provider;

pub(crate) use search::{extract_tar_gz_bytes, extract_zip_bytes, remove_recursive, validate_archive_entry};
mod search;

#[cfg(test)]
mod tests;
