//! `golden`: эталонные сцены -> один кадр (последний) -> сравнение с ref/.
//! `bench`: таблица миллисекунд по тем же сценам.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::stage::Stage;
use crate::synth;

/// Пиксель считается другим при расхождении канала больше TOLERANCE;
/// кадр - при доле таких пикселей больше MAX_SHARE (края MSAA на другом GPU).
const TOLERANCE: u8 = 8;
const MAX_SHARE: f64 = 0.005;

fn scenes(root: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let dir = root.join("scenes");
    let mut out: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p))
        .collect();
    out.sort();
    Ok(out)
}

fn frames(stage: &Stage) -> usize {
    (stage.scene.duration * stage.scene.fps).round().max(1.) as usize
}

pub fn golden(root: &Path, update: bool, sheet: Option<PathBuf>) -> Result<(), String> {
    if update {
        synth::write_all(&root.join("skins"))?;
        std::fs::create_dir_all(root.join("ref")).map_err(|e| e.to_string())?;
    }
    let mut shots = Vec::new();
    let mut failed = 0;
    for (name, path) in scenes(root)? {
        let mut stage = Stage::load(&path)?;
        for i in 0..frames(&stage) {
            stage.seek(i as f32 / stage.scene.fps);
        }
        let frame = stage.render()?;
        let image = image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels).ok_or("кадр")?;
        let reference = root.join("ref").join(format!("{name}.png"));
        if update {
            image.save(&reference).map_err(|e| e.to_string())?;
            println!("{name:<20} записан");
        } else {
            let want = image::open(&reference).map_err(|e| format!("{}: {e}", reference.display()))?.to_rgba8();
            let share = if want.dimensions() != image.dimensions() {
                1.
            } else {
                let differs = image.pixels().zip(want.pixels()).filter(|(a, b)| a.0.iter().zip(b.0).any(|(x, y)| x.abs_diff(y) > TOLERANCE));
                differs.count() as f64 / f64::from(frame.width * frame.height)
            };
            let ok = share <= MAX_SHARE;
            failed += usize::from(!ok);
            println!("{name:<20} {:>7.3}% {}", share * 100., if ok { "ok" } else { "ОТЛИЧАЕТСЯ" });
        }
        shots.push(image);
    }
    if let Some(path) = sheet {
        contact_sheet(&shots).save(&path).map_err(|e| e.to_string())?;
    }
    match failed {
        0 => Ok(()),
        n => Err(format!("кадров отличается: {n}")),
    }
}

fn contact_sheet(shots: &[image::RgbaImage]) -> image::RgbaImage {
    let (w, h) = shots.first().map_or((1, 1), |s| s.dimensions());
    let cols = 4;
    let rows = (shots.len() as u32).div_ceil(cols).max(1);
    let mut sheet = image::RgbaImage::from_pixel(w * cols, h * rows, image::Rgba([255; 4]));
    for (i, shot) in shots.iter().enumerate() {
        image::imageops::overlay(&mut sheet, shot, i64::from(i as u32 % cols * w), i64::from(i as u32 / cols * h));
    }
    sheet
}

/// Медианы по 120 кадрам: step - поза, скиннинг и ткань; render - GPU и readback.
pub fn bench(root: &Path) -> Result<(), String> {
    println!("| сцена | размер | актёров | загрузка, мс | step p50, мс | render p50, мс | render p99, мс |");
    println!("|---|---|---|---|---|---|---|");
    for (name, path) in scenes(root)? {
        for (width, height) in [(240, 340), (1080, 1920)] {
            let t = Instant::now();
            let mut stage = Stage::load(&path)?;
            let load = t.elapsed().as_secs_f64() * 1000.;
            stage.scene.width = width;
            stage.scene.height = height;
            let (mut steps, mut renders) = (Vec::new(), Vec::new());
            for i in 0..120 {
                let t = Instant::now();
                stage.seek(i as f32 / 30.);
                steps.push(t.elapsed().as_secs_f64() * 1000.);
                let t = Instant::now();
                stage.render()?;
                renders.push(t.elapsed().as_secs_f64() * 1000.);
            }
            steps.sort_by(f64::total_cmp);
            renders.sort_by(f64::total_cmp);
            println!(
                "| {name} | {width}x{height} | {} | {load:.0} | {:.2} | {:.2} | {:.2} |",
                stage.actor_count(), steps[60], renders[60], renders[118]
            );
        }
    }
    Ok(())
}
