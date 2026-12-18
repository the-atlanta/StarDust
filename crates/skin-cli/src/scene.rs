//! Формат сцены (JSON). Пути - относительно файла сцены.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub width: u32,
    pub height: u32,
    #[serde(default = "fps")]
    pub fps: f32,
    pub duration: f32,
    /// RGBA 0..255; нет - прозрачный фон.
    pub background: Option<[u8; 4]>,
    /// Ключи камеры по времени (линейная интерполяция).
    #[serde(default)]
    pub camera: Vec<CameraKey>,
    pub actors: Vec<ActorSpec>,
}

impl Scene {
    /// Пределы, чтобы чужая сцена не съела машину.
    pub fn check_limits(&self) -> Result<(), String> {
        let size = |v: u32| (1..=4096).contains(&v);
        if !size(self.width) || !size(self.height) {
            return Err("width/height: 1..4096".into());
        }
        if !(self.fps > 0. && self.duration >= 0. && self.fps * self.duration <= 36_000.) {
            return Err("fps*duration: не больше 36000 кадров".into());
        }
        if self.actors.len() > 200 {
            return Err("actors: не больше 200".into());
        }
        Ok(())
    }
}

fn fps() -> f32 {
    30.
}

const CAMERA_TARGET: [f32; 3] = [0., 16., 0.];

#[derive(Deserialize, Clone, Copy, Default)]
#[serde(default, deny_unknown_fields)]
pub struct CameraKey {
    pub t: f32 = 0.,
    pub yaw: f32 = 0.,
    pub pitch: f32 = 0.,
    pub distance: f32 = 50.,
    pub target: [f32; 3] = CAMERA_TARGET,
    pub fov: f32 = 55.,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActorSpec {
    pub skin: String,
    pub cape: Option<String>,
    /// Жёсткость ткани плаща (1 = базовая; больше - плащ плотнее держит форму).
    #[serde(default)]
    pub cape_stiffness: Option<f32>,
    /// Множитель ветра на плащ (1 = базовый; 0 = без ветра).
    #[serde(default)]
    pub cape_wind: Option<f32>,
    /// "slim" | "classic"; нет - определить по текстуре.
    pub model: Option<String>,
    /// Пальцы (по умолчанию выключены).
    #[serde(default)]
    pub fingers: bool,
    #[serde(default)]
    pub position: [f32; 3],
    #[serde(default)]
    pub yaw: f32,
    #[serde(default)]
    pub clips: Vec<ClipUse>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipUse {
    pub clip: String,
    #[serde(default)]
    pub start: f32,
    /// Конец действия клипа на таймлайне сцены.
    pub end: Option<f32>,
    #[serde(default = "one")]
    pub weight: f32,
    #[serde(default)]
    pub fade: f32,
    #[serde(default)]
    pub additive: bool,
}

fn one() -> f32 {
    1.
}
