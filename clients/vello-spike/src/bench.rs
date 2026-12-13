//! `vello-spike bench-cpu|bench-gpu [threads=N]`: время кадра вместе с выводом в окно.

use std::sync::Arc;
use std::time::Instant;

use winit::window::Window;

use crate::scene::Home;
use crate::{cpu, gpu, pages, Backend};

const FRAMES: usize = 90;

/// Размер окна в пикселях; страница масштабируется, чтобы заполнить его.
const SIZES: [(&str, u32, u32); 4] =
    [("1100x700", 1100, 700), ("1920x1080", 1920, 1080), ("2x 2200x1400", 2200, 1400), ("2x 3840x2160", 3840, 2160)];

fn report(label: &str, size: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    let p99 = times[(times.len() - 1) * 99 / 100];
    println!("{label} | {size} | mean {mean:.2} ms | p99 {p99:.2} ms | worst {:.2} ms", times[times.len() - 1]);
}

pub fn run(window: &Arc<Window>, home: &Home, mode: &str, threads: u16) {
    let mut backend = if mode.ends_with("hybrid") {
        Backend::Hybrid(Box::new(crate::hybrid::Hybrid::new(window.clone(), home)))
    } else if mode.ends_with("gpu") {
        Backend::Gpu(gpu::Gpu::new(window.clone(), home))
    } else {
        Backend::Cpu(cpu::Cpu::new(window.clone(), home, threads))
    };
    let (news, rating) = (pages::news(home), pages::rating(home));
    // Видеокарта на больших окнах уже подвешивала систему: только два размера.
    let sizes = if mode.ends_with("cpu") { &SIZES[..] } else { &SIZES[..2] };
    for &(size, width, height) in sizes {
        let scale = (width as f64 / 1100.0).min(height as f64 / 700.0);
        for (label, page, step) in [("home", home, 0.0), ("news", &news, 0.0), ("rating", &rating, 0.0), ("news scroll", &news, 9.0), ("rating scroll", &rating, 9.0)] {
            backend.resize(width, height);
            let mut times = Vec::with_capacity(FRAMES);
            for i in 0..FRAMES + 3 {
                let started = Instant::now();
                backend.full(page, scale, i as f64 * step);
                if i >= 3 {
                    times.push(started.elapsed().as_secs_f64() * 1000.0);
                }
            }
            report(label, size, times);
        }
        // Ресайз: каждый кадр новый размер, буферы выделяются заново.
        let mut times = Vec::with_capacity(FRAMES);
        for i in 0..FRAMES {
            let delta = (i % 30) as u32 * 4;
            let started = Instant::now();
            backend.resize(width - delta, height - delta);
            backend.full(home, scale, 0.0);
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        report("home resize", size, times);
    }
}
