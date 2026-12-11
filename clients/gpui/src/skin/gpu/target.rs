//! Offscreen-цели, текстуры скина/плаща и чтение кадра обратно в RGBA.

use super::context::{Context, COLOR, SAMPLES};
use crate::raster::Bitmap;

pub(super) fn attachment(
    context: &Context,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    samples: u32,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    context.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub(super) fn upload(
    context: &Context,
    width: u32,
    height: u32,
    texel: impl Fn(usize, usize) -> [u8; 4],
) -> wgpu::TextureView {
    let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
    let texture = attachment(context, width, height, COLOR, 1, usage);
    let pixels: Vec<u8> = (0..height as usize)
        .flat_map(|y| (0..width as usize).map(move |x| (x, y)))
        .flat_map(|(x, y)| texel(x, y))
        .collect();
    context.queue.write_texture(
        texture.as_image_copy(),
        &pixels,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
        texture.size(),
    );
    texture.create_view(&Default::default())
}

pub(super) fn color_targets(context: &Context, width: u32, height: u32) -> (wgpu::Texture, wgpu::Texture) {
    let render = wgpu::TextureUsages::RENDER_ATTACHMENT;
    (
        attachment(context, width, height, COLOR, SAMPLES, render),
        attachment(context, width, height, COLOR, 1, render | wgpu::TextureUsages::COPY_SRC),
    )
}

/// Дождаться GPU и вернуть straight-alpha RGBA (resolve даёт premultiplied).
pub(super) fn read_back(
    context: &Context,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
) -> Option<Bitmap> {
    let (width, height) = (texture.width(), texture.height());
    let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(row * height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
        },
        texture.size(),
    );
    context.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    context.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    let mapped = slice.get_mapped_range().ok()?;
    let mut bitmap = Bitmap::new(width, height);
    for (out, line) in bitmap.pixels.chunks_exact_mut(width as usize * 4).zip(mapped.chunks(row as usize)) {
        out.copy_from_slice(&line[..out.len()]);
        for pixel in out.chunks_exact_mut(4) {
            let alpha = u32::from(pixel[3]);
            if alpha > 0 && alpha < 255 {
                for channel in &mut pixel[..3] {
                    *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
    }
    Some(bitmap)
}
