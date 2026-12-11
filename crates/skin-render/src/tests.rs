use skin_core::math::Xform;
use skin_core::mesh::Mesh;
use skin_core::rig::Rig;
use skin_core::skin::{Skin, Texture};

use crate::{Camera, Draw, Renderer};

#[test]
fn renders_a_silhouette() {
    let texture = Texture { width: 64, height: 64, pixels: vec![200; 64 * 64 * 4] };
    let skin = Skin::new(texture, Some(false)).expect("скин");
    let rig = Rig::player(false);
    let mesh = Mesh::player(&rig, &skin, false);
    let posed = mesh.posed(&rig.skin_matrices(&rig.rest_pose(), Xform::IDENTITY));
    let renderer = Renderer::new().expect("GPU");
    let avatar = renderer.avatar(&skin, None).expect("avatar");
    let draw = Draw { avatar: &avatar, mesh: &mesh, posed: &posed, cape: None };
    let frame = renderer.render(&[draw], &Camera::default(), 120, 170, None).expect("кадр");
    let covered = frame.pixels.chunks_exact(4).filter(|p| p[3] > 0).count();
    assert!(covered > 2000, "{covered}");
    assert_eq!(frame.pixels[3], 0);
}
