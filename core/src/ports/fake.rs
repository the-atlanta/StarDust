//! Fake-адаптеры портов для тестов (docs/TESTING.md): один раз на границу,
//! дальше комбинируют генераторы property/model-тестов.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::StreamExt;

use crate::error::{DomainError, ErrorKind, Result};
use crate::ports::file_system::{FileMetadata, FileSystem};
use crate::ports::http::{ByteStream, HttpClient, HttpRequest, HttpResponse};
use crate::ports::local_store::LocalStore;
use crate::ports::process::{ExitStatus, ProcessInfo, ProcessRunner, SpawnSpec};
use crate::ports::secret::{SecretStore, SecretStoreStrength};

pub use crate::ports::clock::ManualClock;

// ---------- FakeFileSystem ----------

#[derive(Debug, Clone)]
struct FakeEntry {
    bytes: Vec<u8>,
    mode: u32,
    mtime_ms: i64,
}

#[derive(Debug, Default)]
struct FakeFsState {
    files: HashMap<PathBuf, FakeEntry>,
    dirs: HashSet<PathBuf>,
    dir_modes: HashMap<PathBuf, u32>,
    dir_mtimes: HashMap<PathBuf, i64>,
    events: Vec<String>,
    fail_on_write_at_byte: Option<u64>,
    read_only: bool,
    clock_ms: i64,
}

#[derive(Debug, Clone, Default)]
pub struct FakeFileSystem {
    state: Arc<Mutex<FakeFsState>>,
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

    fn tick(st: &mut FakeFsState) -> i64 {
        st.clock_ms += 1;
        st.clock_ms
    }

    fn check_writable(st: &FakeFsState) -> Result<()> {
        if st.read_only {
            return Err(DomainError::new(
                ErrorKind::PermissionDenied,
                "fs.read_only",
                false,
            ));
        }
        Ok(())
    }

    fn check_write_failure(st: &FakeFsState, len: usize) -> bool {
        matches!(st.fail_on_write_at_byte, Some(n) if len as u64 > n)
    }
}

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

// ---------- FakeHttpClient ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct FakeRoute {
    method: String,
    url_prefix: String,
    status: u16,
    headers: Vec<(String, String)>,
    chunks: Vec<Vec<u8>>,
    fail_after_chunks: Option<usize>,
}

#[derive(Debug)]
struct FakeRouteEntry {
    method: String,
    url_prefix: String,
    queue: std::collections::VecDeque<FakeRoute>,
    last: Option<FakeRoute>,
    repeat_single: bool,
}

#[derive(Debug, Clone, Default)]
pub struct FakeHttpClient {
    state: Arc<Mutex<FakeHttpState>>,
}

#[derive(Debug, Default)]
struct FakeHttpState {
    routes: Vec<FakeRouteEntry>,
    requests: Vec<RecordedRequest>,
    chunks_read: Arc<Mutex<usize>>,
}

impl FakeHttpClient {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_route(
        &self,
        method: &str,
        url_prefix: &str,
        status: u16,
        headers: Vec<(String, String)>,
        chunks: Vec<Vec<u8>>,
    ) {
        self.add_route_impl(method, url_prefix, status, headers, chunks, None);
    }

    pub fn add_route_failing(
        &self,
        method: &str,
        url_prefix: &str,
        status: u16,
        headers: Vec<(String, String)>,
        chunks: Vec<Vec<u8>>,
        fail_after_chunks: usize,
    ) {
        self.add_route_impl(
            method,
            url_prefix,
            status,
            headers,
            chunks,
            Some(fail_after_chunks),
        );
    }

    /// Последовательность ответов на один маршрут: каждый запрос потребляет
    /// следующий ответ; после исчерпания повторяется последний.
    pub fn add_route_sequence(
        &self,
        method: &str,
        url_prefix: &str,
        responses: Vec<(u16, Vec<(String, String)>, Vec<Vec<u8>>)>,
    ) {
        self.add_route_sequence_failing(
            method,
            url_prefix,
            responses
                .into_iter()
                .map(|(status, headers, chunks)| (status, headers, chunks, None))
                .collect(),
        );
    }

    /// Как `add_route_sequence`, но с опциональным обрывом стрима на чанке.
    pub fn add_route_sequence_failing(
        &self,
        method: &str,
        url_prefix: &str,
        responses: Vec<(u16, Vec<(String, String)>, Vec<Vec<u8>>, Option<usize>)>,
    ) {
        let mut queue = std::collections::VecDeque::new();
        for (status, headers, chunks, fail_after_chunks) in responses {
            queue.push_back(FakeRoute {
                method: method.to_string(),
                url_prefix: url_prefix.to_string(),
                status,
                headers,
                chunks,
                fail_after_chunks,
            });
        }
        self.state
            .lock()
            .expect("FakeHttpClient mutex отравлен")
            .routes
            .push(FakeRouteEntry {
                method: method.to_string(),
                url_prefix: url_prefix.to_string(),
                queue,
                last: None,
                repeat_single: false,
            });
    }

    pub fn chunks_read(&self) -> usize {
        *self
            .state
            .lock()
            .expect("FakeHttpClient mutex отравлен")
            .chunks_read
            .lock()
            .expect("FakeHttpClient chunks mutex отравлен")
    }

    fn add_route_impl(
        &self,
        method: &str,
        url_prefix: &str,
        status: u16,
        headers: Vec<(String, String)>,
        chunks: Vec<Vec<u8>>,
        fail_after_chunks: Option<usize>,
    ) {
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(FakeRoute {
            method: method.to_string(),
            url_prefix: url_prefix.to_string(),
            status,
            headers,
            chunks,
            fail_after_chunks,
        });
        self.state
            .lock()
            .expect("FakeHttpClient mutex отравлен")
            .routes
            .push(FakeRouteEntry {
                method: method.to_string(),
                url_prefix: url_prefix.to_string(),
                queue,
                last: None,
                repeat_single: true,
            });
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.state
            .lock()
            .expect("FakeHttpClient mutex отравлен")
            .requests
            .clone()
    }
}

#[async_trait]
impl HttpClient for FakeHttpClient {
    async fn execute_once(&self, req: HttpRequest) -> Result<HttpResponse> {
        let req_body: Vec<u8> = match req.body {
            Some(mut stream) => {
                let mut all = Vec::new();
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(bytes) => all.extend_from_slice(&bytes),
                        Err(_) => break,
                    }
                }
                all
            }
            None => Vec::new(),
        };
        let (route, chunks_counter) = {
            let mut st = self.state.lock().expect("FakeHttpClient mutex отравлен");
            st.requests.push(RecordedRequest {
                method: req.method.clone(),
                url: req.url.clone(),
                headers: req.headers.clone(),
                body: req_body,
            });
            let entry = st.routes.iter_mut().find(|r| {
                r.method.eq_ignore_ascii_case(&req.method) && req.url.starts_with(&r.url_prefix)
            });
            let found = entry.and_then(|entry| {
                if entry.repeat_single {
                    entry.queue.front().cloned()
                } else if let Some(next) = entry.queue.pop_front() {
                    entry.last = Some(next.clone());
                    Some(next)
                } else {
                    entry.last.clone()
                }
            });
            (found, st.chunks_read.clone())
        };
        let route = match route {
            Some(r) => r,
            None => {
                return Err(DomainError::new(
                    ErrorKind::NetworkTransient,
                    "http.no_route",
                    true,
                ))
            }
        };
        let mut items: Vec<Result<Bytes>> = Vec::new();
        for (i, chunk) in route.chunks.iter().enumerate() {
            if route.fail_after_chunks == Some(i) {
                items.push(Err(DomainError::new(
                    ErrorKind::NetworkTransient,
                    "http.stream_aborted",
                    true,
                )));
                break;
            }
            items.push(Ok(Bytes::copy_from_slice(chunk)));
        }
        let counting = futures_util::stream::unfold(
            (items.into_iter(), chunks_counter),
            |(mut iter, counter)| async move {
                iter.next().map(|item| {
                    *counter.lock().expect("FakeHttpClient chunks mutex отравлен") += 1;
                    (item, (iter, counter))
                })
            },
        );
        let body: ByteStream = Box::pin(counting);
        Ok(HttpResponse {
            status: route.status,
            headers: route.headers,
            body,
        })
    }
}

// ---------- FakeDnsResolver (Task 2) ----------

#[derive(Debug, Default)]
pub struct FakeDnsResolver {
    map: Mutex<HashMap<String, Vec<IpAddr>>>,
    queries: Mutex<Vec<String>>,
}

impl FakeDnsResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&self, host: &str, ips: Vec<IpAddr>) {
        self.map
            .lock()
            .expect("FakeDnsResolver mutex отравлен")
            .insert(host.to_string(), ips);
    }

    pub fn add_ip(&self, host: &str, ip: IpAddr) {
        self.add(host, vec![ip]);
    }

    pub fn queries(&self) -> Vec<String> {
        self.queries.lock().expect("FakeDnsResolver mutex отравлен").clone()
    }
}

#[async_trait]
impl crate::backend::DnsResolver for FakeDnsResolver {
    async fn resolve(&self, host: &str) -> Result<Vec<IpAddr>> {
        self.queries
            .lock()
            .expect("FakeDnsResolver mutex отравлен")
            .push(host.to_string());
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(vec![ip]);
        }
        match self
            .map
            .lock()
            .expect("FakeDnsResolver mutex отравлен")
            .get(host)
        {
            Some(ips) => Ok(ips.clone()),
            None => Err(DomainError::new(ErrorKind::NetworkTransient, "net.dns_failed", true)),
        }
    }
}

// ---------- FakeProcessRunner ----------

#[derive(Debug, Clone)]
struct FakeProc {
    info: ProcessInfo,
    spec: SpawnSpec,
    exit: Option<ExitStatus>,
}

#[derive(Debug)]
struct FakeProcState {
    procs: HashMap<u32, FakeProc>,
    next_pid: u32,
    next_start_time: u64,
    scripted_pids: VecDeque<u32>,
    scripts: Vec<(String, String)>,
    captures: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct FakeProcessRunner {
    state: Arc<Mutex<FakeProcState>>,
}

impl Default for FakeProcessRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeProcessRunner {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeProcState {
                procs: HashMap::new(),
                next_pid: 1000,
                next_start_time: 1_000_000,
                scripted_pids: VecDeque::new(),
                scripts: Vec::new(),
                captures: Vec::new(),
            })),
        }
    }

    /// Скриптует вывод для capture: первое правило, чей needle встречается
    /// в склеенном argv, побеждает.
    pub fn script_output(&self, needle: &str, output: &str) {
        self.state
            .lock()
            .expect("FakeProcessRunner mutex отравлен")
            .scripts
            .push((needle.to_string(), output.to_string()));
    }

    pub fn spawn_log(&self) -> Vec<SpawnSpec> {
        let st = self.state.lock().expect("FakeProcessRunner mutex отравлен");
        let mut specs: Vec<SpawnSpec> = st.procs.values().map(|p| p.spec.clone()).collect();
        specs.sort_by_key(|s| s.argv.first().cloned().unwrap_or_default());
        specs
    }

    pub fn capture_log(&self) -> Vec<String> {
        self.state
            .lock()
            .expect("FakeProcessRunner mutex отравлен")
            .captures
            .clone()
    }

    pub fn set_scripted_pids(&self, pids: Vec<u32>) {
        self.state
            .lock()
            .expect("FakeProcessRunner mutex отравлен")
            .scripted_pids = pids.into_iter().collect();
    }

    /// Подмена exe у живого процесса (PID-reuse сценарии Task 4).
    pub fn set_exe_path(&self, pid: u32, exe_path: &str) {
        let mut st = self.state.lock().expect("FakeProcessRunner mutex отравлен");
        if let Some(proc) = st.procs.get_mut(&pid) {
            proc.info.exe_path = exe_path.to_string();
        }
    }

    pub fn substitute_exe(&self, pid: u32, exe_path: &str) {
        self.set_exe_path(pid, exe_path)
    }

    pub fn complete(&self, pid: u32, exit: ExitStatus) {
        let mut st = self.state.lock().expect("FakeProcessRunner mutex отравлен");
        if let Some(proc) = st.procs.get_mut(&pid) {
            proc.exit = Some(exit);
        }
    }

    pub fn is_running(&self, pid: u32) -> bool {
        let st = self.state.lock().expect("FakeProcessRunner mutex отравлен");
        match st.procs.get(&pid) {
            Some(proc) => proc.exit.is_none(),
            None => false,
        }
    }
}

#[async_trait]
impl ProcessRunner for FakeProcessRunner {
    async fn spawn(&self, spec: SpawnSpec) -> Result<u32> {
        let mut st = self.state.lock().expect("FakeProcessRunner mutex отравлен");
        let pid = st.scripted_pids.pop_front().unwrap_or_else(|| {
            let pid = st.next_pid;
            st.next_pid += 1;
            pid
        });
        let start_time = st.next_start_time;
        st.next_start_time += 1000;
        let exe_path = spec.argv.first().cloned().unwrap_or_default();
        st.procs.insert(
            pid,
            FakeProc {
                info: ProcessInfo {
                    pid,
                    start_time,
                    exe_path,
                },
                spec,
                exit: None,
            },
        );
        Ok(pid)
    }

    async fn try_wait(&self, pid: u32) -> Result<Option<ExitStatus>> {
        let st = self.state.lock().expect("FakeProcessRunner mutex отравлен");
        match st.procs.get(&pid) {
            Some(proc) => Ok(proc.exit.clone()),
            None => Err(DomainError::new(ErrorKind::NotFound, "process.not_found", false)),
        }
    }

    async fn kill(&self, pid: u32) -> Result<()> {
        let mut st = self.state.lock().expect("FakeProcessRunner mutex отравлен");
        match st.procs.get_mut(&pid) {
            Some(proc) => {
                proc.exit = Some(ExitStatus {
                    code: None,
                    signal: Some(9),
                });
                Ok(())
            }
            None => Err(DomainError::new(
                ErrorKind::NotFound,
                "process.not_found",
                false,
            )),
        }
    }

    async fn probe(&self, pid: u32) -> Result<Option<ProcessInfo>> {
        let st = self.state.lock().expect("FakeProcessRunner mutex отравлен");
        match st.procs.get(&pid) {
            Some(proc) if proc.exit.is_none() => Ok(Some(proc.info.clone())),
            _ => Ok(None),
        }
    }

    async fn capture(&self, spec: SpawnSpec) -> Result<(ExitStatus, String)> {
        let joined = spec.argv.join(" ");
        let mut st = self.state.lock().expect("FakeProcessRunner mutex отравлен");
        st.captures.push(joined.clone());
        for (needle, output) in &st.scripts {
            if joined.contains(needle.as_str()) {
                return Ok((ExitStatus { code: Some(0), signal: None }, output.clone()));
            }
        }
        Err(DomainError::new(ErrorKind::Unspecified, "process.capture_unsupported", false))
    }
}

// ---------- InMemoryLocalStore ----------

#[derive(Debug, Clone, Default)]
pub struct InMemoryLocalStore {
    map: Arc<Mutex<HashMap<(String, String), Vec<u8>>>>,
}

impl InMemoryLocalStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl LocalStore for InMemoryLocalStore {
    async fn get(&self, table: &str, key: &str) -> Result<Option<Vec<u8>>> {
        let map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        Ok(map.get(&(table.to_string(), key.to_string())).cloned())
    }

    async fn put(&self, table: &str, key: &str, value: &[u8]) -> Result<()> {
        let mut map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        map.insert((table.to_string(), key.to_string()), value.to_vec());
        Ok(())
    }

    async fn delete(&self, table: &str, key: &str) -> Result<()> {
        let mut map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        map.remove(&(table.to_string(), key.to_string()));
        Ok(())
    }

    async fn list_keys(&self, table: &str, prefix: &str) -> Result<Vec<String>> {
        let map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        let mut out: Vec<String> = map
            .keys()
            .filter(|(t, k)| t == table && k.starts_with(prefix))
            .map(|(_, k)| k.clone())
            .collect();
        out.sort();
        Ok(out)
    }

    async fn incr(&self, table: &str, key: &str) -> Result<u64> {
        let mut map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        let slot = map
            .entry((table.to_string(), key.to_string()))
            .or_insert_with(Vec::new);
        let current = if slot.len() == 8 {
            u64::from_be_bytes(slot.as_slice().try_into().expect("len == 8"))
        } else {
            0
        };
        let next = current + 1;
        *slot = next.to_be_bytes().to_vec();
        Ok(next)
    }
}

// ---------- InMemorySecretStore ----------

pub struct InMemorySecretStore {
    map: Mutex<HashMap<String, String>>,
    strength: SecretStoreStrength,
}

impl InMemorySecretStore {
    pub fn new(strength: SecretStoreStrength) -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
            strength,
        }
    }
}

impl Default for InMemorySecretStore {
    fn default() -> Self {
        Self::new(SecretStoreStrength::Strong)
    }
}

#[async_trait]
impl SecretStore for InMemorySecretStore {
    fn strength(&self) -> SecretStoreStrength {
        self.strength
    }

    async fn get(&self, key: &str) -> Result<Option<String>> {
        let map = self.map.lock().expect("InMemorySecretStore mutex отравлен");
        Ok(map.get(key).cloned())
    }

    async fn set(&self, key: &str, value: &str) -> Result<()> {
        let mut map = self.map.lock().expect("InMemorySecretStore mutex отравлен");
        map.insert(key.to_string(), value.to_string());
        Ok(())
    }

    async fn delete(&self, key: &str) -> Result<()> {
        let mut map = self.map.lock().expect("InMemorySecretStore mutex отравлен");
        map.remove(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::clock::Clock;
    use futures_util::StreamExt;
    use std::path::PathBuf;

    #[tokio::test]
    async fn fake_fs_write_read_rename_roundtrip() {
        let fs = FakeFileSystem::new();
        let a = PathBuf::from("/data/a.txt");
        let b = PathBuf::from("/data/b.txt");
        assert!(!fs.exists(&a).await);
        fs.write_atomic(&a, b"hello", 0o600).await.unwrap();
        assert!(fs.exists(&a).await);
        assert_eq!(fs.read(&a).await.unwrap(), b"hello");
        fs.rename(&a, &b).await.unwrap();
        assert!(!fs.exists(&a).await);
        assert_eq!(fs.read(&b).await.unwrap(), b"hello");
        assert!(!fs.has_tmp_keys());
    }

    #[tokio::test]
    async fn manual_clock_sleep_advances_virtual_time_exactly() {
        let clock = ManualClock::new(1_000);
        assert_eq!(clock.now_ms(), 1_000);
        clock.sleep(std::time::Duration::from_secs(5)).await;
        assert_eq!(clock.now_ms(), 6_000);
    }

    #[tokio::test]
    async fn fake_http_streams_chunks_and_records_request() {
        let http = FakeHttpClient::new();
        http.add_route(
            "GET",
            "http://x.test/",
            200,
            vec![("content-type".into(), "text/plain".into())],
            vec![b"ab".to_vec(), b"cd".to_vec()],
        );
        let resp = http
            .execute_once(HttpRequest {
                method: "GET".into(),
                url: "http://x.test/file".into(),
                headers: vec![("accept".into(), "*/*".into())],
                body: None,
            })
            .await
            .unwrap();
        assert_eq!(resp.status, 200);
        let mut body = resp.body;
        let mut all = Vec::new();
        while let Some(chunk) = body.next().await {
            all.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(all, b"abcd");
        let requests = http.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url, "http://x.test/file");
    }
}
