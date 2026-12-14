//! Pipe-режим: дочерние процессы (мигратор) не должны писать в stdout
//! модуля — туда идёт только NDJSON. Фейковый мигатор печатает текст
//! в stdout; stdout установщика обязан остаться чистым NDJSON.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use stardust_installer::progress::ProgressEvent;

fn temp_dir(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("stardust-pipe-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[test]
fn pipe_mode_fake_migrator_stdout_does_not_corrupt_ndjson() {
    let root = temp_dir("root");
    let home = temp_dir("home");

    // Установленные версии: миграция — единственный «работник» на этом пути.
    std::fs::create_dir_all(root.join("state")).unwrap();
    std::fs::write(
        root.join("state").join("versions.json"),
        r#"{"core":"0.2.0","winui":"0.2.0","gpui":"0.2.0"}"#,
    )
    .unwrap();
    for (comp, exe) in [
        ("core-0.2.0", "stardust-core.exe"),
        ("winui-0.2.0", "StardustApp.exe"),
        ("gpui-0.2.0", "stardust-gpui.exe"),
    ] {
        let dir = root.join("components").join(comp);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(exe), b"fake").unwrap();
    }

    // Legacy-сессия есть (только сам факт файла: содержимое не читается).
    for candidate in [
        home.join("Library")
            .join("Application Support")
            .join("com.stardust.launcher"),
        home.join(".config").join("com.stardust.launcher"),
    ] {
        std::fs::create_dir_all(&candidate).unwrap();
        std::fs::write(candidate.join("session.json"), b"{}").unwrap();
    }

    // Фейковый мигатор: печатает в stdout, как настоящий stardust-migrate.
    let migrator = home.join("fake-migrator.sh");
    std::fs::write(&migrator, "#!/bin/sh\necho ФЕЙК-МИГРАТОР-STDOUT\nexit 0\n").unwrap();
    std::fs::set_permissions(&migrator, std::fs::Permissions::from_mode(0o755)).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_stardust-installer"))
        .args(["--dir", root.to_str().unwrap(), "--no-launch"])
        .env_clear()
        .env("HOME", &home)
        .env("STARDUST_PIPE_PROTOCOL", "1")
        .env("STARDUST_CHANNEL_URL", "http://127.0.0.1:1")
        .env("STARDUST_MIGRATOR_PATH", &migrator)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("запуск установщика");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "exit={:?}\nstdout:\n{stdout}\nstderr:\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !stdout.contains("ФЕЙК-МИГРАТОР"),
        "stdout мигатора попал в NDJSON:\n{stdout}"
    );
    let events: Vec<ProgressEvent> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line)
                .unwrap_or_else(|e| panic!("не-NDJSON строка в stdout: {line:?} ({e})"))
        })
        .collect();
    let migrating_at = events
        .iter()
        .position(|e| matches!(e, ProgressEvent::Migrating))
        .expect("событие Migrating");
    let done_at = events
        .iter()
        .position(|e| matches!(e, ProgressEvent::Done))
        .expect("событие Done");
    assert!(migrating_at < done_at, "Migrating должен идти раньше Done: {events:?}");
    assert_eq!(
        std::fs::read_to_string(root.join("state").join("migrated.txt"))
            .unwrap()
            .trim(),
        "ok",
        "фейковый мигатор должен был отработать"
    );
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&home);
    let _: &Path = &root;
}
