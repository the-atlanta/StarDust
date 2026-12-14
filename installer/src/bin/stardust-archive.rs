#![cfg_attr(windows, windows_subsystem = "windows")]
//! Архив-шелл StarDust: монтирует встроенный SDAR-payload, извлекает
//! модули и компоненты в staging по sha256 payload и запускает GUI-модуль.
//! Сам ничего не устанавливает; GUI-подсистема на Windows (без консоли).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use sha2::{Digest, Sha256};
use stardust_fs::Archive;
use stardust_os::{kill_on_close_guard, ChildPipes, ModuleSpec, PlatformServices, RealPlatform};

static PAYLOAD: &[u8] = include_bytes!(env!("STARDUST_PAYLOAD_SDAR"));
const MARKER_FILE: &str = ".ok";

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Режим шелла по argv0: имя файла содержит `setup` — установка, иначе обновление.
fn mode_install_from_argv0(argv0: &str) -> bool {
    let name = Path::new(argv0)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.to_lowercase().contains("setup")
}

/// Короткий ключ бандла из имени staging-каталога (`archive-<short8>`).
fn bundle_short(staging: &Path) -> String {
    let name = staging
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.strip_prefix("archive-")
        .map(str::to_owned)
        .unwrap_or(name)
}

/// Число записей payload для телеметрии. Staging уже смонтирован, поэтому
/// повторное открытие только читает таблицу записей; битый заголовок здесь
/// недостижим, но на всякий случай даём 0, а не падаем.
fn payload_entry_count(payload: &[u8]) -> usize {
    Archive::open(payload)
        .map(|archive| archive.entries().len())
        .unwrap_or(0)
}

/// Сообщение телеметрии шелла: только short8 бандла и число записей payload,
/// без путей (staging-путь содержит имя пользователя).
fn bundle_mounted_message(staging: &Path, entries: usize) -> String {
    format!(
        "bundle mounted sha={} entries={entries}",
        bundle_short(staging)
    )
}

/// Инвокация GUI-модуля из staging: программа, `--mode=...` и env протокола.
/// `STARDUST_CHANNEL_URL` пробрасывается из окружения шелла, если задан.
pub fn build_gui_invocation(staging: &Path, mode_install: bool) -> ModuleSpec {
    let channel_url = std::env::var("STARDUST_CHANNEL_URL")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    build_gui_invocation_with_channel(staging, mode_install, channel_url.as_deref())
}

fn build_gui_invocation_with_channel(
    staging: &Path,
    mode_install: bool,
    channel_url: Option<&str>,
) -> ModuleSpec {
    let gui_program = staging.join("modules").join("stardust-gui.exe");
    let mut env = vec![
        (
            "STARDUST_FS_ROOT".to_string(),
            staging.display().to_string(),
        ),
        ("STARDUST_BUNDLE_SHA".to_string(), bundle_short(staging)),
        (
            "STARDUST_COMPONENTS_DIR".to_string(),
            staging.join("components").display().to_string(),
        ),
        (
            "STARDUST_MIGRATOR_PATH".to_string(),
            staging
                .join("modules")
                .join("stardust-migrate.exe")
                .display()
                .to_string(),
        ),
        (
            "STARDUST_GUI_MODULE".to_string(),
            gui_program.display().to_string(),
        ),
    ];
    if let Some(channel_url) = channel_url {
        env.push(("STARDUST_CHANNEL_URL".to_string(), channel_url.to_string()));
    }
    ModuleSpec {
        program: gui_program,
        args: vec![if mode_install {
            "--mode=install"
        } else {
            "--mode=update"
        }
        .to_string()],
        env,
        cwd: None,
    }
}

fn marker_matches(staging: &Path, full_sha: &str) -> bool {
    staging.is_dir()
        && std::fs::read_to_string(staging.join(MARKER_FILE))
            .map(|text| text.trim() == full_sha)
            .unwrap_or(false)
}

fn remove_path_best_effort(path: &Path) {
    if path.is_dir() {
        let _ = std::fs::remove_dir_all(path);
    } else if path.exists() {
        let _ = std::fs::remove_file(path);
    }
}

/// Прежние `archive-*` каталоги рядом с текущим — удалить best-effort.
fn cleanup_old_staging_dirs(current: &Path) {
    let Some(parent) = current.parent() else {
        return;
    };
    let Some(current_name) = current.file_name() else {
        return;
    };
    let current_name = current_name.to_string_lossy().into_owned();
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != current_name && name.starts_with("archive-") {
            remove_path_best_effort(&entry.path());
        }
    }
}

/// Путь назначения записи внутри staging. Крейт fs пути из имён не строит —
/// строим здесь и отклоняем traversal/абсолютные имена.
fn safe_destination(staging: &Path, entry_name: &str) -> Result<PathBuf, String> {
    let corrupt =
        |reason: &str| format!("Payload повреждён: запись «{entry_name}» отклонена ({reason})");
    if entry_name.starts_with('/') || entry_name.starts_with('\\') || entry_name.contains('\\') {
        return Err(corrupt("абсолютное имя или разделитель '\\'"));
    }
    let mut dest = staging.to_path_buf();
    for part in entry_name.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(corrupt("пустой сегмент или выход за staging"));
        }
        dest.push(part);
    }
    Ok(dest)
}

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::metadata(path) {
        let mut permissions = metadata.permissions();
        permissions.set_mode(permissions.mode() | 0o755);
        let _ = std::fs::set_permissions(path, permissions);
    }
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) {}

fn extract_payload_entries(archive: &Archive, staging: &Path) -> Result<(), String> {
    for entry in archive.entries() {
        if !entry.name.starts_with("modules/") && !entry.name.starts_with("components/") {
            continue;
        }
        let dest = safe_destination(staging, &entry.name)?;
        archive.extract(&entry.name, &dest).map_err(|err| {
            format!(
                "Payload повреждён: запись «{}» не извлечена: {err}",
                entry.name
            )
        })?;
        if entry.name.starts_with("modules/") {
            make_executable(&dest);
        }
    }
    Ok(())
}

/// Текст ошибки создания staging: только `archive-<short8>`, без полных
/// путей (лог шелла прикладывают к баг-репортам, путь содержит имя пользователя).
fn staging_dir_error(short8: &str, err: &std::io::Error) -> String {
    format!("Не удалось создать каталог staging archive-{short8}: {err}")
}

fn marker_write_error(short8: &str, err: &std::io::Error) -> String {
    format!("Не удалось записать маркер .ok каталога archive-{short8}: {err}")
}

/// Ошибка спавна GUI: только имя файла программы, без абсолютного пути.
fn spawn_gui_error(program: &Path, err: &impl std::fmt::Display) -> String {
    let name = program
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "stardust-gui.exe".to_string());
    format!("Не удалось запустить GUI-модуль {name}: {err}")
}

/// Код выхода GUI для шелла: годится только 0..=255, остальное (NTSTATUS
/// краша на Windows приходит отрицательным i32) — failure 1, не успех.
fn exit_code_u8(code: Option<i32>) -> u8 {
    code.filter(|c| (0..=255).contains(c)).unwrap_or(1) as u8
}

/// Staging встроенного payload: каталог по short8 от sha256 байтов payload.
/// Совпадение маркера `.ok` (полный sha256) — reuse без переизвлечения;
/// иначе `modules/*` и `components/*` извлекаются целиком, `.ok` пишется
/// последним, прежние `archive-*` удаляются best-effort. Битый payload —
/// `Err` понятным текстом и без `.ok`.
pub fn staging_for_payload(payload: &[u8], os: &dyn PlatformServices) -> Result<PathBuf, String> {
    let full_sha = sha256_hex(payload);
    let short8 = &full_sha[..8];
    let staging = os.staging_dir(short8);

    if marker_matches(&staging, &full_sha) {
        cleanup_old_staging_dirs(&staging);
        return Ok(staging);
    }

    // Открываем архив до любых записей на диск: битый заголовок не трогает staging.
    let archive = Archive::open(payload)
        .map_err(|err| format!("Встроенный payload повреждён, открыть не удалось: {err}"))?;

    if staging.exists() {
        remove_path_best_effort(&staging);
    }
    std::fs::create_dir_all(&staging).map_err(|err| staging_dir_error(short8, &err))?;

    if let Err(message) = extract_payload_entries(&archive, &staging) {
        remove_path_best_effort(&staging);
        return Err(message);
    }

    // Маркер — строго после успешной распаковки всего.
    if let Err(err) = std::fs::write(staging.join(MARKER_FILE), format!("{full_sha}\n")) {
        remove_path_best_effort(&staging);
        return Err(marker_write_error(short8, &err));
    }

    cleanup_old_staging_dirs(&staging);
    Ok(staging)
}

fn report_shell_error(os: &dyn PlatformServices, message: &str) {
    eprintln!("Ошибка StarDust: {message}");
    // GUI-подсистема: stderr не виден — дополнительно пишем в лог установки.
    let log_dir = os.install_dir().join("logs");
    if std::fs::create_dir_all(&log_dir).is_ok() {
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir.join("archive-shell.log"))
        {
            let _ = writeln!(file, "archive-shell: {message}");
        }
    }
}

fn main() -> ExitCode {
    let code = {
        let _telemetry = stardust_telemetry::init(
            stardust_telemetry::TelemetryConfig::from_env(),
            "archive-shell",
        );
        real_main()
    };
    stardust_telemetry::flush_current(std::time::Duration::from_secs(2));
    code
}

fn real_main() -> ExitCode {
    let os = RealPlatform::new();
    let argv0 = std::env::args().next().unwrap_or_default();
    let mode_install = mode_install_from_argv0(&argv0);

    let staging = match staging_for_payload(PAYLOAD, &os) {
        Ok(staging) => staging,
        Err(message) => {
            report_shell_error(&os, &message);
            return ExitCode::FAILURE;
        }
    };
    // Телеметрия шелла: бандл смонтирован — только short8 и число записей.
    stardust_telemetry::capture_message(
        stardust_telemetry::LogLevel::Info,
        "archive-shell",
        &bundle_mounted_message(&staging, payload_entry_count(PAYLOAD)),
    );

    let spec = build_gui_invocation(&staging, mode_install);
    let pipes = match os.spawn_module(&spec) {
        Ok(pipes) => pipes,
        Err(err) => {
            report_shell_error(&os, &spawn_gui_error(&spec.program, &err));
            return ExitCode::FAILURE;
        }
    };

    // GUI не читает stdin шелла; stdout дренируем фоном, чтобы труба не встала.
    let ChildPipes {
        stdin: _,
        stdout,
        mut child,
    } = pipes;
    let _guard = kill_on_close_guard(&child);
    std::thread::spawn(move || {
        let mut stdout = stdout;
        let mut sink = std::io::sink();
        let _ = std::io::copy(&mut stdout, &mut sink);
    });

    match child.wait() {
        Ok(status) => ExitCode::from(exit_code_u8(status.code())),
        Err(err) => {
            report_shell_error(&os, &format!("GUI-модуль завершился неожиданно: {err}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use stardust_fs::{Archive, ArchiveWriter};
    use stardust_os::PlatformServices;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn sha256_hex(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn temp_home(tag: &str) -> (PathBuf, RealPlatform) {
        let home = std::env::temp_dir().join(format!(
            "stardust-archive-test-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("создать временный HOME");
        let home_value = home.display().to_string();
        let vars: HashMap<String, String> =
            [("HOME".to_string(), home_value)].into_iter().collect();
        (
            home,
            RealPlatform::with_env(move |name| vars.get(name).cloned()),
        )
    }

    fn fixture_payload() -> Vec<u8> {
        let mut writer = ArchiveWriter::new();
        writer.add_bytes("modules/stardust-gui.exe", b"fake-gui");
        writer.add_bytes("modules/stardust-installer.exe", b"fake-installer");
        writer.add_bytes("modules/stardust-migrate.exe", b"fake-migrate");
        writer.add_bytes("components/core.zip", b"fake-core-zip");
        writer.add_bytes("components/core.json", b"{}");
        writer.add_bytes("README", b"ignore-me");
        writer.finish()
    }

    fn env_value<'a>(spec: &'a ModuleSpec, key: &str) -> Option<&'a str> {
        spec.env
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn build_gui_invocation_install_mode_paths_args_env() {
        let staging = PathBuf::from("/install")
            .join(".bundle")
            .join("archive-ab12cd34");

        let spec = build_gui_invocation_with_channel(&staging, true, None);

        assert_eq!(
            spec.program,
            staging.join("modules").join("stardust-gui.exe")
        );
        assert_eq!(spec.args, vec!["--mode=install".to_string()]);
        assert_eq!(
            env_value(&spec, "STARDUST_FS_ROOT"),
            Some(staging.display().to_string().as_str())
        );
        assert_eq!(env_value(&spec, "STARDUST_BUNDLE_SHA"), Some("ab12cd34"));
        assert_eq!(
            env_value(&spec, "STARDUST_COMPONENTS_DIR"),
            Some(staging.join("components").display().to_string().as_str())
        );
        assert_eq!(
            env_value(&spec, "STARDUST_MIGRATOR_PATH"),
            Some(
                staging
                    .join("modules")
                    .join("stardust-migrate.exe")
                    .display()
                    .to_string()
                    .as_str()
            )
        );
        assert_eq!(
            env_value(&spec, "STARDUST_GUI_MODULE"),
            Some(
                staging
                    .join("modules")
                    .join("stardust-gui.exe")
                    .display()
                    .to_string()
                    .as_str()
            )
        );
        assert_eq!(env_value(&spec, "STARDUST_CHANNEL_URL"), None);
        assert_eq!(spec.cwd, None);
    }

    #[test]
    fn build_gui_invocation_update_mode_and_channel_forwarding() {
        let staging = PathBuf::from("/install")
            .join(".bundle")
            .join("archive-ab12cd34");

        let spec = build_gui_invocation_with_channel(
            &staging,
            false,
            Some("https://example.invalid/stable"),
        );
        assert_eq!(spec.args, vec!["--mode=update".to_string()]);
        assert_eq!(
            env_value(&spec, "STARDUST_CHANNEL_URL"),
            Some("https://example.invalid/stable")
        );

        // Публичная обёртка: те же программа/args/env (канал зависит от окружения процесса).
        let pub_spec = build_gui_invocation(&staging, false);
        assert_eq!(pub_spec.program, spec.program);
        assert_eq!(pub_spec.args, spec.args);
        assert_eq!(
            env_value(&pub_spec, "STARDUST_BUNDLE_SHA"),
            Some("ab12cd34")
        );
    }

    #[test]
    fn mode_install_from_argv0_setup_only() {
        assert!(mode_install_from_argv0("StarDust-Setup.exe"));
        assert!(mode_install_from_argv0("/tmp/StarDust-Setup"));
        assert!(!mode_install_from_argv0("/tmp/stardust-archive"));
        assert!(!mode_install_from_argv0(""));
    }

    #[test]
    fn staging_extracts_modules_and_components_then_reuses_marker() {
        let (home, os) = temp_home("reuse");
        let payload = fixture_payload();
        let full_sha = sha256_hex(&payload);
        let short8 = &full_sha[..8];

        let staging = staging_for_payload(&payload, &os).expect("первая распаковка");
        assert_eq!(staging, os.staging_dir(short8));
        assert_eq!(
            std::fs::read(staging.join("modules/stardust-gui.exe")).expect("gui"),
            b"fake-gui"
        );
        assert_eq!(
            std::fs::read(staging.join("components/core.zip")).expect("core.zip"),
            b"fake-core-zip"
        );
        assert!(
            !staging.join("README").exists(),
            "записи вне modules/ и components/ не извлекаются"
        );
        let marker = staging.join(".ok");
        assert_eq!(
            std::fs::read_to_string(&marker).expect(".ok").trim(),
            full_sha,
            "в .ok — полный sha256 payload"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(staging.join("modules/stardust-gui.exe"))
                .expect("metadata gui")
                .permissions()
                .mode();
            assert_ne!(mode & 0o111, 0, "модули на unix исполняемы: {mode:o}");
        }

        // Повторный вызов: reuse — маркер не переписывается, файлы не трогаются.
        let marker_mtime = std::fs::metadata(&marker)
            .expect("mtime .ok")
            .modified()
            .expect("mtime");
        std::fs::write(staging.join("modules/stardust-gui.exe"), b"modified").expect("sentinel");
        let again = staging_for_payload(&payload, &os).expect("reuse");
        assert_eq!(again, staging);
        assert_eq!(
            std::fs::metadata(&marker)
                .expect("mtime .ok")
                .modified()
                .expect("mtime"),
            marker_mtime,
            "mtime маркера при reuse неизменен"
        );
        assert_eq!(
            std::fs::read(staging.join("modules/stardust-gui.exe")).expect("gui"),
            b"modified",
            "reuse не переизвлекает файлы"
        );

        // Маркер не совпадает — распаковка повторяется целиком.
        std::fs::write(&marker, "deadbeef").expect("испортить маркер");
        let third = staging_for_payload(&payload, &os).expect("повторная распаковка");
        assert_eq!(third, staging);
        assert_eq!(
            std::fs::read(staging.join("modules/stardust-gui.exe")).expect("gui"),
            b"fake-gui"
        );
        assert_eq!(
            std::fs::read_to_string(&marker).expect(".ok").trim(),
            full_sha
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn staging_corrupt_module_body_is_err_without_ok_marker() {
        let (home, os) = temp_home("corrupt-body");
        let mut writer = ArchiveWriter::new();
        let content: Vec<u8> = (0..4096u32).map(|i| (i % 251) as u8).collect();
        writer.add_bytes("modules/stardust-gui.exe", &content);
        writer.add_bytes("components/core.zip", b"fake-core-zip");
        let mut payload = writer.finish();

        let probe = Archive::open(&payload).expect("открыть фикстуру");
        let entry = probe
            .entries()
            .iter()
            .find(|e| e.name == "modules/stardust-gui.exe")
            .expect("запись gui")
            .clone();
        let flip_at = entry.offset as usize + entry.comp_size as usize / 2;
        payload[flip_at] ^= 0xFF;

        let expected_staging = os.staging_dir(&sha256_hex(&payload)[..8]);
        let err =
            staging_for_payload(&payload, &os).expect_err("битое тело модуля обязано дать Err");
        assert!(!err.is_empty(), "понятный текст ошибки");
        assert!(
            !expected_staging.join(".ok").exists(),
            ".ok при битом payload не пишется"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn staging_bad_header_is_err_without_staging_dir() {
        let (home, os) = temp_home("bad-header");
        let payload = b"not an sdar payload at all";
        let expected_staging = os.staging_dir(&sha256_hex(payload)[..8]);
        let err = staging_for_payload(payload, &os).expect_err("open обязан отказать");
        assert!(err.contains("payload"), "{err}");
        assert!(
            !expected_staging.exists(),
            "каталог staging не создаётся при open Err"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn staging_removes_old_archive_dirs_best_effort() {
        let (home, os) = temp_home("cleanup");
        let bundle = os.install_dir().join(".bundle");
        let old = bundle.join("archive-oldold12");
        std::fs::create_dir_all(&old).expect("старый staging");
        std::fs::write(old.join("junk.txt"), b"junk").expect("junk");
        std::fs::write(bundle.join("keepme.txt"), b"keep").expect("keepme");

        let staging = staging_for_payload(&fixture_payload(), &os).expect("распаковка");
        assert!(staging.exists());
        assert!(!old.exists(), "прежний archive-* каталог удалён");
        assert!(
            bundle.join("keepme.txt").exists(),
            "прочее в .bundle не тронуто"
        );
        assert!(staging.join(".ok").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn staging_rejects_traversal_entry_names() {
        let (home, os) = temp_home("traversal");
        let mut writer = ArchiveWriter::new();
        writer.add_bytes("modules/../evil.txt", b"evil");
        let payload = writer.finish();

        let err = staging_for_payload(&payload, &os).expect_err("traversal отклоняется");
        assert!(!err.is_empty());
        let bundle = os.install_dir().join(".bundle");
        assert!(
            !bundle.join("evil.txt").exists(),
            "файл не записан вне staging"
        );
        assert!(!bundle.join("archive-__never__").exists());
        let staging = os.staging_dir(&sha256_hex(&payload)[..8]);
        assert!(!staging.join(".ok").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn shell_error_messages_contain_no_absolute_paths() {
        // Ошибки/лог шелла идут в баг-репорты: только archive-<short8> и имя
        // файла программы, никаких абсолютных путей с именем пользователя.
        let err = std::io::Error::from_raw_os_error(13);

        let create = staging_dir_error("ab12cd34", &err);
        assert!(create.contains("archive-ab12cd34"), "{create}");
        assert!(!create.contains('/'), "{create}");
        assert!(!create.contains('\\'), "{create}");
        assert!(!create.contains("secretuser"), "{create}");

        let marker = marker_write_error("ab12cd34", &err);
        assert!(marker.contains("archive-ab12cd34"), "{marker}");
        assert!(!marker.contains('/'), "{marker}");
        assert!(!marker.contains('\\'), "{marker}");
        assert!(!marker.contains("secretuser"), "{marker}");

        let program =
            Path::new("/home/secretuser/.bundle/archive-ab12cd34/modules/stardust-gui.exe");
        let spawn = spawn_gui_error(program, &err);
        assert!(spawn.contains("stardust-gui.exe"), "{spawn}");
        assert!(!spawn.contains("secretuser"), "{spawn}");
        assert!(!spawn.contains("archive-ab12cd34"), "{spawn}");
        assert!(!spawn.contains('/'), "{spawn}");
        assert!(!spawn.contains('\\'), "{spawn}");
    }

    #[test]
    fn exit_code_u8_maps_only_0_to_255() {
        assert_eq!(exit_code_u8(Some(0)), 0);
        assert_eq!(exit_code_u8(Some(5)), 5);
        assert_eq!(exit_code_u8(Some(255)), 255);
        assert_eq!(exit_code_u8(Some(256)), 1);
        assert_eq!(exit_code_u8(Some(-1)), 1);
        // 0xC0000005 (access violation) как i32: краш GUI — не успех.
        assert_eq!(exit_code_u8(Some(-1073741819)), 1);
        assert_eq!(exit_code_u8(None), 1);
    }

    #[test]
    fn bundle_mounted_message_exact_short_sha_and_no_paths() {
        // Step 1 (Task 7): сообщение шелла — только short8 и число записей,
        // без путей с именем пользователя (`secretuser` в staging-пути).
        let staging = PathBuf::from("/home/secretuser/.bundle").join("archive-ab12cd34");

        let message = bundle_mounted_message(&staging, 7);

        assert_eq!(message, "bundle mounted sha=ab12cd34 entries=7");
        assert!(!message.contains('/'), "{message}");
        assert!(!message.contains('\\'), "{message}");
        assert!(!message.contains("secretuser"), "{message}");

        let sha = message
            .split("sha=")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .expect("sha в сообщении");
        assert_eq!(sha.len(), 8, "sha — ровно short8: {message}");
        assert!(sha.chars().all(|c| c.is_ascii_hexdigit()), "{message}");
    }

    #[test]
    fn payload_entry_count_counts_archive_entries() {
        // fixture_payload: gui, installer, migrate, core.zip, core.json, README.
        assert_eq!(payload_entry_count(&fixture_payload()), 6);
        assert_eq!(payload_entry_count(b"not an archive"), 0);
    }
}
