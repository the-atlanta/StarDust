//! Пробная главная для замера потребления: `vello-spike cpu|gpu|empty-cpu|empty-gpu [anim] [skin.png]`.
#![windows_subsystem = "windows"]

mod bench;
mod cpu;
mod gpu;
mod hybrid;
mod pages;
mod scene;

use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

pub enum Backend {
    Cpu(cpu::Cpu),
    Gpu(gpu::Gpu),
    Hybrid(Box<hybrid::Hybrid>),
}

impl Backend {
    fn resize(&mut self, width: u32, height: u32) {
        match self {
            Self::Cpu(c) => c.resize(width, height),
            Self::Gpu(g) => g.resize(width, height),
            Self::Hybrid(h) => h.resize(width, height),
        }
    }

    fn full(&mut self, page: &scene::Home, scale: f64, scroll: f64) {
        match self {
            Self::Cpu(c) => c.full(page, scale, scroll),
            Self::Gpu(g) => g.full(page, scale, scroll),
            Self::Hybrid(h) => h.full(page, scale, scroll),
        }
    }
}

struct App {
    mode: String,
    animate: bool,
    home: scene::Home,
    started: Instant,
    drawn: Duration,
    reported: bool,
    state: Option<(Arc<Window>, Backend)>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        let attributes = Window::default_attributes()
            .with_title(format!("vello-spike {}", self.mode))
            .with_resizable(false)
            .with_inner_size(PhysicalSize::new(scene::W, scene::H));
        let window = Arc::new(events.create_window(attributes).expect("окно"));
        if self.mode.starts_with("bench") {
            let threads = std::env::args().find_map(|a| a.strip_prefix("threads=")?.parse().ok()).unwrap_or(0);
            bench::run(&window, &self.home, &self.mode, threads);
            events.exit();
            return;
        }
        let backend = if self.mode.ends_with("hybrid") {
            Backend::Hybrid(Box::new(hybrid::Hybrid::new(window.clone(), &self.home)))
        } else if self.mode.ends_with("gpu") {
            Backend::Gpu(gpu::Gpu::new(window.clone(), &self.home))
        } else {
            Backend::Cpu(cpu::Cpu::new(window.clone(), &self.home, 0))
        };
        self.state = Some((window, backend));
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some((window, backend)) = &mut self.state else { return };
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::RedrawRequested if window.is_minimized() != Some(true) => {
                let bob = if self.animate { (self.started.elapsed().as_secs_f64() * 2.0).sin() * 4.0 } else { 0.0 };
                // Холодный старт: скрипт кладёт в T0 время запуска (мс от эпохи).
                let cold = !self.reported;
                match backend {
                    Backend::Cpu(c) => c.draw(&self.home, bob),
                    Backend::Gpu(g) => g.draw(&self.home, bob),
                    Backend::Hybrid(h) => h.full(&self.home, 1.0, 0.0),
                }
                if cold {
                    self.reported = true;
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
                    if let Some(t0) = std::env::var("T0").ok().and_then(|v| v.parse::<u128>().ok()) {
                        println!("first frame {} ms", now.saturating_sub(t0));
                        events.exit();
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let visible = self.state.as_ref().is_some_and(|(w, _)| w.is_minimized() != Some(true));
        if self.animate && visible {
            events.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(33)));
            if let Some((window, _)) = &self.state {
                if self.started.elapsed().saturating_sub(self.drawn) >= Duration::from_millis(30) {
                    self.drawn = self.started.elapsed();
                    window.request_redraw();
                }
            }
        } else {
            events.set_control_flow(ControlFlow::Wait);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().cloned().unwrap_or_else(|| "cpu".into());
    let animate = args.iter().any(|a| a == "anim");
    let skin = args.iter().find(|a| a.ends_with(".png")).cloned();
    let mut home = scene::build(skin);
    if mode.starts_with("empty") {
        home.ops.truncate(1);
    }
    let mut app = App { mode, animate, home, started: Instant::now(), drawn: Duration::ZERO, reported: false, state: None };
    EventLoop::new().expect("цикл событий").run_app(&mut app).expect("окно");
}
