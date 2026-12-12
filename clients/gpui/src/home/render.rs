use super::*;

impl Render for HomeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let started = Instant::now();
        let probe_start = crate::env_gate::var_os("STARDUST_GPUI_STARTUP_PROBE").is_some();

        // Шрифт Minecraft регистрируется в фоне уже после ПЕРВОГО кадра:
        // UI успевает показаться с системным фолбэком и подменяется.
        self.apply_fixture(window, cx);
        self.render_count += 1;
        if self.render_count == 2 && !self.fonts_requested {
            self.fonts_requested = true;
            let text_system = cx.text_system().clone();
            let executor = cx.background_executor().clone();
            let task = executor.spawn(async move {
                let added = text_system.add_fonts(vec![
                    std::borrow::Cow::Borrowed(
                        &include_bytes!("../../assets/fonts/macsMinecraft-Regular.ttf")[..],
                    ),
                    std::borrow::Cow::Borrowed(
                        &include_bytes!("../../assets/fonts/macsMinecraft-Bold.ttf")[..],
                    ),
                ]);
                if let Err(error) = added {
                    eprintln!("minecraft font not registered: {error}");
                }
                if crate::env_gate::var_os("STARDUST_GPUI_STARTUP_PROBE").is_some() {
                    let names = text_system.all_font_names();
                    eprintln!("font names: {:?}", names.iter().filter(|n| n.to_lowercase().contains("craft")).collect::<Vec<_>>());
                }
            });
            cx.spawn(async move |weak, cx| {
                task.await;
                theme::pixel_font_loaded();
                weak.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }

        // Аврора считается один раз под размер окна и дальше живёт картинкой.
        self.view_width = f32::from(window.viewport_size().width);
        if self.aurora.is_none() {
            self.aurora = Some(aurora::render_aurora(window.viewport_size()));
        }
        let aurora_image = self.aurora.clone().expect("аврора инициализирована выше");
        let paused = self.motion_paused();
        self.apply_skin(window);

        // Внимание: `app-in` из CSS сознательно не навешиваем на корень -
        // скин-колонка должна быть видна в первом кадре (time-to-skin),
        // остальные блоки появляются через свой stagger.
        let root = div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(theme::bg_deep())
            // Оригинал использует system-ui/-apple-system (SF Pro);
            // дефолт GPUI - Helvetica (src/text_system.rs:77).
            .font_family(".SystemUIFont")
            .id("root")
            .on_mouse_move(cx.listener(|this, _, _, cx| this.note_activity(cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.note_activity(cx)))
            // Фон-аврора: один квад на весь кадр вместо тысяч путей.
            .child(
                img(aurora_image)
                    .absolute()
                    // У страницы сборки оригинала свой фон, и он начинается под шапкой окна.
                    .top(px(if matches!(self.screen, Screen::Build(_)) { 38. } else { 0. }))
                    .left(px(0.))
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Fill),
            )
            .child(self.titlebar())
            .child(Self::screen_transition(self.screen_key(), self.animations_on, match self.screen {
                _ if self.onboarding => self.onboarding_screen(cx),
                _ if self.needs_login() || crate::env_gate::var("STARDUST_GPUI_SCREEN").as_deref() == Some("login") => {
                    self.login_screen(cx)
                }
                Screen::Main => div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.header(cx))
                    .child(self.hero(window, cx, paused))
                    .into_any_element(),
                Screen::Settings(section) => self.settings_screen(section, cx).into_any_element(),
                Screen::News => self.news_screen(cx).into_any_element(),
                Screen::Build(tab) => self.build_screen(tab, cx).into_any_element(),
                Screen::Customize(tab) => self.customize_screen(tab, cx).into_any_element(),
            }))
            .when(self.players_open, |root| root.child(self.players_modal(cx)))
            .when(self.crashes_open, |root| root.child(self.crashes_modal(cx)))
            .children(self.dialog_view(cx))
            .when(self.screen == Screen::Main && self.crash_card_shown(), |root| root.child(self.crash_card(cx)))
            // Версия сборки мелко в правом нижнем углу: debug - всегда,
            // release - только STARDUST_SHOW_VERSION=1|true (см. env_gate).
            .when(crate::env_gate::version_visible_now(), |root| {
                root.child(
                    div()
                        .absolute()
                        .bottom(px(6.))
                        .right(px(10.))
                        .text_size(px(10.))
                        .text_color(theme::white_alpha(0.35))
                        .child(crate::env_gate::build_version_label()),
                )
            });

        if probe_start {
            eprintln!("startup-probe: first render {:?}", started.elapsed());
        }
        frame_stats::record(started.elapsed());
        root
    }
}
