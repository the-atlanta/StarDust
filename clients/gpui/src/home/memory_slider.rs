//! Ползунок памяти: щелчок и перетаскивание, как у `input[type=range]`.

use std::{cell::Cell, rc::Rc};

use gpui::{canvas, Bounds, Div, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Stateful};

use super::*;

impl HomeView {
    fn memory_from(&mut self, x: Pixels, track: Bounds<Pixels>, max: u32, cx: &mut Context<Self>) {
        let share = (f32::from(x - track.left()) / f32::from(track.size.width).max(1.)).clamp(0., 1.);
        let step = (share * (max - 4096) as f32 / 512.).round() as u32 * 512;
        self.prefs.memory_mb = (4096 + step).min(max);
        cx.notify();
    }

    pub(crate) fn memory_track(&self, max: u32, cx: &mut Context<Self>) -> Stateful<Div> {
        // Границы дорожки известны только после раскладки - их пишет canvas.
        let track = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let (seen, down, drag) = (track.clone(), track.clone(), track);
        let commit = |this: &mut Self, _: &gpui::MouseUpEvent, _: &mut Window, _: &mut Context<Self>| {
            this.core.send(Command::SetMemory(this.prefs.memory_mb));
        };
        div()
            .id("memory-track")
            .cursor_pointer()
            .child(canvas(move |bounds, _, _| seen.set(bounds), |_, _, _, _| {}).absolute().size_full())
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| this.memory_from(e.position.x, down.get(), max, cx)))
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    this.memory_from(e.position.x, drag.get(), max, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(commit))
    }
}
