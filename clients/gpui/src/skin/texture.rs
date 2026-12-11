use super::*;

impl SkinTexture {
    /// Скин по умолчанию: запечённая текстура старого лаунчера.
    pub fn default_skin() -> Self {
        let mut pixels = Vec::with_capacity(TEX_SIZE * TEX_SIZE);
        for y in 0..skin_texture::HEIGHT {
            for x in 0..skin_texture::WIDTH {
                let (r, g, b, a) = skin_texture::texel(x, y);
                pixels.push([r, g, b, a]);
            }
        }
        Self { pixels }
    }

    /// Порядок выбора: env-скин → последний из кеша → встроенный дефолт.
    pub fn load() -> Self {
        Self::load_with_model().0
    }

    /// Загрузка вместе с моделью (slim/classic) из метаданных скина:
    /// детект по сырым пикселям env-скина; для кеша - sidecar
    /// `<hash>.model`, иначе метаданные старого лаунчера из того же
    /// каталога (`*.json` с dataUrl+model, подбор по пикселям), иначе
    /// детект по пикселям кеша. None - вызывающий решает (classic).
    pub fn load_with_model() -> (Self, Option<SkinModel>) {
        if crate::env_gate::var_os("STARDUST_GPUI_SKIN").is_some() {
            if let Some(runtime) = skin_texture::runtime_skin() {
                let texture = Self {
                    pixels: runtime
                        .pixels
                        .iter()
                        .map(|&(r, g, b, a)| [r, g, b, a])
                        .collect(),
                };
                let model = if runtime.slim_detected {
                    SkinModel::Slim
                } else {
                    SkinModel::Classic
                };
                cache_store(&texture, Some(model));
                return (texture, Some(model));
            }
        }
        match cache_load_last_with_model() {
            Some((texture, model)) => (texture, model),
            None => (Self::default_skin(), None),
        }
    }

    pub(crate) fn pixels(&self) -> &[[u8; 4]] {
        &self.pixels
    }

    pub(crate) fn from_pixels(pixels: Vec<[u8; 4]>) -> Self {
        Self { pixels }
    }

    pub(crate) fn texel(&self, x: usize, y: usize) -> [u8; 4] {
        if x >= TEX_SIZE || y >= TEX_SIZE {
            return [0, 0, 0, 0];
        }
        self.pixels[y * TEX_SIZE + x]
    }

    pub(crate) fn to_png(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(TEX_SIZE * TEX_SIZE * 4);
        for pixel in &self.pixels {
            bytes.extend_from_slice(pixel);
        }
        use image::ImageEncoder as _;
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&bytes, 64, 64, image::ExtendedColorType::Rgba8)
            .expect("PNG в памяти кодируется всегда");
        png
    }

    /// PNG любого поддерживаемого размера → нормализованные пиксели 64×64
    /// (для подбора скина по метаданным старого лаунчера).
    pub(crate) fn from_png_any_size(png: &[u8]) -> Option<Vec<[u8; 4]>> {
        let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .ok()?
            .to_rgba8();
        let raw: Vec<(u8, u8, u8, u8)> = image
            .pixels()
            .map(|pixel| (pixel[0], pixel[1], pixel[2], pixel[3]))
            .collect();
        let normalized =
            skin_texture::normalize_raw_pixels(raw, image.width() as usize, image.height() as usize)?;
        Some(
            normalized
                .iter()
                .map(|&(r, g, b, a)| [r, g, b, a])
                .collect(),
        )
    }

    pub(crate) fn from_png(png: &[u8]) -> Option<Self> {
        let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .ok()?
            .to_rgba8();
        if image.width() != 64 || image.height() != 64 {
            return None;
        }
        Some(Self {
            pixels: image.pixels().map(|pixel| pixel.0).collect(),
        })
    }
}

/// FNV-1a: стабильный ключ кеша без внешних зависимостей.
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Каталог кеша скинов.
///
/// `STARDUST_GPUI_SKIN_CACHE_DIR` → `STARDUST_DATA_DIR/skin-cache` →
/// `~/Library/Application Support/com.stardust.launcher/skin-cache`
/// (на других ОС - `$XDG_DATA_HOME`/`~/.local/share`).
pub fn cache_dir() -> PathBuf {
    if let Some(dir) = crate::env_gate::var_os("STARDUST_GPUI_SKIN_CACHE_DIR") {
        return PathBuf::from(dir);
    }
    if let Some(dir) = crate::env_gate::var_os("STARDUST_DATA_DIR") {
        return PathBuf::from(dir).join("skin-cache");
    }
    let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/com.stardust.launcher/skin-cache")
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("stardust/skin-cache")
    }
}

/// Сохранить текстуру в кеш и обновить указатель `last`.
/// Модель пишем в sidecar `<hash>.model` - без неё кеш терял slim/classic.
pub(crate) fn cache_store(texture: &SkinTexture, model: Option<SkinModel>) {
    let dir = cache_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let png = texture.to_png();
    let key = format!("{:016x}", fnv1a(&png));
    if fs::write(dir.join(format!("{key}.png")), &png).is_ok() {
        let _ = fs::write(dir.join("last"), &key);
        if let Some(model) = model {
            let _ = fs::write(dir.join(format!("{key}.model")), model.label());
        }
    }
}

/// Последний скин из кеша (`last` → `<hash>.png`) вместе с моделью:
/// sidecar → метаданные старого лаунчера в том же каталоге → детект.
pub(crate) fn cache_load_last_with_model() -> Option<(SkinTexture, Option<SkinModel>)> {
    let dir = cache_dir();
    let key = fs::read_to_string(dir.join("last")).ok()?;
    let key = key.trim().to_string();
    if key.is_empty() {
        return None;
    }
    let png = fs::read(dir.join(format!("{key}.png"))).ok()?;
    let texture = SkinTexture::from_png(&png)?;
    // Надёжные источники (sidecar, метаданные старого лаунчера) можно
    // закрепить в sidecar. Детект по уже нормализованным пикселям кеша
    // ненадёжен (колонка-признак закрашена) - его не persist-им.
    let from_metadata = fs::read_to_string(dir.join(format!("{key}.model")))
        .ok()
        .and_then(|raw| SkinModel::parse(raw.trim()))
        .or_else(|| super::legacy_meta::legacy_cache_model(&texture));
    let model = from_metadata.or_else(|| {
        let raw: Vec<(u8, u8, u8, u8)> = texture
            .pixels()
            .iter()
            .map(|p| (p[0], p[1], p[2], p[3]))
            .collect();
        Some(if skin_texture::detect_slim_raw(&raw, 64, 64) {
            SkinModel::Slim
        } else {
            SkinModel::Classic
        })
    });
    if let Some(model) = from_metadata {
        let _ = fs::write(dir.join(format!("{key}.model")), model.label());
    }
    Some((texture, model))
}

// ── Плащ ──────────────────────────────────────────────────────────

/// Текстура плаща 64×32 (современный формат).
#[derive(Clone)]
pub struct CapeTexture {
    pub(crate) pixels: Vec<[u8; 4]>,
    pub(crate) width: usize,
}

impl CapeTexture {
    /// `STARDUST_GPUI_CAPE` - путь к PNG плаща; иначе плаща нет.
    pub fn load() -> Option<Self> {
        let path = crate::env_gate::var_os("STARDUST_GPUI_CAPE")?;
        let bytes = fs::read(path).ok()?;
        Self::from_png(&bytes)
    }

    /// Плащ из тех же источников, что скин: env → метаданные старого
    /// лаунчера в кеш-каталоге (подбор по текстуре). Нет данных - без плаща.
    pub fn load_with_skin(skin: &SkinTexture) -> Option<Self> {
        if let Some(cape) = Self::load() {
            return Some(cape);
        }
        let meta = super::legacy_meta::legacy_cache_metadata(skin);
        meta.cape_png.and_then(|png| Self::from_png(&png))
    }

    pub(crate) fn from_png(bytes: &[u8]) -> Option<Self> {
        let image = image::load_from_memory(bytes).ok()?.to_rgba8();
        if image.width() != 64 || image.height() != 32 {
            return None;
        }
        Some(Self {
            pixels: image.pixels().map(|pixel| pixel.0).collect(),
            width: 64,
        })
    }

    pub(crate) fn texel(&self, x: usize, y: usize) -> [u8; 4] {
        if y >= 32 || x >= self.width {
            return [0, 0, 0, 0];
        }
        self.pixels[y * self.width + x]
    }
}

// ── Поза ──────────────────────────────────────────────────────────
