//! Встроенные ассеты клиента.
//!
//! GPUI забирает их через [`AssetSource`]: `svg()` - SVG-иконки старого
//! лаунчера, `img()` - текстуру скина. Шрифты грузятся отдельно через
//! `cx.text_system().add_fonts(...)` (см. `main.rs`).

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons/logo.svg" => Some(&include_bytes!("../assets/icons/logo.svg")[..]),
            "icons/map.svg" => Some(&include_bytes!("../assets/icons/map.svg")[..]),
            "icons/members.svg" => Some(&include_bytes!("../assets/icons/members.svg")[..]),
            "icons/settings.svg" => Some(&include_bytes!("../assets/icons/settings.svg")[..]),
            "skins/default.png" => Some(&include_bytes!("../assets/skins/default.png")[..]),
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        match path {
            "" => Ok(vec!["icons".into(), "skins".into()]),
            "icons" => Ok(vec![
                "icons/logo.svg".into(),
                "icons/map.svg".into(),
                "icons/members.svg".into(),
                "icons/settings.svg".into(),
            ]),
            "skins" => Ok(vec!["skins/default.png".into()]),
            _ => Ok(Vec::new()),
        }
    }
}
