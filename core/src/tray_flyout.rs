//! Меню значка как `MenuFlyout` из WinUI: акрил, скруглённые углы, значки
//! Fluent. Системное меню Win32 так не умеет, а поднимать ради него
//! WinUI-процесс дорого. Выбранный пункт уходит окну значка сообщением.

use std::cell::RefCell;

use super::canvas::Canvas;
use super::flyout_sys::*;

pub(super) const CHOSEN: u32 = 0x8002;

pub(super) struct Item {
    pub id: usize,
    pub glyph: &'static str,
    pub text: &'static str,
    pub enabled: bool,
    /// Черта над пунктом.
    pub separated: bool,
}

struct Flyout {
    owner: Handle,
    caption: String,
    items: Vec<Item>,
    hover: Option<usize>,
    light: bool,
    acrylic: bool,
    dpi: i32,
}

thread_local!(static FLYOUT: RefCell<Option<Flyout>> = const { RefCell::new(None) });

// Размеры в точках при 96 dpi — как у MenuFlyout.
const WIDTH: i32 = 232;
const CAPTION: i32 = 32;
const ROW: i32 = 36;
const LINE: i32 = 5;
const PAD: i32 = 3;

fn px(value: i32, dpi: i32) -> i32 {
    value * dpi / 96
}

/// Верх каждого пункта и высота всего меню, в точках.
fn layout(items: &[Item]) -> (Vec<i32>, i32) {
    let mut y = PAD + CAPTION + LINE;
    let tops = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            if item.separated && i > 0 {
                y += LINE;
            }
            y += ROW;
            y - ROW
        })
        .collect();
    (tops, y + PAD)
}

fn row_at(y: i32, dpi: i32, items: &[Item]) -> Option<usize> {
    layout(items).0.iter().position(|top| (px(*top, dpi)..px(top + ROW, dpi)).contains(&y))
}

fn draw(canvas: &mut Canvas, f: &Flyout) {
    // ARGB: цвета текста и подсветки из тем WinUI.
    let (solid, text, dim, hover, line) = if f.light {
        (0xFFF9F9F9, 0xE4000000, 0x9E000000, 0x0A000000, 0x0F000000)
    } else {
        (0xFF2C2C2C, 0xFFFFFFFF, 0xC5FFFFFF, 0x0FFFFFFF, 0x15FFFFFF)
    };
    let s = |v| px(v, f.dpi);
    let width = s(WIDTH);
    let (tops, height) = layout(&f.items);
    canvas.clear(if f.acrylic { 0 } else { solid });
    canvas.text(&f.caption, [s(16), s(PAD), width, s(PAD + CAPTION)], s(12), "Segoe UI Variable Text", dim);
    canvas.round([0, s(PAD + CAPTION + 2), width, s(PAD + CAPTION + 2) + 1], 0, line);
    for (i, (item, top)) in f.items.iter().zip(tops).enumerate() {
        if item.separated && i > 0 {
            canvas.round([0, s(top - 3), width, s(top - 3) + 1], 0, line);
        }
        let row = [s(5), s(top + 2), width - s(5), s(top + ROW - 2)];
        if item.enabled && f.hover == Some(i) {
            canvas.round(row, s(4), hover);
        }
        let color = if item.enabled { text } else { (dim & 0x00FF_FFFF) | 0x5C00_0000 };
        canvas.text(item.glyph, [s(16), s(top), s(36), s(top + ROW)], s(16), "Segoe Fluent Icons", color);
        canvas.text(item.text, [s(44), s(top), width, s(top + ROW)], s(14), "Segoe UI Variable Text", color);
    }
    debug_assert!(height > 0);
}

unsafe extern "system" fn handle(window: Handle, message: u32, wparam: usize, lparam: isize) -> isize {
    let y = (lparam >> 16) as i16 as i32;
    match message {
        0x0F => paint(window, |canvas| FLYOUT.with_borrow(|f| f.iter().for_each(|f| draw(canvas, f)))),
        0x200 => {
            let moved = FLYOUT.with_borrow_mut(|f| {
                let f = f.as_mut()?;
                let hover = row_at(y, f.dpi, &f.items);
                (std::mem::replace(&mut f.hover, hover) != hover).then_some(())
            });
            track_leave(window);
            if moved.is_some() {
                repaint(window);
            }
        }
        0x2A3 => {
            FLYOUT.with_borrow_mut(|f| f.iter_mut().for_each(|f| f.hover = None));
            repaint(window);
        }
        0x202 => {
            let picked = FLYOUT.with_borrow(|f| {
                let f = f.as_ref()?;
                let item = f.items.get(row_at(y, f.dpi, &f.items)?)?;
                item.enabled.then_some((f.owner, item.id))
            });
            if let Some((owner, id)) = picked {
                destroy(window);
                post(owner, CHOSEN, id);
            }
        }
        // Щелчок мимо (окно теряет активность) и Esc закрывают меню.
        0x06 if wparam & 0xFFFF == 0 => destroy(window),
        0x100 if wparam == 0x1B => destroy(window),
        // Фон рисуется в WM_PAINT целиком.
        0x14 => return 1,
        _ => return default(window, message, wparam, lparam),
    }
    0
}

/// Открыть меню у курсора; повторный вызов заменяет прежнее.
pub(super) fn show(owner: Handle, caption: String, items: Vec<Item>) {
    if let Some(window) = find("StardustFlyout") {
        destroy(window);
    }
    let (at, work, dpi) = placement();
    let (width, height) = (px(WIDTH, dpi), px(layout(&items).1, dpi));
    let light = taskbar_is_light();
    let x = (at[0] - width / 2).clamp(work[0] + px(8, dpi), work[2] - width - px(8, dpi));
    let y = (at[1] - height - px(8, dpi)).clamp(work[1] + px(8, dpi), work[3] - height - px(8, dpi));
    let flyout = Flyout { owner, caption, items, hover: None, light, acrylic: false, dpi };
    FLYOUT.with_borrow_mut(|f| *f = Some(flyout));
    let Some(window) = popup(handle, [x, y, width, height]) else { return };
    let acrylic = material(window, light);
    FLYOUT.with_borrow_mut(|f| f.iter_mut().for_each(|f| f.acrylic = acrylic));
    present(window);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_follow_caption_and_separators() {
        let item = |separated| Item { id: 0, glyph: "", text: "", enabled: true, separated };
        let items = [item(false), item(false), item(true)];
        let (tops, height) = layout(&items);
        assert_eq!(tops, [40, 76, 117]);
        assert_eq!(height, 156);
        assert_eq!(row_at(10, 96, &items), None);
        assert_eq!(row_at(41, 96, &items), Some(0));
        assert_eq!(row_at(114, 96, &items), None);
        assert_eq!(row_at(120, 96, &items), Some(2));
    }
}
