use crate::skin::*;

/// На машине с GPU кадр обязан идти через него, а не молча через fallback.
#[test]
fn gpu_adapter_renders_silhouette() {
    assert!(super::context::context().is_some(), "wgpu-адаптер не создан");
    let (texture, _) = SkinTexture::load_with_model();
    let bitmap = render_pose_bitmap(&texture, SkinModel::Classic, Pose::default(), None, 1);
    let covered = bitmap.pixels.chunks_exact(4).filter(|p| p[3] == 255).count();
    assert!(covered > 5_000, "силуэт пуст: {covered}");
    assert_eq!(bitmap.pixels[3], 0, "фон прозрачный");
}
