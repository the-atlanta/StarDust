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

fn system_search_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(home) = std::env::var("JAVA_HOME") {
        if !home.is_empty() {
            out.push(java_bin_in(Path::new(&home)));
        }
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            out.push(java_bin_in(&dir));
        }
    }
    out.push(PathBuf::from("/usr/local/opt/openjdk/bin/java"));
    out.push(PathBuf::from("/opt/homebrew/opt/openjdk/bin/java"));
    out.push(PathBuf::from("/usr/lib/jvm/default-java/bin/java"));
    // Синхронный скан известных каталогов — через std::fs (пути хоста, не FS-порта:
    // FakeFS в тестах подставляет system_paths через with_catalog_entries).
    if let Ok(entries) = std::fs::read_dir("/usr/lib/jvm") {
        for entry in entries.flatten() {
            out.push(entry.path().join("bin/java"));
        }
    }
    if let Ok(entries) = std::fs::read_dir("/Library/Java/JavaVirtualMachines") {
        for entry in entries.flatten() {
            out.push(entry.path().join("Contents/Home/bin/java"));
        }
    }
    out
}

pub(crate) async fn remove_recursive(fs: &dyn FileSystem, path: &Path) -> Result<()> {
    let meta = match fs.metadata(path).await? {
        Some(meta) => meta,
        None => return Ok(()),
    };
    if meta.is_dir {
        if let Ok(names) = fs.read_dir(path).await {
            for name in names {
                Box::pin(remove_recursive(fs, &path.join(name))).await?;
            }
        }
    }
    match fs.remove(path).await {
        Ok(()) => Ok(()),
        Err(err) if err.kind == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

pub(crate) async fn extract_zip_bytes(fs: &dyn FileSystem, bytes: &[u8], dest: &Path) -> Result<()> {
    use std::io::Read as _;
    // Сначала собираем всё в память (архив и так целиком в RAM из downloader):
    // без borrows через await future остаётся Send.
    let mut collected: Vec<(String, Vec<u8>)> = Vec::new();
    {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| {
            DomainError::new(ErrorKind::IntegrityMismatch, "java.archive_bad", false)
        })?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "java.archive_bad", false)
            })?;
            let name = entry.name().to_string();
            validate_archive_entry(&name)?;
            if name.ends_with('/') {
                continue;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "java.archive_bad", false)
            })?;
            collected.push((name, buf));
        }
    }
    for (name, buf) in collected {
        let out_path = dest.join(&name);
        if let Some(parent) = out_path.parent() {
            fs.create_private_dir(parent).await.ok();
        }
        // 0755: бинарям нужен exec, write_atomic применяет mode при создании.
        fs.write_atomic(&out_path, &buf, 0o755).await?;
    }
    Ok(())
}

pub(crate) fn validate_archive_entry(name: &str) -> Result<()> {
    if name.starts_with('/') || name.contains('\\') {
        return Err(DomainError::new(ErrorKind::InvalidInput, "java.archive_traversal", false));
    }
    for segment in name.split('/') {
        if segment == ".." {
            return Err(DomainError::new(ErrorKind::InvalidInput, "java.archive_traversal", false));
        }
    }
    Ok(())
}

pub(crate) async fn extract_tar_gz_bytes(fs: &dyn FileSystem, bytes: &[u8], dest: &Path) -> Result<()> {
    use std::io::Read as _;
    let mut collected: Vec<(String, Vec<u8>)> = Vec::new();
    {
        let decoder = flate2::read::GzDecoder::new(Cursor::new(bytes));
        let mut archive = tar::Archive::new(decoder);
        let entries = archive.entries().map_err(|_| {
            DomainError::new(ErrorKind::IntegrityMismatch, "java.archive_bad", false)
        })?;
        for entry in entries {
            let mut entry = entry.map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "java.archive_bad", false)
            })?;
            let path = entry.path().map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "java.archive_bad", false)
            })?.to_path_buf();
            let name = path.to_string_lossy().into_owned();
            validate_archive_entry(&name)?;
            if entry.header().entry_type().is_dir() {
                continue;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).map_err(|_| {
                DomainError::new(ErrorKind::IntegrityMismatch, "java.archive_bad", false)
            })?;
            collected.push((name, buf));
        }
    }
    for (name, buf) in collected {
        let out_path = dest.join(&name);
        if let Some(parent) = out_path.parent() {
            fs.create_private_dir(parent).await.ok();
        }
        fs.write_atomic(&out_path, &buf, 0o755).await?;
    }
    Ok(())
}

async fn find_java_bin(fs: &dyn FileSystem, root: &Path, depth: usize) -> Result<Option<PathBuf>> {
    if depth == 0 {
        return Ok(None);
    }
    let names = match fs.read_dir(root).await {
        Ok(names) => names,
        Err(_) => return Ok(None),
    };
    let has_java_file = names.iter().any(|n| n == "java" || n == "java.exe");
    let here_is_bin = root.file_name().map(|n| n.to_string_lossy() == "bin").unwrap_or(false);
    if here_is_bin && has_java_file {
        for name in &names {
            if name == "java" || name == "java.exe" {
                return Ok(Some(root.join(name)));
            }
        }
    }
    for name in names {
        let child = root.join(&name);
        if let Ok(Some(meta)) = fs.metadata(&child).await {
            if meta.is_dir {
                if let Some(found) = Box::pin(find_java_bin(fs, &child, depth - 1)).await? {
                    return Ok(Some(found));
                }
            }
        }
    }
    Ok(None)
}

impl JavaResolver {
    pub fn new(
        fs: Arc<dyn FileSystem>,
        downloader: Arc<Downloader>,
        paths: DataPaths,
        runner: Arc<dyn ProcessRunner>,
    ) -> Self {
        let (os, arch) = current_os_arch();
        Self::with_catalog_entries(
            fs,
            downloader,
            paths,
            runner,
            catalog(os, arch),
            system_search_paths(),
        )
    }

    pub fn with_catalog_entries(
        fs: Arc<dyn FileSystem>,
        downloader: Arc<Downloader>,
        paths: DataPaths,
        runner: Arc<dyn ProcessRunner>,
        entries: Vec<JavaCatalogEntry>,
        system_paths: Vec<PathBuf>,
    ) -> Self {
        Self { fs, downloader, paths, runner, entries, system_paths }
    }

    async fn probe(&self, java_bin: &Path) -> Option<(u32, String, String)> {
        let spec = SpawnSpec {
            argv: vec![java_bin.to_string_lossy().into_owned(), "--version".to_string()],
            env: Vec::new(),
            cwd: PathBuf::from("/"),
        };
        let captured = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            self.runner.capture(spec),
        )
        .await
        .ok()?
        .ok()?;
        if captured.0.code != Some(0) {
            return None;
        }
        parse_version_text_with_vendor(&captured.1)
    }

    fn cve_warning(&self, vendor: JavaVendor, major: u32, version: &str) -> Option<String> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.vendor == vendor && e.major == major)?;
        if entry
            .known_bad_versions
            .iter()
            .any(|bad| version == bad || version.starts_with(bad.as_str()))
        {
            Some(format!("known vulnerable java version: {version}"))
        } else {
            None
        }
    }

    async fn managed_runtime(&self, vendor: JavaVendor, major: u32) -> Result<Option<JavaRuntime>> {
        let dir = self.paths.java_runtime_dir(vendor.dir_name(), major);
        let bin = java_bin_in(&dir);
        if !self.fs.exists(&bin).await {
            return Ok(None);
        }
        let Some((actual_major, version, _vendor_hint)) = self.probe(&bin).await else {
            return Ok(None);
        };
        if actual_major != major {
            return Ok(None);
        }
        Ok(Some(JavaRuntime {
            vendor: vendor.dir_name().to_string(),
            major,
            version_string: version.clone(),
            java_bin: bin,
            source: JavaSource::Managed,
            cve_warning: self.cve_warning(vendor, major, &version),
        }))
    }

    async fn download_managed(&self, entry: &JavaCatalogEntry) -> Result<JavaRuntime> {
        let dest_dir = self
            .paths
            .java_runtime_dir(entry.vendor.dir_name(), entry.major);
        let staging_dir = dest_dir.with_extension("staging");
        let archive_path = dest_dir.with_extension("archive-download");
        if let Some(parent) = archive_path.parent() {
            let _ = self.fs.create_private_dir(parent).await;
        }
        let valid_entry = self
            .downloader
            .download(
                DownloadSpec {
                    url: entry.download_url.clone(),
                    dest_path: archive_path.clone(),
                    expected: ExpectedHash::Sha256(entry.sha256.clone()),
                    max_bytes: JAVA_DOWNLOAD_MAX_BYTES,
                },
                DownloadPriority::Launch,
                &|_| {},
            )
            .await?;
        let _ = valid_entry;
        let bytes = self.fs.read(&archive_path).await?;
        let is_tar_gz = bytes.starts_with(&[0x1f, 0x8b]);
        if self.fs.exists(&staging_dir).await {
            remove_recursive(&*self.fs, &staging_dir).await?;
        }
        let _ = self.fs.create_private_dir(&staging_dir).await;
        let extract_result = if is_tar_gz {
            extract_tar_gz_bytes(&*self.fs, &bytes, &staging_dir).await
        } else {
            extract_zip_bytes(&*self.fs, &bytes, &staging_dir).await
        };
        let _ = self.fs.remove(&archive_path).await;
        extract_result?;
        let Some(staged_bin) = find_java_bin(&*self.fs, &staging_dir, 5).await? else {
            remove_recursive(&*self.fs, &staging_dir).await?;
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "java.extract_no_java_bin",
                false,
            ));
        };
        // java_home = родитель bin/
        let java_home = staged_bin
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| staging_dir.clone());
        if self.fs.exists(&dest_dir).await {
            remove_recursive(&*self.fs, &dest_dir).await?;
        }
        if let Some(parent) = dest_dir.parent() {
            let _ = self.fs.create_private_dir(parent).await;
        }
        self.fs.rename(&java_home, &dest_dir).await?;
        let _ = remove_recursive(&*self.fs, &staging_dir).await;
        let bin = java_bin_in(&dest_dir);
        let (actual_major, version, _vendor_hint) = self.probe(&bin).await.ok_or_else(|| {
            DomainError::new(ErrorKind::IntegrityMismatch, "java.probe_failed", false)
        })?;
        if actual_major != entry.major {
            return Err(DomainError::new(
                ErrorKind::IntegrityMismatch,
                "java.major_mismatch",
                false,
            ));
        }
        Ok(JavaRuntime {
            vendor: entry.vendor.dir_name().to_string(),
            major: entry.major,
            version_string: version.clone(),
            java_bin: bin,
            source: JavaSource::Managed,
            cve_warning: self.cve_warning(entry.vendor, entry.major, &version),
        })
    }

    pub async fn resolve(&self, required_major: u32) -> Result<JavaRuntime> {
        for vendor in MANAGED_VENDORS {
            if let Some(runtime) = self.managed_runtime(vendor, required_major).await? {
                return Ok(runtime);
            }
        }
        for bin in &self.system_paths {
            if !self.fs.exists(bin).await {
                continue;
            }
            if let Some((major, version, vendor)) = self.probe(bin).await {
                if major == required_major {
                    return Ok(JavaRuntime {
                        vendor,
                        major,
                        version_string: version,
                        java_bin: bin.clone(),
                        source: JavaSource::System,
                        cve_warning: None,
                    });
                }
            }
        }
        let entry = self
            .entries
            .iter()
            .find(|e| e.major == required_major && MANAGED_VENDORS.contains(&e.vendor))
            .cloned();
        match entry {
            Some(entry) => self.download_managed(&entry).await,
            None => Err(DomainError::new(
                ErrorKind::InvalidInput,
                "java.no_catalog_entry",
                false,
            )),
        }
    }

    pub async fn list_runtimes(&self) -> Result<Vec<JavaRuntime>> {
        let mut out: Vec<JavaRuntime> = Vec::new();
        let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
        for vendor in MANAGED_VENDORS {
            for major in [8u32, 17, 21, 25] {
                if let Some(runtime) = self.managed_runtime(vendor, major).await? {
                    if seen.insert(runtime.java_bin.clone()) {
                        out.push(runtime);
                    }
                }
            }
        }
        for bin in &self.system_paths {
            if seen.contains(bin) || !self.fs.exists(bin).await {
                continue;
            }
            if let Some((major, version, vendor)) = self.probe(bin).await {
                seen.insert(bin.clone());
                out.push(JavaRuntime {
                    vendor,
                    major,
                    version_string: version,
                    java_bin: bin.clone(),
                    source: JavaSource::System,
                    cve_warning: None,
                });
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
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
            zip.start_file("jdk-21/bin/java", options).unwrap();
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
}
