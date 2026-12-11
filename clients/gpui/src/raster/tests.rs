use super::*;
use gpui::rgb;

#[test]
fn png_has_valid_signature_and_size() {
    let bitmap = Bitmap::filled(4, 3, color(rgb(0xff0000)));
    let png = bitmap.encode_png();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let decoded = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .unwrap()
        .to_rgba8();
    assert_eq!((decoded.width(), decoded.height()), (4, 3));
    assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
}

#[test]
fn fill_quad_paints_inside_only() {
    let mut bitmap = Bitmap::new(10, 10);
    bitmap.fill_quad(
        [(2., 2.), (8., 2.), (8., 8.), (2., 8.)],
        [255, 255, 255, 255],
    );
    assert_eq!(bitmap.pixels[0], 0, "левый верхний угол вне квада");
    let index = ((5 * 10 + 5) * 4) as usize;
    assert_eq!(bitmap.pixels[index], 255, "центр закрашен");
    // Z-buffer: ближний квад выигрывает при любом порядке отрисовки.
    let near = [(3., 3.), (7., 3.), (7., 7.), (3., 7.)];
    let far = [(2., 2.), (8., 2.), (8., 8.), (2., 8.)];
    let mut near_first = Bitmap::new(10, 10);
    near_first.fill_quad_z(near, [5.; 4], [255, 0, 0, 255]);
    near_first.fill_quad_z(far, [9.; 4], [0, 0, 255, 255]);
    let mut far_first = Bitmap::new(10, 10);
    far_first.fill_quad_z(far, [9.; 4], [0, 0, 255, 255]);
    far_first.fill_quad_z(near, [5.; 4], [255, 0, 0, 255]);
    for bitmap in [&near_first, &far_first] {
        assert_eq!(&bitmap.pixels[index..index + 4], &[255, 0, 0, 255], "центр - ближний");
        let corner = ((2 * 10 + 2) * 4) as usize;
        assert_eq!(&bitmap.pixels[corner..corner + 4], &[0, 0, 255, 255], "угол - дальний");
    }
}

#[test]
fn downsample_averages_four_pixels() {
    let mut bitmap = Bitmap::new(2, 2);
    bitmap.set(0, 0, [255, 0, 0, 255]);
    bitmap.set(1, 0, [255, 0, 0, 255]);
    bitmap.set(0, 1, [0, 0, 255, 255]);
    bitmap.set(1, 1, [0, 0, 255, 255]);
    let small = bitmap.downsample(2);
    // Целочисленное среднее: (255+255+0+0)/4 = 127.
    assert_eq!(small.pixels, [127, 0, 127, 255]);
}
