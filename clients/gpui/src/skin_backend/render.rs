use super::*;

// ── Элементы ─────────────────────────────────────────────────────

/// Кадр одним квадом `img()`.
pub fn image_element(frame: std::sync::Arc<RenderImage>) -> impl IntoElement {
    gpui::img(ImageSource::Render(frame))
        .w(px(VIEW_W))
        .h(px(VIEW_H))
        .object_fit(gpui::ObjectFit::Fill)
}

/// Тик анимации: пока viewer активен, GPUI запрашивает следующий кадр.
pub fn tick_element(element: impl IntoElement) -> impl IntoElement {
    element.into_any_element().with_animation(
        "skin-tick",
        gpui::Animation::new(Duration::from_millis(16)).repeat(),
        |element, _| element,
    )
}

/// Отрендерить позу в кадр (тот же путь, что у ReferenceBackend).
pub fn render_frame(
    texture: &SkinTexture,
    _model: SkinModel,
    skeleton: &mc_model::Skeleton,
    pose: Pose,
    cape: Option<&CapeTexture>,
    supersample: u32,
) -> std::sync::Arc<RenderImage> {
    let bitmap = skin::render_skeleton_bitmap(texture, skeleton, pose, cape, supersample);
    let mut bgra = bitmap.pixels;
    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bgra)
        .expect("размер согласован");
    std::sync::Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]))
}
