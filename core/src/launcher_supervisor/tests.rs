use super::*;
use crate::ports::SystemIdGen;
use std::os::unix::fs::PermissionsExt;

// TERM гасит и `sleep`: тесты не оставляют осиротевших процессов.
const FAKE_SCRIPT: &str = "#!/bin/sh\ntrap 'kill $!; exit' TERM\nsleep 60 &\nwait\n";

fn fake_launcher(dir: &Path, name: &str) -> PathBuf {
    let script = dir.join(name);
    std::fs::write(&script, FAKE_SCRIPT).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

fn supervisor(dir: &Path) -> Arc<LauncherSupervisor> {
    let macos = fake_launcher(dir, "fake-macos-launcher");
    let gpui = fake_launcher(dir, "fake-gpui-launcher");
    Arc::new(LauncherSupervisor::new(
        Arc::new(OperationRegistry::new(Arc::new(SystemIdGen))),
        None,
        LauncherPaths { macos, gpui, winui: PathBuf::from("/nonexistent/winui") },
        dir,
    ))
}

#[test]
fn launch_state_kill_and_unsafe_refusal_cycle() {
    let dir = std::env::temp_dir().join(format!("stardust-supervisor-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sup = supervisor(&dir);

    let empty = sup.state_view();
    assert!(!empty.alive);
    assert!(!sup.kill(false).unwrap(), "kill без лаунчера — не ошибка");

    let (pid, variant) = sup.launch(LauncherVariantKind::Macos).unwrap();
    assert!(pid > 0);
    assert_eq!(variant, LauncherVariantKind::Macos);
    let view = sup.state_view();
    assert!(view.alive);
    assert_eq!(view.pid, pid);

    // Идемпотентность того же варианта и отказ другого.
    let (again, _) = sup.launch(LauncherVariantKind::Macos).unwrap();
    assert_eq!(again, pid);
    assert!(sup.launch(LauncherVariantKind::Gpui).is_err());

    // Активная операция без force — typed отказ; после завершения — kill.
    let op = sup.registry.register("sync");
    let refused = sup.kill(false).unwrap_err();
    assert_eq!(refused.code, "launcher.unsafe_to_stop");
    sup.registry.finish(&op, "succeeded", None);
    assert!(sup.kill(false).unwrap());
    assert!(!sup.state_view().alive);

    // Switch-цикл: другой вариант после kill стартует чистым pid.
    let (pid2, variant2) = sup.launch(LauncherVariantKind::Gpui).unwrap();
    assert_eq!(variant2, LauncherVariantKind::Gpui);
    assert!(sup.kill(true).unwrap());
    assert!(!sup.state_view().alive);
    let _ = pid2;

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switch_kills_previous_only_when_safe_or_forced() {
    let dir = std::env::temp_dir().join(format!("stardust-supervisor-switch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sup = supervisor(&dir);

    // Switch с нуля = просто запуск.
    let first = sup.switch_to(LauncherVariantKind::Macos, false).unwrap();
    assert!(!first.killed_previous);
    // Тот же вариант — идемпотентный no-op, pid не меняется.
    let same = sup.switch_to(LauncherVariantKind::Macos, false).unwrap();
    assert_eq!(same.pid, first.pid);
    assert!(!same.killed_previous);

    // Активная операция: без force отказ, текущий жив; с force — переключение.
    let op = sup.registry.register("sync");
    let refused = sup.switch_to(LauncherVariantKind::Gpui, false).unwrap_err();
    assert_eq!(refused.code, "launcher.unsafe_to_stop");
    let view = sup.state_view();
    assert!(view.alive);
    assert_eq!(view.pid, first.pid);
    assert!(!view.safe_to_stop);

    let forced = sup.switch_to(LauncherVariantKind::Gpui, true).unwrap();
    assert!(forced.killed_previous);
    assert_eq!(forced.variant, LauncherVariantKind::Gpui);
    assert_ne!(forced.pid, first.pid);
    sup.registry.finish(&op, "succeeded", None);
    assert!(sup.state_view().safe_to_stop);
    assert!(sup.kill(false).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switch_to_missing_binary_keeps_current_launcher() {
    let dir = std::env::temp_dir().join(format!("stardust-supervisor-switchmiss-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sup = Arc::new(LauncherSupervisor::new(
        Arc::new(OperationRegistry::new(Arc::new(SystemIdGen))),
        None,
        LauncherPaths {
            macos: fake_launcher(&dir, "present-macos"),
            gpui: dir.join("missing-gpui"),
            winui: dir.join("missing-winui"),
        },
        &dir,
    ));
    let (pid, _) = sup.launch(LauncherVariantKind::Macos).unwrap();
    let err = sup.switch_to(LauncherVariantKind::Gpui, true).unwrap_err();
    assert_eq!(err.code, "launcher.binary_not_found");
    let view = sup.state_view();
    assert!(view.alive, "отказ switch не должен оставлять без лаунчера");
    assert_eq!(view.pid, pid);
    assert!(sup.kill(true).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn register_adopts_only_live_known_binary() {
    let dir = std::env::temp_dir().join(format!("stardust-supervisor-register-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sup = supervisor(&dir);

    // Чужой pid (сам тестовый процесс) — отказ.
    let refused = sup.register(std::process::id() as i32, LauncherVariantKind::Gpui).unwrap_err();
    assert_eq!(refused.code, "launcher.register_refused");
    assert!(!sup.state_view().alive);

    // Живой фейк нашего бинаря, поднятый мимо ядра, усыновляется;
    // после этого switch убивает именно его.
    let gpui_path = sup.paths.for_variant(LauncherVariantKind::Gpui).to_path_buf();
    let child = std::process::Command::new(&gpui_path).spawn().unwrap();
    let pid = child.id() as i32;
    // Даём shell-скрипту стартовать, чтобы comm успел совпасть.
    std::thread::sleep(std::time::Duration::from_millis(200));
    let (registered, variant) = sup.register(pid, LauncherVariantKind::Gpui).unwrap();
    assert_eq!(registered, i64::from(pid));
    assert_eq!(variant, LauncherVariantKind::Gpui);
    let switched = sup.switch_to(LauncherVariantKind::Macos, false).unwrap();
    assert!(switched.killed_previous);
    assert!(sup.kill(true).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_binary_is_typed_not_found() {
    let dir = std::env::temp_dir().join(format!("stardust-supervisor-missing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sup = Arc::new(LauncherSupervisor::new(
        Arc::new(OperationRegistry::new(Arc::new(SystemIdGen))),
        None,
        LauncherPaths {
            macos: dir.join("no-such-binary"),
            gpui: dir.join("also-missing"),
            winui: dir.join("missing-winui"),
        },
        &dir,
    ));
    let err = sup.launch(LauncherVariantKind::Macos).unwrap_err();
    assert_eq!(err.code, "launcher.binary_not_found");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn same_file_name_elsewhere_is_not_our_launcher() {
    let dir = std::env::temp_dir().join(format!("stardust-supervisor-foreign-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("other")).unwrap();
    let sup = supervisor(&dir);
    let foreign = fake_launcher(&dir.join("other"), "fake-gpui-launcher");
    let mut child = std::process::Command::new(&foreign).spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    let refused = sup.register(child.id() as i32, LauncherVariantKind::Gpui).unwrap_err();
    assert_eq!(refused.code, "launcher.register_refused");
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
    child.wait().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn killed_launcher_is_reaped() {
    let dir = std::env::temp_dir().join(format!("stardust-supervisor-reap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sup = supervisor(&dir);
    let (pid, _) = sup.launch(LauncherVariantKind::Macos).unwrap();
    assert!(sup.kill(true).unwrap());
    // kill(pid, 0) успешен и для зомби: ESRCH означает, что wait() сделан.
    let gone = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        unsafe { libc::kill(pid as i32, 0) != 0 }
    });
    assert!(gone, "лаунчер остался зомби");
    let _ = std::fs::remove_dir_all(&dir);
}
