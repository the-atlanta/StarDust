use std::path::PathBuf;
use std::process::Command;

fn dep_version(lock: &str, name: &str) -> String {
    for block in lock.split("[[package]]") {
        let mut found_name: Option<String> = None;
        let mut found_version: Option<String> = None;
        for line in block.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("name = \"") {
                found_name = Some(rest.trim_end_matches('"').to_string());
            } else if let Some(rest) = line.strip_prefix("version = \"") {
                found_version = Some(rest.trim_end_matches('"').to_string());
            }
        }
        if found_name.as_deref() == Some(name) {
            return found_version.unwrap_or_else(|| "unknown".to_string());
        }
    }
    "unknown".to_string()
}

fn main() {
    let hash = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|hash| hash.trim().to_string())
        .filter(|hash| !hash.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=STARDUST_BUILD_GIT_HASH={hash}");

    // Версии ключевых библиотек из workspace Cargo.lock (для «Для разработчиков»).
    let lock_path = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("../../Cargo.lock");
    let lock = std::fs::read_to_string(&lock_path).unwrap_or_default();
    for name in ["gpui", "image", "serde", "serde_json", "regex", "libc"] {
        let version = dep_version(&lock, name);
        println!(
            "cargo:rustc-env=STARDUST_DEP_{}={version}",
            name.to_ascii_uppercase()
        );
    }
    println!("cargo:rerun-if-changed=../../proto/stardust/core/v1/core.proto");
    tonic_prost_build::configure()
        .build_server(false)
        .compile_protos(
            &["../../proto/stardust/core/v1/core.proto"],
            &["../../proto"],
        )
        .expect("core.proto компилируется protoc");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../Cargo.lock");
}
