use skin_core::math::{self, V3};

#[derive(Clone, Copy)]
pub struct Camera {
    /// Орбита вокруг target, градусы. yaw=0 - камера спереди (+Z).
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: V3,
    pub fov: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { yaw: 0., pitch: 0., distance: 50., target: [0., 16., 0.], fov: 55. }
    }
}

impl Camera {
    pub fn direction(&self) -> V3 {
        let (yaw, pitch) = (self.yaw.to_radians(), self.pitch.to_radians());
        [pitch.cos() * yaw.sin(), pitch.sin(), pitch.cos() * yaw.cos()]
    }

    /// Clip-координаты, reverse-Z, near = 1.
    pub(crate) fn clip(&self, p: V3, aspect: f32) -> [f32; 4] {
        let z = self.direction();
        let x = math::norm(math::cross([0., 1., 0.], z));
        let y = math::cross(z, x);
        let d = math::sub(p, math::add(self.target, math::scale(z, self.distance)));
        let f = 1. / (self.fov.to_radians() / 2.).tan();
        [f / aspect * math::dot(x, d), f * math::dot(y, d), 1., -math::dot(z, d)]
    }
}
