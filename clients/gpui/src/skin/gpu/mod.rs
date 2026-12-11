//! Настоящий GPU 3D: wgpu offscreen с аппаратным depth-буфером и MSAA 4x.
//! Кадр возвращается как RGBA-bitmap, его показывает GPUI (`img()`), а
//! OptimizedBackend запекает в кеш. Software-растеризатор - только fallback.

mod context;
mod mesh;
mod target;
#[cfg(test)]
mod tests;

use wgpu::util::DeviceExt;

use super::{Camera, CapeTexture, FaceQuad, SkinTexture};
use crate::raster::Bitmap;
use context::{context, DEPTH, SAMPLES};

/// Создать устройство заранее в фоне, чтобы первый кадр не ждал Metal.
pub(crate) fn prewarm() {
    std::thread::spawn(|| {
        context();
    });
}

/// None - GPU нет или явно выбран software (debug env).
pub(super) fn render(
    quads: &[FaceQuad],
    camera: &Camera,
    texture: &SkinTexture,
    cape: Option<&CapeTexture>,
    width: u32,
    height: u32,
) -> Option<Bitmap> {
    if crate::env_gate::var("STARDUST_GPUI_RENDERER").as_deref() == Some("software") {
        return None;
    }
    let context = context()?;
    let vertices = mesh::vertices(quads, camera);
    let buffer = context.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("skin-mesh"),
        contents: mesh::bytes(&vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let skin = target::upload(context, 64, 64, |x, y| texture.texel(x, y));
    let cape = target::upload(context, 64, 32, |x, y| cape.map_or([0; 4], |c| c.texel(x, y)));
    let bind = context.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &context.layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&skin) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&cape) },
        ],
    });
    let (multisampled, resolved) = target::color_targets(context, width, height);
    let depth = target::attachment(context, width, height, DEPTH, SAMPLES, wgpu::TextureUsages::RENDER_ATTACHMENT);
    let color_view = multisampled.create_view(&Default::default());
    let resolve_view = resolved.create_view(&Default::default());
    let depth_view = depth.create_view(&Default::default());
    let mut encoder = context.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("skin"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                depth_slice: None,
                resolve_target: Some(&resolve_view),
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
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
        pass.set_bind_group(0, &bind, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for pipeline in [&context.opaque, &context.translucent] {
            pass.set_pipeline(pipeline);
            pass.draw(0..vertices.len() as u32, 0..1);
        }
    }
    target::read_back(context, encoder, &resolved)
}
