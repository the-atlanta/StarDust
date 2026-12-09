use super::*;
use super::fs::{FakeEntry, FakeFsState};

#[async_trait]
impl FileSystem for FakeFileSystem {
    async fn read(&self, path: &Path) -> Result<Vec<u8>> {
        let mut st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        st.events.push(format!("read:{}", path.display()));
        match st.files.get(path) {
            Some(entry) => Ok(entry.bytes.clone()),
            None => Err(DomainError::new(ErrorKind::NotFound, "fs.not_found", false)),
        }
    }

    async fn write_atomic(&self, path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
        let mut st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        Self::check_writable(&st)?;
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "file".to_string());
        let tmp_name = format!("{file_name}.tmp-{}-{}", std::process::id(), st.events.len());
        let tmp = match path.parent() {
            Some(parent) => parent.join(&tmp_name),
            None => PathBuf::from(&tmp_name),
        };
        if Self::check_write_failure(&st, bytes.len()) {
            let n = st.fail_on_write_at_byte.unwrap_or(0) as usize;
            let partial = &bytes[..n.min(bytes.len())];
            let mtime = Self::tick(&mut st);
            st.files.insert(
                tmp.clone(),
                FakeEntry {
                    bytes: partial.to_vec(),
                    mode,
                    mtime_ms: mtime,
                },
            );
            st.events
                .push(format!("write_atomic_failed:{}:{}", path.display(), bytes.len()));
            // Упавшая запись не оставляет .tmp (как реальный адаптер при ошибке).
            st.files.remove(&tmp);
            return Err(DomainError::new(
                ErrorKind::DiskFull,
                "fs.write_failed_at_byte",
                false,
            ));
        }
        if let Some(parent) = path.parent() {
            st.dirs.insert(parent.to_path_buf());
        }
        let mtime = Self::tick(&mut st);
        st.files.insert(
            path.to_path_buf(),
            FakeEntry {
                bytes: bytes.to_vec(),
                mode,
                mtime_ms: mtime,
            },
        );
        st.events
            .push(format!("write_atomic:{}:{}", path.display(), bytes.len()));
        Ok(())
    }

    async fn append(&self, path: &Path, bytes: &[u8]) -> Result<()> {
        let mut st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        Self::check_writable(&st)?;
        if Self::check_write_failure(&st, bytes.len()) {
            let n = st.fail_on_write_at_byte.unwrap_or(0) as usize;
            let entry = st.files.entry(path.to_path_buf()).or_insert(FakeEntry {
                bytes: Vec::new(),
                mode: 0o600,
                mtime_ms: 0,
            });
            entry.bytes.extend_from_slice(&bytes[..n.min(bytes.len())]);
            st.events
                .push(format!("append_failed:{}:{}", path.display(), bytes.len()));
            return Err(DomainError::new(
                ErrorKind::DiskFull,
                "fs.write_failed_at_byte",
                false,
            ));
        }
        let mtime = Self::tick(&mut st);
        let entry = st.files.entry(path.to_path_buf()).or_insert(FakeEntry {
            bytes: Vec::new(),
            mode: 0o600,
            mtime_ms: 0,
        });
        entry.bytes.extend_from_slice(bytes);
        entry.mtime_ms = mtime;
        st.events
            .push(format!("append:{}:{}", path.display(), bytes.len()));
        Ok(())
    }

    async fn rename(&self, from: &Path, to: &Path) -> Result<()> {
        let mut st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        Self::check_writable(&st)?;
        if let Some(entry) = st.files.remove(from) {
            st.files.insert(to.to_path_buf(), entry);
            st.events
                .push(format!("rename:{}->{}", from.display(), to.display()));
            return Ok(());
        }
        if st.dirs.contains(from) {
            // Переименование каталога: переносим всё под префиксом.
            let prefix = format!("{}/", from.display());
            let dir_moves: Vec<PathBuf> = st
                .dirs
                .iter()
                .filter(|d| *d == from || d.to_string_lossy().starts_with(&prefix))
                .cloned()
                .collect();
            for dir in &dir_moves {
                st.dirs.remove(dir);
            }
            for dir in dir_moves {
                let suffix = dir.strip_prefix(from).unwrap_or(Path::new(""));
                st.dirs.insert(to.join(suffix));
            }
            let file_moves: Vec<PathBuf> = st
                .files
                .keys()
                .filter(|f| f.to_string_lossy().starts_with(&prefix))
                .cloned()
                .collect();
            for file in file_moves {
                if let Some(entry) = st.files.remove(&file) {
                    let suffix = file.strip_prefix(from).unwrap_or(Path::new(""));
                    st.files.insert(to.join(suffix), entry);
                }
            }
            if let Some(parent) = to.parent() {
                st.dirs.insert(parent.to_path_buf());
            }
            st.events
                .push(format!("rename_dir:{}->{}", from.display(), to.display()));
            return Ok(());
        }
        Err(DomainError::new(ErrorKind::NotFound, "fs.not_found", false))
    }

    async fn remove(&self, path: &Path) -> Result<()> {
        let mut st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        Self::check_writable(&st)?;
        if st.files.remove(path).is_some() {
            st.events.push(format!("remove:{}", path.display()));
            Ok(())
        } else if st.dirs.remove(path) {
            st.events.push(format!("remove_dir:{}", path.display()));
            Ok(())
        } else {
            Err(DomainError::new(ErrorKind::NotFound, "fs.not_found", false))
        }
    }

    async fn metadata(&self, path: &Path) -> Result<Option<FileMetadata>> {
        let st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        if let Some(entry) = st.files.get(path) {
            return Ok(Some(FileMetadata {
                size: entry.bytes.len() as u64,
                mtime_ms: entry.mtime_ms,
                is_dir: false,
                is_symlink: false,
            }));
        }
        if st.dirs.contains(path) {
            return Ok(Some(FileMetadata {
                size: 0,
                mtime_ms: st.dir_mtimes.get(path).copied().unwrap_or(0),
                is_dir: true,
                is_symlink: false,
            }));
        }
        Ok(None)
    }

    async fn exists(&self, path: &Path) -> bool {
        let st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        st.files.contains_key(path) || st.dirs.contains(path)
    }

    async fn create_private_dir(&self, path: &Path) -> Result<()> {
        let mut st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        Self::check_writable(&st)?;
        let mut current = PathBuf::new();
        for part in path.components() {
            current.push(part.as_os_str());
            st.dirs.insert(current.clone());
        }
        st.dirs.insert(path.to_path_buf());
        st.dir_modes.insert(path.to_path_buf(), 0o700);
        let mtime = Self::tick(&mut st);
        st.dir_mtimes.insert(path.to_path_buf(), mtime);
        st.events
            .push(format!("create_private_dir:{}", path.display()));
        Ok(())
    }

    async fn create_new_file_nofollow(&self, path: &Path, mode: u32) -> Result<()> {
        let mut st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        Self::check_writable(&st)?;
        if st.files.contains_key(path) {
            return Err(DomainError::new(
                ErrorKind::Conflict,
                "fs.already_exists",
                false,
            ));
        }
        let mtime = Self::tick(&mut st);
        st.files.insert(
            path.to_path_buf(),
            FakeEntry {
                bytes: Vec::new(),
                mode,
                mtime_ms: mtime,
            },
        );
        st.events
            .push(format!("create_new_file:{}", path.display()));
        Ok(())
    }

    async fn read_dir(&self, path: &Path) -> Result<Vec<String>> {
        let st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        // Каталог существует, если он явно создан ИЛИ под ним что-то лежит
        // (промежуточные каталоги seed_file не материализует — как на реальном ФС).
        let mut names: Vec<String> = Vec::new();
        for candidate in st.files.keys().chain(st.dirs.iter()) {
            if candidate == path {
                continue;
            }
            if let Ok(rel) = candidate.strip_prefix(path) {
                if let Some(first) = rel.components().next() {
                    names.push(first.as_os_str().to_string_lossy().into_owned());
                }
            }
        }
        if !st.dirs.contains(path) && names.is_empty() {
            return Err(DomainError::new(ErrorKind::NotFound, "fs.not_found", false));
        }
        names.sort();
        names.dedup();
        Ok(names)
    }
}
