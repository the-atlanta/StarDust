//! Headless-рендер кадров скина в PNG с альфой (debug-инструмент):
//! `STARDUST_GPUI_RENDER_FRAMES=<dir>` — рендерит клипы анимаций движка
//! напрямую бэкендом (без окна, фон прозрачный) и выходит.
//! Опции (debug env): `STARDUST_GPUI_RENDER_H` — высота кадра в px
//! (дефолт 340; ширина по аспекту 240:340), `STARDUST_GPUI_RENDER_FPS`
//! (дефолт 30; шаг симуляции всегда 1/120с), `STARDUST_GPUI_RENDER_ZBUF=1`
//! — z-buffer путь вместо painter.
//! Кадры дальше кодируются в .mov с альфой внешним энкодером.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::mc_animation::{AnimationConfig, AnimationController};
use crate::mc_bb::HeroSequence;
use crate::skin::{self, Pose, SkinModel, SkinTexture};
use crate::{mc_bb, mc_model};

const STEP: f32 = 1. / 120.;

#[derive(Clone, Copy)]
struct RenderOpts {
    width: u32,
    height: u32,
    fps: usize,
    substeps: usize,
}

fn camera_pose(yaw_degrees: f32, zoom: f32) -> Pose {
    Pose {
        yaw: yaw_degrees,
        zoom,
        ..Default::default()
    }
}

fn save_bitmap(bitmap: crate::raster::Bitmap, path: &Path) -> Result<(), String> {
    let image = image::RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.pixels)
        .ok_or("размер кадра не согласован")?;
    image
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(|error| format!("{}: {error}", path.display()))
}

fn save_frame(
    opts: RenderOpts,
    texture: &SkinTexture,
    skeleton: &mc_model::Skeleton,
    pose: Pose,
    cape: Option<&skin::CapeTexture>,
    path: &Path,
) -> Result<(), String> {
    let bitmap = skin::render_skeleton_bitmap_sized(
        texture, skeleton, pose, cape, 1, opts.width, opts.height,
    );
    save_bitmap(bitmap, path)
}

fn frame_path(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("frame_{index:04}.png"))
}

fn frames_for(seconds: f32, fps: usize) -> usize {
    (seconds * fps as f32).round() as usize
}

pub(crate) fn run(out_root: &str) -> Result<usize, String> {
    let root = PathBuf::from(out_root);
    let height: u32 = crate::env_gate::var("STARDUST_GPUI_RENDER_H")
        .and_then(|value| value.parse().ok())
        .unwrap_or(340);
    let fps: usize = crate::env_gate::var("STARDUST_GPUI_RENDER_FPS")
        .and_then(|value| value.parse().ok())
        .unwrap_or(30)
        .max(1);
    let opts = RenderOpts {
        width: ((height as f32 * 240. / 340.).round() as u32).max(1),
        height,
        fps,
        substeps: (120 / fps).max(1),
    };
    // Остальные клипы при fps>30 снимаем в 30 (полный 4K120 объём - слишком долго).
    let rest_fps = if opts.fps > 30 { 30 } else { opts.fps };
    let rest_opts = RenderOpts { fps: rest_fps, substeps: (120 / rest_fps).max(1), ..opts };
    // STARDUST_GPUI_RENDER_ONLY=orbit,zoom,... - только указанные клипы
    // (последовательность всё равно шагается тихо для замороженного скелета).
    let only: Vec<String> = crate::env_gate::var("STARDUST_GPUI_RENDER_ONLY")
        .map(|v| v.split(',').map(|s| s.trim().to_string()).collect())
        .unwrap_or_default();
    let want = |name: &str| only.is_empty() || only.iter().any(|o| o == name);
    let (texture, texture_model) = SkinTexture::load_with_model();
    let model = SkinModel::env_override()
        .or(texture_model)
        .unwrap_or(SkinModel::Classic);
    let variant = mc_model::ModelVariant::from_skin_model(model);
    let cape = skin::CapeTexture::load_with_skin(&texture);
    let mut total = 0usize;
    let started = Instant::now();
    eprintln!(
        "render-dump: {}x{} @{}fps substeps={}",
        opts.width, opts.height, opts.fps, opts.substeps
    );

    // SHOW (arm-throw, 1.2с) -> IDLE_PLACEHOLDER (6с loop, дыхание рук):
    // один HeroSequence, как в приложении.
    let show_dir = root.join("show");
    let idle_dir = root.join("idle_placeholder");
    std::fs::create_dir_all(&show_dir).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&idle_dir).map_err(|e| e.to_string())?;
    let mut sequence = HeroSequence::new(variant, 1);
    let show_frames = frames_for(1.2, fps);
    for index in 0..show_frames {
        for _ in 0..opts.substeps {
            sequence.update(STEP);
        }
        if want("show") { save_frame(opts, &texture, &sequence.controller.skeleton, camera_pose(0., 50.), cape.as_ref(), &frame_path(&show_dir, index))?; }
        total += 1;
    }
    eprintln!("render-dump show: {} кадров, {:?}", show_frames, started.elapsed());
    // Замороженный скелет placeholder-середины - для orbit/zoom ниже.
    let mut frozen = sequence.controller.skeleton.clone();
    let idle_frames = frames_for(6.0, fps);
    for index in 0..idle_frames {
        for _ in 0..opts.substeps {
            sequence.update(STEP);
        }
        if index == idle_frames / 2 {
            frozen = sequence.controller.skeleton.clone();
        }
        if want("idle_placeholder") { save_frame(opts, &texture, &sequence.controller.skeleton, camera_pose(0., 50.), cape.as_ref(), &frame_path(&idle_dir, index))?; }
        total += 1;
    }
    eprintln!("render-dump idle_placeholder: {} кадров, всего {:?}", idle_frames, started.elapsed());

    // ORBIT 360° (turntable) на замороженном placeholder-скелете.
    let orbit_dir = root.join("orbit");
    std::fs::create_dir_all(&orbit_dir).map_err(|e| e.to_string())?;
    let orbit_frames = frames_for(2.0, fps);
    for index in 0..orbit_frames {
        let yaw = index as f32 * 360. / orbit_frames as f32;
        if want("orbit") { save_frame(opts, &texture, &frozen, camera_pose(yaw, 50.), cape.as_ref(), &frame_path(&orbit_dir, index))?; }
        total += 1;
    }

    // ZOOM туда-обратно на том же скелете.
    let zoom_dir = root.join("zoom");
    std::fs::create_dir_all(&zoom_dir).map_err(|e| e.to_string())?;
    let zoom_frames = frames_for(2.0, rest_opts.fps);
    for index in 0..zoom_frames {
        let t = if zoom_frames > 1 { index as f32 / (zoom_frames - 1) as f32 } else { 0. };
        let zoom = 50. - 24. * (std::f32::consts::PI * t).sin();
        if want("zoom") { save_frame(rest_opts, &texture, &frozen, camera_pose(0., zoom), cape.as_ref(), &frame_path(&zoom_dir, index))?; }
        total += 1;
    }

    // BB_IDLE one-shot (поворот головы/тела из Blockbench, 2.333с).
    let idlebb_dir = root.join("bb_idle");
    std::fs::create_dir_all(&idlebb_dir).map_err(|e| e.to_string())?;
    let mut controller = AnimationController::new(mc_model::create_player_skeleton(variant));
    controller.play(mc_bb::idle_animation(variant), AnimationConfig::default());
    let bb_frames = frames_for(2.3333, rest_opts.fps);
    for index in 0..bb_frames {
        for _ in 0..rest_opts.substeps {
            controller.update(STEP);
        }
        if want("bb_idle") { save_frame(rest_opts, &texture, &controller.skeleton, camera_pose(0., 50.), cape.as_ref(), &frame_path(&idlebb_dir, index))?; }
        total += 1;
    }

    // WAVE и CROUCH: pose-путь (render_pose_bitmap + apply_pose), sized.
    for (name, kind, secs) in [
        ("wave", skin::AnimationKind::Wave, 1.0f32),
        ("crouch", skin::AnimationKind::Crouch, 0.5f32),
    ] {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let frames = frames_for(secs, rest_opts.fps);
        for index in 0..frames {
            let phase = if frames > 1 { index as f32 / (frames - 1) as f32 } else { 0. };
            let mut pose = skin::animation_pose(kind, phase, 0.);
            pose.zoom = 50.;
            if want(name) {
                let bitmap = skin::render_pose_bitmap_sized(
                    &texture, model, pose, cape.as_ref(), 1, opts.width, opts.height,
                );
                save_bitmap(bitmap, &frame_path(&dir, index))?;
            }
            total += 1;
        }
    }

    eprintln!(
        "render-dump: {total} кадров ({}fps, {}x{}) -> {} (модель {}) за {:?}",
        opts.fps,
        opts.width,
        opts.height,
        root.display(),
        model.label(),
        started.elapsed()
    );
    Ok(total)
}
