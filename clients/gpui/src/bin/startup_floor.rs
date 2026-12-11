//! Замер «пола» старта GPUI 0.2.2: пустое окно без клиентского контента.
//!
//! Нужен как доказательство для отчёта: сколько времени уходит на сам
//! GPUI/Metal runtime, а сколько - на клиентскую инициализацию.
//!
//! Запуск:
//! `cargo run --release -p stardust-gpui --bin startup-floor -- --probe`

use gpui::{
    div, prelude::*, px, size, App, Application, Bounds, Context, Render, Window, WindowBounds,
    WindowOptions,
};

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(gpui::rgb(0x060810))
    }
}

fn main() {
    let started = std::time::Instant::now();
    let probe = std::env::args().any(|arg| arg == "--probe");
    Application::new().run(move |cx: &mut App| {
        if probe {
            eprintln!("floor-probe: application {:?}", started.elapsed());
        }
        let bounds = Bounds::centered(None, size(px(1100.), px(700.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Empty),
        )
        .expect("не удалось открыть окно");
        if probe {
            eprintln!("floor-probe: window {:?}", started.elapsed());
        }
        cx.activate(true);
    });
}
