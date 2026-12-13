//! vello_cpu + softbuffer: без GPU-устройства вообще.

use std::num::NonZeroU32;
use std::sync::Arc;

use vello_cpu::kurbo::{Affine, Rect, RoundedRect, Shape};
use vello_cpu::peniko::{Blob, Color, FontData, ImageAlphaType};
use vello_cpu::{Glyph, PixelMetadata, Pixmap, RenderContext, RenderSettings, Resources};
use winit::window::Window;

use crate::pages;
use crate::scene::{Home, Op, H, W};

pub struct Cpu {
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    context: RenderContext,
    resources: Resources,
    pixmap: Pixmap,
    fonts: [FontData; 2],
    skin: Arc<Pixmap>,
    /// Статичный слой в формате окна: векторы и текст растеризуются один раз.
    still: Vec<u32>,
    threads: u16,
}

impl Cpu {
    pub fn new(window: Arc<Window>, home: &Home, threads: u16) -> Self {
        let display = softbuffer::Context::new(window.clone()).expect("softbuffer");
        let surface = softbuffer::Surface::new(&display, window).expect("поверхность");
        let font = |b: &Vec<u8>| FontData::new(Blob::from(b.clone()), 0);
        let (pixels, w, h) = &home.skin;
        Self {
            surface: resized(surface),
            still: Vec::new(),
            threads,
            context: context(W, H, threads),
            resources: Resources::default(),
            pixmap: Pixmap::new(W as u16, H as u16),
            fonts: [font(&home.fonts[0]), font(&home.fonts[1])],
            skin: Arc::new(Pixmap::from_parts(
                pixels.clone(),
                *w as u16,
                *h as u16,
                PixelMetadata::new(ImageAlphaType::Alpha, true),
            )),
        }
    }

    /// Кадр: статичный слой из кеша плюс персонаж; наружу уходит только его прямоугольник.
    pub fn draw(&mut self, home: &Home, bob: f64) {
        if self.still.is_empty() {
            self.bake(home);
        }
        let (width, height) = (self.skin.width() as usize, self.skin.height() as usize);
        let top = (172.0 + bob).round() as usize;
        let mut buffer = self.surface.buffer_mut().expect("буфер");
        let fresh = buffer.age() == 0;
        let damage = softbuffer::Rect { x: 83, y: 164, width: NonZeroU32::new(width as u32).unwrap(), height: NonZeroU32::new(height as u32 + 16).unwrap() };
        if fresh {
            buffer.copy_from_slice(&self.still);
        } else {
            for y in 164..164 + height + 16 {
                let start = y * W as usize + 83;
                buffer[start..start + width].copy_from_slice(&self.still[start..start + width]);
            }
        }
        for (row, line) in self.skin.data().chunks_exact(width).enumerate() {
            let start = (top + row) * W as usize + 83;
            for (out, p) in buffer[start..start + width].iter_mut().zip(line) {
                let keep = 255 - p.a as u32;
                let mix = |src: u8, shift: u32| (src as u32 + ((*out >> shift) & 255) * keep / 255) << shift;
                *out = mix(p.r, 16) | mix(p.g, 8) | mix(p.b, 0);
            }
        }
        if fresh { buffer.present() } else { buffer.present_with_damage(&[damage]) }.expect("present");
    }

    fn bake(&mut self, home: &Home) {
        self.render(home, 1.0, 0.0);
        self.still = self.pixmap.data().iter().map(pixel).collect();
    }

    fn render(&mut self, home: &Home, scale: f64, scroll: f64) {
        let ctx = &mut self.context;
        ctx.reset();
        let rgba = |c: [u8; 4]| Color::from_rgba8(c[0], c[1], c[2], c[3]);
        let view = f64::from(self.pixmap.height()) / scale;
        for (i, op) in home.ops.iter().enumerate() {
            // Первый примитив — фон: он не едет и заливает всё окно.
            if i > 0 && !pages::visible(op, scroll, view) {
                continue;
            }
            ctx.set_transform(Affine::scale(scale) * Affine::translate((0.0, if i > 0 { -scroll } else { 0.0 })));
            match op {
                Op::Rect([x, y, w, h], radius, color) => {
                    ctx.set_paint(rgba(*color));
                    let (w, h) = if i > 0 { (*w, *h) } else { (w * 4.0, h * 4.0) };
                    let rect = Rect::new(*x, *y, x + w, y + h);
                    if *radius > 0.0 {
                        ctx.fill_path(&RoundedRect::from_rect(rect, *radius).to_path(0.1));
                    } else {
                        ctx.fill_rect(&rect);
                    }
                }
                Op::Text(bold, size, color, glyphs) => {
                    ctx.set_paint(rgba(*color));
                    ctx.glyph_run(&mut self.resources, &self.fonts[*bold as usize])
                        .font_size(*size)
                        .fill_glyphs(glyphs.iter().map(|&(id, x, y)| Glyph { id, x, y }));
                }
            }
        }
        ctx.flush();
        ctx.render(&mut self.pixmap, &mut self.resources);
    }

    /// Новый размер окна: контекст, картинка и поверхность выделяются заново.
    pub fn resize(&mut self, width: u32, height: u32) {
        let nz = |v| NonZeroU32::new(v).expect("размер");
        self.surface.resize(nz(width), nz(height)).expect("resize");
        self.context = context(width, height, self.threads);
        self.pixmap = Pixmap::new(width as u16, height as u16);
    }

    /// Полный кадр без кеша — худший случай для прокрутки и ресайза.
    pub fn full(&mut self, home: &Home, scale: f64, scroll: f64) {
        self.render(home, scale, scroll);
        let mut buffer = self.surface.buffer_mut().expect("буфер");
        for (out, p) in buffer.iter_mut().zip(self.pixmap.data()) {
            *out = pixel(p);
        }
        buffer.present().expect("present");
    }
}

fn pixel(p: &vello_cpu::peniko::color::PremulRgba8) -> u32 {
    (p.r as u32) << 16 | (p.g as u32) << 8 | p.b as u32
}

fn context(width: u32, height: u32, threads: u16) -> RenderContext {
    let settings = RenderSettings { num_threads: threads, ..Default::default() };
    RenderContext::new_with(width as u16, height as u16, settings)
}

fn resized(mut surface: softbuffer::Surface<Arc<Window>, Arc<Window>>) -> softbuffer::Surface<Arc<Window>, Arc<Window>> {
    let nz = |v| NonZeroU32::new(v).expect("размер");
    surface.resize(nz(W), nz(H)).expect("resize");
    surface
}
