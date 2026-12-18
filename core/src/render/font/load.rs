//! Поиск jar клиента и разбор провайдеров шрифта.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Glyph;

type Zip = zip::ZipArchive<Cursor<Vec<u8>>>;

/// Все клиентские jar `versions/<v>/<v>.jar` с каталогом assets их игры.
fn jars(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if entry.file_name() == "versions" {
            for version in std::fs::read_dir(&path).into_iter().flatten().flatten() {
                let name = version.file_name().to_string_lossy().into_owned();
                let jar = version.path().join(format!("{name}.jar"));
                if jar.is_file() {
                    out.push((jar, dir.join("assets")));
                }
            }
        } else if depth > 0 {
            jars(&path, depth - 1, out);
        }
    }
}

fn open(bytes: Vec<u8>) -> Option<Zip> {
    zip::ZipArchive::new(Cursor::new(bytes)).ok()
}

fn read(zip: &mut Zip, name: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut out).ok()?;
    Some(out)
}

pub fn glyphs(data_dir: &Path) -> Option<HashMap<char, Glyph>> {
    let mut found = Vec::new();
    jars(data_dir, 4, &mut found);
    // Самый свежий клиент первым.
    found.sort_by_key(|(jar, _)| std::fs::metadata(jar).and_then(|m| m.modified()).ok());
    for (jar, assets) in found.into_iter().rev() {
        let Some(mut jar) = std::fs::read(jar).ok().and_then(open) else { continue };
        let mut map = HashMap::new();
        if bitmaps(&mut jar, &mut map).is_none() {
            continue;
        }
        // Без unifont остаются латиница, кириллица и часть значков.
        unifont(&assets, &mut map);
        map.insert(' ', Glyph { dots: Vec::new(), dot: 2, advance: 8 });
        return Some(map);
    }
    None
}

fn bitmaps(jar: &mut Zip, map: &mut HashMap<char, Glyph>) -> Option<()> {
    let json: Value =
        serde_json::from_slice(&read(jar, "assets/minecraft/font/include/default.json")?).ok()?;
    for provider in json["providers"].as_array()? {
        if provider["type"] != "bitmap" {
            continue;
        }
        let file = provider["file"].as_str()?.strip_prefix("minecraft:")?;
        let png = read(jar, &format!("assets/minecraft/textures/{file}"))?;
        let image = image::load_from_memory(&png).ok()?.to_rgba8();
        let rows: Vec<Vec<char>> =
            provider["chars"].as_array()?.iter().filter_map(|r| r.as_str()).map(|r| r.chars().collect()).collect();
        let height = provider["height"].as_u64().unwrap_or(8) as u32;
        let ascent = provider["ascent"].as_i64().unwrap_or(7) as i32;
        let (cw, ch) = (image.width() / rows.first()?.len() as u32, image.height() / rows.len() as u32);
        // Все шрифты игры здесь 1:1 (ячейка = высота).
        if ch != height {
            continue;
        }
        for (row, chars) in rows.iter().enumerate() {
            for (col, &c) in chars.iter().enumerate() {
                if c == '\0' || map.contains_key(&c) {
                    continue;
                }
                let (mut dots, mut width) = (Vec::new(), 0);
                for y in 0..ch {
                    for x in 0..cw {
                        let line = 7 - ascent + y as i32;
                        if image.get_pixel(col as u32 * cw + x, row as u32 * ch + y)[3] > 0 {
                            width = width.max(x + 1);
                            if line >= 0 {
                                dots.push((x as u16 * 2, line as u16 * 2));
                            }
                        }
                    }
                }
                map.insert(c, Glyph { dots, dot: 2, advance: (width as u16 + 1) * 2 });
            }
        }
    }
    Some(())
}

fn unifont(assets: &Path, map: &mut HashMap<char, Glyph>) -> Option<()> {
    let object = |hash: &str| std::fs::read(assets.join("objects").join(&hash[..2]).join(hash)).ok();
    for index in std::fs::read_dir(assets.join("indexes")).ok()?.flatten() {
        let json: Value = serde_json::from_slice(&std::fs::read(index.path()).ok()?).ok()?;
        for name in ["minecraft/font/unifont.zip", "minecraft/font/unifont_pua.zip"] {
            let Some(mut zip) = json["objects"][name]["hash"].as_str().filter(|h| h.len() > 2).and_then(object).and_then(open)
            else {
                continue;
            };
            for i in 0..zip.len() {
                let mut text = String::new();
                if zip.by_index(i).ok()?.read_to_string(&mut text).is_err() {
                    continue;
                }
                for line in text.lines() {
                    if let Some((c, glyph)) = hex_glyph(line) {
                        let _ = map.try_insert(c, glyph);
                    }
                }
            }
        }
    }
    Some(())
}

/// Строка unihex: `КОД:БИТЫ`, 16 строк шириной 8, 16, 24 или 32.
pub(super) fn hex_glyph(line: &str) -> Option<(char, Glyph)> {
    let (code, bits) = line.trim().split_once(':')?;
    let c = char::from_u32(u32::from_str_radix(code, 16).ok()?)?;
    let digits = bits.len() / 16;
    if bits.len() % 16 != 0 || !matches!(digits, 2 | 4 | 6 | 8) {
        return None;
    }
    let width = digits as u32 * 4;
    let mut dots = Vec::new();
    for y in 0..16 {
        let row = u32::from_str_radix(bits.get(y * digits..(y + 1) * digits)?, 16).ok()?;
        for x in 0..width {
            if row >> (width - 1 - x) & 1 == 1 {
                dots.push((x as u16, y as u16));
            }
        }
    }
    // Пустые поля по бокам отрезаются, как в игре.
    let left = dots.iter().map(|d| d.0).min().unwrap_or(0);
    let right = dots.iter().map(|d| d.0 + 1).max().unwrap_or(width as u16);
    dots.iter_mut().for_each(|d| d.0 -= left);
    Some((c, Glyph { dots, dot: 1, advance: (right - left) + 2 }))
}
