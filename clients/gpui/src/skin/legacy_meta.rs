//! Метаданные скина из старого лаунчера: тот же кеш-каталог, `*.json`
//! с `{dataUrl, model}` (стора старого лаунчера хранит skin_model).
//! GPUI-кеш пишет только PNG - модель восстанавливаем подбором по пикселям.

use super::*;

/// Метаданные скина из старого лаунчера для подобранной по пикселям текстуры.
pub(crate) struct LegacySkinMeta {
    pub model: Option<SkinModel>,
    /// PNG плаща (64×32) из `capeUrl`, если в метаданных он есть.
    pub cape_png: Option<Vec<u8>>,
}

/// Метаданные из старого лаунчера в общем кеш-каталоге: `*.json` вида
/// `{dataUrl, model, capeUrl}`; скин подбирается по пикселям
/// (dataUrl нормализуется так же, как текстура при загрузке).
pub(crate) fn legacy_cache_metadata(texture: &SkinTexture) -> LegacySkinMeta {
    let empty = LegacySkinMeta {
        model: None,
        cape_png: None,
    };
    let Ok(entries) = fs::read_dir(cache_dir()) else {
        return empty;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        let Some(data_url) = json.get("dataUrl").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(encoded) = data_url.split_once(',').map(|(_, b64)| b64) else {
            continue;
        };
        let Some(png) = decode_base64(encoded) else {
            continue;
        };
        let Some(candidate) = SkinTexture::from_png_any_size(&png) else {
            continue;
        };
        if candidate == texture.pixels().to_vec() {
            let model = json
                .get("model")
                .and_then(|v| v.as_str())
                .and_then(SkinModel::parse);
            let cape_png = json
                .get("capeUrl")
                .and_then(|v| v.as_str())
                .and_then(|url| url.split_once(',').map(|(_, b64)| b64))
                .and_then(decode_base64);
            return LegacySkinMeta { model, cape_png };
        }
    }
    empty
}

pub(crate) fn legacy_cache_model(texture: &SkinTexture) -> Option<SkinModel> {
    legacy_cache_metadata(texture).model
}

/// Минимальный base64-декодер (стандартный алфавит, с padding).
pub(crate) fn decode_base64(encoded: &str) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u32> {
        match byte {
            b'A'..=b'Z' => Some((byte - b'A') as u32),
            b'a'..=b'z' => Some((byte - b'a' + 26) as u32),
            b'0'..=b'9' => Some((byte - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = encoded.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for chunk in bytes.chunks(4) {
        let mut vals = [0u32; 4];
        let mut pad = 0usize;
        for (i, &byte) in chunk.iter().enumerate() {
            if byte == b'=' {
                pad += 1;
            } else {
                vals[i] = value(byte)?;
            }
        }
        if pad > 2 || chunk.len() < 2 {
            return None;
        }
        let triple = (vals[0] << 18) | (vals[1] << 12) | (vals[2] << 6) | vals[3];
        out.push((triple >> 16) as u8);
        if pad < 2 && chunk.len() > 2 {
            out.push((triple >> 8) as u8);
        }
        if pad < 1 && chunk.len() > 3 {
            out.push(triple as u8);
        }
    }
    Some(out)
}
