//! Минимальный PNG-кодек для скинов (RGBA8): энкодер (фильтр 0) и
//! декодер с анфильтром. Нужен только для кропа головы и демо-фикстур —
//! чужие PNG отдаём как есть байтами, не перекодируя.

use std::io::Read as _;

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(kind);
    crc_data.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
}

/// rgba: width*height*4 байт, построчно без фильтров.
pub fn encode_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let stride = (width * 4) as usize;
    let mut raw = Vec::with_capacity((stride + 1) * height as usize);
    for row in rgba.chunks(stride) {
        raw.push(0u8);
        raw.extend_from_slice(row);
    }
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    use std::io::Write as _;
    let _ = encoder.write_all(&raw);
    let compressed = encoder.finish().unwrap_or_default();
    let mut out = PNG_SIGNATURE.to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &compressed);
    chunk(&mut out, b"IEND", &[]);
    out
}

struct Decoded {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// Декодирует только 8-битный RGBA PNG (тип 6) — формат скинов Mojang.
pub fn decode_rgba8(png: &[u8]) -> Option<Decoded> {
    if png.len() < 8 || png[..8] != PNG_SIGNATURE {
        return None;
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut idat: Vec<u8> = Vec::new();
    while pos + 12 <= png.len() {
        let len = u32::from_be_bytes([png[pos], png[pos + 1], png[pos + 2], png[pos + 3]]) as usize;
        let kind = &png[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len)?;
        if data_end + 4 > png.len() {
            return None;
        }
        match kind {
            b"IHDR" => {
                if len < 13 {
                    return None;
                }
                width = u32::from_be_bytes([png[data_start], png[data_start + 1], png[data_start + 2], png[data_start + 3]]);
                height = u32::from_be_bytes([png[data_start + 4], png[data_start + 5], png[data_start + 6], png[data_start + 7]]);
                if png[data_start + 8] != 8 || png[data_start + 9] != 6 {
                    return None;
                }
            }
            b"IDAT" => idat.extend_from_slice(&png[data_start..data_end]),
            b"IEND" => break,
            _ => {}
        }
        pos = data_end + 4;
    }
    if width == 0 || height == 0 || idat.is_empty() {
        return None;
    }
    let mut decoder = flate2::read::ZlibDecoder::new(&idat[..]);
    let mut raw = Vec::new();
    decoder.read_to_end(&mut raw).ok()?;
    let stride = (width * 4) as usize;
    if raw.len() < (stride + 1) * height as usize {
        return None;
    }
    let mut rgba = vec![0u8; stride * height as usize];
    let mut prev_row = vec![0u8; stride];
    for y in 0..height as usize {
        let row_start = y * (stride + 1);
        let filter = raw[row_start];
        let mut row = raw[row_start + 1..row_start + 1 + stride].to_vec();
        for x in 0..stride {
            let left = if x >= 4 { row[x - 4] } else { 0 };
            let up = prev_row[x];
            let up_left = if x >= 4 { prev_row[x - 4] } else { 0 };
            let predictor = match filter {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
                4 => paeth(left, up, up_left),
                _ => return None,
            };
            row[x] = row[x].wrapping_add(predictor);
        }
        rgba[y * stride..(y + 1) * stride].copy_from_slice(&row);
        prev_row = row;
    }
    Some(Decoded { width, height, rgba })
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = i32::from(a);
    let b = i32::from(b);
    let c = i32::from(c);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

/// Кроп головы: регион (8, 8) размером 8x8 в классической раскладке скина.
pub fn crop_head_png(png: &[u8]) -> Option<Vec<u8>> {
    let decoded = decode_rgba8(png)?;
    if decoded.width < 16 || decoded.height < 16 {
        return None;
    }
    let stride = (decoded.width * 4) as usize;
    let mut cropped = Vec::with_capacity(8 * 8 * 4);
    for y in 8..16 {
        let start = y * stride + 8 * 4;
        cropped.extend_from_slice(&decoded.rgba[start..start + 8 * 4]);
    }
    // Шапка (второй слой, x=40..48) поверх лица. В старых 64×32 скинах она
    // часто залита сплошным цветом — такую не накладываем.
    let hat: Vec<&[u8]> = (8..16)
        .flat_map(|y| decoded.rgba[y * stride + 40 * 4..].chunks_exact(4).take(8))
        .collect();
    let legacy_fill = decoded.height * 2 == decoded.width && hat.iter().all(|p| p[3] == 255);
    if decoded.width >= 64 && !legacy_fill {
        for (face, hat) in cropped.chunks_exact_mut(4).zip(hat) {
            let a = u32::from(hat[3]);
            for c in 0..3 {
                face[c] = ((u32::from(hat[c]) * a + u32::from(face[c]) * (255 - a)) / 255) as u8;
            }
            face[3] = face[3].max(hat[3]);
        }
    }
    Some(encode_rgba(8, 8, &cropped))
}

pub fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    decode_rgba8(png).map(|d| (d.width, d.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_roundtrip_and_head_crop() {
        let mut rgba = vec![0u8; 64 * 64 * 4];
        for (i, px) in rgba.chunks_mut(4).enumerate() {
            px[0] = (i % 256) as u8;
            px[1] = 128;
            px[2] = 200;
            px[3] = 255;
        }
        // Шапка прозрачна, кроме одного пикселя: он ложится поверх лица.
        for y in 8..16 {
            for x in 40..48 {
                rgba[(y * 64 + x) * 4 + 3] = if (x, y) == (41, 8) { 255 } else { 0 };
            }
        }
        let png = encode_rgba(64, 64, &rgba);
        assert_eq!(&png[..8], &PNG_SIGNATURE);
        assert_eq!(png_dimensions(&png), Some((64, 64)));
        let head = crop_head_png(&png).expect("head crop");
        assert_eq!(png_dimensions(&head), Some((8, 8)));
        // Пиксель (8,8) оригинала равен пикселю (0,0) кропа.
        let orig = decode_rgba8(&png).unwrap();
        let cropped = decode_rgba8(&head).unwrap();
        let orig_px = &orig.rgba[(8 * 64 + 8) * 4..(8 * 64 + 8) * 4 + 4];
        assert_eq!(&cropped.rgba[0..4], orig_px);
        let hat_px = &orig.rgba[(8 * 64 + 41) * 4..(8 * 64 + 41) * 4 + 4];
        assert_eq!(&cropped.rgba[4..8], hat_px);
    }
}
