//! Загруженная сцена и её шаг по времени.

use std::path::Path;

use skin_core::anim::{self, Clip};
use skin_core::cloth::Cloth;
use skin_core::collide::{self, Obb};
use skin_core::math::{self, Xform, V3};
use skin_core::mesh::Mesh;
use skin_core::pose;
use skin_core::rig::Rig;
use skin_core::skin::{Skin, Texture};
use skin_render::{Avatar, Camera, Draw, Frame, Renderer};

use crate::scene::{ActorSpec, ClipUse, Scene};

struct Actor {
    rig: Rig,
    mesh: Mesh,
    avatar: Avatar,
    place: Xform,
    clips: Vec<(Clip, ClipUse)>,
    has_cape: bool,
    cape_stiffness: f32,
    cape_wind: f32,
    cloth: Option<Cloth>,
    posed: Vec<V3>,
    pub boxes: Vec<Obb>,
}

pub struct Stage {
    pub scene: Scene,
    renderer: Renderer,
    actors: Vec<Actor>,
    time: Option<f32>,
}

impl Stage {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut scene: Scene = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        scene.check_limits()?;
        let root = path.parent().unwrap_or(Path::new("."));
        let renderer = Renderer::new()?;
        let actors = std::mem::take(&mut scene.actors)
            .into_iter()
            .map(|spec| Actor::load(root, spec, &renderer))
            .collect::<Result<_, _>>()?;
        Ok(Self { scene, renderer, actors, time: None })
    }

    /// Перевести сцену в момент t (только вперёд: ткань интегрируется).
    pub fn seek(&mut self, t: f32) {
        let dt = self.time.map_or(0., |last| t - last);
        self.time = Some(t);
        for actor in &mut self.actors {
            actor.update(t, dt);
        }
    }

    pub fn actor_count(&self) -> usize {
        self.actors.len()
    }

    pub fn render(&self) -> Result<Frame, String> {
        let draws: Vec<Draw> = self
            .actors
            .iter()
            .map(|a| Draw { avatar: &a.avatar, mesh: &a.mesh, posed: &a.posed, cape: a.cloth.as_ref() })
            .collect();
        let background = self.scene.background.map(|c| c.map(|v| f64::from(v) / 255.));
        let camera = self.camera(self.time.unwrap_or(0.));
        self.renderer.render(&draws, &camera, self.scene.width, self.scene.height, background)
    }

    fn camera(&self, t: f32) -> Camera {
        let keys = &self.scene.camera;
        let Some(first) = keys.first() else { return Camera::default() };
        let next = keys.iter().position(|k| k.t > t);
        let (a, b) = match next {
            Some(0) => (*first, *first),
            Some(i) => (keys[i - 1], keys[i]),
            None => (keys[keys.len() - 1], keys[keys.len() - 1]),
        };
        let x = if b.t > a.t { (t - a.t) / (b.t - a.t) } else { 0. };
        let mix = |a: f32, b: f32| a + (b - a) * x;
        Camera {
            yaw: mix(a.yaw, b.yaw),
            pitch: mix(a.pitch, b.pitch),
            distance: mix(a.distance, b.distance),
            target: math::lerp(a.target, b.target, x),
            fov: mix(a.fov, b.fov),
        }
    }

    /// Пересечения сегментов тела в текущем кадре: (актёр, a, b, глубина).
    pub fn penetrations(&self, threshold: f32) -> Vec<(usize, &'static str, &'static str, f32)> {
        self.actors
            .iter()
            .enumerate()
            .flat_map(|(i, a)| collide::penetrations(&a.boxes, threshold).into_iter().map(move |p| (i, p.0, p.1, p.2)))
            .collect()
    }
}

impl Actor {
    fn load(root: &Path, spec: ActorSpec, renderer: &Renderer) -> Result<Self, String> {
        let slim = match spec.model.as_deref() {
            None => None,
            Some("slim") => Some(true),
            Some("classic") => Some(false),
            Some(other) => return Err(format!("model {other}: slim или classic")),
        };
        let skin = Skin::load(&root.join(&spec.skin), slim)?;
        let cape = spec.cape.map(|p| Texture::load(&root.join(p))).transpose()?;
        let rig = Rig::player(skin.slim);
        let clips = spec
            .clips
            .into_iter()
            .map(|used| {
                let clip = load_clip(root, &used.clip, &rig).map_err(|e| format!("{}: {e}", used.clip))?;
                Ok((clip, used))
            })
            .collect::<Result<_, String>>()?;
        Ok(Self {
            mesh: Mesh::player(&rig, &skin, spec.fingers),
            avatar: renderer.avatar(&skin, cape.as_ref())?,
            place: Xform { rot: math::quat_euler([0., spec.yaw, 0.]), pos: spec.position },
            clips,
            has_cape: cape.is_some(),
            cape_stiffness: spec.cape_stiffness.unwrap_or(1.0),
            cape_wind: spec.cape_wind.unwrap_or(1.0),
            cloth: None,
            posed: Vec::new(),
            boxes: Vec::new(),
            rig,
        })
    }

    fn update(&mut self, t: f32, dt: f32) {
        let mut pose = self.rig.rest_pose();
        for (clip, used) in &self.clips {
            if t < used.start || used.end.is_some_and(|end| t >= end) {
                continue;
            }
            let fade = if used.fade > 0. { ((t - used.start) / used.fade).min(1.) } else { 1. };
            clip.apply(&self.rig, &mut pose, t - used.start, used.weight * fade, used.additive);
        }
        let matrices = self.rig.skin_matrices(&pose, self.place);
        self.posed = self.mesh.posed(&matrices);
        self.boxes = collide::body_boxes(&self.rig, &matrices);
        if self.has_cape {
            let anchor = matrices[self.rig.bone("cape")];
            match &mut self.cloth {
                Some(cloth) if dt > 0. => cloth.advance(dt, anchor, &self.boxes),
                Some(_) => {}
                None => {
                    self.cloth =
                        Some(Cloth::with_params(anchor, &self.boxes, self.cape_stiffness, self.cape_wind))
                }
            }
        }
    }
}

/// "builtin:NAME", "pose:NAME" или путь к .sdanim / .sdpose.
fn load_clip(root: &Path, spec: &str, rig: &Rig) -> Result<Clip, String> {
    if let Some(name) = spec.strip_prefix("pose:") {
        return pose::parse(pose::builtin(name).ok_or("нет такой позы")?, rig);
    }
    if let Some(name) = spec.strip_prefix("builtin:") {
        return Clip::parse(anim::builtin(name).ok_or("нет такого клипа")?, rig);
    }
    let text = std::fs::read_to_string(root.join(spec)).map_err(|e| e.to_string())?;
    if spec.ends_with(".sdpose") {
        pose::parse(&text, rig)
    } else {
        Clip::parse(&text, rig)
    }
}
