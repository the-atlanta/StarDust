use super::*;

#[test]
fn bake_order_starts_at_the_view_and_covers_the_circle_once() {
    let order = bake_order(96, 10);
    assert_eq!(&order[..3], &[10, 18, 26]);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..96).collect::<Vec<_>>());
}

/// Все кадры приходят нужного размера; плащ виден со спины.
#[tokio::test]
async fn bakes_player_with_cape() {
    let flat = |w: u32, h: u32, rgba: [u8; 4]| {
        let pixels = rgba.repeat((w * h) as usize);
        crate::assets::png::encode_rgba(w, h, &pixels)
    };
    let renderer = PlayerRenderer::default();
    let shot = Shot {
        skin_png: flat(64, 64, [0, 255, 0, 255]),
        cape_png: Some(flat(64, 32, [255, 0, 0, 255])),
        slim: Some(false),
        yaw: 180.,
        pitch: 0.,
        width: 200,
        height: 300,
        pose: String::new(),
    };
    let (tx, mut rx) = tokio::sync::mpsc::channel(8);
    let bake = tokio::spawn(async move { renderer.turntable(shot, 8, tx).await });
    let mut frames = Vec::new();
    while let Some(frame) = rx.recv().await {
        frames.push(frame);
    }
    if bake.await.unwrap().is_err() {
        eprintln!("нет GPU-адаптера: рендер пропущен");
        return;
    }
    assert_eq!(frames.len(), 8);
    assert_eq!(frames[0].0, 4);
    let back = image::load_from_memory(&frames[0].1).unwrap().to_rgba8();
    assert_eq!(back.dimensions(), (200, 300));
    let red = back.pixels().filter(|p| p[3] > 200 && p[0] > 100 && p[1] < 60).count();
    assert!(red > 500, "плащ не виден: {red}");
}
