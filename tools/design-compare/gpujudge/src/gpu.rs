//! D3D11: текстуры, compute-шейдер и чтение результата.

use windows::core::{s, Result};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

pub struct Gpu {
    pub device: ID3D11Device,
    context: ID3D11DeviceContext,
    shader: ID3D11ComputeShader,
}

impl Gpu {
    pub fn new() -> Result<Self> {
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, Default::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
            let (device, context) = (device.unwrap(), context.unwrap());
            let source = include_str!("compare.hlsl");
            let (mut code, mut errors) = (None, None);
            let compiled = D3DCompile(source.as_ptr() as _, source.len(), None, None, None, s!("main"), s!("cs_5_0"), 0, 0, &mut code, Some(&mut errors));
            if let Some(e) = &errors {
                eprintln!("{}", String::from_utf8_lossy(std::slice::from_raw_parts(e.GetBufferPointer() as *const u8, e.GetBufferSize())));
            }
            compiled?;
            let code = code.unwrap();
            let bytes = std::slice::from_raw_parts(code.GetBufferPointer() as *const u8, code.GetBufferSize());
            let mut shader = None;
            device.CreateComputeShader(bytes, None, Some(&mut shader))?;
            Ok(Self { device, context, shader: shader.unwrap() })
        }
    }

    pub fn texture(&self, w: u32, h: u32, format: DXGI_FORMAT, rgba: Option<&[u8]>, usage: D3D11_USAGE) -> Result<ID3D11Texture2D> {
        let staging = usage == D3D11_USAGE_STAGING;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: usage,
            BindFlags: if staging { 0 } else { D3D11_BIND_SHADER_RESOURCE.0 as u32 },
            CPUAccessFlags: if staging { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let data = rgba.map(|p| D3D11_SUBRESOURCE_DATA { pSysMem: p.as_ptr() as _, SysMemPitch: w * 4, SysMemSlicePitch: 0 });
        let mut texture = None;
        unsafe { self.device.CreateTexture2D(&desc, data.as_ref().map(|d| d as *const _), Some(&mut texture))? };
        Ok(texture.unwrap())
    }

    /// Копия куска кадра (клиентская область) в свою текстуру.
    pub fn crop(&self, frame: &ID3D11Texture2D, area: D3D11_BOX) -> Result<ID3D11Texture2D> {
        let out = self.texture(area.right - area.left, area.bottom - area.top, DXGI_FORMAT_B8G8R8A8_UNORM, None, D3D11_USAGE_DEFAULT)?;
        unsafe { self.context.CopySubresourceRegion(&out, 0, 0, 0, 0, frame, 0, Some(&area)) };
        Ok(out)
    }

    /// Пиксели текстуры в памяти (нужны только для картинки-примера).
    pub fn read(&self, texture: &ID3D11Texture2D, w: u32, h: u32) -> Result<Vec<u8>> {
        let staging = self.texture(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, None, D3D11_USAGE_STAGING)?;
        unsafe {
            self.context.CopyResource(&staging, texture);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                let row = std::slice::from_raw_parts((map.pData as *const u8).add((y * map.RowPitch) as usize), (w * 4) as usize);
                out.extend(row.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]));
            }
            self.context.Unmap(&staging, 0);
            Ok(out)
        }
    }

    /// Счётчики отличий по плиткам 8x8.
    pub fn compare(&self, old: &ID3D11Texture2D, new: &ID3D11Texture2D, w: u32, h: u32) -> Result<(Vec<u32>, u32, u32)> {
        let (columns, rows) = (w.div_ceil(8), h.div_ceil(8));
        let bytes = columns * rows * 4;
        unsafe {
            let mut desc = D3D11_BUFFER_DESC {
                ByteWidth: bytes, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
                CPUAccessFlags: 0, MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32, StructureByteStride: 4,
            };
            let mut tiles = None;
            self.device.CreateBuffer(&desc, None, Some(&mut tiles))?;
            let tiles = tiles.unwrap();
            let constants_desc = D3D11_BUFFER_DESC { ByteWidth: 16, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            let constants = [w, h, columns, 0u32];
            let data = D3D11_SUBRESOURCE_DATA { pSysMem: constants.as_ptr() as _, ..Default::default() };
            let mut cbuffer = None;
            self.device.CreateBuffer(&constants_desc, Some(&data), Some(&mut cbuffer))?;
            let (mut a, mut b, mut uav) = (None, None, None);
            self.device.CreateShaderResourceView(old, None, Some(&mut a))?;
            self.device.CreateShaderResourceView(new, None, Some(&mut b))?;
            self.device.CreateUnorderedAccessView(&tiles, None, Some(&mut uav))?;
            self.context.CSSetShader(&self.shader, None);
            self.context.CSSetConstantBuffers(0, Some(&[cbuffer]));
            self.context.CSSetShaderResources(0, Some(&[a, b]));
            self.context.CSSetUnorderedAccessViews(0, 1, Some(&uav), None);
            self.context.Dispatch(columns, rows, 1);
            self.context.CSSetShaderResources(0, Some(&[None, None]));
            self.context.CSSetUnorderedAccessViews(0, 1, Some(&None), None);

            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut staging = None;
            self.device.CreateBuffer(&desc, None, Some(&mut staging))?;
            let staging = staging.unwrap();
            self.context.CopyResource(&staging, &tiles);
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            let out = std::slice::from_raw_parts(map.pData as *const u32, (columns * rows) as usize).to_vec();
            self.context.Unmap(&staging, 0);
            Ok((out, columns, rows))
        }
    }
}
