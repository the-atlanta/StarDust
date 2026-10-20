//! Интеграционный тест IPC: запускаем настоящий бинарь `stardust`,
//! подключаемся через unix-сокет, `status` возвращает координаты машины.
//! Критерий приёмки M0 (SPEC §7: «pylctl status печатает координату»).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

struct LauncherGuard {
    child: Child,
    dir: PathBuf,
}

impl Drop for LauncherGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn start_launcher() -> LauncherGuard {
    let dir = std::env::temp_dir().join(format!("stardust-ipc-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("tempdir");
    let bin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/debug/stardust");
    let child = Command::new(bin)
        .env("STARDUST_DATA_DIR", &dir)
        // Без XDG_RUNTIME_DIR: сокет уедет в data-dir — изолировано.
        .env_remove("XDG_RUNTIME_DIR")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("бинарь stardust запускается");
    LauncherGuard { child, dir }
}

fn request(socket: &PathBuf, command: &str) -> serde_json::Value {
    let mut stream = UnixStream::connect(socket).expect("connect");
    stream.write_all(command.as_bytes()).expect("write");
    stream.write_all(b"\n").expect("nl");
    stream.shutdown(std::net::Shutdown::Write).expect("shutdown");
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).expect("read");
    serde_json::from_str(line.trim()).expect("ответ — JSON")
}

#[test]
fn status_reports_machine_coordinates() {
    let guard = start_launcher();
    let socket = guard.dir.join("stardust.sock");
    // Ждём появления сокета (bind происходит после replay журнала).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !socket.exists() {
        assert!(std::time::Instant::now() < deadline, "сокет не появился за 10 с");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    let reply = request(&socket, "status");
    assert_eq!(reply["ok"], true, "status ok: {reply}");
    let coords = reply["coords"].as_object().expect("coords — объект");
    assert_eq!(coords["auth"], "Unauthenticated");
    assert_eq!(coords["sync"], "NoManifest");
    assert_eq!(coords["game"], "Idle");
    assert_eq!(coords["update"], "Unchecked");
    assert!(reply["rss_mb"].as_f64().expect("rss_mb — число") > 0.0);

    // ping и неизвестная команда — протокол держится.
    let ping = request(&socket, "ping");
    assert_eq!(ping["ok"], true);
    let unknown = request(&socket, "nonsense");
    assert_eq!(unknown["ok"], false);

    // kill-game без игры — честная ошибка, не паника.
    let kill = request(&socket, "kill-game");
    assert_eq!(kill["ok"], false);
}
