//! Гейт тест/харнесс env: подмена данных (скин, профиль, модель, тайминги
//! съёмок) работает только в debug-сборках. В release env игнорируются
//! полностью — там данные могут прийти только из ядра.
//! Платформенные `HOME`/`XDG_DATA_HOME` сюда не входят и не гейтятся.

pub(crate) fn var(key: &str) -> Option<String> {
    if cfg!(debug_assertions) {
        std::env::var(key).ok()
    } else {
        None
    }
}

pub(crate) fn var_os(key: &str) -> Option<std::ffi::OsString> {
    if cfg!(debug_assertions) {
        std::env::var_os(key)
    } else {
        None
    }
}

/// Видимость строки версии сборки: debug - всегда; release - только при
/// env `STARDUST_SHOW_VERSION` ∈ {`1`, `true`} (регистр не важен).
/// Это единственное env-чтение, разрешённое в release: флаг явный.
pub(crate) fn show_version(is_debug: bool, env_value: Option<&str>) -> bool {
    if is_debug {
        return true;
    }
    matches!(
        env_value.map(|value| value.trim().to_ascii_lowercase()).as_deref(),
        Some("1") | Some("true")
    )
}

pub(crate) fn version_visible_now() -> bool {
    // На кадрах для сравнения строки версии быть не должно: у оригинала её нет.
    if var("STARDUST_GPUI_FIXTURE").is_some() {
        return false;
    }
    show_version(
        cfg!(debug_assertions),
        std::env::var("STARDUST_SHOW_VERSION").ok().as_deref(),
    )
}

/// Формат строки версии: `v{version} · {hash}` (+ ` debug` в debug-сборках).
pub(crate) fn build_version_label_with(
    is_debug: bool,
    version: &str,
    git_hash: &str,
) -> String {
    if is_debug {
        format!("v{version} · {git_hash} debug")
    } else {
        format!("v{version} · {git_hash}")
    }
}

/// Секция «Для разработчиков» в настройках видна только при включённом
/// Developer mode. Тоггл сам по себе не меняет данные - только видимость.
pub(crate) fn developer_details_visible(developer_mode: bool) -> bool {
    developer_mode
}

/// Сохраняемое состояние Developer mode: `{"developerMode":true}`.
pub(crate) fn parse_developer_mode(json: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(json)
        .ok()
        .and_then(|value| {
            value
                .get("developerMode")
                .and_then(|mode| mode.as_bool())
        })
        .unwrap_or(false)
}

pub(crate) fn developer_mode_config_json(enabled: bool) -> String {
    format!("{{\"developerMode\":{enabled}}}")
}

/// Вход для текста «Для разработчиков»: общие ключи - по схеме макос-клиента
/// (`SettingsDeveloperInfo.swift`, порядок и имена), GPUI-специфичные - после.
/// Правило (зафиксировано в handoff): объём дебаг-инфы можно только
/// увеличивать - новые ключи в конец, существующие не удалять/не переименовывать.
pub(crate) struct DeveloperInfoInput<'a> {
    pub is_debug: bool,
    pub version: &'a str,
    pub git_hash: &'a str,
    pub core_version: &'a str,
    pub core_protocol: &'a str,
    pub core_address: &'a str,
    pub net_state: &'a str,
    pub authenticated: bool,
    pub build_channel: &'a str,
    pub username: &'a str,
    pub data_dir: &'a str,
    pub skin_model: &'a str,
    pub skin_cache_dir: &'a str,
    pub build_caption: &'a str,
    pub minecraft: &'a str,
    pub loader: &'a str,
    pub mods: &'a str,
    pub os_arch: &'a str,
    pub skin_backend: &'a str,
    pub animations: &'a str,
    pub cape: &'a str,
    pub operation: &'a str,
    pub dep_gpui: &'a str,
    pub dep_image: &'a str,
    pub dep_serde_json: &'a str,
    pub dep_regex: &'a str,
    pub dep_libc: &'a str,
}

/// Моноширный блок метаданных: строки `ключ: значение`, ключи выровнены
/// пробелами как у мака. Неизвестное значение - «—».
pub(crate) fn developer_info_text(input: &DeveloperInfoInput<'_>) -> String {
    let known = |value: &str| if value.is_empty() { "—".to_string() } else { value.to_string() };
    let rows: Vec<(&str, String)> = vec![
        ("app.version", format!("{} ({})", input.version, input.git_hash)),
        ("app.channel", if input.is_debug { "debug".into() } else { "release".into() }),
        ("os", input.os_arch.to_string()),
        ("core.version", known(input.core_version)),
        ("core.protocol", known(input.core_protocol)),
        ("core.demo_mode", "false".into()),
        ("core.change_id", "—".into()),
        ("net.core_address", input.core_address.to_string()),
        ("net.state", input.net_state.to_string()),
        ("net.ping_ms", "—".into()),
        ("session.username", input.username.to_string()),
        ("session.authenticated", input.authenticated.to_string()),
        ("build.name", input.build_caption.to_string()),
        ("build.loader", input.loader.to_string()),
        ("build.minecraft", input.minecraft.to_string()),
        ("build.channel", known(input.build_channel)),
        ("build.mods", input.mods.to_string()),
        ("data_dir.app", input.data_dir.to_string()),
        ("data_dir.core", "—".into()),
        ("data", "real".into()),
        ("libs.gpui", input.dep_gpui.to_string()),
        ("libs.image", input.dep_image.to_string()),
        ("libs.serde_json", input.dep_serde_json.to_string()),
        ("libs.regex", input.dep_regex.to_string()),
        ("libs.libc", input.dep_libc.to_string()),
        ("operation", input.operation.to_string()),
        ("developer.mode", "on".into()),
        // GPUI-специфичное (после общих ключей):
        ("skin_model", input.skin_model.to_string()),
        ("skin_backend", input.skin_backend.to_string()),
        ("animations", input.animations.to_string()),
        ("cape", input.cape.to_string()),
        ("skin_cache", input.skin_cache_dir.to_string()),
    ];
    let key_width = rows.iter().map(|(key, _)| key.len()).max().unwrap_or(0);
    rows.iter()
        .map(|(key, value)| format!("{key:<key_width$}: {value}"))
        .collect::<Vec<_>>()
        .join("
")
}

pub(crate) fn build_version_label() -> String {
    build_version_label_with(
        cfg!(debug_assertions),
        env!("CARGO_PKG_VERSION"),
        env!("STARDUST_BUILD_GIT_HASH"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_visibility_and_label_matrix() {
        // Debug: всегда видна, env не важен.
        for value in [None, Some(""), Some("0"), Some("false"), Some("1")] {
            assert!(show_version(true, value), "debug {:?}", value);
        }
        // Release: только явные 1/true (регистр и пробелы не важны).
        for value in [None, Some(""), Some("0"), Some("false"), Some("yes"), Some("2")] {
            assert!(!show_version(false, value), "release {:?}", value);
        }
        for value in [Some("1"), Some("true"), Some("TRUE"), Some("True"), Some(" 1 ")] {
            assert!(show_version(false, value), "release {:?}", value);
        }
        assert_eq!(
            build_version_label_with(true, "0.1.0", "fd260ba"),
            "v0.1.0 · fd260ba debug"
        );
        assert_eq!(
            build_version_label_with(false, "0.1.0", "fd260ba"),
            "v0.1.0 · fd260ba"
        );
        // Developer mode: секция видна только при включённом тоггле;
        // конфиг roundtrip + битый JSON -> false.
        assert!(!developer_details_visible(false));
        assert!(developer_details_visible(true));
        assert!(parse_developer_mode(&developer_mode_config_json(true)));
        assert!(!parse_developer_mode(&developer_mode_config_json(false)));
        assert!(!parse_developer_mode("{ not json"));
        assert!(!parse_developer_mode("{}"));
        // Моноширный блок: формат `ключ: значение`, ядро честно not connected.
        let text = developer_info_text(&DeveloperInfoInput {
            is_debug: true,
            version: "0.1.0",
            git_hash: "abc1234",
            core_version: "",
            core_protocol: "",
            core_address: "127.0.0.1:47627",
            net_state: "unavailable",
            authenticated: false,
            build_channel: "",
            username: "nikki",
            data_dir: "/tmp/app-data",
            operation: "idle",
            skin_model: "slim",
            skin_cache_dir: "/tmp/skin-cache",
            build_caption: "Minecraft 1.21.1 · NeoForge",
            minecraft: "1.21.1",
            loader: "NeoForge",
            mods: "142 (optional 12/30)",
            os_arch: "macos/aarch64",
            skin_backend: "Optimized",
            animations: "on",
            cape: "none",
            dep_gpui: "0.2.2",
            dep_image: "0.25.10",
            dep_serde_json: "1.0.157",
            dep_regex: "1.13.2",
            dep_libc: "0.2.191",
        });
        assert!(text.starts_with("app.version"), "{text}");
        assert!(text.contains("0.1.0 (abc1234)"), "{text}");
        assert!(text.contains("net.state") && text.contains("unavailable"), "{text}");
        assert!(text.contains("core.change_id"), "{text}");
        assert!(text.contains("data"), "{text}");
        // Общие ключи идут общим блоком в порядке макос-схемы, GPUI-специфичные - после.
        let gp = text.find("skin_model").expect("skin_model");
        let common = text.find("libs.gpui").expect("libs.gpui");
        assert!(common < gp, "{text}");
        assert!(text.ends_with("/tmp/skin-cache"), "{text}");
        assert!(text.lines().all(|line| line.contains(": ")), "{text}");
    }
}
