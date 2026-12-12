use super::*;

pub(super) fn system_search_paths() -> Vec<PathBuf> {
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
    // На Windows `join("C:/x")` отбрасывает базовый каталог: запрещаем буквы
    // дисков (и NTFS-потоки `file:stream`).
    if name.starts_with('/') || name.contains('\\') || (cfg!(windows) && name.contains(':')) {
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

pub(super) async fn find_java_bin(fs: &dyn FileSystem, root: &Path, depth: usize) -> Result<Option<PathBuf>> {
    tracing::trace!(root = %root.display(), depth, "java binary search");
    if depth == 0 {
        return Ok(None);
    }
    let names = match fs.read_dir(root).await {
        Ok(names) => names,
        Err(_) => return Ok(None),
    };
    let has_java_file = names.iter().any(|n| n == "java" || n == "java.exe");
    let here_is_bin = root.file_name().map(|n| n.to_string_lossy() == "bin").unwrap_or(false);
    tracing::trace!(root = %root.display(), has_java_file, here_is_bin, "java binary search: dir contents");
    if here_is_bin && has_java_file {
        for name in &names {
            if name == "java" || name == "java.exe" {
                let found = root.join(name);
                tracing::trace!(path = %found.display(), decision = "selected java binary", "java binary search");
                return Ok(Some(found));
            }
        }
    }
    for name in names {
        let child = root.join(&name);
        if let Ok(Some(meta)) = fs.metadata(&child).await {
            if meta.is_dir {
                if let Some(found) = Box::pin(find_java_bin(fs, &child, depth - 1)).await? {
                    tracing::trace!(path = %found.display(), root = %root.display(), decision = "found in subdir", "java binary search");
                    return Ok(Some(found));
                }
            }
        }
    }
    Ok(None)
}
