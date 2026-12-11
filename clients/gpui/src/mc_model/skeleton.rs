use super::*;

pub(crate) fn create_bone(
    index: BoneIndex,
    name: &'static str,
    parent: Option<BoneIndex>,
    position: Vec3,
    pivot: Vec3,
    size: Vec3,
) -> Bone {
    Bone {
        index,
        name,
        parent,
        position,
        pivot,
        rotation: quat_identity(),
        position_offset: [0., 0., 0.],
        size,
    }
}

pub(crate) fn create_overlay_bone(
    index: BoneIndex,
    name: &'static str,
    parent: BoneIndex,
    parent_size: Vec3,
    scale: f32,
) -> Bone {
    create_bone(
        index,
        name,
        Some(parent),
        [0., 0., 0.],
        [0., 0., 0.],
        [
            parent_size[0] + scale * 2.,
            parent_size[1] + scale * 2.,
            parent_size[2] + scale * 2.,
        ],
    )
}

/// `createPlayerSkeleton(variant)` - дословно.
pub fn create_player_skeleton(variant: ModelVariant) -> Skeleton {
    let arm_width = variant.arm_width();
    let mut bones: [Option<Bone>; 16] = Default::default();
    let mut put = |bone: Bone| {
        let index = bone.index as usize;
        bones[index] = Some(bone);
    };

    put(create_bone(BoneIndex::Root, "root", None, [0., 0., 0.], [0., 0., 0.], [0., 0., 0.]));
    put(create_bone(BoneIndex::Body, "body", Some(BoneIndex::Root), [0., 24., 0.], [0., 0., 0.], [8., 12., 4.]));
    put(create_bone(BoneIndex::Head, "head", Some(BoneIndex::Body), [0., 0., 0.], [0., 0., 0.], [8., 8., 8.]));
    put(create_bone(BoneIndex::RightArm, "rightArm", Some(BoneIndex::Body), [-(4. + arm_width / 2.), 0., 0.], [0., 0., 0.], [arm_width, 12., 4.]));
    put(create_bone(BoneIndex::LeftArm, "leftArm", Some(BoneIndex::Body), [4. + arm_width / 2., 0., 0.], [0., 0., 0.], [arm_width, 12., 4.]));
    put(create_bone(BoneIndex::RightLeg, "rightLeg", Some(BoneIndex::Body), [-2., -12., 0.], [0., 0., 0.], [4., 12., 4.]));
    put(create_bone(BoneIndex::LeftLeg, "leftLeg", Some(BoneIndex::Body), [2., -12., 0.], [0., 0., 0.], [4., 12., 4.]));

    put(create_overlay_bone(BoneIndex::HeadOverlay, "headOverlay", BoneIndex::Head, [8., 8., 8.], 0.5));
    put(create_overlay_bone(BoneIndex::BodyOverlay, "bodyOverlay", BoneIndex::Body, [8., 12., 4.], 0.25));
    put(create_overlay_bone(BoneIndex::RightArmOverlay, "rightArmOverlay", BoneIndex::RightArm, [arm_width, 12., 4.], 0.25));
    put(create_overlay_bone(BoneIndex::LeftArmOverlay, "leftArmOverlay", BoneIndex::LeftArm, [arm_width, 12., 4.], 0.25));
    put(create_overlay_bone(BoneIndex::RightLegOverlay, "rightLegOverlay", BoneIndex::RightLeg, [4., 12., 4.], 0.25));
    put(create_overlay_bone(BoneIndex::LeftLegOverlay, "leftLegOverlay", BoneIndex::LeftLeg, [4., 12., 4.], 0.25));

    put(create_bone(BoneIndex::Cape, "cape", Some(BoneIndex::Body), [0., 0., -2.], [0., 0., 0.], [10., 16., 1.]));
    put(create_bone(BoneIndex::LeftWing, "leftWing", Some(BoneIndex::Body), [5., -1., -2.], [0., 0., 0.], [10., 20., 2.]));
    put(create_bone(BoneIndex::RightWing, "rightWing", Some(BoneIndex::Body), [-5., -1., -2.], [0., 0., 0.], [10., 20., 2.]));

    // Начальный поворот крыльев - «закрытая» поза idle.
    if let Some(wing) = &mut bones[BoneIndex::LeftWing as usize] {
        wing.rotation = quat_from_euler(deg_to_rad(15.), deg_to_rad(0.5), deg_to_rad(15.));
    }
    if let Some(wing) = &mut bones[BoneIndex::RightWing as usize] {
        wing.rotation = quat_from_euler(deg_to_rad(15.), deg_to_rad(-0.5), deg_to_rad(-15.));
    }

    Skeleton { variant, bones }
}

/// `setBoneRotation(skeleton, boneIndex, rotation)` - дословно.
pub fn set_bone_rotation(skeleton: &mut Skeleton, index: BoneIndex, rotation: Quat) {
    if let Some(bone) = skeleton.bone_mut(index) {
        bone.rotation = rotation;
    }
}

// ── src/viewer/BoneMatrixComputer.ts ────────────────────────────

/// Порядок обхода костей (parent-first), дословно.
pub const BONE_ORDER: [BoneIndex; 16] = [
    BoneIndex::Root,
    BoneIndex::Body,
    BoneIndex::Head,
    BoneIndex::RightArm,
    BoneIndex::LeftArm,
    BoneIndex::RightLeg,
    BoneIndex::LeftLeg,
    BoneIndex::HeadOverlay,
    BoneIndex::BodyOverlay,
    BoneIndex::RightArmOverlay,
    BoneIndex::LeftArmOverlay,
    BoneIndex::RightLegOverlay,
    BoneIndex::LeftLegOverlay,
    BoneIndex::Cape,
    BoneIndex::LeftWing,
    BoneIndex::RightWing,
];

/// `computeBoneMatrices(skeleton, out)` - дословно:
/// `world = parent · T(pos+offset) · T(pivot) · R(quat) · T(-pivot)`.
pub fn compute_bone_matrices(skeleton: &Skeleton, out: &mut [Mat4; 16]) {
    for matrix in out.iter_mut() {
        *matrix = mat4_identity();
    }
    let mut world: [Mat4; 16] = [mat4_identity(); 16];

    for index in BONE_ORDER {
        let Some(bone) = skeleton.bone(index) else { continue };
        let parent_matrix = bone
            .parent
            .map(|parent| world[parent as usize])
            .unwrap_or_else(mat4_identity);

        let mut local = mat4_identity();
        let translate = [
            bone.position[0] + bone.position_offset[0],
            bone.position[1] + bone.position_offset[1],
            bone.position[2] + bone.position_offset[2],
        ];
        local = mat4_translate(local, translate);
        local = mat4_translate(local, bone.pivot);
        let rot = quat_to_mat4(bone.rotation);
        let temp = mat4_multiply(local, rot);
        local = mat4_translate(temp, [-bone.pivot[0], -bone.pivot[1], -bone.pivot[2]]);

        world[index as usize] = mat4_multiply(parent_matrix, local);
        out[index as usize] = world[index as usize];
    }
}

// ── model/uv/common.ts + model/uv/SkinUV.ts ─────────────────────
