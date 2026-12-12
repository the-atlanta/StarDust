//! Блок «Для разработчиков»: сведения о сборке одним текстом и Copy.

use super::*;
use super::ui;

impl HomeView {
    pub(crate) fn developer_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Моноширный блок метаданных одним текстом + Copy в буфер.
        let loader = crate::profile::loader_label(&self.profile.loader_kind);
        let mods = match self.profile.total_mods {
            Some(total) => format!("{total} (enabled {})", self.profile.enabled_mods),
            None => "—".to_string(),
        };
        let cache_dir_path = crate::skin::cache_dir();
        let cache_dir = cache_dir_path.display().to_string();
        let data_dir = cache_dir_path
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_else(|| cache_dir.clone());
        let os_arch = format!(
            "{} ({})",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let operation = if self.state.sync.is_some() {
            "sync"
        } else if self.state.game.state.is_empty() {
            "—"
        } else {
            &self.state.game.state
        };
        let core_address = crate::core_link::core_address();
        let net_state = match &self.state.link {
            crate::core_link::LinkStatus::Up => "connected",
            crate::core_link::LinkStatus::Connecting => "connecting",
            crate::core_link::LinkStatus::Down(_) => "unavailable",
        };
        let dev_text = crate::env_gate::developer_info_text(
            &crate::env_gate::DeveloperInfoInput {
                is_debug: cfg!(debug_assertions),
                version: env!("CARGO_PKG_VERSION"),
                git_hash: env!("STARDUST_BUILD_GIT_HASH"),
                core_version: &self.state.version,
                core_protocol: &self.state.protocol,
                core_address: &core_address,
                net_state,
                authenticated: self.profile.authenticated,
                build_channel: self.state.manifest.as_ref().map(|m| m.channel.as_str()).unwrap_or(""),
                username: &self.profile.username,
                data_dir: &data_dir,
                operation,
                skin_model: self.model.label(),
                skin_cache_dir: &cache_dir,
                build_caption: &self.profile.build_caption,
                minecraft: &self.profile.minecraft,
                loader: &loader,
                mods: &mods,
                os_arch: &os_arch,
                skin_backend: match self.viewer.backend {
                    crate::skin_backend::Backend::Optimized => "Optimized",
                    crate::skin_backend::Backend::Reference => "Reference",
                },
                animations: if self.animations_on { "on" } else { "off" },
                cape: if self.cape.is_some() { "loaded" } else { "none" },
                dep_gpui: env!("STARDUST_DEP_GPUI"),
                dep_image: env!("STARDUST_DEP_IMAGE"),
                dep_serde_json: env!("STARDUST_DEP_SERDE_JSON"),
                dep_regex: env!("STARDUST_DEP_REGEX"),
                dep_libc: env!("STARDUST_DEP_LIBC"),
            },
        );
        let copy = dev_text.clone();
        ui::panel()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::heading("Для разработчиков"))
                    .child(ui::button("copy-developer-info", "Copy", false).h(px(30.)).on_click(cx.listener(
                        move |_, _, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone())),
                    ))),
            )
            .child(ui::caption(dev_text).font_family(crate::platform::MONO))
    }
}
