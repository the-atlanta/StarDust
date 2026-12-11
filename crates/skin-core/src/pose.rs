//! Библиотека поз: .sdpose = {"name","title","bones":{кость:{"rot":[x,y,z],"pos":[..]}}}.
//! Поза превращается в клип с одним ключом; переход задаётся `fade` в сцене.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::anim::{Clip, Ease, Key, Track};
use crate::math::V3;
use crate::rig::Rig;

macro_rules! library {
    ($($name:literal),*) => {
        /// Встроенные позы ("pose:NAME" в сцене).
        pub const LIBRARY: &[(&str, &str)] = &[$(($name, include_str!(concat!("../poses/", $name, ".sdpose")))),*];
    };
}
library!(
    "stand", "t_pose", "arms_crossed", "hands_on_hips", "point", "shrug", "victory",
    "think", "sit", "kneel", "salute", "bow"
);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: String,
    title: String,
    bones: BTreeMap<String, Bone>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bone {
    rot: Option<V3>,
    pos: Option<V3>,
    pole: Option<V3>,
}

pub fn builtin(name: &str) -> Option<&'static str> {
    LIBRARY.iter().find(|(n, _)| *n == name).map(|(_, json)| *json)
}

/// Название позы для списков.
pub fn title(json: &str) -> Option<String> {
    serde_json::from_str::<File>(json).ok().map(|f| f.title)
}

pub fn parse(json: &str, rig: &Rig) -> Result<Clip, String> {
    let file: File = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let key = |v: Option<V3>| v.map(|v| Key { t: 0., v, ease: Ease::Linear }).into_iter().collect();
    let mut tracks = BTreeMap::new();
    for (name, bone) in file.bones {
        if rig.index(&name).is_none() && crate::anim::ik_side(&name).is_none() {
            return Err(format!("неизвестная кость {name}"));
        }
        tracks.insert(name, Track { rot: key(bone.rot), pos: key(bone.pos), pole: key(bone.pole) });
    }
    Ok(Clip { name: file.name, duration: 1., looped: false, tracks })
}
