//! Headless 3D-рендер сцены с игроками (wgpu, аппаратный depth, MSAA 4x).
//!
//! `Renderer::new()` -> `avatar(skin, cape)` -> на каждый кадр
//! `render(&[Draw], &Camera, w, h, background)`.

#![feature(
    portable_simd, float_minimum_maximum, float_mul_add_relaxed, likely_unlikely, postfix_match,
    try_blocks, default_field_values, sort_floats, range_intersect, iter_map_windows,
    iter_next_chunk, iter_array_chunks, try_with_capacity, string_replace_in_place,
    once_cell_try, slice_partial_sort_unstable, yeet_expr, never_patterns, deref_patterns,
    mut_ref, half_open_range_patterns_in_slices, explicit_tail_calls, unsafe_fields,
    inherent_associated_types, associated_type_defaults, derive_from, splat, contracts,
    field_projections, extern_types, profiling_marker_api
)]
#![allow(incomplete_features, unused_features)]

mod camera;
mod context;
mod mesh;
mod target;
#[cfg(test)]
mod tests;

use skin_core::cloth::Cloth;
use skin_core::math::V3;
use skin_core::mesh::Mesh;
use skin_core::skin::{Skin, Texture};
use wgpu::util::DeviceExt;

pub use camera::Camera;
pub(crate) use mesh::Vertex;

/// RGBA, straight alpha.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Текстуры игрока на GPU; создаются один раз.
pub struct Avatar {
    bind: wgpu::BindGroup,
    scale: f32,
}

pub struct Draw<'a> {
    pub avatar: &'a Avatar,
    pub mesh: &'a Mesh,
    /// Результат `Mesh::posed`.
    pub posed: &'a [V3],
    pub cape: Option<&'a Cloth>,
}

pub struct Renderer {
    context: context::Context,
}

impl Renderer {
    pub fn new() -> Result<Self, String> {
        Ok(Self { context: context::create()? })
    }

    pub fn avatar(&self, skin: &Skin, cape: Option<&Texture>) -> Result<Avatar, String> {
        let c = &self.context;
        let t = &skin.texture;
        let skin_view = target::upload(c, t.width, t.height, &t.pixels);
        let cape_view = match cape {
            Some(t) if t.width == 64 && t.height == 32 => target::upload(c, 64, 32, &t.pixels),
            Some(t) => return Err(format!("плащ {}x{}: нужен 64x32", t.width, t.height)),
            None => target::upload(c, 64, 32, &[0; 64 * 32 * 4]),
        };
        let bind = c.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &c.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&skin_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&cape_view) },
            ],
        });
        Ok(Avatar { bind, scale: skin.scale as f32 })
    }

    /// background: RGBA 0..1, None - прозрачный.
    pub fn render(
        &self,
        draws: &[Draw],
        camera: &Camera,
        width: u32,
        height: u32,
        background: Option<[f64; 4]>,
    ) -> Result<Frame, String> {
        let c = &self.context;
        let mut builder = mesh::Builder { camera, aspect: width as f32 / height as f32, out: Vec::new() };
        let mut ranges = Vec::with_capacity(draws.len());
        for draw in draws {
            let start = builder.out.len() as u32;
            builder.body(draw.mesh, draw.posed, draw.avatar.scale);
            if let Some(cloth) = draw.cape {
                builder.cape(cloth);
            }
            ranges.push(start..builder.out.len() as u32);
        }
        // SAFETY: Vertex - repr(C) из f32/u32 без паддинга.
        let bytes = unsafe {
            std::slice::from_raw_parts(builder.out.as_ptr().cast::<u8>(), std::mem::size_of_val(&builder.out[..]))
        };
        let buffer = c.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytes,
            usage: wgpu::BufferUsages::VERTEX,
        });
        let (multisampled, resolved) = target::color_targets(c, width, height);
        let depth = target::attachment(c, width, height, context::DEPTH, context::SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let color_view = multisampled.create_view(&Default::default());
        let resolve_view = resolved.create_view(&Default::default());
        let depth_view = depth.create_view(&Default::default());
        let [r, g, b, a] = background.unwrap_or([0.; 4]);
        let mut encoder = c.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    depth_slice: None,
                    resolve_target: Some(&resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: r * a, g: g * a, b: b * a, a }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_vertex_buffer(0, buffer.slice(..));
            for pipeline in [&c.opaque, &c.translucent] {
                pass.set_pipeline(pipeline);
                for (draw, range) in draws.iter().zip(&ranges) {
                    pass.set_bind_group(0, &draw.avatar.bind, &[]);
                    pass.draw(range.clone(), 0..1);
                }
            }
        }
        target::read_back(c, encoder, &resolved)
    }
}
