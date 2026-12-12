//! Мышь и колесо фикстуры: события подаются внутрь окна, настоящий курсор
//! не трогается. По шагу на кадр: отпустить, прокрутить, навести/нажать.

use std::io::Write;

use gpui::{App, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Point, ScrollDelta, ScrollWheelEvent, Window};
use serde_json::Value;

#[derive(Clone)]
struct Input {
    id: String,
    scroll: f32,
    pointer: Option<(f32, f32, bool, bool)>,
}

pub(crate) fn apply(f: &Value, window: &mut Window) {
    let number = |v: &Value| v.as_f64().unwrap_or_default() as f32;
    let p = &f["pointer"];
    let input = Input {
        id: f["id"].as_str().unwrap_or_default().to_string(),
        scroll: number(&f["scroll"]),
        pointer: p.is_object().then(|| (number(&p["x"]), number(&p["y"]), p["down"].as_bool().unwrap_or(false), p["click"].as_bool().unwrap_or(false))),
    };
    step(window, 0, input);
}

fn at(x: f32, y: f32) -> Point<gpui::Pixels> {
    gpui::point(gpui::px(x), gpui::px(y))
}

/// `dispatch_event` открыт, а тип его ответа - нет: вызываем через обобщение.
fn send<R>(dispatch: impl FnOnce(&mut Window, PlatformInput, &mut App) -> R, event: PlatformInput, window: &mut Window, cx: &mut App) {
    let _ = dispatch(window, event, cx);
}

fn moved(x: f32, y: f32, window: &mut Window, cx: &mut App) {
    send(Window::dispatch_event, PlatformInput::MouseMove(MouseMoveEvent { position: at(x, y), ..Default::default() }), window, cx);
}

fn step(window: &mut Window, n: u8, input: Input) {
    window.on_next_frame(move |window, cx| {
        match n {
            // Нажатие прошлого состояния отпускается вне окна - клика не будет.
            0 => {
                moved(-10., -10., window, cx);
                send(Window::dispatch_event, PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at(-10., -10.), ..Default::default() }), window, cx);
            }
            1 if input.scroll > 0. => {
                let size = window.viewport_size();
                let position = at(f32::from(size.width) * 0.65, f32::from(size.height) * 0.6);
                moved(f32::from(position.x), f32::from(position.y), window, cx);
                let delta = ScrollDelta::Pixels(at(0., -input.scroll));
                send(Window::dispatch_event, PlatformInput::ScrollWheel(ScrollWheelEvent { position, delta, ..Default::default() }), window, cx);
                moved(-10., -10., window, cx);
            }
            2 => {
                if let Some((x, y, down, click)) = input.pointer {
                    moved(x, y, window, cx);
                    if down || click {
                        send(Window::dispatch_event, PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: at(x, y), click_count: 1, ..Default::default() }), window, cx);
                    }
                }
            }
            // Клик - это отпускание на том же месте следующим кадром.
            3 => {
                if let Some((x, y, _, true)) = input.pointer {
                    send(Window::dispatch_event, PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at(x, y), click_count: 1, ..Default::default() }), window, cx);
                    moved(-10., -10., window, cx);
                }
            }
            6 => {
                println!("ready {}", input.id);
                let _ = std::io::stdout().flush();
                return;
            }
            _ => {}
        }
        window.refresh();
        step(window, n + 1, input);
    });
}
