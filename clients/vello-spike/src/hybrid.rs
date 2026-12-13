//! vello_hybrid: пути разбирает процессор, закрашивает видеокарта. Версия 0.2
//! собрана на wgpu 29, поэтому рядом с wgpu 30 здесь своё устройство.

use std::sync::Arc;

use glifo::Glyph;
use vello_common::kurbo::{Affine, Rect, RoundedRect, Shape};
use vello_common::peniko::{color::AlphaColor, Blob, FontData};
use vello_hybrid::{RenderSize, RenderTargetConfig, Renderer, Resources, Scene, TextureBindings};
use wgpu29 as wgpu;
use winit::window::Window;

use crate::pages;
use crate::scene::{Home, Op, H, W};

pub struct Hybrid {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    resources: Resources,
    scene: Scene,
    fonts: [FontData; 2],
}

impl Hybrid {
    pub fn new(window: Arc<Window>, home: &Home) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::from_env().unwrap_or_default(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance.create_surface(window).expect("поверхность");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .expect("адаптер");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("устройство");
        let mut config = surface.get_default_config(&adapter, W, H).expect("формат");
        let formats = surface.get_capabilities(&adapter).formats;
        config.format = formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(config.format);
        config.present_mode = if std::env::args().any(|a| a.starts_with("bench")) {
            wgpu::PresentMode::AutoNoVsync
        } else {
            wgpu::PresentMode::AutoVsync
        };
        surface.configure(&device, &config);
        let (renderer, resources) = Renderer::new(&device, &RenderTargetConfig { format: config.format, width: W, height: H });
        let font = |b: &Vec<u8>| FontData::new(Blob::from(b.clone()), 0);
        let fonts = [font(&home.fonts[0]), font(&home.fonts[1])];
        Self { surface, device, queue, config, renderer, resources, scene: Scene::new(W as u16, H as u16), fonts }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        (self.config.width, self.config.height) = (width, height);
        self.surface.configure(&self.device, &self.config);
        self.scene = Scene::new(width as u16, height as u16);
    }

    pub fn full(&mut self, home: &Home, scale: f64, scroll: f64) {
        self.scene.reset();
        let rgba = |c: [u8; 4]| AlphaColor::from_rgba8(c[0], c[1], c[2], c[3]);
        let view = f64::from(self.config.height) / scale;
        for (i, op) in home.ops.iter().enumerate() {
            if i > 0 && !pages::visible(op, scroll, view) {
                continue;
            }
            self.scene.set_transform(Affine::scale(scale) * Affine::translate((0.0, if i > 0 { -scroll } else { 0.0 })));
            match op {
                Op::Rect([x, y, w, h], radius, color) => {
                    self.scene.set_paint(rgba(*color));
                    let (w, h) = if i > 0 { (*w, *h) } else { (w * 4.0, h * 4.0) };
                    let rect = Rect::new(*x, *y, x + w, y + h);
                    if *radius > 0.0 {
                        self.scene.fill_path(&RoundedRect::from_rect(rect, *radius).to_path(0.1));
                    } else {
                        self.scene.fill_rect(&rect);
                    }
                }
                Op::Text(bold, size, color, glyphs) => {
                    self.scene.set_paint(rgba(*color));
                    self.scene
                        .glyph_run(&mut self.resources, &self.fonts[*bold as usize])
                        .font_size(*size)
                        .fill_glyphs(glyphs.iter().map(|&(id, x, y)| Glyph { id, x, y }));
                }
            }
        }
        let wgpu::CurrentSurfaceTexture::Success(frame) = self.surface.get_current_texture() else {
            self.surface.configure(&self.device, &self.config);
            return;
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let size = RenderSize { width: self.config.width, height: self.config.height };
        self.renderer
            .render(&self.scene, &mut self.resources, &self.device, &self.queue, &mut encoder, &size, &view, &TextureBindings::new())
            .expect("рендер");
        self.queue.submit([encoder.finish()]);
        frame.present();
        // Без ожидания замерялась бы только постановка в очередь.
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    }
}
