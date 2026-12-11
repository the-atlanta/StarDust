use super::*;

impl Bitmap {
    /// Заливка квада с z-тестом: глубина пикселя интерполируется
    /// перспективно-корректно (1/depth по барицентрическим весам
    /// треугольников); фрагмент пишется только если ближе сохранённого.
    /// Настоящая окклюзия объектов независимо от порядка граней.
    pub fn fill_quad_z(
        &mut self,
        quad: [(f32, f32); 4],
        corner_depths: [f32; 4],
        color: [u8; 4],
    ) {
        if color[3] == 0 {
            return;
        }
        for tri in [[0usize, 1, 2], [0, 2, 3]] {
            let p = [quad[tri[0]], quad[tri[1]], quad[tri[2]]];
            let d = [corner_depths[tri[0]], corner_depths[tri[1]], corner_depths[tri[2]]];
            if d.iter().any(|v| !v.is_finite() || *v <= 0.) {
                continue;
            }
            let area = edge(p[0], p[1], p[2].0, p[2].1);
            if area.abs() < 1e-6 {
                continue;
            }
            let min_x = p.iter().map(|c| c.0).fold(f32::MAX, f32::min);
            let max_x = p.iter().map(|c| c.0).fold(f32::MIN, f32::max);
            let min_y = p.iter().map(|c| c.1).fold(f32::MAX, f32::min);
            let max_y = p.iter().map(|c| c.1).fold(f32::MIN, f32::max);
            let x0 = (min_x.floor() as i32).max(0);
            let x1 = (max_x.ceil() as i32).min(self.width as i32);
            let y0 = (min_y.floor() as i32).max(0);
            let y1 = (max_y.ceil() as i32).min(self.height as i32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let point = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = edge(p[1], p[2], point.0, point.1) / area;
                    let w1 = edge(p[2], p[0], point.0, point.1) / area;
                    let w2 = edge(p[0], p[1], point.0, point.1) / area;
                    if w0 < 0. || w1 < 0. || w2 < 0. {
                        continue;
                    }
                    let depth = 1. / (w0 / d[0] + w1 / d[1] + w2 / d[2]);
                    let index = (y * self.width as i32 + x) as usize;
                    if depth < self.depth[index] {
                        self.depth[index] = depth;
                        self.blend(x, y, color);
                    }
                }
            }
        }
    }

    /// Заливка выпуклого четырёхугольника (координаты в пикселях буфера).
    pub fn fill_quad(&mut self, quad: [(f32, f32); 4], color: [u8; 4]) {
        if color[3] == 0 {
            return;
        }
        let mut min_x = f32::MAX;
        let mut max_x = f32::MIN;
        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;
        for (x, y) in quad {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        let x0 = (min_x.floor() as i32).max(0);
        let x1 = (max_x.ceil() as i32).min(self.width as i32);
        let y0 = (min_y.floor() as i32).max(0);
        let y1 = (max_y.ceil() as i32).min(self.height as i32);

        // Ориентация многоугольника: внутри все рёберные функции одного знака.
        let area = edge(quad[0], quad[1], quad[2].0, quad[2].1);
        if area.abs() < 0.0001 {
            return;
        }
        let sign = area.signum();

        for y in y0..y1 {
            for x in x0..x1 {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let mut inside = true;
                for i in 0..4 {
                    let a = quad[i];
                    let b = quad[(i + 1) % 4];
                    if sign * edge(a, b, px, py) < -0.0001 {
                        inside = false;
                        break;
                    }
                }
                if inside {
                    self.blend(x, y, color);
                }
            }
        }
    }

    /// Размытие (три прохода box blur ≈ гаусс), как CSS `filter: blur(r)`.
    /// Считается по premultiplied alpha, чтобы не было тёмной каймы.
    pub fn blur(&mut self, radius: u32) {
        if radius == 0 { return; }
        let w = self.width as usize; let h = self.height as usize;
        // premultiply
        let mut buf: Vec<f32> = Vec::with_capacity(w*h*4);
        for px in self.pixels.chunks_exact(4) {
            let a = px[3] as f32 / 255.;
            buf.extend_from_slice(&[px[0] as f32*a, px[1] as f32*a, px[2] as f32*a, px[3] as f32]);
        }
        let mut tmp = vec![0f32; buf.len()];
        let r = radius as isize;
        let norm = 1. / (2*r+1) as f32;
        for _ in 0..3 {
            // horizontal
            for y in 0..h {
                for x in 0..w {
                    let mut acc = [0f32;4];
                    for dx in -r..=r {
                        let sx = (x as isize + dx).clamp(0, w as isize - 1) as usize;
                        let i = (y*w + sx)*4;
                        for c in 0..4 { acc[c] += buf[i+c]; }
                    }
                    let o = (y*w + x)*4;
                    for c in 0..4 { tmp[o+c] = acc[c]*norm; }
                }
            }
            // vertical
            for y in 0..h {
                for x in 0..w {
                    let mut acc = [0f32;4];
                    for dy in -r..=r {
                        let sy = (y as isize + dy).clamp(0, h as isize - 1) as usize;
                        let i = (sy*w + x)*4;
                        for c in 0..4 { acc[c] += tmp[i+c]; }
                    }
                    let o = (y*w + x)*4;
                    for c in 0..4 { buf[o+c] = acc[c]*norm; }
                }
            }
        }
        // unpremultiply
        for (i, px) in self.pixels.chunks_exact_mut(4).enumerate() {
            let a = buf[i*4+3];
            let alpha = (a / 255.).max(1e-4);
            px[0] = (buf[i*4]/alpha).clamp(0.,255.) as u8;
            px[1] = (buf[i*4+1]/alpha).clamp(0.,255.) as u8;
            px[2] = (buf[i*4+2]/alpha).clamp(0.,255.) as u8;
            px[3] = a.clamp(0.,255.) as u8;
        }
    }
}

pub(crate) fn edge(a: (f32, f32), b: (f32, f32), x: f32, y: f32) -> f32 {
    (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0)
}
