use super::*;

/// Кадр покоя: показывается до первой анимации.
pub(crate) fn first_frame(
    texture: &SkinTexture,
    model: SkinModel,
    cape: Option<&skin::CapeTexture>,
) -> Arc<RenderImage> {
    let pose = skin::animation_pose(skin::AnimationKind::Show, 0., skin_backend::BASE_YAW);
    let skeleton = crate::mc_bb::HeroSequence::new(
        crate::mc_model::ModelVariant::from_skin_model(model),
        1,
    )
    .controller
    .skeleton
    .clone();
    skin_backend::render_frame(texture, model, &skeleton, pose, cape, 2)
}

/// Тот же кадр покоя под другим углом (сравнение вращения с оригиналом).
pub(crate) fn turned_frame(
    texture: &SkinTexture,
    model: SkinModel,
    cape: Option<&skin::CapeTexture>,
    yaw: f32,
    pitch: f32,
) -> Arc<RenderImage> {
    let mut pose = skin::animation_pose(skin::AnimationKind::Show, 0., skin_backend::BASE_YAW);
    pose.yaw = yaw;
    pose.pitch = pitch;
    let skeleton = crate::mc_bb::HeroSequence::new(
        crate::mc_model::ModelVariant::from_skin_model(model),
        1,
    )
    .controller
    .skeleton
    .clone();
    skin_backend::render_frame(texture, model, &skeleton, pose, cape, 2)
}

impl HomeView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // Первый кадр - из кеша прошлого скина; свежий придёт из ядра.
        let (texture, texture_model) = SkinTexture::load_with_model();
        // Модель: env-override (тесты) → метаданные/детект текстуры → classic.
        let model = SkinModel::env_override().or(texture_model).unwrap_or(SkinModel::Classic);
        let cape = skin::CapeTexture::load_with_skin(&texture);
        let backend = Backend::from_env();
        let viewer = Viewer::new(backend, crate::mc_model::ModelVariant::from_skin_model(model));
        let avatar = skin::render_avatar(&texture);
        let first_frame = first_frame(&texture, model, cape.as_ref());
        let core = CoreLink::start();
        // Снимки: STARDUST_GPUI_AUTOLOGIN=имя:пароль входит без формы (debug-инструмент).
        if let Some((u, p)) = crate::env_gate::var("STARDUST_GPUI_AUTOLOGIN").as_deref().and_then(|v| v.split_once(':')) {
            core.send(Command::Login { username: u.into(), password: p.into() });
        }
        let state = core.state();
        let profile = Profile::from_core(&state);
        Self::follow_core(cx);

        // Тестовый хук для снимков: STARDUST_GPUI_SCREEN=settings:logs
        let screen = match crate::env_gate::var("STARDUST_GPUI_SCREEN").as_deref() {
            Some("settings:logs") => Screen::Settings(SettingsSection::Logs),
            Some("settings:about") => Screen::Settings(SettingsSection::About),
            Some("settings") => Screen::Settings(SettingsSection::Game),
            Some("settings:interface") => Screen::Settings(SettingsSection::Interface),
            Some("settings:account") => Screen::Settings(SettingsSection::Account),
            Some("settings:logcards") => Screen::Settings(SettingsSection::Logs),
            Some("news") => Screen::News,
            Some("build") => Screen::Build(0),
            Some("customize") => Screen::Customize(0),
            Some(tab) if tab.starts_with("build:") => Screen::Build(tab[6..].parse().unwrap_or(0)),
            Some(tab) if tab.starts_with("customize:") => Screen::Customize(tab[10..].parse().unwrap_or(0)),
            _ => Screen::Main,
        };
        let logs = cx.new(LogsView::new);

        let login = login::LoginForm::new(cx);

        let account = account::AccountForm::new(cx);
        let (look, accent) = super::appearance::load_appearance();
        let custom_input = cx.new(|cx| {
            let mut input = crate::input::TextInput::new("#7c5cff", false, cx);
            input.set_text(&format!("#{:06x}", theme::custom_hex()), cx);
            input
        });
        cx.subscribe(&custom_input, |this, input, _: &crate::input::Submit, cx| {
            let text = input.read(cx).text().to_string();
            if let Some(hex) = super::appearance::parse_hex(&text) {
                this.set_custom_accent(hex, cx);
            }
        })
        .detach();

        Self {
            account,
            picked_skin: None,
            from_license: false,
            license: cx.new(|cx| crate::input::TextInput::new("Ник или UUID", false, cx)),
            keep_synced: false,
            nick_choice: None,
            crashes_open: crate::env_gate::var("STARDUST_GPUI_SCREEN").as_deref() == Some("crashes"),
            onboarding: onboarding::needed(),
            news_seen: std::fs::read_to_string(super::news::seen_path()).ok().map(|t| t.trim().to_string()),
            custom_input,
            dialog: dialogs::debug_dialog(),
            crash_card_dismissed: String::new(),
            mod_search: cx.new(|cx| crate::input::TextInput::new("Поиск модов…", false, cx)),
            pack_search: cx.new(|cx| crate::input::TextInput::new("Фильтр по имени…", false, cx)),
            java_path: cx.new(|cx| crate::input::TextInput::new("/usr/local/opt/openjdk/bin/java", false, cx)),
            java_path_seeded: false,
            login,
            screen,
            settings_scroll: gpui::ScrollHandle::new(),
            animations_on: true,
            developer_mode: load_developer_mode(),
            logs,
            logs_open: crate::env_gate::var("STARDUST_GPUI_SCREEN").as_deref() == Some("settings:logs"),
            players_open: crate::env_gate::var("STARDUST_GPUI_SCREEN").as_deref() == Some("players"),
            // (crashes_open ниже)
            prefs: Prefs {
                memory_mb: state.memory_mb().unwrap_or(section_game::MEMORY_MIN),
                theme: look,
                accent,
                skin3d: true,
                auto_update: true,
                model_choice: usize::from(model == SkinModel::Slim),
            },
            core,
            state,
            skin_applied: None,
            profile,
            texture,
            model,
            cape,
            viewer,
            // Покой с плащом - до ~30 разных кадров по 326 КБ.
            frame_cache: FrameCache::new(32),
            skin_visible: false,
            first_frame,
            reference_frame: None,
            avatar,
            glow: skin::render_platform_glow(true),
            glow_still: skin::render_platform_glow(false),
            aurora: None,
            view_width: 1100.,
            accent_open: false,
            fonts_requested: false,
            render_count: 0,
            last_activity: Instant::now(),
            idle_timeout: idle_timeout(),
            focus_account: cx.focus_handle(),
            focus_settings: cx.focus_handle(),
            focus_logout: cx.focus_handle(),
            focus_news: cx.focus_handle(),
            focus_customize: cx.focus_handle(),
            focus_play: cx.focus_handle(),
            focus_map: cx.focus_handle(),
            focus_members: cx.focus_handle(),
            focus_build: cx.focus_handle(),
        }
    }

    /// Бесконечные анимации остановлены после 3с простоя.
    pub(crate) fn motion_paused(&self) -> bool {
        !self.animations_on || self.last_activity.elapsed() > self.idle_timeout
    }

    /// Отметить взаимодействие; если анимации были на паузе - разбудить кадр.
    pub(crate) fn note_activity(&mut self, cx: &mut Context<Self>) {
        let was_paused = self.motion_paused();
        self.last_activity = Instant::now();
        if was_paused {
            cx.notify();
        }
    }

    // ── Titlebar 38px ─────────────────────────────────────────────
}
