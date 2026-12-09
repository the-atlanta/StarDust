use super::*;

#[derive(Debug, Clone)]
pub(super) struct FakeEntry {
    pub(super) bytes: Vec<u8>,
    pub(super) mode: u32,
    pub(super) mtime_ms: i64,
}

#[derive(Debug, Default)]
pub(super) struct FakeFsState {
    pub(super) files: HashMap<PathBuf, FakeEntry>,
    pub(super) dirs: HashSet<PathBuf>,
    pub(super) dir_modes: HashMap<PathBuf, u32>,
    pub(super) dir_mtimes: HashMap<PathBuf, i64>,
    pub(super) events: Vec<String>,
    pub(super) fail_on_write_at_byte: Option<u64>,
    pub(super) read_only: bool,
    pub(super) clock_ms: i64,
}

#[derive(Debug, Clone, Default)]
pub struct FakeFileSystem {
    pub(super) state: Arc<Mutex<FakeFsState>>,
}

impl FakeFileSystem {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn seed_file(&self, path: impl AsRef<Path>, bytes: impl Into<Vec<u8>>) {
        let path = path.as_ref().to_path_buf();
        let mut st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        st.clock_ms += 1;
        let mtime = st.clock_ms;
        if let Some(parent) = path.parent() {
            st.dirs.insert(parent.to_path_buf());
        }
        st.files.insert(
            path,
            FakeEntry {
                bytes: bytes.into(),
                mode: 0o600,
                mtime_ms: mtime,
            },
        );
    }

    pub fn set_fail_on_write_at_byte(&self, value: Option<u64>) {
        self.state
            .lock()
            .expect("FakeFileSystem mutex отравлен")
            .fail_on_write_at_byte = value;
    }

    pub fn fail_on_write_at_byte(&self) -> Option<u64> {
        self.state
            .lock()
            .expect("FakeFileSystem mutex отравлен")
            .fail_on_write_at_byte
    }

    pub fn set_read_only(&self, value: bool) {
        self.state
            .lock()
            .expect("FakeFileSystem mutex отравлен")
            .read_only = value;
    }

    pub fn read_only(&self) -> bool {
        self.state
            .lock()
            .expect("FakeFileSystem mutex отравлен")
            .read_only
    }

    pub fn events(&self) -> Vec<String> {
        self.state
            .lock()
            .expect("FakeFileSystem mutex отравлен")
            .events
            .clone()
    }

    pub fn file_bytes(&self, path: &Path) -> Option<Vec<u8>> {
        self.state
            .lock()
            .expect("FakeFileSystem mutex отравлен")
            .files
            .get(path)
            .map(|e| e.bytes.clone())
    }

    pub fn dir_mode(&self, path: &Path) -> Option<u32> {
        self.state
            .lock()
            .expect("FakeFileSystem mutex отравлен")
            .dir_modes
            .get(path)
            .copied()
    }

    pub fn set_dir_mtime(&self, path: &Path, mtime_ms: i64) {
        let mut st = self.state.lock().expect("FakeFileSystem mutex отравлен");
        st.dirs.insert(path.to_path_buf());
        st.dir_mtimes.insert(path.to_path_buf(), mtime_ms);
    }

    pub fn file_mode(&self, path: &Path) -> Option<u32> {
        self.state
            .lock()
            .expect("FakeFileSystem mutex отравлен")
            .files
            .get(path)
            .map(|e| e.mode)
    }

    pub fn keys(&self) -> Vec<PathBuf> {
        let mut keys: Vec<PathBuf> = self
            .state
            .lock()
            .expect("FakeFileSystem mutex отравлен")
            .files
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    }

    pub fn has_tmp_keys(&self) -> bool {
        self.keys()
            .iter()
            .any(|k| k.to_string_lossy().contains(".tmp-"))
    }

    pub(super) fn tick(st: &mut FakeFsState) -> i64 {
        st.clock_ms += 1;
        st.clock_ms
    }

    pub(super) fn check_writable(st: &FakeFsState) -> Result<()> {
        if st.read_only {
            return Err(DomainError::new(
                ErrorKind::PermissionDenied,
                "fs.read_only",
                false,
            ));
        }
        Ok(())
    }

    pub(super) fn check_write_failure(st: &FakeFsState, len: usize) -> bool {
        matches!(st.fail_on_write_at_byte, Some(n) if len as u64 > n)
    }
}
