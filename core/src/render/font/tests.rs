use super::*;

#[test]
fn unihex_line_is_trimmed_and_measured() {
    let line = format!("2605:{}", "0180".repeat(16));
    let (c, glyph) = load::hex_glyph(&line).unwrap();
    assert_eq!(c, '★');
    assert_eq!((glyph.dots.len(), glyph.advance), (32, 4));
    assert_eq!(glyph.dots[0], (0, 0));
}

#[test]
fn run_is_drawn_with_color_and_shadow() {
    let glyph = Glyph { dots: vec![(0, 0)], dot: 2, advance: 4 };
    let glyphs = HashMap::from([('a', glyph)]);
    let runs = [Run { text: "a".into(), color: [200, 100, 40], end_color: None }];
    let image = image::load_from_memory(&draw(&glyphs, &runs, 2)).unwrap().to_rgba8();
    assert_eq!(image.dimensions(), (6, 20));
    assert_eq!(image.get_pixel(0, 0).0, [200, 100, 40, 255]);
    assert_eq!(image.get_pixel(2, 2).0, [50, 25, 10, 255]);
}
