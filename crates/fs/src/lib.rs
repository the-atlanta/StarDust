//! Контейнер SDAR (stardust-fs): виртуальная файловая система StarDust.
//!
//! Формат v1: `[magic "SDAR"][version u16 LE][header_len u32 LE][JSON-таблица
//! entries][тела LZ4]`. `offset` в таблице — абсолютный от начала архива.
//! Тела — `lz4_flex::compress_prepend_size` (размер в префиксе блока).
//! Одинаковые по sha256 записи дедупятся: одно тело, несколько строк таблицы.

#![feature(contracts, try_with_capacity, string_replace_in_place, iter_map_windows,
    iter_next_chunk, iter_array_chunks, likely_unlikely, sort_floats, range_intersect,
    path_absolute_method, once_cell_try, postfix_match, yeet_expr, mut_ref,
    half_open_range_patterns_in_slices, derive_from, splat, field_projections, extern_types,
    profiling_marker_api, unsafe_fields, inherent_associated_types, default_field_values)]
#![allow(incomplete_features, unused_features)]

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::Path;

const MAGIC: &[u8; 4] = b"SDAR";
/// Префикс: magic (4) + version (2) + header_len (4).
const PREFIX_LEN: u64 = 10;

#[core::contracts::ensures(|ret: &String| ret.len() == 64)]
fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn corrupt(message: impl Into<String>) -> FsError {
    FsError::Corrupt(message.into())
}

pub const FORMAT_VERSION: u16 = 1;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub name: String,
    pub offset: u64,
    pub comp_size: u64,
    pub raw_size: u64,
    pub sha256: String,
}

#[derive(Debug)]
pub enum FsError {
    UnsupportedVersion(u16),
    NotFound(String),
    BadMagic,
    Corrupt(String),
    ChecksumMismatch {
        name: String,
        expected: String,
        actual: String,
    },
    Io(std::io::Error),
}

impl std::fmt::Display for FsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FsError::UnsupportedVersion(v) => {
                write!(f, "неподдерживаемая версия формата SDAR: {v}")
            }
            FsError::NotFound(n) => write!(f, "запись не найдена в архиве: {n}"),
            FsError::BadMagic => write!(f, "неверная сигнатура SDAR"),
            FsError::Corrupt(m) => write!(f, "повреждённый архив SDAR: {m}"),
            FsError::ChecksumMismatch {
                name,
                expected,
                actual,
            } => {
                write!(
                    f,
                    "sha256 не совпадает для «{name}»: ожидался {expected}, получен {actual}"
                )
            }
            FsError::Io(e) => write!(f, "ошибка ввода-вывода: {e}"),
        }
    }
}

impl std::error::Error for FsError {}

impl From<std::io::Error> for FsError {
    fn from(e: std::io::Error) -> Self {
        FsError::Io(e)
    }
}

pub struct Archive {
    entries: Vec<Entry>,
    bytes: Vec<u8>,
}

impl Archive {
    /// Разобрать архив из байтов. Проверяет сигнатуру, версию и таблицу;
    /// тела проверяются лениво в [`Archive::read`].
    pub fn open(bytes: &[u8]) -> Result<Archive, FsError> {
        if (bytes.len() as u64) < PREFIX_LEN {
            return Err(corrupt(format!(
                "архив короче префикса: {} байт",
                bytes.len()
            )));
        }
        if &bytes[0..4] != MAGIC {
            return Err(FsError::BadMagic);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != FORMAT_VERSION {
            return Err(FsError::UnsupportedVersion(version));
        }
        let header_len = u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]) as u64;
        let header_start = PREFIX_LEN as usize;
        let header_end = header_start
            .checked_add(header_len as usize)
            .ok_or_else(|| corrupt("header_len переполняет адресное пространство"))?;
        if header_end > bytes.len() {
            return Err(corrupt(format!(
                "таблица ({} байт) выходит за пределы архива ({} байт)",
                header_len,
                bytes.len()
            )));
        }
        let entries: Vec<Entry> = serde_json::from_slice(&bytes[header_start..header_end])
            .map_err(|e| corrupt(format!("нечитаемая таблица записей: {e}")))?;
        for entry in &entries {
            let start = entry.offset as usize;
            let end = start.checked_add(entry.comp_size as usize).ok_or_else(|| {
                corrupt(format!("тело «{}» выходит за пределы архива", entry.name))
            })?;
            if start < header_end || end > bytes.len() {
                return Err(corrupt(format!(
                    "тело «{}» [{start}..{end}) вне данных архива (таблица кончается на {header_end}, архив — {} байт)",
                    entry.name,
                    bytes.len()
                )));
            }
        }
        Ok(Archive {
            entries,
            bytes: bytes.to_vec(),
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Распаковать запись в память и проверить её sha256.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, FsError> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| FsError::NotFound(name.to_string()))?;
        let start = entry.offset as usize;
        let end = start + entry.comp_size as usize;
        let body = self
            .bytes
            .get(start..end)
            .ok_or_else(|| corrupt(format!("тело «{name}» отсутствует в архиве")))?;
        if body.len() < 4 {
            return Err(corrupt(format!("тело «{name}» короче префикса размера")));
        }
        // Размер в префиксе обязан совпасть с табличным ДО декомпрессии:
        // иначе повреждённый префикс заставил бы декомпрессор аллоцировать лишнее.
        let declared = u32::from_le_bytes([body[0], body[1], body[2], body[3]]) as u64;
        if declared != entry.raw_size {
            return Err(corrupt(format!(
                "размер тела «{name}»: таблица говорит {}, префикс блока — {declared}",
                entry.raw_size
            )));
        }
        let data = lz4_flex::decompress_size_prepended(body)
            .map_err(|e| corrupt(format!("не декомпрессируется тело «{name}»: {e}")))?;
        if data.len() as u64 != entry.raw_size {
            return Err(corrupt(format!(
                "размер распакованного «{name}»: {} != {} в таблице",
                data.len(),
                entry.raw_size
            )));
        }
        let actual = sha256_hex(&data);
        if actual != entry.sha256 {
            return Err(FsError::ChecksumMismatch {
                name: name.to_string(),
                expected: entry.sha256.clone(),
                actual,
            });
        }
        Ok(data)
    }

    /// Извлечь запись в файл `dest` (родительские каталоги создаются).
    pub fn extract(&self, name: &str, dest: &Path) -> Result<(), FsError> {
        let data = self.read(name)?;
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(dest, &data)?;
        Ok(())
    }

    pub fn entry_sha256(&self, name: &str) -> Option<String> {
        self.entries
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.sha256.clone())
    }
}

#[derive(Default)]
pub struct ArchiveWriter {
    items: Vec<(String, Vec<u8>)>,
}

impl ArchiveWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Добавить содержимое в память под именем `name` (повторное имя заменяет прежнее).
    pub fn add_bytes(&mut self, name: impl Into<String>, bytes: &[u8]) {
        let name = name.into();
        match self
            .items
            .iter_mut()
            .find(|(existing, _)| *existing == name)
        {
            Some(slot) => slot.1 = bytes.to_vec(),
            None => self.items.push((name, bytes.to_vec())),
        }
    }

    pub fn add_file(&mut self, name: &str, path: &Path) -> Result<(), FsError> {
        let bytes = std::fs::read(path)?;
        self.add_bytes(name, &bytes);
        Ok(())
    }

    /// Собрать архив. Имена сортируются (детерминизм); одинаковый sha256
    /// дедупится в одно тело с общими offset/comp_size в строках таблицы.
    pub fn finish(self) -> Vec<u8> {
        let mut items = self.items;
        items.sort_by(|a, b| a.0.cmp(&b.0));

        let mut bodies: Vec<Vec<u8>> = Vec::new();
        let mut body_index_by_sha: HashMap<String, usize> = HashMap::new();
        // (имя, индекс тела, raw_size, sha256)
        let mut metas: Vec<(String, usize, u64, String)> = Vec::with_capacity(items.len());
        for (name, data) in &items {
            let sha = sha256_hex(data);
            let index = match body_index_by_sha.get(&sha) {
                Some(&i) => i,
                None => {
                    bodies.push(lz4_flex::compress_prepend_size(data));
                    let i = bodies.len() - 1;
                    body_index_by_sha.insert(sha.clone(), i);
                    i
                }
            };
            metas.push((name.clone(), index, data.len() as u64, sha));
        }

        // Смещения тел относительно начала секции тел.
        let mut relative_offsets: Vec<u64> = Vec::with_capacity(bodies.len());
        let mut rel = 0u64;
        for body in &bodies {
            relative_offsets.push(rel);
            rel += body.len() as u64;
        }

        // Абсолютные offset зависят от длины таблицы, а длина таблицы — от
        // числа цифр в offset. Итерация монотонна и сходится за несколько шагов.
        let mut header_len: u64 = 0;
        let table = loop {
            let entries: Vec<Entry> = metas
                .iter()
                .map(|(name, index, raw_size, sha)| Entry {
                    name: name.clone(),
                    offset: PREFIX_LEN + header_len + relative_offsets[*index],
                    comp_size: bodies[*index].len() as u64,
                    raw_size: *raw_size,
                    sha256: sha.clone(),
                })
                .collect();
            let serialised =
                serde_json::to_vec(&entries).expect("таблица Entry сериализуется всегда");
            if serialised.len() as u64 == header_len {
                break serialised;
            }
            header_len = serialised.len() as u64;
        };

        let mut out = Vec::with_capacity(PREFIX_LEN as usize + table.len() + rel as usize);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
        out.extend_from_slice(&(table.len() as u32).to_le_bytes());
        out.extend_from_slice(&table);
        for body in &bodies {
            out.extend_from_slice(body);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("stardust-fs-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("создать временный каталог");
        dir
    }

    /// Тест-хелпер: подменяет версию формата в заголовке собранного writer-ом архива.
    fn with_version(bytes: &[u8], version: u16) -> Vec<u8> {
        let mut patched = bytes.to_vec();
        patched[4..6].copy_from_slice(&version.to_le_bytes());
        patched
    }

    #[test]
    fn round_trip_two_files() {
        let mut writer = ArchiveWriter::new();
        writer.add_bytes("a.txt", "привет".as_bytes());
        writer.add_bytes("dir/b.bin", &[0u8, 1, 2, 255, 42]);
        let bytes = writer.finish();

        let archive = Archive::open(&bytes).expect("открыть собранный архив");
        assert_eq!(archive.entries().len(), 2);
        assert_eq!(archive.read("a.txt").expect("a.txt"), "привет".as_bytes());
        assert_eq!(
            archive.read("dir/b.bin").expect("b.bin"),
            vec![0u8, 1, 2, 255, 42]
        );
        assert_eq!(archive.entry_sha256("a.txt").expect("sha a.txt").len(), 64);
    }

    #[test]
    fn dedup_same_content_two_names_one_offset() {
        let content: Vec<u8> = (0..512u32).map(|i| (i % 251) as u8).collect();
        let mut writer = ArchiveWriter::new();
        writer.add_bytes("one.bin", &content);
        writer.add_bytes("two.bin", &content);
        let bytes = writer.finish();

        let archive = Archive::open(&bytes).expect("открыть собранный архив");
        assert_eq!(archive.entries().len(), 2, "две строки таблицы");
        let unique_offsets: HashSet<u64> = archive.entries().iter().map(|e| e.offset).collect();
        assert_eq!(unique_offsets.len(), 1, "уникальное тело одно");
        assert_eq!(
            archive.entries()[0].sha256,
            archive.entries()[1].sha256,
            "sha256 совпадает"
        );

        let dir = temp_dir("dedup");
        archive
            .extract("one.bin", &dir.join("one.bin"))
            .expect("extract one");
        archive
            .extract("two.bin", &dir.join("two.bin"))
            .expect("extract two");
        assert_eq!(
            std::fs::read(dir.join("one.bin")).expect("one.bin"),
            content
        );
        assert_eq!(
            std::fs::read(dir.join("two.bin")).expect("two.bin"),
            content
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_body_byte_read_err() {
        let content: Vec<u8> = (0..1024u32).map(|i| (i % 251) as u8).collect();
        let mut writer = ArchiveWriter::new();
        writer.add_bytes("f.bin", &content);
        let mut bytes = writer.finish();

        let probe = Archive::open(&bytes).expect("открыть собранный архив");
        let entry = probe.entries()[0].clone();
        assert!(
            entry.comp_size > 8,
            "тело достаточно длинное для порчи в середине"
        );
        let flip_at = entry.offset as usize + entry.comp_size as usize / 2;
        bytes[flip_at] ^= 0xFF;

        let archive = Archive::open(&bytes).expect("заголовок цел — open проходит");
        assert!(
            archive.read("f.bin").is_err(),
            "повреждённое тело обязано дать Err (декомпрессия или sha256)"
        );
    }

    #[test]
    fn unsupported_version_open_err() {
        let mut writer = ArchiveWriter::new();
        writer.add_bytes("a.txt", "данные".as_bytes());
        let packed = writer.finish();
        let patched = with_version(&packed, FORMAT_VERSION + 1);

        assert!(
            matches!(Archive::open(&patched), Err(FsError::UnsupportedVersion(v)) if v == FORMAT_VERSION + 1),
            "версия FORMAT_VERSION+1 обязана отклоняться"
        );
    }

    #[test]
    fn missing_name_not_found() {
        let mut writer = ArchiveWriter::new();
        writer.add_bytes("a.txt", "данные".as_bytes());
        let bytes = writer.finish();
        let archive = Archive::open(&bytes).expect("открыть собранный архив");

        assert!(matches!(
            archive.read("нет-такого"),
            Err(FsError::NotFound(_))
        ));
        assert_eq!(archive.entry_sha256("нет-такого"), None);
        assert!(matches!(
            archive.extract("нет-такого", Path::new("куда-угодно")),
            Err(FsError::NotFound(_))
        ));
    }
}
