//! Minimal 3D double vector. Operation order is fixed so the Java port
//! performs the exact same IEEE-754 double operations in the same order.
//! No transcendental functions: square root uses a fixed-iteration Newton
//! refinement so both sides agree bit-for-bit.

#[derive(Clone, Copy)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Vec3 { x, y, z }
    }

    pub fn add_scaled_assign(&mut self, o: &Vec3, k: f64) {
        self.x += o.x * k;
        self.y += o.y * k;
        self.z += o.z * k;
    }

    pub fn scale_assign(&mut self, k: f64) {
        self.x *= k;
        self.y *= k;
        self.z *= k;
    }

    #[allow(dead_code)]
    pub fn dot(&self, o: &Vec3) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn length_sq(&self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }

    pub fn distance_sq(&self, o: &Vec3) -> f64 {
        let dx = self.x - o.x;
        let dy = self.y - o.y;
        let dz = self.z - o.z;
        dx * dx + dy * dy + dz * dz
    }

    #[allow(dead_code)]
    pub fn lerp(&self, o: &Vec3, t: f64) -> Vec3 {
        Vec3::new(
            self.x + (o.x - self.x) * t,
            self.y + (o.y - self.y) * t,
            self.z + (o.z - self.z) * t,
        )
    }

    /// Deterministic sqrt: Newton refinement from a fixed initial guess,
    /// 6 iterations, only + - * / involved. Identical on both sides.
    pub fn sqrt_newton(v: f64) -> f64 {
        if v <= 0.0 {
            return 0.0;
        }
        let mut g = if v >= 1.0 { v } else { 1.0 };
        for _ in 0..6 {
            g = 0.5 * (g + v / g);
        }
        g
    }

    /// Returns a normalized copy; zero vector maps to zero vector.
    pub fn normalized(&self) -> Vec3 {
        let ls = self.length_sq();
        if ls == 0.0 {
            return Vec3::new(0.0, 0.0, 0.0);
        }
        let inv = 1.0 / Self::sqrt_newton(ls);
        Vec3::new(self.x * inv, self.y * inv, self.z * inv)
    }

    /// Reflect the component against +/- bound; returns true if bounced.
    pub fn bounce_axis(pos: &mut [f64; 3], vel: &mut [f64; 3], axis: usize, bound: f64) -> bool {
        if pos[axis] > bound {
            pos[axis] = bound;
            vel[axis] = -vel[axis];
            true
        } else if pos[axis] < -bound {
            pos[axis] = -bound;
            vel[axis] = -vel[axis];
            true
        } else {
            false
        }
    }
}

/// Java Math.round(double) equivalent: floor(x + 0.5) as i64.
pub fn round_half_up(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}
