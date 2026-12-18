//! skin-cli: headless-рендер сцены.
//!
//! skin-cli render scene.json --out DIR      PNG-кадры frame_0000.png...
//! skin-cli sheet  scene.json --out F.png [--count N]   контактный лист
//! skin-cli check  scene.json                пересечения частей тела по кадрам
//! skin-cli bones                            список костей

#![feature(
    sort_floats, default_field_values, range_intersect, iter_map_windows, string_replace_in_place,
    path_absolute_method, try_blocks, likely_unlikely, postfix_match, yeet_expr, mut_ref,
    half_open_range_patterns_in_slices, derive_from, splat, contracts, field_projections,
    extern_types, profiling_marker_api, unsafe_fields, inherent_associated_types
)]
#![allow(incomplete_features, unused_features)]

mod golden;
mod scene;
mod stage;
mod synth;

use std::path::{Path, PathBuf};

use skin_core::rig::Rig;
use stage::Stage;

fn main() {
    if let Err(error) = run(std::env::args().skip(1).collect()) {
        eprintln!("skin-cli: {error}");
        std::process::exit(1);
    }
}

fn option(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn save(path: &Path, width: u32, height: u32, pixels: Vec<u8>) -> Result<(), String> {
    image::RgbaImage::from_raw(width, height, pixels)
        .ok_or("размер кадра не согласован")?
        .save(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

fn run(args: Vec<String>) -> Result<(), String> {
    let command = args.first().map(String::as_str).unwrap_or("");
    if command == "bones" {
        let rig = Rig::player(false);
        for bone in &rig.bones {
            println!("{:<16} <- {:<16} {:?}", bone.name, rig.bones[bone.parent].name, bone.joint);
        }
        return Ok(());
    }
    if command == "golden" || command == "bench" {
        let root = option(&args, "--dir").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("golden"));
        return if command == "bench" {
            golden::bench(&root)
        } else {
            golden::golden(&root, args.iter().any(|a| a == "--update"), option(&args, "--sheet").map(PathBuf::from))
        };
    }
    if command == "poses" {
        for (name, json) in skin_core::pose::LIBRARY {
            println!("{name:<16} {}", skin_core::pose::title(json).unwrap_or_default());
        }
        return Ok(());
    }
    let usage = "render|sheet|check SCENE.json [--out PATH] [--count N] | bones";
    let mut stage = Stage::load(Path::new(args.get(1).ok_or(usage)?))?;
    let (fps, duration) = (stage.scene.fps, stage.scene.duration);
    let frames = (duration * fps).round().max(1.) as usize;
    let out = || option(&args, "--out").map(PathBuf::from).ok_or_else(|| usage.to_string());
    match command {
        "render" => {
            let dir = out()?;
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            for i in 0..frames {
                stage.seek(i as f32 / fps);
                let f = stage.render()?;
                save(&dir.join(format!("frame_{i:04}.png")), f.width, f.height, f.pixels)?;
            }
            println!("{frames} кадров {}x{} @{fps} -> {}", stage.scene.width, stage.scene.height, dir.display());
        }
        "sheet" => {
            let count: usize = option(&args, "--count").and_then(|v| v.parse().ok()).unwrap_or(6).clamp(1, frames);
            let (w, h) = (stage.scene.width as usize, stage.scene.height as usize);
            let mut sheet = vec![255u8; w * count * h * 4];
            let mut next = 0;
            for i in 0..frames {
                stage.seek(i as f32 / fps);
                if next < count && i == next * frames / count {
                    let f = stage.render()?;
                    for (y, row) in f.pixels.chunks_exact(w * 4).enumerate() {
                        for (x, p) in row.chunks_exact(4).enumerate() {
                            // Прозрачное - на белый фон листа.
                            let at = (y * w * count + next * w + x) * 4;
                            let a = u32::from(p[3]);
                            for c in 0..3 {
                                sheet[at + c] = ((u32::from(p[c]) * a + 255 * (255 - a)) / 255) as u8;
                            }
                        }
                    }
                    next += 1;
                }
            }
            save(&out()?, (w * count) as u32, h as u32, sheet)?;
        }
        "check" => {
            let mut bad = 0;
            for i in 0..frames {
                stage.seek(i as f32 / fps);
                for (actor, a, b, depth) in stage.penetrations(0.5) {
                    println!("кадр {i:4} актёр {actor}: {a} x {b} {depth:.2}");
                    bad += 1;
                }
            }
            println!("пересечений: {bad}");
        }
        _ => return Err(usage.into()),
    }
    Ok(())
}
