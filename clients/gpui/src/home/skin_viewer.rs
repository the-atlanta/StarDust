use super::*;

impl HomeView {
    /// `.main__hero`: grid 220px + 1fr, gap 22, padding 18 22 22.
    pub(crate) fn hero(&mut self, window: &mut Window, cx: &mut Context<Self>, paused: bool) -> impl IntoElement {
        div()
            .id("hero-scroll")
            .flex()
            .flex_1()
            .min_h(px(0.))
            // На низких окнах (маленький экран) hero прокручивается,
            // чтобы Play и скин-колонка оставались доступны.
            .overflow_y_scroll()
            .items_start()
            .gap(px(22.))
            .px(px(22.))
            .pt(px(18.))
            .pb(px(22.))
            .child(self.skin_column(window, cx, paused))
            .child(self.launch_card(cx, paused))
    }

    /// Левая колонка 220px: площадка-свечение, модель скина, «Кастомизация».
    ///
    /// Без `fade_in`: скин обязан быть виден в первом кадре (time-to-skin),
    /// остальные блоки могут анимироваться.
    pub(crate) fn skin_column(&mut self, window: &mut Window, cx: &mut Context<Self>, paused: bool) -> impl IntoElement {
        let customize = div()
            .id("customize")
            .track_focus(&self.focus_customize)
            .focus(|style| style.border_color(theme::accent()))
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .px(px(16.))
            .py(px(8.))
            .line_height(px(17.))
            .rounded(px(theme::RADIUS_SM))
            .bg(theme::white_alpha(0.07))
            .border_1()
            .border_color(theme::glass_border())
            .text_size(px(13.))
            .font_weight(FontWeight::BOLD)
            .text_color(theme::text())
            .cursor_pointer()
            .shadow(vec![theme::glow_shadow(theme::black_alpha(0.7), 6., 18., -10.)])
            .hover(|style| {
                style
                    .bg(theme::white_alpha(0.13))
                    .shadow(vec![theme::glow_shadow(theme::accent_alpha(0.6), 10., 26., -12.)])
            })
            .active(|style| style.opacity(0.85))
            .on_click(cx.listener(|this, _, window, cx| {
                window.focus(&this.focus_customize);
                this.open(Screen::Customize(0), cx);
            }))
            .child("Кастомизация");

        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .w(px(220.))
            .flex_shrink_0()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(340.))
                    // Свечение площадки: кешированная картинка 200×70,
                    // пульсирует opacity + размером (как CSS scale).
                    .child(self.platform_glow(paused))
                    // Модель 240×340 шире колонки на 20px и центрируется,
                    // как в CSS (вьюер выходит за 220px колонку).
                    .child(
                        div()
                            .absolute()
                            .left(px(-10.))
                            .top(px(0.))
                            .child(self.skin_viewer(window, cx, paused)),
                    ),
            )
            .child(customize)
    }

    /// Скин-вьюер: `ReferenceBackend` растеризует позу каждый кадр,
    /// `OptimizedBackend` играет запечённые кадры (один квад).
    /// Перерисовку просит тикер `animate_skin` (30 к/с), а не vsync.
    ///
    /// Скин анимируется всегда, в т.ч. при скрытом/нефокусном окне.
    pub(crate) fn skin_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>, paused: bool) -> AnyElement {
        let now = Instant::now();
        let focused = window.is_window_active();
        self.viewer.tick(now, focused, self.idle_timeout);
        let paused = paused || self.viewer.paused(now, focused, self.idle_timeout);

        // Оба бэкенда показывают один и тот же честный рендер: reference
        // рисует каждый кадр, optimized берёт точный кадр из кеша по ключу
        // квантованной позы (попадание = попиксельно тот же вывод).
        let pose = self.viewer.pose(now);
        // В движении суперсэмплинг 1x (дешевле кадр), в покое - 2x для качества.
        // Оба бэкенда используют одно и то же решение - дифф остаётся 0.
        let supersample = if paused { 2 } else { 1 };
        // Wave/Crouch живут только в Pose-пути (render_pose_bitmap):
        // скелетный путь их не показывает. Оба бэкенда идут одной функцией.
        let use_pose_path = matches!(
            self.viewer.animation(now),
            skin::AnimationKind::Wave | skin::AnimationKind::Crouch
        );
        let produce_frame = || -> Arc<RenderImage> {
            if use_pose_path {
                let bitmap = skin::render_pose_bitmap(
                    &self.texture,
                    self.model,
                    pose,
                    self.cape.as_ref(),
                    supersample,
                );
                let mut bgra = bitmap.pixels;
                for pixel in bgra.chunks_exact_mut(4) {
                    pixel.swap(0, 2);
                }
                let buffer = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bgra)
                    .expect("размер согласован");
                Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
            } else {
                skin_backend::render_frame(
                    &self.texture,
                    self.model,
                    self.viewer.skeleton(),
                    pose,
                    self.cape.as_ref(),
                    supersample,
                )
            }
        };
        let frame = match self.viewer.backend {
            Backend::Optimized => {
                let key = self.viewer.frame_key(now, self.cape.is_some());
                match self.frame_cache.get(key) {
                    Some(frame) => frame,
                    None => {
                        let frame = produce_frame();
                        if let Some(old) = self.frame_cache.insert(key, frame.clone()) {
                            let _ = window.drop_image(old);
                        }
                        frame
                    }
                }
            }
            Backend::Reference => {
                // Через тот же кеш (без чтения), чтобы старые кадры освобождались.
                let frame = produce_frame();
                if let Some(old) = self.frame_cache.insert(self.viewer.frame_key(now, self.cape.is_some()), frame.clone()) {
                    let _ = window.drop_image(old);
                }
                frame
            }
        };
        // Сравнение с оригиналом: поза покоя и без тиков, иначе кадры не повторяются.
        if super::fixture::enabled() {
            return div()
                .w(px(skin_backend::VIEW_W))
                .h(px(skin_backend::VIEW_H))
                .child(skin_backend::image_element(self.first_frame.clone()))
                .into_any_element();
        }
        // `skinFloat` оригинала - CSS-сдвиг готового холста, рендерить заново нечего.
        let content: AnyElement = div()
            .relative()
            .top(px(self.viewer.float_offset()))
            .child(skin_backend::image_element(frame))
            .into_any_element();

        let viewer = div()
            .id("skin-viewer")
            .relative()
            .w(px(skin_backend::VIEW_W))
            .h(px(skin_backend::VIEW_H))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.viewer.on_drag_start(
                        f32::from(event.position.x),
                        f32::from(event.position.y),
                        Instant::now(),
                    );
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.viewer.on_drag_move(
                    f32::from(event.position.x),
                    f32::from(event.position.y),
                    Instant::now(),
                );
                cx.notify();
            }))
            // Колесо над скином = зум камеры (OrbitControls), страница не скроллится.
            .on_scroll_wheel(cx.listener(|this, event: &ScrollWheelEvent, _, cx| {
                let delta_y = match event.delta {
                    ScrollDelta::Pixels(delta) => f32::from(delta.y),
                    ScrollDelta::Lines(delta) => delta.y,
                };
                this.viewer.on_scroll(delta_y, Instant::now());
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.viewer.on_drag_end(Instant::now());
                cx.notify();
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.viewer.on_drag_end(Instant::now());
                cx.notify();
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                let now = Instant::now();
                if this.viewer.register_click(now) {
                    // Пасхалка: двойной клик - присед.
                    this.viewer.toggle_crouch(now);
                }
                cx.notify();
            }))
            .child(content);
        // «3D-модель скина» выключена: плоская аватарка вместо вьюера.
        if !self.prefs.skin3d {
            return div()
                .w(px(skin_backend::VIEW_W))
                .h(px(skin_backend::VIEW_H))
                .flex()
                .items_center()
                .justify_center()
                .child(img(self.avatar.clone()).w(px(128.)).h(px(128.)))
                .into_any_element();
        }

        // Анимируется всегда, в т.ч. без фокуса (решение владелицы): отмечаем,
        // что персонаж на экране, и тикер попросит следующий кадр.
        self.skin_visible = true;
        viewer.into_any_element()
    }
}
