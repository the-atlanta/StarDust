//! GPU-судья пары кадров. Протокол тот же, что у matrix/judge.py:
//! строка JSON {"id","screen","pid","old": base64 PNG} в stdin, вердикт в stdout.

mod capture;
mod gpu;

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use base64::Engine;
use serde_json::{json, Value};
use windows::Win32::Graphics::Direct3D11::D3D11_USAGE_DEFAULT;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn decode(png_bytes: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
    let mut decoder = png::Decoder::new(png_bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut data = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut data)?;
    data.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => data,
        png::ColorType::Rgb => data.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        other => return Err(format!("unexpected png {other:?}").into()),
    };
    Ok((rgba, info.width, info.height))
}

/// Связные группы отличающихся плиток: прямоугольники в пикселях, крупные первыми.
fn regions(tiles: &[u32], columns: u32, rows: u32) -> Vec<[u32; 4]> {
    let mut seen = vec![false; tiles.len()];
    let mut boxes = Vec::new();
    for start in 0..tiles.len() {
        if seen[start] || tiles[start] < 4 {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (columns, rows, 0, 0);
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (x, y) = (i as u32 % columns, i as u32 / columns);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            for ny in y.saturating_sub(1)..=(y + 1).min(rows - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(columns - 1) {
                    let n = (ny * columns + nx) as usize;
                    if !seen[n] && tiles[n] >= 4 {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
        }
        let b = [x0 * 8, y0 * 8, (x1 - x0 + 1) * 8, (y1 - y0 + 1) * 8];
        if b[2] * b[3] >= 400 {
            boxes.push(b);
        }
    }
    boxes.sort_by_key(|b| std::cmp::Reverse(b[2] * b[3]));
    boxes.truncate(12);
    boxes
}

/// Имена элементов оригинала, в которых лежат центры областей (самый мелкий).
/// Группа по ним не дробится, когда блок просто сдвинулся вместе с контентом.
fn elements(regions: &[[u32; 4]], dom: &Value) -> Vec<String> {
    let mut names: Vec<String> = regions
        .iter()
        .map(|r| {
            let (cx, cy) = (i64::from(r[0] + r[2] / 2), i64::from(r[1] + r[3] / 2));
            dom.as_array()
                .into_iter()
                .flatten()
                .filter_map(|b| {
                    let at = |i: usize| b[i].as_i64().unwrap_or(0);
                    let inside = cx >= at(1) && cx < at(1) + at(3) && cy >= at(2) && cy < at(2) + at(4);
                    inside.then(|| (at(3) * at(4), b[0].as_str().unwrap_or("?").to_string()))
                })
                .min()
                .map_or_else(|| "background".to_string(), |(_, name)| name)
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Оригинал слева, новый справа, отличия обведены.
fn save_sheet(path: &Path, frames: [(&[u8], u32, u32); 2], boxes: &[[u32; 4]]) -> Result<()> {
    let width = frames[0].1 + frames[1].1 + 8;
    let height = frames[0].2.max(frames[1].2);
    let mut sheet = [255, 0, 0, 255].repeat((width * height) as usize);
    let mut left = 0;
    for (pixels, w, h) in frames {
        for y in 0..h {
            let from = (y * w * 4) as usize;
            let to = ((y * width + left) * 4) as usize;
            sheet[to..to + (w * 4) as usize].copy_from_slice(&pixels[from..from + (w * 4) as usize]);
        }
        for &[bx, by, bw, bh] in boxes {
            let (right, bottom) = ((bx + bw).min(w - 1), (by + bh).min(h - 1));
            let mut dot = |x: u32, y: u32| {
                let at = ((y * width + left + x) * 4) as usize;
                sheet[at..at + 4].copy_from_slice(&[255, 64, 64, 255]);
            };
            (bx.min(w - 1)..=right).for_each(|x| {
                dot(x, by.min(h - 1));
                dot(x, bottom);
            });
            (by.min(h - 1)..=bottom).for_each(|y| {
                dot(bx.min(w - 1), y);
                dot(right, y);
            });
        }
        left += w + 8;
    }
    // Дорожки находят одну группу одновременно: пишем в свой файл и переименовываем.
    let draft = path.with_extension(format!("{}.tmp", std::process::id()));
    // Вдвое меньше по каждой стороне: диск старый, а картинок много.
    let (sw, sh) = (width / 2, height / 2);
    let mut small = Vec::with_capacity((sw * sh * 4) as usize);
    for y in 0..sh {
        for x in 0..sw {
            for c in 0..4 {
                let px = |dx: u32, dy: u32| u32::from(sheet[(((y * 2 + dy) * width + x * 2 + dx) * 4 + c) as usize]);
                small.push(((px(0, 0) + px(1, 0) + px(0, 1) + px(1, 1)) / 4) as u8);
            }
        }
    }
    let mut encoder = png::Encoder::new(std::fs::File::create(&draft)?, sw, sh);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header()?.write_image_data(&small)?;
    // Проигравший гонку просто убирает свой черновик.
    if std::fs::rename(&draft, path).is_err() {
        std::fs::remove_file(&draft)?;
    }
    Ok(())
}

/// Кадр GPUI как есть, быстрым сжатием; пишется в черновик и переименовывается.
fn save_frame(path: &std::path::Path, pixels: &[u8], width: u32, height: u32) -> Result<()> {
    let draft = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut encoder = png::Encoder::new(std::fs::File::create(&draft)?, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header()?.write_image_data(pixels)?;
    if std::fs::rename(&draft, path).is_err() {
        std::fs::remove_file(&draft)?;
    }
    Ok(())
}

const SHEETS: usize = 300;

struct Judge {
    gpu: gpu::Gpu,
    captures: HashMap<u32, capture::Capture>,
    examples: PathBuf,
    clusters: HashSet<String>,
}

impl Judge {
    fn verdict(&mut self, job: &Value) -> Result<Value> {
        let pid = job["pid"].as_u64().ok_or("no pid")? as u32;
        let hwnd = capture::window_of(pid).ok_or("no window")?;
        if self.captures.get(&pid).is_none_or(|c| c.hwnd != hwnd) {
            self.captures.insert(pid, capture::Capture::new(&self.gpu.device, hwnd)?);
        }
        let frame = self.captures.get_mut(&pid).unwrap().latest()?;
        let area = capture::client_box(hwnd)?;
        let (nw, nh) = (area.right - area.left, area.bottom - area.top);
        let new = self.gpu.crop(&frame, area)?;

        let png_bytes = base64::engine::general_purpose::STANDARD.decode(job["old"].as_str().ok_or("no frame")?)?;
        let (pixels, ow, oh) = decode(&png_bytes)?;
        let old = self.gpu.texture(ow, oh, DXGI_FORMAT_R8G8B8A8_UNORM, Some(&pixels), D3D11_USAGE_DEFAULT)?;
        let (w, h) = (ow.min(nw), oh.min(nh));
        let (tiles, columns, rows) = self.gpu.compare(&old, &new, w, h)?;
        let share = tiles.iter().sum::<u32>() as f64 / f64::from(w * h);
        let boxes = regions(&tiles, columns, rows);
        let size_differs = (ow, oh) != (nw, nh);

        let screen = job["screen"].as_str().unwrap_or("?");
        let names = elements(&boxes, &job["boxes"]);
        let mut hasher = DefaultHasher::new();
        (screen, size_differs, &names).hash(&mut hasher);
        let cluster = format!("{screen}-{:010}", hasher.finish() % 10_000_000_000);
        // Не больше SHEETS картинок на судью; остальное восстанавливается по id.
        if !boxes.is_empty() && self.clusters.insert(cluster.clone()) && self.clusters.len() <= SHEETS {
            let path = self.examples.join(format!("{cluster}.png"));
            if !path.exists() {
                let live = self.gpu.read(&new, nw, nh)?;
                save_sheet(&path, [(&pixels, ow, oh), (&live, nw, nh)], &boxes)?;
            }
        }
        if let Some(path) = job["save"].as_str() {
            save_frame(path.as_ref(), &self.gpu.read(&new, nw, nh)?, nw, nh)?;
        }
        let mut reply = json!({"id": job["id"], "elements": names, "score": share, "regions": boxes, "cluster": cluster, "size_differs": size_differs});
        if job["hash"].as_bool() == Some(true) {
            let mut frame_hash = DefaultHasher::new();
            self.gpu.read(&new, nw, nh)?.hash(&mut frame_hash);
            reply["frame"] = json!(frame_hash.finish().to_string());
        }
        Ok(reply)
    }
}

fn main() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let out = PathBuf::from(std::env::args().nth(1).ok_or("usage: gpujudge OUT_DIR")?).join("examples");
    std::fs::create_dir_all(&out)?;
    let mut judge = Judge { gpu: gpu::Gpu::new()?, captures: HashMap::new(), examples: out, clusters: HashSet::new() };
    for line in std::io::stdin().lock().lines() {
        let job: Value = serde_json::from_str(&line?)?;
        // Один сбойный кадр не должен ронять ночной прогон.
        let reply = judge.verdict(&job).unwrap_or_else(|e| json!({"id": job["id"], "error": e.to_string()}));
        println!("{reply}");
        std::io::stdout().flush()?;
    }
    Ok(())
}
