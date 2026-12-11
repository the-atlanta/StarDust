use super::*;

/// `pingColor`: <80мс - emerald, <200мс - amber, иначе - coral.
pub fn ping_color(ping_ms: Option<u32>) -> Rgba {
    match ping_ms {
        None => crate::theme::muted(),
        Some(ping) if ping < 80 => crate::theme::emerald(),
        Some(ping) if ping < 200 => crate::theme::amber(),
        Some(_) => crate::theme::danger(),
    }
}

/// Человеческое имя загрузчика: fabric → Fabric, neoforge → NeoForge.
pub fn loader_label(kind: &str) -> String {
    match kind.to_ascii_lowercase().as_str() {
        "fabric" => "Fabric".into(),
        "neoforge" => "NeoForge".into(),
        "forge" => "Forge".into(),
        "quilt" => "Quilt".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

/// Подпись сборки: «Minecraft 26.2 · Fabric 0.20.1».
pub fn build_caption(minecraft: &str, loader_kind: &str, loader_version: &str) -> String {
    let loader = loader_label(loader_kind);
    if loader_version.is_empty() {
        format!("Minecraft {minecraft} · {loader}")
    } else {
        format!("Minecraft {minecraft} · {loader} {loader_version}")
    }
}
