//! Превью экрана логов (только дизайн, НЕ прод): окно 1100×700, три варианта.
//!
//! Вариант задаётся аргументом (`A`/`B`/`C`, `--variant B`, `--variant=C`)
//! или env `LOGS_DESIGN_VARIANT`. Неизвестные аргументы (например `--mock`
//! от capture-харнесса) игнорируются.
//!
//! Запуск:
//! `cargo run -p stardust-gpui --bin logs_preview -- B`

#[path = "../logs_design/mod.rs"]
mod logs_design;

use gpui::{
    point, prelude::*, px, size, App, Application, Bounds, TitlebarOptions, WindowBounds,
    WindowOptions,
};

use logs_design::{LogsView, Variant};

fn parse_variant() -> Variant {
    // Env-вариант - только debug (превью-бинарь и так тестовый инструмент).
    let mut chosen: Option<String> = if cfg!(debug_assertions) {
        std::env::var("LOGS_DESIGN_VARIANT").ok()
    } else {
        None
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--variant" {
            if let Some(next) = args.get(i + 1) {
                chosen = Some(next.clone());
            }
            i += 2;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--variant=") {
            chosen = Some(value.to_string());
        } else if !arg.starts_with('-') {
            chosen = Some(arg.clone());
        }
        i += 1;
    }
    let raw = chosen.unwrap_or_else(|| "A".to_string());
    Variant::parse(&raw).unwrap_or(Variant::Console)
}

fn main() {
    let variant = parse_variant();
    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1100.), px(700.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1000.), px(640.))),
                titlebar: Some(TitlebarOptions {
                    title: Some(format!("StarDust — Логи (превью, {})", variant.title()).into()),
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(20.), px(12.))),
                }),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| LogsView::new(cx, variant)),
        )
        .expect("не удалось открыть окно превью логов");
        cx.activate(true);
    });
}
