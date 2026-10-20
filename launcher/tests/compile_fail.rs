//! Compile-fail тесты напрямую через rustc (M2-критерий «недостижимые
//! состояния не компилируются», начиная с M0). Без trybuild: на этом
//! железе сборка trybuild-харнесса заняла >16 минут — неприемлемо для
//! итерации; прямой rustc даёт те же гарантии за секунды.
//!
//! Кейсы компилируют СГЕНЕРИРОВАННЫЙ код напрямую (codegen со стабом
//! serde: типстейд-гарантии от serde не зависят), поэтому тест не зависит
//! от раскладки target/ и не требует собранных rlib.
//!
//! Каждый tests/ui/fail-*.rs обязан НЕ компилироваться; tests/ui/fail-*.stderr
//! хранит подстроку ожидаемой диагностики. tests/ui/pass-*.rs — обязан
//! компилироваться (позитивный контроль: харнесс не «всё красное»).

use std::path::PathBuf;
use std::process::Command;

fn ui_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/ui")
}

/// Сгенерировать скелет машины со стабом serde во временный файл.
/// Перегенерируется на каждый прогон: кейсы всегда против текущей спеки.
fn stub_generated() -> PathBuf {
    let spec = stardust_graph::canonical_spec().expect("machine.kdl парсится");
    stardust_graph::check::assert_valid(&spec);
    let code = stardust_graph::codegen::generate_rust_with_serde_path(&spec, "");
    let path = std::env::temp_dir()
        .join(format!("stardust-stub-generated-{}.rs", std::process::id()));
    std::fs::write(&path, code).expect("стаб generated.rs пишется");
    path
}

/// Скомпилировать кейс как crate-type=lib; вернуть (успех, stderr).
fn try_compile(path: &PathBuf, stub: &PathBuf) -> (bool, String) {
    let output = Command::new(std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string()))
        .arg("--edition=2021")
        .arg("--crate-type=lib")
        .arg(path)
        .arg("-o")
        .arg(std::env::temp_dir().join(format!(
            "stardust-uicase-{}-{}.rlib",
            std::process::id(),
            path.file_stem().expect("имя файла").to_string_lossy()
        )))
        .env("STUB_GENERATED_RS", stub)
        .output()
        .expect("rustc запускается");
    (output.status.success(), String::from_utf8_lossy(&output.stderr).into_owned())
}

#[test]
fn compile_fail_cases() {
    let stub = stub_generated();
    let dir = ui_dir();
    let mut failures = Vec::new();
    let mut found = 0;
    for entry in std::fs::read_dir(&dir).expect("tests/ui читается") {
        let path = entry.expect("entry").path();
        let name = path.file_name().expect("имя").to_string_lossy().into_owned();
        if !name.starts_with("fail-") || !name.ends_with(".rs") {
            continue;
        }
        found += 1;
        let (ok, stderr) = try_compile(&path, &stub);
        eprintln!("case {name}: compiled={ok}");
        if ok {
            failures.push(format!("{name}: скомпилировался, а не должен"));
            continue;
        }
        // Диагностика обязана быть осмысленной (не «cannot find file»).
        let stderr_path = path.with_extension("stderr");
        match std::fs::read_to_string(&stderr_path) {
            Ok(expected) => {
                let needle = expected.trim();
                if !needle.is_empty() && !stderr.contains(needle) {
                    failures.push(format!(
                        "{name}: диагностика не содержит {needle:?}; stderr:\n{stderr}"
                    ));
                }
            }
            Err(_) => failures.push(format!("{name}: нет файла .stderr с ожидаемой диагностикой")),
        }
    }
    assert!(found >= 4, "ожидались хотя бы 4 fail-кейса, найдено {found}");
    assert!(failures.is_empty(), "compile-fail:\n{}", failures.join("\n\n"));
}

#[test]
fn compile_pass_control() {
    let stub = stub_generated();
    let path = ui_dir().join("pass-launch_ok.rs");
    let (ok, stderr) = try_compile(&path, &stub);
    assert!(ok, "позитивный контроль не скомпилировался:\n{stderr}");
}
