use super::*;

/// Грань, готовая к отрисовке: аффинное отображение UV-прямоугольника
/// в мировые координаты + глубина и затенение из шейдера.
pub(crate) struct FaceQuad {
    pub(crate) origin: [f32; 3],
    pub(crate) du: [f32; 3],
    pub(crate) dv: [f32; 3],
    pub(crate) uv: mc_model::FaceUV,
    pub(crate) shade: f32,
    pub(crate) depth: f32,
    pub(crate) outer: bool,
    /// Грань плаща: тексели берутся из cape-текстуры, не из скина.
    pub(crate) cape: bool,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_face(
    quads: &mut Vec<FaceQuad>,
    camera: &Camera,
    matrix: &mc_model::Mat4,
    offset: [f32; 3],
    size: [f32; 3],
    inflate: f32,
    box_uv: &mc_model::BoxUV,
    face: usize,
    light: [f32; 3],
    outer: bool,
    cape: bool,
) {
    let half = [
        size[0] / 2. + inflate,
        size[1] / 2. + inflate,
        size[2] / 2. + inflate,
    ];
    let signs = mc_model::FACE_POSITIONS[face];
    let mut corners = [[0f32; 3]; 4];
    for (i, sign) in signs.iter().enumerate() {
        let local = [
            offset[0] + sign[0] * half[0],
            offset[1] + sign[1] * half[1],
            offset[2] + sign[2] * half[2],
        ];
        let p = mc_model::mat4_transform_point(matrix, local);
        corners[i] = [p[0], p[1], p[2]];
    }

    // Отсечение задних граней только для внутреннего слоя
    // (skinPipeline: CullBack). Overlay и плащ в оригинале рисуются
    // с CullMode::None (ResourceManager.ts) - иначе на углах обзора
    // inflated-шапка/плащ рвутся на парящие куски.
    let normal = mc_model::mat4_transform_vector(matrix, mc_model::FACE_NORMALS[face]);
    let center = [
        (corners[0][0] + corners[1][0] + corners[2][0] + corners[3][0]) / 4.,
        (corners[0][1] + corners[1][1] + corners[2][1] + corners[3][1]) / 4.,
        (corners[0][2] + corners[1][2] + corners[2][2] + corners[3][2]) / 4.,
    ];
    let to_camera = [
        camera.position()[0] - center[0],
        camera.position()[1] - center[1],
        camera.position()[2] - center[2],
    ];
    if !outer && !cape && dot(normal, to_camera) <= 0. {
        return;
    }

    quads.push(FaceQuad {
        origin: corners[0],
        du: [
            corners[1][0] - corners[0][0],
            corners[1][1] - corners[0][1],
            corners[1][2] - corners[0][2],
        ],
        dv: [
            corners[3][0] - corners[0][0],
            corners[3][1] - corners[0][1],
            corners[3][2] - corners[0][2],
        ],
        uv: box_uv.face(face),
        shade: mc_model::shade(normal, light),
        depth: camera.depth(center),
        outer,
        cape,
    });
}

/// Отрисовать позу в bitmap 240×340 дословным конвейером либы:
/// скелет -> матрицы костей -> геометрия граней -> UV -> шейдинг -> проекция.
pub fn render_pose_bitmap(
    texture: &SkinTexture,
    model: SkinModel,
    pose: Pose,
    cape: Option<&CapeTexture>,
    supersample: u32,
) -> Bitmap {
    render_pose_bitmap_sized(texture, model, pose, cape, supersample, 240, 340)
}

pub fn render_pose_bitmap_sized(
    texture: &SkinTexture,
    model: SkinModel,
    pose: Pose,
    cape: Option<&CapeTexture>,
    supersample: u32,
    out_width: u32,
    out_height: u32,
) -> Bitmap {
    let variant = mc_model::ModelVariant::from_skin_model(model);
    let mut skeleton = mc_model::create_player_skeleton(variant);
    apply_pose(&mut skeleton, pose);
    render_skeleton_bitmap_sized(texture, &skeleton, pose, cape, supersample, out_width, out_height)
}

/// Рендер готового скелета (из AnimationController на портированных треках).
pub fn render_skeleton_bitmap(
    texture: &SkinTexture,
    skeleton: &mc_model::Skeleton,
    pose: Pose,
    cape: Option<&CapeTexture>,
    supersample: u32,
) -> Bitmap {
    render_skeleton_bitmap_sized(texture, skeleton, pose, cape, supersample, 240, 340)
}

/// Тот же рендер в произвольном разрешении (headless 4K-записи анимаций).
pub fn render_skeleton_bitmap_sized(
    texture: &SkinTexture,
    skeleton: &mc_model::Skeleton,
    pose: Pose,
    cape: Option<&CapeTexture>,
    supersample: u32,
    out_width: u32,
    out_height: u32,
) -> Bitmap {
    use mc_model::BoneIndex;
    let ss = supersample.max(1);
    let ss_f = ss as f32;
    
    let camera = Camera {
        lift: pose.lift / 340.,
        theta: pose.yaw.to_radians(),
        phi: std::f32::consts::FRAC_PI_2 - pose.pitch.to_radians(),
        distance: pose.zoom.clamp(20., 200.),
        fov: 55.,
        width: out_width as f32 * ss_f,
        height: out_height as f32 * ss_f,
    };

    let variant = skeleton.variant;
    let mut matrices = [mc_model::mat4_identity(); 16];
    mc_model::compute_bone_matrices(skeleton, &mut matrices);

    let uv = mc_model::get_skin_uv(variant);
    let light = mc_model::light_direction(camera.position(), Camera::target());
    let mut quads: Vec<FaceQuad> = Vec::new();

    // ResourceManager.ts:99-160: offset [0,4,0] у головы, [0,-6,0] у остальных;
    // инфляция overlay: шляпа 0.5, куртка/рукава/штаны 0.25.
    // Последнее число - микро-раздув части: грани соседних частей (куртка,
    // рукава, штанины) иначе лежат в одной плоскости и z-fight'ятся крапинками.
    // Порядок «кто сверху»: торс < ноги < руки < голова.
    let parts = [
        (BoneIndex::Head, Some(BoneIndex::HeadOverlay), 0.5, uv.head, [0., 4., 0.], 0.01),
        (BoneIndex::Body, Some(BoneIndex::BodyOverlay), 0.25, uv.body, [0., -6., 0.], 0.),
        (BoneIndex::RightArm, Some(BoneIndex::RightArmOverlay), 0.25, uv.right_arm, [0., -6., 0.], 0.006),
        (BoneIndex::LeftArm, Some(BoneIndex::LeftArmOverlay), 0.25, uv.left_arm, [0., -6., 0.], 0.008),
        (BoneIndex::RightLeg, Some(BoneIndex::RightLegOverlay), 0.25, uv.right_leg, [0., -6., 0.], 0.002),
        (BoneIndex::LeftLeg, Some(BoneIndex::LeftLegOverlay), 0.25, uv.left_leg, [0., -6., 0.], 0.004),
    ];
    for (bone, overlay, inflate, part_uv, offset, bias) in parts {
        let Some(definition) = skeleton.bone(bone) else { continue };
        let size = definition.size;
        for face in 0..6 {
            push_face(&mut quads, &camera, &matrices[bone as usize], offset, size, bias, &part_uv.inner, face, light, false, false);
            if let Some(overlay) = overlay {
                push_face(&mut quads, &camera, &matrices[overlay as usize], offset, size, inflate + bias, &part_uv.outer, face, light, true, false);
            }
        }
    }

    // Плащ: кость Cape, геометрия 10×16×1, UV-раскладка "cape" (common.ts).
    // Пивот от шеи (vendor createCapeGeometry offset [0,-8,-0.5]): центр
    // бокса на 8 ниже кости и на полглубины назад - верхняя кромка строго
    // у шеи, плащ висит вдоль спины, а не центрирован на кости.
    // Полглубины назад + 0.3, чтобы спинка куртки (inflate 0.25) не протыкала плащ.
    const CAPE_OFFSET: [f32; 3] = [0., -8., -0.8];
    if let Some(cape_texture) = cape {
        let cape_uv = mc_model::get_cape_uv();
        let size = skeleton
            .bone(BoneIndex::Cape)
            .map(|bone| bone.size)
            .unwrap_or([10., 16., 1.]);
        for face in 0..6 {
            push_face(&mut quads, &camera, &matrices[BoneIndex::Cape as usize], CAPE_OFFSET, size, 0., &cape_uv, face, light, false, true);
        }
        let _ = cape_texture;
    }

    // Основной путь - GPU (кадр out-размера, сглаживание MSAA вместо
    // supersample). Ниже - software-fallback без GPU.
    if let Some(frame) = super::gpu::render(&quads, &camera, texture, cape, out_width, out_height) {
        return frame;
    }

    // Окклюзия - z-buffer. Сначала непрозрачные тексели, затем полупрозрачные
    // (линзы) от дальних к ближним, чтобы сквозь них было видно то, что за ними.
    quads.sort_by(|a, b| b.depth.total_cmp(&a.depth));
    let mut bitmap = Bitmap::new(out_width * ss, out_height * ss);
    for translucent in [false, true] {
        for quad in &quads {
            paint_textured_face(&mut bitmap, &camera, quad, texture, cape, translucent);
        }
    }

    if ss > 1 {
        bitmap.downsample(ss)
    } else {
        bitmap
    }
}
