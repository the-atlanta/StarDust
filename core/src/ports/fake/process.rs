use super::*;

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
        // Скрипты пишутся с `/`; на Windows argv приходит с `\`.
        let matchable = joined.replace('\\', "/");
        for (needle, output) in &st.scripts {
            if matchable.contains(needle.as_str()) {
                return Ok((ExitStatus { code: Some(0), signal: None }, output.clone()));
            }
        }
        Err(DomainError::new(ErrorKind::Unspecified, "process.capture_unsupported", false))
    }
}

// ---------- InMemoryLocalStore ----------
