//! Главная как список примитивов: оба рендера рисуют одно и то же.

use skrifa::instance::{LocationRef, Size};
use skrifa::{FontRef, MetadataProvider};

pub const W: u32 = 1100;
pub const H: u32 = 700;

pub enum Op {
    /// x, y, w, h, радиус, RGBA.
    Rect([f64; 4], f64, [u8; 4]),
    /// Жирный ли, кегль, цвет, глифы с позициями.
    Text(bool, f32, [u8; 4], Vec<(u32, f32, f32)>),
}

pub struct Home {
    pub ops: Vec<Op>,
    pub fonts: [Vec<u8>; 2],
    /// RGBA-картинка персонажа и её размер.
    pub skin: (Vec<u8>, u32, u32),
}

impl Home {
    pub(crate) fn text(&mut self, x: f32, y: f32, size: f32, color: [u8; 4], bold: bool, text: &str) {
        let font = FontRef::new(&self.fonts[bold as usize]).expect("шрифт");
        let map = font.charmap();
        let metrics = font.glyph_metrics(Size::new(size), LocationRef::default());
        let mut pen = x;
        let glyphs = text
            .chars()
            .map(|c| {
                let id = map.map(c).unwrap_or_default();
                let at = (id.to_u32(), pen, y);
                pen += metrics.advance_width(id).unwrap_or(0.0);
                at
            })
            .collect();
        self.ops.push(Op::Text(bold, size, color, glyphs));
    }

    pub(crate) fn rect(&mut self, rect: [f64; 4], radius: f64, color: [u8; 4]) {
        self.ops.push(Op::Rect(rect, radius, color));
    }

    pub(crate) fn card(&mut self, rect: [f64; 4]) {
        let [x, y, w, h] = rect;
        self.rect(rect, 14.0, [46, 50, 78, 255]);
        self.rect([x + 1.0, y + 1.0, w - 2.0, h - 2.0], 13.0, [19, 22, 38, 255]);
    }
}

pub fn build(skin_path: Option<String>) -> Home {
    // Segoe UI есть только на Windows; на macOS берём Arial.
    let dir = if cfg!(windows) { r"C:\Windows\Fonts" } else { "/System/Library/Fonts/Supplemental" };
    let [regular, bold] = if cfg!(windows) { ["segoeui.ttf", "segoeuib.ttf"] } else { ["Arial.ttf", "Arial Bold.ttf"] };
    let font = |name: &str| std::fs::read(format!("{dir}/{name}")).expect("системный шрифт");
    let skin = skin_path
        .and_then(|p| image::open(p).ok())
        .map(|i| i.crop_imm(83, 172, 115, 230).to_rgba8())
        .map(|i| { let (w, h) = i.dimensions(); (i.into_raw(), w, h) })
        .unwrap_or_else(|| (vec![200; 115 * 230 * 4], 115, 230));
    let mut home = Home { ops: Vec::new(), fonts: [font(regular), font(bold)], skin };
    let (white, dim, green, red) = ([240, 240, 250, 255], [150, 154, 180, 255], [125, 225, 170, 255], [255, 120, 140, 255]);
    home.rect([0.0, 0.0, W as f64, H as f64], 0.0, [9, 11, 22, 255]);
    let mut seed = 0x9E37_79B9u32;
    for _ in 0..140 {
        let mut next = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed };
        let (x, y) = ((next() % W) as f64, (next() % H) as f64);
        home.rect([x, y, 2.0, 2.0], 1.0, [255, 255, 255, 60 + (next() % 120) as u8]);
    }
    home.text(48.0, 24.0, 13.0, white, true, "StarDust Launcher");
    home.text(72.0, 70.0, 18.0, white, true, "69 nikki");
    home.rect([17.0, 50.0, 42.0, 42.0], 10.0, [200, 80, 180, 255]);
    for (x, w, label) in [(897.0, 104.0, "Настройки"), (1007.0, 75.0, "Выйти")] {
        home.card([x, 54.0, w, 36.0]);
        home.text(x as f32 + 14.0, 77.0, 13.0, white, true, label);
    }
    home.card([264.0, 116.0, 814.0, 117.0]);
    home.text(285.0, 158.0, 23.0, white, true, "Всё готово к приключению");
    home.text(285.0, 190.0, 15.0, dim, false, "Нажми «Играть» — мы всё подготовим сами и запустим игру под твоим именем. Ничего настраивать");
    home.text(285.0, 211.0, 15.0, dim, false, "не нужно.");
    home.card([264.0, 247.0, 814.0, 71.0]);
    home.text(283.0, 277.0, 15.0, white, true, "Новости!");
    home.text(283.0, 298.0, 13.0, dim, false, "Начиная с этой версии лаунчера в новостях будет информация о нововведениях и изменениях");
    for x in [264.0, 539.0, 815.0] {
        home.card([x, 333.0, 263.0, 144.0]);
    }
    for (x, title) in [(284.0, "СТАТИСТИКА"), (560.0, "СЕРВЕР"), (835.0, "СБОРКА")] {
        home.text(x, 358.0, 11.0, dim, true, title);
    }
    home.text(284.0, 391.0, 19.0, white, true, "40ч 56м");
    home.text(284.0, 408.0, 11.0, dim, false, "В ИГРЕ");
    home.text(284.0, 440.0, 19.0, white, true, "13.12 01:17");
    home.text(284.0, 457.0, 11.0, dim, false, "ПОСЛЕДНИЙ ЗАХОД");
    home.text(560.0, 391.0, 19.0, green, true, "Онлайн ·");
    home.text(652.0, 391.0, 19.0, red, true, "428мс");
    home.text(560.0, 440.0, 19.0, white, true, "3/40");
    home.text(560.0, 457.0, 11.0, dim, false, "ИГРОКОВ");
    home.text(835.0, 391.0, 19.0, white, true, "Всего модов: 111");
    home.text(835.0, 408.0, 11.0, dim, false, "Опциональных: 4 из 5");
    home.rect([264.0, 490.0, 814.0, 104.0], 14.0, [35, 195, 135, 255]);
    home.text(625.0, 550.0, 23.0, white, true, "Играть");
    home.card([69.0, 464.0, 126.0, 35.0]);
    home.text(86.0, 486.0, 13.0, white, true, "Кастомизация");
    home
}
