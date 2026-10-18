// R2 bench: RSS cost of text stacks. Each scenario = fresh process.
// RSS from /proc/self/statm (resident pages * 4096).

use std::fs;

const FONT_PATH: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf";

fn rss_kb() -> u64 {
    let s = fs::read_to_string("/proc/self/statm").unwrap();
    let pages: u64 = s.split_whitespace().nth(1).unwrap().parse().unwrap();
    pages * 4
}

fn mark(label: &str, base: u64) {
    let now = rss_kb();
    println!("  {:<42} RSS {:>6} KiB  (delta {:>+6} KiB)", label, now, now as i64 - base as i64);
}

fn sample_paragraph() -> String {
    // Realistic launcher UI text: Latin + Cyrillic mix.
    let unit = "StarDust Launcher — синхронизация модов: скачано 128/512 МиБ, скорость 4.2 МБ/с. \
                Игрок Nika_2026 вошёл на сервер. Версия NeoForge 21.1.77, Java 21.0.4. \
                Нажмите «Играть», чтобы запустить сборку. Ошибка сети: повтор через 30 секунд… ";
    unit.repeat(3)
}

fn long_text() -> String {
    sample_paragraph().repeat(20) // ~ 10+ KB of mixed text
}

fn glyph_charset() -> Vec<char> {
    let mut v: Vec<char> = (0x20u8..0x7Fu8).map(|c| c as char).collect(); // ASCII
    v.extend((0x0400u32..0x0460u32).filter_map(char::from_u32)); // Cyrillic
    v
}

fn main() {
    let scenario = std::env::args().nth(1).unwrap_or_default();
    let base = rss_kb();
    println!("[{scenario}] baseline RSS {base} KiB");

    match scenario.as_str() {
        "baseline" => {}

        "parse" => {
            let data = fs::read(FONT_PATH).unwrap();
            mark("font bytes loaded", base);
            let face = ttf_parser::Face::parse(&data, 0).unwrap();
            let n = face.number_of_glyphs();
            let h = face.units_per_em();
            mark(&format!("ttf-parser parsed ({n} glyphs, upem {h})"), base);
            let mut acc = 0u32;
            for gid in 0..face.number_of_glyphs() {
                if let Some(w) = face.glyph_hor_advance(ttf_parser::GlyphId(gid)) { acc += w as u32; }
            }
            mark(&format!("walked advances (sum {acc})"), base);
        }

        "fontdue" => {
            let data = fs::read(FONT_PATH).unwrap();
            let font = fontdue::Font::from_bytes(&data[..], fontdue::FontSettings::default()).unwrap();
            mark("fontdue font loaded", base);
            let charset = glyph_charset();
            let mut bitmap_bytes = 0usize;
            for &size in &[14.0f32, 20.0] {
                for &c in &charset {
                    let (m, bmp) = font.rasterize(c, size);
                    bitmap_bytes += bmp.len() + std::mem::size_of_val(&m);
                }
            }
            mark(&format!("rasterized {} glyphs x2 sizes ({} KiB bitmaps)", charset.len(), bitmap_bytes/1024), base);
            let mut cache: Vec<Vec<u8>> = Vec::new();
            for &c in &charset {
                let (_, bmp) = font.rasterize(c, 20.0);
                cache.push(bmp);
            }
            mark(&format!("cache holds {} rasters @20px", cache.len()), base);
        }

        "abglyph" => {
            // egui's stack: owned_ttf_parser + ab_glyph_rasterizer, lazy per-glyph
            use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
            let data = fs::read(FONT_PATH).unwrap();
            let font = FontVec::try_from_vec(data).unwrap();
            mark("ab_glyph font loaded", base);
            let charset = glyph_charset();
            let mut cache: Vec<Vec<u8>> = Vec::new();
            for &c in &charset {
                let scaled = font.as_scaled(PxScale::from(20.0));
                let gid = scaled.glyph_id(c);
                if let Some(out) = font.outline_glyph(ab_glyph::Glyph { id: gid, scale: PxScale::from(20.0), position: ab_glyph::point(0.0, 0.0) }) {
                    let mut img = vec![0u8; out.px_bounds().width() as usize * out.px_bounds().height() as usize];
                    out.draw(|x, y, v| { img[y as usize * out.px_bounds().width() as usize + x as usize] = (v * 255.0) as u8; });
                    cache.push(img);
                }
            }
            mark(&format!("rasterized+cached {} glyphs @20px ({} KiB)", cache.len(), cache.iter().map(Vec::len).sum::<usize>()/1024), base);
        }

        "swash" => {
            use swash::scale::{Render, ScaleContext, Source, StrikeWith};
            use swash::shape::{ShapeContext, Direction};
            use swash::text::Script;
            use swash::FontRef;
            let data = fs::read(FONT_PATH).unwrap();
            let font = FontRef::from_index(&data, 0).unwrap();
            mark("swash fontref", base);
            let text = long_text();
            let mut shaper_ctx = Box::new(ShapeContext::new());
            let mut shaper = shaper_ctx.builder(font)
                .script(Script::Cyrillic).direction(Direction::LeftToRight).size(14.0).build();
            let mut glyphs = 0usize;
            shaper.add_str(&text);
            shaper.shape_with(|c| glyphs += c.glyphs.len());
            mark(&format!("shaped {glyphs} glyphs"), base);
            let mut scale_ctx = ScaleContext::new();
            let mut scaler = scale_ctx.builder(font).size(20.0).hint(true).build();
            let charset = glyph_charset();
            let mut rendered = 0usize;
            for &c in &charset {
                let gid = font.charmap().map(c);
                if Render::new(&[Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline])
                    .render(&mut scaler, gid.into()).is_some() { rendered += 1; }
            }
            mark(&format!("rendered {rendered}/{} glyphs @20px", charset.len()), base);
        }

        "rustybuzz" => {
            let data = fs::read(FONT_PATH).unwrap();
            let face = rustybuzz::Face::from_slice(&data, 0).unwrap();
            mark("rustybuzz face", base);
            let text = long_text();
            let mut buf = rustybuzz::UnicodeBuffer::new();
            buf.push_str(&text);
            buf.set_direction(rustybuzz::Direction::LeftToRight);
            buf.set_script(rustybuzz::script::CYRILLIC);
            let out = rustybuzz::shape(&face, &[], buf);
            mark(&format!("shaped {} glyphs", out.len()), base);
        }

        "cosmic" => {
            let mut fs_ = cosmic_text::FontSystem::new(); // loads fontdb (system fonts)
            mark("FontSystem::new (fontdb scan)", base);
            let mut swash_cache = cosmic_text::SwashCache::new();
            let metrics = cosmic_text::Metrics::new(14.0, 20.0);
            let mut buf = cosmic_text::Buffer::new(&mut fs_, metrics);
            let text = long_text();
            buf.set_size(Some(400.0), None);
            buf.set_text(&text, &cosmic_text::Attrs::new(), cosmic_text::Shaping::Advanced, None);
            mark("buffer set_text", base);
            buf.shape_until_scroll(&mut fs_, false);
            mark("shaped+layout", base);
            let mut imgs = 0usize;
            for run in buf.layout_runs() {
                for g in run.glyphs.iter() {
                    let phys = g.physical((0., 0.), 1.0);
                    if swash_cache.get_image(&mut fs_, phys.cache_key).is_some() { imgs += 1; }
                }
            }
            mark(&format!("rasterized {imgs} glyph images via SwashCache"), base);
        }

        "cosmic1" => {
            // cosmic-text with a single embedded font — no system fontdb scan
            let data = fs::read(FONT_PATH).unwrap();
            let mut fs_ = cosmic_text::FontSystem::new_with_fonts([
                cosmic_text::fontdb::Source::Binary(std::sync::Arc::new(data)),
            ]);
            mark("FontSystem 1 embedded font", base);
            let mut swash_cache = cosmic_text::SwashCache::new();
            let metrics = cosmic_text::Metrics::new(14.0, 20.0);
            let mut buf = cosmic_text::Buffer::new(&mut fs_, metrics);
            let text = long_text();
            buf.set_size(Some(400.0), None);
            buf.set_text(&text, &cosmic_text::Attrs::new(), cosmic_text::Shaping::Advanced, None);
            buf.shape_until_scroll(&mut fs_, false);
            mark("shaped+layout", base);
            let mut imgs = 0usize;
            for run in buf.layout_runs() {
                for g in run.glyphs.iter() {
                    let phys = g.physical((0., 0.), 1.0);
                    if swash_cache.get_image(&mut fs_, phys.cache_key).is_some() { imgs += 1; }
                }
            }
            mark(&format!("rasterized {imgs} glyph images"), base);
        }

        "seg" => {
            use unicode_segmentation::UnicodeSegmentation;
            let text = long_text();
            let g: Vec<&str> = text.graphemes(true).collect();
            mark(&format!("{} graphemes from {} B text", g.len(), text.len()), base);
            let w: Vec<&str> = text.split_word_bounds().collect();
            mark(&format!("{} word bounds", w.len()), base);
        }

        "atlas" => {
            // glyph atlas: alpha-8 vs RGBA textures of typical sizes, fully dirtied
            let arg = std::env::args().nth(2).unwrap_or("2048".into());
            let side: usize = arg.parse().unwrap();
            for fmt in ["A8", "RGBA"] {
                let bpp = if fmt == "A8" { 1 } else { 4 };
                let mut tex = vec![0u8; side * side * bpp];
                for (i, b) in tex.iter_mut().enumerate() { *b = (i & 0xFF) as u8; }
                mark(&format!("atlas {side}x{side} {fmt} ({} KiB alloc)", tex.len()/1024), base);
                std::hint::black_box(&tex);
            }
        }

        "atlas2" => {
            // realistic egui-style: one 2048x2048 A8, partially used rows
            let side = 2048usize;
            let mut tex = vec![0u8; side * side];
            let used_rows = 256;
            for b in tex.iter_mut().take(side * used_rows) { *b = 0xAB; }
            mark(&format!("atlas 2048x2048 A8, {used_rows} rows dirtied ({} KiB alloc)", tex.len()/1024), base);
            std::hint::black_box(&tex);
        }

        "taffy" => {
            use taffy::prelude::*;
            let n: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
            let mut t: TaffyTree<()> = TaffyTree::new();
            mark("taffy tree new", base);
            let mut leaves = Vec::new();
            for _ in 0..n {
                let leaf = t.new_leaf(Style {
                    size: Size { width: Dimension::length(100.0), height: Dimension::length(24.0) },
                    ..Default::default()
                }).unwrap();
                leaves.push(leaf);
            }
            let root = t.new_with_children(Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                gap: Size { width: LengthPercentage::length(4.0), height: LengthPercentage::length(4.0) },
                ..Default::default()
            }, &leaves).unwrap();
            mark(&format!("built flex column of {n} leaves"), base);
            t.compute_layout(root, Size::MAX_CONTENT).unwrap();
            mark("computed layout", base);
            let rect = t.layout(root).unwrap();
            println!("    root size: {:.0}x{:.0}", rect.size.width, rect.size.height);
        }

        _ => { eprintln!("unknown scenario"); std::process::exit(2); }
    }

    let mut ru: libc_rusage = unsafe { std::mem::zeroed() };
    unsafe { getrusage(0, &mut ru) };
    println!("  {:<42} peak {} KiB", "ru_maxrss", ru.ru_maxrss);
}

#[repr(C)]
struct libc_rusage {
    ru_utime: [i64; 2], ru_stime: [i64; 2],
    ru_maxrss: i64, _pad: [i64; 13],
}
unsafe extern "C" { fn getrusage(who: i32, usage: *mut libc_rusage) -> i32; }
