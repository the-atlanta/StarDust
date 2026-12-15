//! Апдейтер компонентов: манифесты канала, скачивание в staging,
//! проверка подписи/хэша, переключение версии. Сеть или битый манифест
//! при живом установленном компоненте — не блокер запуска.

use std::io::Read;
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

use stardust_update_sign::{compare_versions, UpdateManifestDto};

use crate::install::{
    component_dir, ensure_component_download_marker, record_component, sha256_matches,
};
use crate::manifest::parse_and_verify;
use crate::progress::{CancelToken, InstallSource, ProgressEvent, ProgressSink};
use crate::{InstallError, Result};

pub const COMPONENTS: [&str; 3] = ["core", "winui", "gpui"];

/// Нужна ли эта версия вместо установленной.
pub fn needs_update(installed: Option<&str>, dto: &UpdateManifestDto) -> bool {
    match installed {
        None => true,
        Some(current) => compare_versions(&dto.version, current) == std::cmp::Ordering::Greater,
    }
}

pub fn manifest_url(base: &str, component: &str) -> String {
    format!("{}/{}.json", base.trim_end_matches('/'), component)
}

pub(crate) fn http_get(url: &str, timeout_secs: u64) -> Result<Vec<u8>> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(timeout_secs))
        .build();
    let response = agent
        .get(url)
        .call()
        .map_err(|e| InstallError::new("installer.network", format!("сеть: {e}")))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut response.into_reader(), &mut bytes)
        .map_err(|e| InstallError::new("installer.network", format!("чтение: {e}")))?;
    Ok(bytes)
}

/// Скачать и проверить манифест компонента. `None` — сеть недоступна
/// (мягкий отказ: вызывающий решает, блокер это или нет).
pub fn fetch_manifest(base: &str, component: &str) -> Result<Option<UpdateManifestDto>> {
    match http_get(&manifest_url(base, component), 10) {
        Ok(bytes) => Ok(Some(parse_and_verify(&bytes)?)),
        Err(err) if err.code == "installer.network" => {
            eprintln!("{component}: канал недоступен ({err}) — пропускаем");
            Ok(None)
        }
        Err(err) => Err(err),
    }
}

fn cancelled_error() -> InstallError {
    InstallError::new("installer.cancelled", "cancelled")
}

fn check_cancelled(cancel: &CancelToken) -> Result<()> {
    if cancel.is_cancelled() {
        Err(cancelled_error())
    } else {
        Ok(())
    }
}

/// Распаковать пакет и зафиксировать версию (общий хвост локальной и
/// удалённой установки). Состояние пишется только после успешной распаковки.
fn install_package_bytes(root: &Path, component: &str, version: &str, package: &[u8]) -> Result<()> {
    let target = component_dir(root, component, version)?;
    let staging = root.join("staging").join(format!("{component}-{version}"));
    let _ = std::fs::remove_dir_all(&staging);
    crate::install::extract_zip(package, &staging)?;
    ensure_component_download_marker(&staging, component)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| InstallError::new("installer.fs", format!("каталог: {e}")))?;
    }
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&staging, &target)
        .map_err(|e| InstallError::new("installer.fs", format!("фиксация версии: {e}")))?;
    record_component(root, component, version)?;
    Ok(())
}

/// Попробовать офлайн-сид: `<dir>/<comp>.json` верифицируется тем же
/// `parse_and_verify` (подпись `UPDATE_PUBLIC_KEY_HEX`), zip сверяется по
/// sha256 манифеста. `Ok(Some(v))` — установлен из сида; `Ok(None)` — сид
/// неприменим/не подошёл, вызывающий идёт прежним удалённым путём; отмена
/// пробрасывается ошибкой сразу.
fn try_embedded_seed(
    root: &Path,
    component: &str,
    installed: Option<&str>,
    sink: &dyn ProgressSink,
    cancel: &CancelToken,
    dir: &Path,
) -> Result<Option<String>> {
    let manifest_path = dir.join(format!("{component}.json"));
    let zip_path = dir.join(format!("{component}.zip"));
    if !manifest_path.is_file() || !zip_path.is_file() {
        return Ok(None);
    }
    let attempt = (|| -> Result<Option<String>> {
        check_cancelled(cancel)?;
        let manifest_bytes = std::fs::read(&manifest_path).map_err(|e| {
            InstallError::new("installer.fs", format!("локальный манифест {component}: {e}"))
        })?;
        let dto = parse_and_verify(&manifest_bytes)?;
        if !needs_update(installed, &dto) {
            return Ok(None);
        }
        let package = std::fs::read(&zip_path).map_err(|e| {
            InstallError::new("installer.fs", format!("локальный пакет {component}: {e}"))
        })?;
        sink.on_event(&ProgressEvent::ComponentStarted {
            name: component.to_string(),
            version: dto.version.clone(),
        });
        sink.on_event(&ProgressEvent::Downloading {
            name: component.to_string(),
            downloaded: package.len() as u64,
            total: package.len() as u64,
        });
        sink.on_event(&ProgressEvent::Verifying { name: component.to_string() });
        check_cancelled(cancel)?;
        if !sha256_matches(&package, &dto.sha256) {
            return Err(InstallError::new(
                "installer.bad_hash",
                format!("{component}: хэш пакета не совпал с манифестом"),
            ));
        }
        install_package_bytes(root, component, &dto.version, &package)?;
        sink.on_event(&ProgressEvent::Installed {
            name: component.to_string(),
            version: dto.version.clone(),
            source: InstallSource::Embedded,
        });
        Ok(Some(dto.version))
    })();
    match attempt {
        Ok(result) => Ok(result),
        Err(err) if err.code == "installer.cancelled" => Err(err),
        Err(err) => {
            eprintln!("{component}: офлайн-копия не подошла ({err}) — пробуем канал");
            Ok(None)
        }
    }
}

/// Обеспечить компонент актуальной версией. Возвращает установленную версию
/// после вызова (`Some`), если есть что запускать; `None` только когда
/// компонента нет и скачать не удалось (тогда вызывающий решает, ошибка это).
#[allow(clippy::too_many_arguments)]
pub fn ensure_component(
    root: &Path,
    base: &str,
    component: &str,
    installed: Option<&str>,
    manifest_override: Option<&str>,
    sink: &dyn ProgressSink,
    cancel: &CancelToken,
    components_dir: Option<&Path>,
) -> Result<Option<String>> {
    check_cancelled(cancel)?;
    if manifest_override.is_none() {
        if let Some(dir) = components_dir {
            if let Some(version) =
                try_embedded_seed(root, component, installed, sink, cancel, dir)?
            {
                return Ok(Some(version));
            }
        }
    }
    let dto = match manifest_override {
        Some(url) => {
            let bytes = http_get(url, 10)?;
            Some(parse_and_verify(&bytes)?)
        }
        None => match fetch_manifest(base, component) {
            Ok(dto) => dto,
            Err(err) => {
                // Канал отдал невалидный манифест: установленная версия уже
                // проверена при установке — запускаем её, а не валим старт.
                if let Some(v) = installed {
                    eprintln!(
                        "{component}: манифест канала не принят ({err}) — запускаем установленную версию {v}"
                    );
                    return Ok(Some(v.to_string()));
                }
                return Err(err);
            }
        },
    };
    let Some(dto) = dto else {
        return Ok(installed.map(str::to_string));
    };
    if !needs_update(installed, &dto) {
        sink.on_event(&ProgressEvent::AlreadyCurrent {
            name: component.to_string(),
            version: dto.version.clone(),
        });
        return Ok(Some(dto.version));
    }
    match download_and_install(root, component, &dto, sink, cancel) {
        Ok(()) => Ok(Some(dto.version)),
        Err(err) => {
            if err.code == "installer.cancelled" {
                return Err(err);
            }
            if installed.is_some() {
                eprintln!("{component}: обновление не удалось ({err}) — остаёмся на установленной версии");
                Ok(installed.map(str::to_string))
            } else {
                Err(err)
            }
        }
    }
}

/// Скачать пакет потоком: `Downloading` кумулятивно по записанным байтам,
/// total — из Content-Length (0, если неизвестен). Отмена прерывает чтение
/// до любой записи состояния.
fn download_package(
    url: &str,
    component: &str,
    sink: &dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<Vec<u8>> {
    check_cancelled(cancel)?;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(120))
        .build();
    let response = agent
        .get(url)
        .call()
        .map_err(|e| InstallError::new("installer.network", format!("сеть: {e}")))?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0);
    let mut reader = response.into_reader();
    let mut package = Vec::new();
    let mut downloaded: u64 = 0;
    let mut buf = [0u8; 64 * 1024];
    loop {
        check_cancelled(cancel)?;
        let n = reader
            .read(&mut buf)
            .map_err(|e| InstallError::new("installer.network", format!("чтение: {e}")))?;
        if n == 0 {
            break;
        }
        downloaded += n as u64;
        package.extend_from_slice(&buf[..n]);
        sink.on_event(&ProgressEvent::Downloading {
            name: component.to_string(),
            downloaded,
            total,
        });
    }
    Ok(package)
}

fn download_and_install(
    root: &Path,
    component: &str,
    dto: &UpdateManifestDto,
    sink: &dyn ProgressSink,
    cancel: &CancelToken,
) -> Result<()> {
    check_cancelled(cancel)?;
    sink.on_event(&ProgressEvent::ComponentStarted {
        name: component.to_string(),
        version: dto.version.clone(),
    });
    let package = download_package(&dto.url, component, sink, cancel)?;
    sink.on_event(&ProgressEvent::Verifying { name: component.to_string() });
    check_cancelled(cancel)?;
    if !sha256_matches(&package, &dto.sha256) {
        return Err(InstallError::new(
            "installer.bad_hash",
            format!("{component}: хэш пакета не совпал с манифестом"),
        ));
    }
    install_package_bytes(root, component, &dto.version, &package)?;
    sink.on_event(&ProgressEvent::Installed {
        name: component.to_string(),
        version: dto.version.clone(),
        source: InstallSource::Remote,
    });
    Ok(())
}

/// Подложить актуальное ядро рядом с WinUI (она ищет exe рядом с собой).
pub fn ensure_core_by_winui(root: &Path, state: &crate::install::InstallState) -> Result<()> {
    let (Some(core_v), Some(winui_v)) = (state.get("core"), state.get("winui")) else {
        return Err(InstallError::new(
            "installer.missing_component",
            "ядро или WinUI не установлены",
        ));
    };
    let src = component_dir(root, "core", core_v)?.join("stardust-core.exe");
    if !src.exists() {
        return Err(InstallError::new(
            "installer.missing_core",
            "stardust-core.exe не найден в установленном ядре",
        ));
    }
    let dst = component_dir(root, "winui", winui_v)?.join("stardust-core.exe");
    let same = std::fs::metadata(&dst).map(|m| m.len()).ok()
        == std::fs::metadata(&src).map(|m| m.len()).ok();
    if !same {
        std::fs::copy(&src, &dst)
            .map_err(|e| InstallError::new("installer.fs", format!("ядро рядом с WinUI: {e}")))?;
    }
    Ok(())
}

/// Поднять ядро для GPUI, если никто не слушает стандартный порт.
pub fn start_core(root: &Path, state: &crate::install::InstallState) -> Result<()> {
    if core_listening() {
        return Ok(());
    }
    let Some(core_v) = state.get("core") else {
        return Err(InstallError::new(
            "installer.missing_component",
            "ядро не установлено",
        ));
    };
    let exe = component_dir(root, "core", core_v)?.join("stardust-core.exe");
    if !exe.exists() {
        return Err(InstallError::new(
            "installer.missing_core",
            "stardust-core.exe не найден",
        ));
    }
    std::process::Command::new(&exe)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| InstallError::new("installer.core_start", format!("ядро: {e}")))?;
    for _ in 0..30 {
        if core_listening() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(InstallError::new(
        "installer.core_start_failed",
        "ядро не поднялось за 15 секунд",
    ))
}

/// Слушает ли ядро на стандартном порту.
pub fn core_listening() -> bool {
    TcpStream::connect_timeout(
        &"127.0.0.1:47627".parse().expect("статичный адрес"),
        Duration::from_millis(300),
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dto(version: &str) -> UpdateManifestDto {
        UpdateManifestDto {
            version: version.to_string(),
            channel: "stable".to_string(),
            url: "https://star.mitsuki.cc/x.zip".to_string(),
            sha256: "abc".to_string(),
            signature_hex: String::new(),
            min_protocol: "1".to_string(),
            rollout_percent: 100,
            mandatory: false,
        }
    }

    #[test]
    fn needs_update_only_for_newer() {
        assert!(needs_update(None, &dto("0.1.0")));
        assert!(needs_update(Some("0.1.0"), &dto("0.2.0")));
        assert!(!needs_update(Some("0.2.0"), &dto("0.2.0")));
        assert!(!needs_update(Some("0.3.0"), &dto("0.2.0")));
    }

    #[test]
    fn manifest_url_joins_base() {
        assert_eq!(
            manifest_url("https://star.mitsuki.cc/launcher/stable/", "core"),
            "https://star.mitsuki.cc/launcher/stable/core.json"
        );
    }

    // --- Офлайн-сид (STARDUST_COMPONENTS_DIR) ---

    use crate::install::{component_dir, sha256_hex};
    use crate::progress::{
        CancelToken, InstallSource, ProgressEvent, ProgressSink,
    };
    use ed25519_dalek::{Signer, SigningKey};
    use std::io::Write as _;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    struct RecordingSink {
        events: Mutex<Vec<ProgressEvent>>,
    }

    impl RecordingSink {
        fn new() -> Self {
            Self { events: Mutex::new(Vec::new()) }
        }
        fn events(&self) -> Vec<ProgressEvent> {
            self.events.lock().unwrap().clone()
        }
    }

    impl ProgressSink for RecordingSink {
        fn on_event(&self, e: &ProgressEvent) {
            self.events.lock().unwrap().push(e.clone());
        }
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir()
            .join(format!("stardust-seed-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn make_zip(exe: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            zip.start_file(exe, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(b"fake-exe").unwrap();
            zip.finish().unwrap();
        }
        buf
    }

    fn signed_manifest(version: &str, sha256: &str, url: &str) -> Vec<u8> {
        let mut dto = UpdateManifestDto {
            version: version.to_string(),
            channel: "stable".to_string(),
            url: url.to_string(),
            sha256: sha256.to_string(),
            signature_hex: String::new(),
            min_protocol: "1".to_string(),
            rollout_percent: 100,
            mandatory: false,
        };
        let key = SigningKey::from_bytes(&[7; 32]);
        let sig = key.sign(stardust_update_sign::canonical_string(&dto).as_bytes());
        dto.signature_hex = sig.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        serde_json::to_vec(&dto).unwrap()
    }

    fn write_seed(
        dir: &Path,
        component: &str,
        version: &str,
        zip_bytes: &[u8],
        manifest_sha: Option<&str>,
    ) {
        std::fs::create_dir_all(dir).unwrap();
        let sha = manifest_sha.map(str::to_string).unwrap_or_else(|| sha256_hex(zip_bytes));
        let manifest = signed_manifest(version, &sha, "http://127.0.0.1:1/x.zip");
        std::fs::write(dir.join(format!("{component}.json")), manifest).unwrap();
        std::fs::write(dir.join(format!("{component}.zip")), zip_bytes).unwrap();
    }

    /// Одноразовый HTTP-сервер манифеста: возвращает (base_url, хиты).
    fn serve_manifest_once(body: Vec<u8>) -> (String, Arc<AtomicUsize>) {
        use std::io::Read as _;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits2 = hits.clone();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                hits2.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        (format!("http://127.0.0.1:{port}"), hits)
    }

    #[test]
    fn offline_seed_installs_embedded_without_channel() {
        let root = temp_dir("root-ok");
        let seed = temp_dir("seed-ok");
        let zip_bytes = make_zip("stardust-core.exe");
        write_seed(&seed, "core", "0.2.0", &zip_bytes, None);
        let sink = RecordingSink::new();
        let cancel = CancelToken::new();
        let got = ensure_component(
            &root,
            "http://127.0.0.1:1",
            "core",
            None,
            None,
            &sink,
            &cancel,
            Some(&seed),
        )
        .expect("офлайн-сид должен устанавливаться без канала");
        assert_eq!(got.as_deref(), Some("0.2.0"));
        let events = sink.events();
        assert!(
            events.iter().any(|e| matches!(
                e,
                ProgressEvent::Installed { name, version, source }
                    if name == "core" && version == "0.2.0" && *source == InstallSource::Embedded
            )),
            "ожидался Installed source=embedded, события: {events:?}"
        );
        assert!(
            events.iter().any(|e| matches!(
                e,
                ProgressEvent::ComponentStarted { name, version }
                    if name == "core" && version == "0.2.0"
            )),
            "ComponentStarted обязан нести версию для CLI-строки: {events:?}"
        );
        assert!(
            component_dir(&root, "core", "0.2.0")
                .unwrap()
                .join("stardust-core.exe")
                .exists()
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&seed);
    }

    #[test]
    fn offline_seed_bad_sha_falls_back_to_remote_attempt() {
        let root = temp_dir("root-badsha");
        let seed = temp_dir("seed-badsha");
        let zip_bytes = make_zip("stardust-core.exe");
        // Подпись валидна для битого sha: сид отклоняется именно по хэшу zip.
        let bogus_sha = "00".repeat(32);
        write_seed(&seed, "core", "0.2.0", &zip_bytes, Some(&bogus_sha));
        // Удалённый канал: манифест отдаёт локальный сервер, zip — мёртвый адрес.
        let remote_manifest =
            signed_manifest("0.3.0", &sha256_hex(b"remote"), "http://127.0.0.1:1/core.zip");
        let (base, hits) = serve_manifest_once(remote_manifest);
        let sink = RecordingSink::new();
        let cancel = CancelToken::new();
        let err = ensure_component(
            &root,
            &base,
            "core",
            None,
            None,
            &sink,
            &cancel,
            Some(&seed),
        )
        .expect_err("ни сид, ни удалёнка не должны пройти");
        assert_eq!(hits.load(Ordering::SeqCst), 1, "должен был быть запрос манифеста канала");
        assert_eq!(err.code, "installer.network", "ошибка попытки remote: {err}");
        assert!(!err.message.contains("хэш"), "ошибка не про локальный файл: {err}");
        let events = sink.events();
        assert!(
            !events.iter().any(|e| matches!(
                e,
                ProgressEvent::Installed { source: InstallSource::Embedded, .. }
            )),
            "локальный сид не должен устанавливаться: {events:?}"
        );
        assert!(
            !component_dir(&root, "core", "0.2.0")
                .unwrap()
                .join("stardust-core.exe")
                .exists()
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&seed);
    }

    #[test]
    fn bad_signature_manifest_falls_back_to_installed() {
        let root = temp_dir("root-badsig");
        let mut dto = UpdateManifestDto {
            version: "0.3.0".to_string(),
            channel: "stable".to_string(),
            url: "http://127.0.0.1:1/core.zip".to_string(),
            sha256: "00".repeat(32),
            signature_hex: String::new(),
            min_protocol: "1".to_string(),
            rollout_percent: 100,
            mandatory: false,
        };
        let key = SigningKey::from_bytes(&[9; 32]);
        let sig = key.sign(stardust_update_sign::canonical_string(&dto).as_bytes());
        dto.signature_hex = sig.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        let (base, hits) = serve_manifest_once(serde_json::to_vec(&dto).unwrap());
        let sink = RecordingSink::new();
        let cancel = CancelToken::new();
        let got = ensure_component(
            &root,
            &base,
            "core",
            Some("0.1.0"),
            None,
            &sink,
            &cancel,
            None,
        )
        .expect("установленная версия должна запускаться при битом манифесте канала");
        assert_eq!(got.as_deref(), Some("0.1.0"));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert!(
            !sink
                .events()
                .iter()
                .any(|e| matches!(e, ProgressEvent::Installed { .. })),
            "ничего не должно устанавливаться: {:?}",
            sink.events()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn bad_signature_manifest_without_installed_errors() {
        let root = temp_dir("root-badsig-ni");
        let mut dto = UpdateManifestDto {
            version: "0.3.0".to_string(),
            channel: "stable".to_string(),
            url: "http://127.0.0.1:1/core.zip".to_string(),
            sha256: "00".repeat(32),
            signature_hex: String::new(),
            min_protocol: "1".to_string(),
            rollout_percent: 100,
            mandatory: false,
        };
        let key = SigningKey::from_bytes(&[9; 32]);
        let sig = key.sign(stardust_update_sign::canonical_string(&dto).as_bytes());
        dto.signature_hex = sig.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        let (base, _hits) = serve_manifest_once(serde_json::to_vec(&dto).unwrap());
        let sink = RecordingSink::new();
        let cancel = CancelToken::new();
        let err = ensure_component(&root, &base, "core", None, None, &sink, &cancel, None)
            .expect_err("без установленной версии битый манифест — ошибка");
        assert_eq!(err.code, "installer.bad_signature", "{err}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn remote_download_emits_cumulative_downloading_with_total() {
        use std::io::Read as _;
        let root = temp_dir("root-remote");
        let zip_bytes = make_zip("stardust-core.exe");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let manifest = signed_manifest(
            "0.4.0",
            &sha256_hex(&zip_bytes),
            &format!("{base}/core.zip"),
        );
        let zip_for_server = zip_bytes.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0u8; 8192];
                let _ = stream.read(&mut buf);
                let request = String::from_utf8_lossy(&buf);
                let body: &[u8] = if request.contains("/core.zip") {
                    &zip_for_server
                } else {
                    &manifest
                };
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                if stream.write_all(head.as_bytes()).is_err() {
                    break;
                }
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });
        let sink = RecordingSink::new();
        let cancel = CancelToken::new();
        let got = ensure_component(&root, &base, "core", None, None, &sink, &cancel, None)
            .expect("удалённая установка");
        assert_eq!(got.as_deref(), Some("0.4.0"));
        let events = sink.events();
        assert!(
            matches!(
                events.first(),
                Some(ProgressEvent::ComponentStarted { name, version })
                    if name == "core" && version == "0.4.0"
            ),
            "первое событие — ComponentStarted с версией: {events:?}"
        );
        let downloads: Vec<(u64, u64)> = events
            .iter()
            .filter_map(|e| match e {
                ProgressEvent::Downloading { downloaded, total, .. } => {
                    Some((*downloaded, *total))
                }
                _ => None,
            })
            .collect();
        assert!(!downloads.is_empty(), "нет событий Downloading: {events:?}");
        assert!(
            downloads.iter().all(|(downloaded, total)| *total == zip_bytes.len() as u64
                && *downloaded <= *total),
            "total из Content-Length: {downloads:?}"
        );
        assert!(
            downloads.windows(2).all(|w| w[1].0 >= w[0].0),
            "downloaded кумулятивен: {downloads:?}"
        );
        assert_eq!(downloads.last().unwrap().0, zip_bytes.len() as u64);
        assert!(
            events.iter().any(|e| matches!(
                e,
                ProgressEvent::Installed { name, version, source }
                    if name == "core" && version == "0.4.0" && *source == InstallSource::Remote
            )),
            "Installed source=remote: {events:?}"
        );
        assert!(
            component_dir(&root, "core", "0.4.0")
                .unwrap()
                .join("stardust-core.exe")
                .exists()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn already_current_emits_event_with_version() {
        let root = temp_dir("root-current");
        // Канал отдаёт ту же версию, что установлена: событие AlreadyCurrent
        // с именем и версией (CliSink печатает им прежнюю строку CLI).
        let manifest =
            signed_manifest("0.2.0", &sha256_hex(b"unused"), "http://127.0.0.1:1/core.zip");
        let (base, hits) = serve_manifest_once(manifest);
        let sink = RecordingSink::new();
        let cancel = CancelToken::new();
        let got = ensure_component(
            &root,
            &base,
            "core",
            Some("0.2.0"),
            None,
            &sink,
            &cancel,
            None,
        )
        .expect("актуальная версия — не ошибка");
        assert_eq!(got.as_deref(), Some("0.2.0"));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        let events = sink.events();
        assert!(
            events.iter().any(|e| matches!(
                e,
                ProgressEvent::AlreadyCurrent { name, version }
                    if name == "core" && version == "0.2.0"
            )),
            "ожидался AlreadyCurrent с версией: {events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, ProgressEvent::Installed { .. })),
            "установка при актуальной версии не нужна: {events:?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
