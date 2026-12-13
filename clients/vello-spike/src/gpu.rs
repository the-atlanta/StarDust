//! vello на wgpu (compute), как он задуман.

use std::sync::Arc;

use vello::kurbo::{Affine, Rect, RoundedRect};
use vello::peniko::{Blob, Color, Fill, FontData, ImageAlphaType, ImageData, ImageFormat};
use vello::util::{RenderContext, RenderSurface};
use vello::{wgpu, AaConfig, AaSupport, Glyph, RenderParams, Renderer, RendererOptions, Scene};
use winit::window::Window;

use crate::pages;
use crate::scene::{Home, Op, H, W};

fn present_mode() -> wgpu::PresentMode {
    // В замере vsync скрыл бы настоящее время кадра.
    if std::env::args().any(|a| a.starts_with("bench")) {
        wgpu::PresentMode::AutoNoVsync
    } else {
        wgpu::PresentMode::AutoVsync
    }
}

pub struct Gpu {
    context: RenderContext,
    surface: RenderSurface<'static>,
    renderer: Renderer,
    scene: Scene,
    fonts: [FontData; 2],
    skin: ImageData,
}

impl Gpu {
    pub fn new(window: Arc<Window>, home: &Home) -> Self {
        let mut context = RenderContext::new();
        let surface = pollster::block_on(context.create_surface(window, W, H, present_mode()))
            .expect("поверхность");
        let renderer = Renderer::new(
            &context.devices[surface.dev_id].device,
            RendererOptions { antialiasing_support: AaSupport::area_only(), ..Default::default() },
        )
        .expect("vello");
        let font = |b: &Vec<u8>| FontData::new(Blob::from(b.clone()), 0);
        let (pixels, width, height) = &home.skin;
        let skin = ImageData {
            data: Blob::from(pixels.clone()),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: *width,
            height: *height,
        };
        let fonts = [font(&home.fonts[0]), font(&home.fonts[1])];
        Self { context, surface, renderer, scene: Scene::new(), fonts, skin }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.context.resize_surface(&mut self.surface, width, height);
    }

    pub fn full(&mut self, home: &Home, scale: f64, scroll: f64) {
        self.encode(home, scale, scroll);
        self.show();
        // Без ожидания замерялась бы только постановка в очередь.
        let device = &self.context.devices[self.surface.dev_id].device;
        device.poll(wgpu::PollType::wait_indefinitely()).expect("poll");
    }

    pub fn draw(&mut self, home: &Home, bob: f64) {
        self.encode(home, 1.0, 0.0);
        self.scene.draw_image(&self.skin, Affine::translate((83.0, 172.0 + bob)));
        self.show();
    }

    fn encode(&mut self, home: &Home, scale: f64, scroll: f64) {
        self.scene.reset();
        let rgba = |c: [u8; 4]| Color::from_rgba8(c[0], c[1], c[2], c[3]);
        let view = f64::from(self.surface.config.height) / scale;
        for (i, op) in home.ops.iter().enumerate() {
            if i > 0 && !pages::visible(op, scroll, view) {
                continue;
            }
            let transform = Affine::scale(scale) * Affine::translate((0.0, if i > 0 { -scroll } else { 0.0 }));
            match op {
                Op::Rect([x, y, w, h], radius, color) => {
                    let (w, h) = if i > 0 { (*w, *h) } else { (w * 4.0, h * 4.0) };
                    let rect = RoundedRect::from_rect(Rect::new(*x, *y, x + w, y + h), *radius);
                    self.scene.fill(Fill::NonZero, transform, rgba(*color), None, &rect);
                }
                Op::Text(bold, size, color, glyphs) => {
                    self.scene
                        .draw_glyphs(&self.fonts[*bold as usize])
                        .transform(transform)
                        .font_size(*size)
                        .brush(rgba(*color))
                        .draw(Fill::NonZero, glyphs.iter().map(|&(id, x, y)| Glyph { id, x, y }));
                }
            }
        }
    }

    fn show(&mut self) {
        let device = &self.context.devices[self.surface.dev_id];
        let params = RenderParams {
            base_color: Color::BLACK,
            width: self.surface.config.width,
            height: self.surface.config.height,
            antialiasing_method: AaConfig::Area,
        };
        self.renderer
            .render_to_texture(&device.device, &device.queue, &self.scene, &self.surface.target_view, &params)
            .expect("рендер");
        let wgpu::CurrentSurfaceTexture::Success(frame) = self.surface.surface.get_current_texture() else {
            self.context.configure_surface(&self.surface);
            return;
        };
        let mut encoder = device.device.create_command_encoder(&Default::default());
        let view = frame.texture.create_view(&Default::default());
        self.surface.blitter.copy(&device.device, &mut encoder, &self.surface.target_view, &view);
        device.queue.submit([encoder.finish()]);
        device.queue.present(frame);
    }
}
