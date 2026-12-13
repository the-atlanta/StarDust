//! Separate integration test binary: exercises the process-global
//! `manager::init` exactly once. Both backends start unreachable (a
//! hanging HyperDX endpoint that accepts TCP but never responds, and a
//! dead Rustrak DSN); init must return fast as Noop, queue events, then
//! switch to HyperDx once a responding mock takes over the same port.

mod common;

use std::fmt;
use std::io;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use stardust_telemetry::{
    capture_error, capture_message, flush_current, init, set_log_line_sink, ActiveBackend,
    BackendKind, LogLevel, TelemetryConfig,
};

#[derive(Debug)]
struct BoomError;

impl fmt::Display for BoomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "boom: startup-down probe")
    }
}

impl std::error::Error for BoomError {}

/// TCP listener that accepts connections and holds them open forever
/// (never responds), with a cooperative stop so the port can be reused.
struct HangingServer {
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl HangingServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind hanging server");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let port = listener.local_addr().expect("local addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let handle = std::thread::spawn(move || {
            let mut held: Vec<std::net::TcpStream> = Vec::new();
            loop {
                if thread_stop.load(Ordering::SeqCst) {
                    break;
                }
                match listener.accept() {
                    Ok((stream, _)) => held.push(stream),
                    Err(ref err) if err.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            port,
            stop,
            handle: Some(handle),
        }
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[test]
fn both_down_starts_as_noop() {
    // Capture manager/probe log lines (finding: both-dead warning must
    // be observable, not just printed). Installed once for this binary.
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink_lines = lines.clone();
    set_log_line_sink(Arc::new(move |line: &str| {
        sink_lines.lock().unwrap().push(line.to_string());
    }));

    let test_started = Instant::now();
    let mut hanging = HangingServer::start();
    let config = TelemetryConfig {
        backend: BackendKind::Auto,
        // No /v1/logs suffix: probe base = this endpoint.
        hyperdx_endpoint: Some(format!("http://127.0.0.1:{}", hanging.port)),
        hyperdx_api_key: Some("test-key".to_string()),
        rustrak_dsn: Some("http://key@127.0.0.1:1/1".to_string()),
        healthcheck_timeout: Duration::from_millis(200),
        recheck_interval: Duration::from_secs(1),
        log_threshold: LogLevel::Warn,
    };

    let started = Instant::now();
    let handle = init(config, "test-component");
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "init with a hanging endpoint must return fast (probing is async), took {elapsed:?}"
    );
    assert_eq!(
        handle.current_backend(),
        ActiveBackend::Noop,
        "both backends down at startup -> Noop"
    );

    // The probe thread's first selection is Noop→Noop: the both-dead
    // warning line must be emitted through the sink exactly for that.
    {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let warned = lines
                .lock()
                .unwrap()
                .iter()
                .any(|line| line.contains("backend -> noop"));
            if warned {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "both-dead warning line not emitted within budget; lines: {:?}",
                lines.lock().unwrap()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    // None of these may panic or block meaningfully; events queue.
    capture_message(LogLevel::Warn, "test", "queued-while-down-msg");
    capture_error(&BoomError, "startup-down-test");
    let flush_started = Instant::now();
    flush_current(Duration::from_millis(200));
    assert!(
        flush_started.elapsed() < Duration::from_secs(2),
        "flush_current must return within its timeout while down"
    );

    // Switch-over portion requires the hyperdx feature (probe + reporter);
    // with it off the backend correctly stays Noop forever.
    if !cfg!(feature = "hyperdx") {
        return;
    }

    // Bring a responding HyperDX mock up on the same port; the probe
    // thread (1s recheck) must switch to it and drain the queue.
    let port = hanging.port;
    hanging.stop();
    let mock = common::MockServer::start_on(port);

    let deadline = Instant::now() + Duration::from_secs(6);
    loop {
        if handle.current_backend() == ActiveBackend::HyperDx {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "backend did not switch to HyperDx within budget (current: {:?})",
            handle.current_backend()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // The switch line is emitted (under the state lock) before the new
    // backend becomes visible, so it is already in the sink by now.
    assert!(
        lines
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains("backend -> hyperdx")),
        "switch line emitted through the sink; lines: {:?}",
        lines.lock().unwrap()
    );

    let req = mock.wait_for_body_contains("queued-while-down-msg", Duration::from_secs(5));
    assert_eq!(req.method, "POST");
    assert!(
        req.path.contains("/v1/logs"),
        "drained queue event posts to /v1/logs, got {}",
        req.path
    );

    assert!(
        test_started.elapsed() < Duration::from_secs(10),
        "total test time must stay bounded, took {:?}",
        test_started.elapsed()
    );
}
