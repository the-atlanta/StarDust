//! Stardust GPUI-клиент: точка входа.
//!
//! Тонкий UI без бизнес-логики и сети: главный экран старого дизайна.
//! Окно 1100×700, минимум 1000×640, контент под нативной полосой macOS.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![feature(
    ergonomic_clones, move_expr, default_field_values, try_blocks, likely_unlikely,
    iter_map_windows, postfix_match, mut_ref, yeet_expr, half_open_range_patterns_in_slices,
    derive_from, splat, contracts, field_projections, extern_types, profiling_marker_api,
    unsafe_fields, inherent_associated_types, associated_type_defaults, sort_floats,
    range_intersect, once_cell_try, string_replace_in_place, path_absolute_method
)]
#![allow(incomplete_features, unused_features)]

mod assets;
mod aurora;
mod components;
mod core_link;
mod core_process;
mod env_gate;
mod frame_stats;
mod home;
mod input;
mod logs;
mod mc_animation;
mod mc_bb;
mod mc_model;
mod motion;
mod platform;
mod profile;
mod render_dump;
mod raster;
mod skin;
mod skin_backend;
mod skin_texture;
mod theme;

use gpui::{
    point, prelude::*, px, size, App, Application, Bounds, TitlebarOptions, WindowBounds,
    WindowOptions,
};

use assets::Assets;
use home::HomeView;

/// Размер окна: `STARDUST_GPUI_WINDOW=WxH` для тестов, иначе
/// min(1100×700, экран - запас). Возвращает логические точки.
fn window_size(cx: &mut App) -> (f32, f32) {
    if let Some(override_size) = crate::env_gate::var("STARDUST_GPUI_WINDOW").and_then(|value| {
        let (w, h) = value.split_once('x')?;
        Some((w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?))
    }) {
        return (override_size.0.max(320.), override_size.1.max(200.));
    }

    // Запас: меню-бар macOS (~25), док и тень окна.
    const MARGIN_W: f32 = 48.;
    const MARGIN_H: f32 = 72.;
    let Some(display) = cx.primary_display() else {
        return (1100., 700.);
    };
    let size = display.bounds().size;
    let available_w = f32::from(size.width) - MARGIN_W;
    let available_h = f32::from(size.height) - MARGIN_H;
    (
        available_w.clamp(320., 1100.),
        available_h.clamp(200., 700.),
    )
}

/// Один ID у обоих дизайнов: на панели задач Windows это одна группа.
#[cfg(windows)]
fn join_taskbar_group() {
    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(id: *const u16) -> i32;
    }
    let id: Vec<u16> = "Stardust.Launcher\0".encode_utf16().collect();
    // SAFETY: строка завершена нулём и жива на всё время вызова.
    unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
}

fn main() {
    let _telemetry = stardust_telemetry::init(stardust_telemetry::TelemetryConfig::from_env(), "gpui");
    core_process::ensure();
    #[cfg(windows)]
    join_taskbar_group();
    // Headless-рендер кадров скина (debug-инструмент, без окна).
    if let Some(out_dir) = crate::env_gate::var("STARDUST_GPUI_RENDER_FRAMES") {
        match render_dump::run(&out_dir) {
            Ok(frames) => eprintln!("render-dump done: {frames} frames"),
            Err(error) => {
                stardust_telemetry::capture_message(
                    stardust_telemetry::LogLevel::Error,
                    "gpui::render_dump",
                    &format!("render-dump failed: {error}"),
                );
                eprintln!("render-dump failed: {error}")
            }
        }
        stardust_telemetry::flush_current(std::time::Duration::from_secs(2));
        return;
    }
    skin::gpu::prewarm();
    let probe_start = std::time::Instant::now();
    let probe = crate::env_gate::var_os("STARDUST_GPUI_STARTUP_PROBE").is_some();
    Application::new().with_assets(Assets).run(move |cx: &mut App| {
        // Шрифт Minecraft грузится в фоне после первого кадра (см. home.rs):
        // окно и скин не должны ждать ~0.35с регистрации шрифта.
        if probe {
            eprintln!("startup-probe: app {:?}", probe_start.elapsed());
        }

        // Адаптация под маленькие экраны: окно никогда не больше
        // видимой области дисплея минус запас (меню-бар, док, тень) и
        // всегда центрируется. 1100×700 - это только максимум.
        let (width, height) = window_size(cx);
        if probe {
            eprintln!(
                "startup-probe: display {:?} -> window {width}x{height}",
                cx.primary_display().map(|display| display.bounds())
            );
        }
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        // Для снимков: не забирать фокус у владелицы.
        let quiet = crate::env_gate::var_os("STARDUST_GPUI_NO_ACTIVATE").is_some();
        cx.open_window(
            WindowOptions {
                focus: !quiet,
                // Снимки: PopUp-окно не попадает в Stage Manager (debug-инструмент).
                kind: if crate::env_gate::var_os("STARDUST_GPUI_POPUP").is_some() { gpui::WindowKind::PopUp } else { gpui::WindowKind::Normal },
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Минимум тоже не больше самого окна (иначе AppKit растянет его).
                window_min_size: Some(size(px(width.min(1000.)), px(height.min(640.)))),
                titlebar: Some(TitlebarOptions {
                    title: Some("StarDust".into()),
                    // Контент уходит под нативную полосу: заголовок 38px
                    // и его затемнение рисуем сами (см. home.rs).
                    appears_transparent: true,
                    traffic_light_position: Some(point(px(20.), px(12.))),
                }),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| HomeView::new(cx)),
        )
        .expect("не удалось открыть окно");
        if probe {
            eprintln!("startup-probe: window {:?}", probe_start.elapsed());
        }

        if !quiet {
            cx.activate(true);
        }
    });
    stardust_telemetry::flush_current(std::time::Duration::from_secs(2));
}
