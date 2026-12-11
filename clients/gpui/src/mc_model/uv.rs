use super::*;

/// `createBoxUV(x, y, width, height, depth, layout = "standard")` - дословно.
pub fn create_box_uv(x: f32, y: f32, width: f32, height: f32, depth: f32) -> BoxUV {
    let right_u1 = x;
    let right_u2 = x + depth;
    let front_u1 = x + depth;
    let front_u2 = x + depth + width;
    let left_u1 = x + depth + width;
    let left_u2 = x + depth + width + depth;
    let back_u1 = x + depth + width + depth;
    let back_u2 = x + depth + width + depth + width;

    let side_v1 = y + depth;
    let side_v2 = y + depth + height;
    let top_v1 = y;
    let top_v2 = y + depth;

    BoxUV {
        right: FaceUV { u1: right_u1, v1: side_v1, u2: right_u2, v2: side_v2 },
        front: FaceUV { u1: front_u1, v1: side_v1, u2: front_u2, v2: side_v2 },
        left: FaceUV { u1: left_u1, v1: side_v1, u2: left_u2, v2: side_v2 },
        back: FaceUV { u1: back_u1, v1: side_v1, u2: back_u2, v2: side_v2 },
        top: FaceUV { u1: front_u1, v1: top_v1, u2: front_u2, v2: top_v2 },
        bottom: FaceUV { u1: left_u1, v1: top_v1, u2: left_u1 + width, v2: top_v2 },
    }
}

/// `getClassicSkinUV()` - дословно.
pub fn get_classic_skin_uv() -> SkinUVMap {
    SkinUVMap {
        head: PartUV { inner: create_box_uv(0., 0., 8., 8., 8.), outer: create_box_uv(32., 0., 8., 8., 8.) },
        body: PartUV { inner: create_box_uv(16., 16., 8., 12., 4.), outer: create_box_uv(16., 32., 8., 12., 4.) },
        right_arm: PartUV { inner: create_box_uv(40., 16., 4., 12., 4.), outer: create_box_uv(40., 32., 4., 12., 4.) },
        left_arm: PartUV { inner: create_box_uv(32., 48., 4., 12., 4.), outer: create_box_uv(48., 48., 4., 12., 4.) },
        right_leg: PartUV { inner: create_box_uv(0., 16., 4., 12., 4.), outer: create_box_uv(0., 32., 4., 12., 4.) },
        left_leg: PartUV { inner: create_box_uv(16., 48., 4., 12., 4.), outer: create_box_uv(0., 48., 4., 12., 4.) },
    }
}

/// `getSlimSkinUV()` - дословно.
pub fn get_slim_skin_uv() -> SkinUVMap {
    let classic = get_classic_skin_uv();
    SkinUVMap {
        head: classic.head,
        body: classic.body,
        right_leg: classic.right_leg,
        left_leg: classic.left_leg,
        right_arm: PartUV { inner: create_box_uv(40., 16., 3., 12., 4.), outer: create_box_uv(40., 32., 3., 12., 4.) },
        left_arm: PartUV { inner: create_box_uv(32., 48., 3., 12., 4.), outer: create_box_uv(48., 48., 3., 12., 4.) },
    }
}

/// `getCapeUV()` (model/uv/CapeUV.ts): layout "cape" — front/back swapped
/// относительно standard, чтобы видимая снаружи сторона читалась правильно.
pub fn get_cape_uv() -> BoxUV {
    let standard = create_box_uv(0., 0., 10., 16., 1.);
    BoxUV {
        right: standard.right,
        front: standard.back,
        left: standard.left,
        back: standard.front,
        top: standard.top,
        bottom: standard.bottom,
    }
}

pub fn get_skin_uv(variant: ModelVariant) -> SkinUVMap {
    match variant {
        ModelVariant::Slim => get_slim_skin_uv(),
        ModelVariant::Classic => get_classic_skin_uv(),
    }
}

// ── model/geometry/BoxGeometry.ts: грани ────────────────────────

/// Вершины 6 граней: [sx, sy, sz], position = offset + sign * halfSize.
/// Порядок: Front(+Z), Back(-Z), Left(-X), Right(+X), Top(+Y), Bottom(-Y).
pub const FACE_POSITIONS: [[[f32; 3]; 4]; 6] = [
    [[-1., -1., 1.], [1., -1., 1.], [1., 1., 1.], [-1., 1., 1.]],
    [[1., -1., -1.], [-1., -1., -1.], [-1., 1., -1.], [1., 1., -1.]],
    [[-1., -1., -1.], [-1., -1., 1.], [-1., 1., 1.], [-1., 1., -1.]],
    [[1., -1., 1.], [1., -1., -1.], [1., 1., -1.], [1., 1., 1.]],
    [[-1., 1., 1.], [1., 1., 1.], [1., 1., -1.], [-1., 1., -1.]],
    [[-1., -1., -1.], [1., -1., -1.], [1., -1., 1.], [-1., -1., 1.]],
];

/// Нормали 6 граней.
pub const FACE_NORMALS: [[f32; 3]; 6] = [
    [0., 0., 1.],
    [0., 0., -1.],
    [-1., 0., 0.],
    [1., 0., 0.],
    [0., 1., 0.],
    [0., -1., 0.],
];

/// `UV_SKIN`: геометрические грани front/back/left/right → UV-ключи.
pub const UV_SKIN_ORDER: [&str; 6] = ["front", "back", "right", "left", "top", "bottom"];

impl BoxUV {
    pub fn face(&self, geometry_face: usize) -> FaceUV {
        match UV_SKIN_ORDER[geometry_face] {
            "front" => self.front,
            "back" => self.back,
            "left" => self.left,
            "right" => self.right,
            "top" => self.top,
            _ => self.bottom,
        }
    }
}

// ── Шейдинг: webgl/shaders/raw.ts + viewer/RenderState.ts ───────
