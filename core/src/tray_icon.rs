//! Значок приложения: в области уведомлений и на окнах лаунчеров.

use super::Handle;

/// Тот же значок, что вшит в клиент Windows.
const APP_ICO: &[u8] = include_bytes!("../../clients/windows-winui/StardustApp/Assets/stardust.ico");

#[link(name = "user32")]
extern "system" {
    fn CreateIconFromResourceEx(data: *const u8, size: u32, icon: i32, version: u32, width: i32, height: i32, flags: u32) -> Handle;
}

/// Самая крупная картинка из `.ico`; ноль — если файл не разобрался.
fn largest(ico: &[u8]) -> Option<&[u8]> {
    let number = |at: usize| ico.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let count = usize::from(*ico.get(4)?);
    (0..count)
        .filter_map(|i| {
            let entry = 6 + i * 16;
            let (size, offset) = (number(entry + 8)?, number(entry + 12)?);
            ico.get(offset..offset.checked_add(size)?)
        })
        .max_by_key(|image| image.len())
}

pub(super) fn app_icon() -> Handle {
    let Some(image) = largest(APP_ICO) else {
        return std::ptr::null_mut();
    };
    // SAFETY: данные живут всю программу, размер передан вместе с ними.
    unsafe { CreateIconFromResourceEx(image.as_ptr(), image.len() as u32, 1, 0x0003_0000, 0, 0, 0) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn app_icon_is_readable() {
        assert!(!super::app_icon().is_null());
    }
}
