//! Дословный порт математики и модели @daidr/minecraft-skin-renderer (MIT).
//!
//! Источник - оригинальный TypeScript из `clients/gpui/vendor/daidr-ts/`
//! (извлечён из `sourcesContent` пакета). Каждая функция помечена файлом
//! оригинала. Всё, что не из исходника, здесь отсутствует.
//!
//! Соглашения оригинала сохранены:
//! - `Mat4` - column-major `[f32; 16]`, как `Float32Array` в TS;
//! - `Quat` - `[x, y, z, w]`;
//! - `mat4_multiply(a, b)` реализует `out = b·a` в терминах кода
//!   (`mat4.ts::mat4MultiplyMut`, строки 305-317) - семантика сохранена.

#![allow(dead_code)]


pub type Vec3 = [f32; 3];
pub type Quat = [f32; 4];
pub type Mat4 = [f32; 16];

// ── core/math/utils.ts ────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(usize)]
pub enum BoneIndex {
    Root = 0,
    Head = 1,
    Body = 2,
    LeftArm = 3,
    RightArm = 4,
    LeftLeg = 5,
    RightLeg = 6,
    HeadOverlay = 7,
    BodyOverlay = 8,
    LeftArmOverlay = 9,
    RightArmOverlay = 10,
    LeftLegOverlay = 11,
    RightLegOverlay = 12,
    Cape = 13,
    LeftWing = 14,
    RightWing = 15,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelVariant {
    Classic,
    Slim,
}

impl ModelVariant {
    pub fn arm_width(self) -> f32 {
        match self {
            Self::Classic => 4.,
            Self::Slim => 3.,
        }
    }

    pub fn from_skin_model(model: crate::skin::SkinModel) -> Self {
        match model {
            crate::skin::SkinModel::Classic => Self::Classic,
            crate::skin::SkinModel::Slim => Self::Slim,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Bone {
    pub index: BoneIndex,
    pub name: &'static str,
    pub parent: Option<BoneIndex>,
    pub position: Vec3,
    pub pivot: Vec3,
    pub rotation: Quat,
    pub position_offset: Vec3,
    pub size: Vec3,
}

#[derive(Clone, Debug)]
pub struct Skeleton {
    pub variant: ModelVariant,
    pub bones: [Option<Bone>; 16],
}

impl Skeleton {
    pub fn bone(&self, index: BoneIndex) -> Option<&Bone> {
        self.bones[index as usize].as_ref()
    }

    pub fn bone_mut(&mut self, index: BoneIndex) -> Option<&mut Bone> {
        self.bones[index as usize].as_mut()
    }
}

// ── src/model/PlayerModel.ts ────────────────────────────────────

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceUV {
    pub u1: f32,
    pub v1: f32,
    pub u2: f32,
    pub v2: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BoxUV {
    pub right: FaceUV,
    pub front: FaceUV,
    pub left: FaceUV,
    pub back: FaceUV,
    pub top: FaceUV,
    pub bottom: FaceUV,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PartUV {
    pub inner: BoxUV,
    pub outer: BoxUV,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SkinUVMap {
    pub head: PartUV,
    pub body: PartUV,
    pub right_arm: PartUV,
    pub left_arm: PartUV,
    pub right_leg: PartUV,
    pub left_leg: PartUV,
}

pub(crate) mod math;
pub(crate) mod skeleton;
pub(crate) mod uv;
pub(crate) mod shade;
#[cfg(test)]
mod tests;
pub(crate) use math::*;
pub(crate) use skeleton::*;
pub(crate) use uv::*;
pub(crate) use shade::*;
