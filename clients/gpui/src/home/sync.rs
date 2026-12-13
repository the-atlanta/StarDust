//! Перенос состояния ядра в экран.

use super::*;

const POLL: Duration = Duration::from_millis(250);
/// Кадр персонажа: фаза квантована по 30 к/с. 30 мс, а не 33: таймер Windows
/// кратен 15,6 мс, и 33 давали бы 47 мс (21 к/с).
const SKIN_FRAME: Duration = Duration::from_millis(30);

impl HomeView {
    /// Опрашивать поколение связи; перерисовка только при изменениях.
    pub(crate) fn follow_core(cx: &mut Context<Self>) {
        Self::animate_skin(cx);
        cx.spawn(async move |weak, cx| {
            let mut seen = 0;
            let poll = if super::fixture::enabled() { Duration::from_millis(4) } else { POLL };
            loop {
                cx.background_executor().timer(poll).await;
                let alive = weak.update(cx, |this, cx| {
                    if super::fixture::pending() {
                        cx.notify();
                    }
                    let generation = this.core.generation();
                    if generation != seen {
                        seen = generation;
                        this.apply_core(cx);
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Перерисовывать, только пока персонаж на экране: отметку ставит его
    /// рендер. Свёрнутое окно не рисуется - отметки нет, тикер молчит.
    fn animate_skin(cx: &mut Context<Self>) {
        cx.spawn(async move |weak, cx| loop {
            cx.background_executor().timer(SKIN_FRAME).await;
            let alive = weak.update(cx, |this, cx| {
                if std::mem::take(&mut this.skin_visible) {
                    cx.notify();
                }
            });
            if alive.is_err() {
                return;
            }
        })
        .detach();
    }

    fn apply_core(&mut self, cx: &mut Context<Self>) {
        let state = self.core.state();
        let (lines, total) = self.core.logs();
        let path = state.core_log_path.clone().unwrap_or_default();
        self.logs.update(cx, |logs, cx| logs.set_data(&lines, total, path, cx));
        if state == self.state {
            return;
        }
        if !self.state.game.active() && state.game.state == "running" {
            // Пасхалка: при запуске игры - мах рукой.
            self.viewer.wave(Instant::now());
        }
        if let Some(animations) = state.animations {
            self.animations_on = animations;
        }
        if let Some(memory_mb) = state.memory_mb() {
            self.prefs.memory_mb = memory_mb;
        }
        if !self.java_path_seeded {
            if let Some(path) = &state.java_custom_path {
                self.java_path_seeded = true;
                let input = self.java_path.clone();
                input.update(cx, |input, cx| input.set_text(path, cx));
            }
        }
        let renamed = self.profile.username != state.user().map(|u| u.username.as_str()).unwrap_or_default();
        self.profile = Profile::from_core(&state);
        self.state = state;
        if renamed {
            self.prefill_name(cx);
        }
        cx.notify();
    }

    /// Скин из ядра: применяется в кадре, где можно освободить старые тайлы.
    pub(crate) fn apply_skin(&mut self, window: &mut Window) {
        let Some(skin) = self.state.skin.clone() else { return };
        if self.skin_applied.as_ref().is_some_and(|old| Arc::ptr_eq(old, &skin) || **old == *skin) {
            return;
        }
        self.skin_applied = Some(skin.clone());
        let Some(texture) = SkinTexture::from_png_any_size(&skin.png).map(SkinTexture::from_pixels) else {
            return;
        };
        let model = match SkinModel::env_override() {
            Some(model) => model,
            None if skin.slim == Some(true) => SkinModel::Slim,
            None => SkinModel::Classic,
        };
        self.cape = skin.cape_png.as_deref().and_then(skin::CapeTexture::from_png);
        skin::cache_store(&texture, Some(model));
        self.texture = texture;
        self.model = model;
        self.prefs.model_choice = usize::from(model == SkinModel::Slim);
        self.viewer = Viewer::new(self.viewer.backend, crate::mc_model::ModelVariant::from_skin_model(model));
        self.avatar = skin::render_avatar(&self.texture);
        let old = std::mem::replace(
            &mut self.first_frame,
            first_frame(&self.texture, model, self.cape.as_ref()),
        );
        for frame in self.frame_cache.clear().into_iter().chain([old]) {
            let _ = window.drop_image(frame);
        }
    }
}
