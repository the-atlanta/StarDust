//! Новости и рейтинг для замера прокрутки: то же число строк и текста, что у живых экранов.

use crate::scene::{Home, Op};

fn frame(base: &Home) -> Home {
    let fonts = [base.fonts[0].clone(), base.fonts[1].clone()];
    let mut page = Home { ops: Vec::new(), fonts, skin: (Vec::new(), 0, 0) };
    page.rect([0.0, 0.0, 1100.0, 700.0], 0.0, [9, 11, 22, 255]);
    page
}

pub fn news(base: &Home) -> Home {
    let mut page = frame(base);
    let white = [240, 240, 250, 255];
    let dim = [150, 154, 180, 255];
    for i in 0..16 {
        let y = 24.0 + i as f32 * 150.0;
        page.card([48.0, y as f64, 1004.0, 138.0]);
        page.text(68.0, y + 34.0, 18.0, white, true, &format!("Обновление сборки №{i}: новые моды и исправления"));
        page.text(68.0, y + 56.0, 12.0, dim, false, "Zeragorn · 13 декабря · закреплено");
        for line in 0..3 {
            page.text(68.0, y + 82.0 + line as f32 * 19.0, 14.0, white, false,
                "Начиная с этой версии лаунчера в новостях будет информация о нововведениях, изменениях и улучшениях связанных с лаунчером и сервером.");
        }
    }
    page
}

pub fn rating(base: &Home) -> Home {
    let mut page = frame(base);
    let white = [240, 240, 250, 255];
    let dim = [150, 154, 180, 255];
    for i in 0..60 {
        let y = 24.0 + i as f32 * 48.0;
        page.card([48.0, y as f64, 1004.0, 42.0]);
        page.rect([110.0, y as f64 + 7.0, 28.0, 28.0], 6.0, [200, 80, 180, 255]);
        page.text(68.0, y + 27.0, 15.0, dim, true, &format!("{}", i + 1));
        page.text(154.0, y + 27.0, 15.0, white, true, &format!("Игрок_{i:02}"));
        for (x, value) in [(520.0, "40ч 56м"), (700.0, "1 284 блока"), (880.0, "57 достижений")] {
            page.text(x, y + 27.0, 14.0, dim, false, value);
        }
    }
    page
}

/// Границы примитива по вертикали: невидимое при прокрутке не рисуется.
pub fn visible(op: &Op, scroll: f64, height: f64) -> bool {
    let (top, bottom) = match op {
        Op::Rect([_, y, _, h], ..) => (*y, y + h),
        Op::Text(_, size, _, glyphs) => {
            let y = glyphs.first().map_or(0.0, |g| g.2 as f64);
            (y - *size as f64, y + *size as f64 * 0.5)
        }
    };
    // Фон (первый примитив) прокрутка не сдвигает, он всегда виден.
    bottom - scroll >= 0.0 && top - scroll <= height
}
