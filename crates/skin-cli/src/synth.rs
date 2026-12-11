//! Синтетические эталонные скины: у каждой грани свой цвет, шахматка и белый
//! маркер в левом верхнем углу, поэтому перевёрнутая или смещённая развёртка
//! видна сразу. Чужие скины в эталоны не попадают.

use std::path::Path;

const FACES: [[u8; 3]; 6] = [[220, 60, 60], [60, 160, 70], [60, 90, 210], [220, 170, 40], [150, 70, 190], [40, 170, 180]];

struct Canvas {
    height: u32,
    pixels: Vec<u8>,
}

impl Canvas {
    fn set(&mut self, x: u32, y: u32, [r, g, b]: [u8; 3]) {
        if x < 64 && y < self.height {
            let at = ((y * 64 + x) * 4) as usize;
            self.pixels[at..at + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }

    /// Развёртка бокса w×h×d с началом (u, v). sparse - только полосы (overlay).
    fn part(&mut self, [u, v]: [u32; 2], [w, h, d]: [u32; 3], tone: u32, sparse: bool) {
        let faces = [
            [u, v + d, d, h],
            [u + d, v + d, w, h],
            [u + d + w, v + d, d, h],
            [u + 2 * d + w, v + d, w, h],
            [u + d, v, w, d],
            [u + d + w, v, w, d],
        ];
        for (face, [x0, y0, fw, fh]) in faces.into_iter().enumerate() {
            for y in 0..fh {
                for x in 0..fw {
                    if sparse && !(y % 5 == 0 || (x + y) % 7 == 0) {
                        continue;
                    }
                    let shade = 100 - tone * 8 - 18 * ((x + y) % 2);
                    let color = FACES[face].map(|c| (u32::from(c) * shade / 100) as u8);
                    let marker = x == 0 && y == 0;
                    self.set(x0 + x, y0 + y, if marker { [255; 3] } else { color });
                }
            }
        }
    }
}

fn skin(height: u32, arm: u32, head_only: bool) -> Vec<u8> {
    let mut c = Canvas { height, pixels: vec![0; (64 * height * 4) as usize] };
    c.part([0, 0], [8, 8, 8], 0, false);
    c.part([32, 0], [8, 8, 8], 1, true);
    if !head_only {
        c.part([16, 16], [8, 12, 4], 2, false);
        c.part([40, 16], [arm, 12, 4], 3, false);
        c.part([0, 16], [4, 12, 4], 4, false);
    }
    if height == 64 && !head_only {
        {
            c.part([32, 48], [arm, 12, 4], 3, false);
            c.part([16, 48], [4, 12, 4], 4, false);
        }
        for (at, w) in [([16, 32], 8), ([40, 32], arm), ([48, 48], arm), ([0, 32], 4), ([0, 48], 4)] {
            c.part(at, [w, 12, 4], 1, true);
        }
    }
    c.pixels
}

/// Кожа без слоя шляпы (он закрыл бы лицо), синие глаза и красный рот.
fn face(mut pixels: Vec<u8>) -> Vec<u8> {
    let mut paint = |x: usize, y: usize, w: usize, h: usize, color: [u8; 4]| {
        for row in y..y + h {
            for col in x..x + w {
                pixels[(row * 64 + col) * 4..][..4].copy_from_slice(&color);
            }
        }
    };
    paint(32, 0, 32, 16, [0; 4]);
    paint(8, 8, 8, 8, [214, 160, 128, 255]);
    paint(9, 12, 2, 1, [30, 60, 160, 255]);
    paint(13, 12, 2, 1, [30, 60, 160, 255]);
    paint(11, 14, 2, 1, [150, 50, 50, 255]);
    pixels
}

pub fn write_all(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut cape = Canvas { height: 32, pixels: vec![0; 64 * 32 * 4] };
    cape.part([0, 0], [10, 16, 1], 0, false);
    let list = [
        ("classic", 64, skin(64, 4, false)),
        ("slim", 64, skin(64, 3, false)),
        ("legacy", 32, skin(32, 4, false)),
        ("floating", 64, skin(64, 4, true)),
        ("cape", 32, cape.pixels),
        ("face", 64, face(skin(64, 4, false))),
    ];
    for (name, height, pixels) in list {
        let path = dir.join(format!("{name}.png"));
        image::RgbaImage::from_raw(64, height, pixels)
            .ok_or("размер скина")?
            .save(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let feature = |u: u32| format!(r#"{{"rect":[{u},12,2,1],"cover":[10,10]}}"#);
    let markup = format!(
        r#"{{"version":1,"face":{{"cheek_l":{{"rect":[12.8,14.4,3.2,1.6],"cover":[10,10],"blush":[255,128,150]}},"cheek_r":{{"rect":[8,14.4,3.2,1.6],"cover":[10,10],"blush":[255,128,150]}},"lash":[40,10,10],"eye_l":{},"eye_r":{},"mouth":{{"rect":[11,14,2,1],"cover":[10,10],"inside":[9,9]}}}}}}"#,
        feature(13),
        feature(9)
    );
    std::fs::write(dir.join("face.skinmarkup.json"), markup).map_err(|e| e.to_string())
}
