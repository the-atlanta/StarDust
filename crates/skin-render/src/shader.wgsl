// Игрок и плащ: вершины приходят уже в clip-space (камера считается на CPU
// теми же формулами, что и Camera::project), глубина reverse-Z.
struct VertexIn {
    @location(0) clip: vec4<f32>,
    @location(1) texel: vec2<f32>,
    @location(2) rect: vec4<f32>, // u0, v0, u1, v1 грани в текселях
    @location(3) shade: f32,
    @location(4) flags: u32,      // 1 = внешний слой, 2 = текстура плаща
}

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) @interpolate(flat) rect: vec4<f32>,
    @location(2) @interpolate(flat) shade: f32,
    @location(3) @interpolate(flat) flags: u32,
}

@group(0) @binding(0) var skin: texture_2d<f32>;
@group(0) @binding(1) var cape: texture_2d<f32>;

@vertex
fn vs(v: VertexIn) -> VertexOut {
    return VertexOut(v.clip, v.texel, v.rect, v.shade, v.flags);
}

// Правила шейдера оригинала: alpha=0 пропускается в обоих слоях, внутренний
// слой непрозрачен, внешний сохраняет исходную alpha.
fn sample_face(f: VertexOut) -> vec4<f32> {
    // clamp: MSAA экстраполирует texel за край грани (соседняя развёртка).
    let at = vec2<i32>(clamp(floor(f.texel), f.rect.xy, f.rect.zw - 1.0));
    var t: vec4<f32>;
    if ((f.flags & 2u) != 0u) {
        t = textureLoad(cape, at, 0);
    } else {
        t = textureLoad(skin, at, 0);
    }
    var alpha = t.a;
    if ((f.flags & 1u) == 0u && alpha > 0.0) {
        alpha = 1.0;
    }
    return vec4<f32>(clamp(t.rgb * f.shade, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
}

@fragment
fn fs_opaque(f: VertexOut) -> @location(0) vec4<f32> {
    let c = sample_face(f);
    if (c.a < 1.0) {
        discard;
    }
    return c;
}

@fragment
fn fs_translucent(f: VertexOut) -> @location(0) vec4<f32> {
    let c = sample_face(f);
    if (c.a <= 0.0 || c.a >= 1.0) {
        discard;
    }
    return c;
}
