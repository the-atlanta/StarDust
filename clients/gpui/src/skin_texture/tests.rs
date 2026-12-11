use super::*;

#[test]
fn legacy_normalization_mirrors_faces_into_bottom_half() {
    // Верхняя половина 64×32: один маркерный пиксель в источнике второй строки таблицы.
    let mut top = vec![(0u8, 0u8, 0u8, 0u8); WIDTH * 32];
    top[20 * WIDTH + 0] = (255, 0, 0, 255);
    let out = normalize_legacy(top);
    // Запись [0,20,24,32,4,12]: dst x = 0+24+(4-1-0)=27, y=52.
    assert_eq!(out[52 * WIDTH + 27], (255, 0, 0, 255));
    // Верхняя половина сохранена.
    assert_eq!(out[20 * WIDTH], (255, 0, 0, 255));
    // Slim-детект по сырым пикселям (vendor detectSlimModel):
    // прозрачная колонка x=46 в левом рукаве -> slim, иначе classic.
    let mut slim = vec![(0u8, 0u8, 0u8, 255); WIDTH * HEIGHT];
    for y in 52..64 {
        slim[y * WIDTH + 46].3 = 0;
    }
    assert!(detect_slim_raw(&slim, WIDTH, HEIGHT));
    let mut classic = slim.clone();
    classic[52 * WIDTH + 46].3 = 255;
    assert!(!detect_slim_raw(&classic, WIDTH, HEIGHT));
}
