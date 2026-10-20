//! Intent-first журнал переходов машины (SPEC §2.6, по ревью 18.10):
//!
//! - формат записи: `u32 len | u32 crc32(payload) | payload (JSON)`;
//! - модель intent→ack: запись намерения на диске (fsync) ДО эффекта;
//!   ack записывается после эффекта; intent без ack при replay
//!   восстанавливается как целевое состояние, эффект НЕ повторяется
//!   (крах «эффект выполнен, ack не записан» не приводит к повторному
//!   эффекту — ревью №4в);
//! - replay: чтение до первой битой записи (длина/CRC/JSON), битый хвост
//!   усекается, fsync файла + fsync каталога (переживает потерю питания);
//! - append-only: удаление истории только явной ротацией (позже).
//!
//! Координаты и события — строками (`axis:auth, event:StoredValid`), чтобы
//! журнал не зависел от сгенерированного кода и читался глазами/тулзами.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::clock::{Clock, Entropy};
use crate::crc32::crc32;

pub const JOURNAL_FILE: &str = "journal.log";

/// Заголовок записи: len + crc32(payload).
const HEADER_LEN: usize = 8;
/// Потолок размера одной записи — защита от мусорной длины после краха.
const MAX_PAYLOAD_LEN: u32 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    Intent,
    Ack,
}

/// Запись журнала (payload). Поля строками — журнал не зависит от codegen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub seq: u64,
    pub id: String,
    pub kind: EntryKind,
    /// Ось (`auth`/`sync`/`game`/`update`) — для intent и ack.
    pub axis: String,
    /// Событие-метка ребра (intent) или эхо intent-события (ack).
    pub event: String,
    /// Целевая координата (intent) или эхо целевой координаты (ack).
    pub to: String,
    /// Для ack — id соответствующего intent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_id: Option<String>,
    /// Wall-clock миллисекунды (SPEC §2.9: дедлайны переживают рестарт).
    pub ts_ms: u64,
}

/// Ошибка журнала.
#[derive(Debug)]
pub enum JournalError {
    Io(io::Error),
    /// Фатально битый журнал (не хвост, а голова/середина после усечения).
    Corrupt(String),
}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JournalError::Io(e) => write!(f, "журнал: io: {e}"),
            JournalError::Corrupt(m) => write!(f, "журнал: битый: {m}"),
        }
    }
}

use std::fmt;

impl std::error::Error for JournalError {}

impl From<io::Error> for JournalError {
    fn from(e: io::Error) -> Self {
        JournalError::Io(e)
    }
}

/// Журнал одной машины (один файл, append-only).
pub struct Journal {
    file: File,
    path: PathBuf,
    seq: u64,
    /// Открытые intent'ы (без ack) в порядке записи — для replay-сводки.
    pending: Vec<Entry>,
}

/// Итог replay: последовательность координат + зависшие intent'ы.
#[derive(Clone, Debug, Default)]
pub struct Replay {
    /// Все подтверждённые ack-переходы (axis, to) в порядке журнала.
    pub transitions: Vec<(String, String)>,
    /// Intent'ы без ack: крах случился между intent и ack — целевое
    /// состояние достигнуто, эффект при replay НЕ повторяется (SPEC §2.6).
    pub orphaned_intents: Vec<Entry>,
    /// Сколько байт отрезано при усечении битого хвоста.
    pub truncated_bytes: u64,
}

impl Replay {
    /// Итоговая координата оси после replay (последний ack + орфаны).
    pub fn coord_of(&self, axis: &str) -> Option<&str> {
        // Орфанный intent — это и есть последнее состояние оси.
        if let Some(last) = self.orphaned_intents.iter().rev().find(|e| e.axis == axis) {
            return Some(last.to.as_str());
        }
        self.transitions
            .iter()
            .rev()
            .find(|(a, _)| a == axis)
            .map(|(_, to)| to.as_str())
    }
}

impl Journal {
    /// Открыть (создать) журнал в `dir` и сделать replay.
    ///
    /// Битый хвост (обрыв записи при крахе) усекается молча — это штатный
    /// случай; битая запись НЕ в хвосте невозможна при append-only записи.
    pub fn open(dir: &Path) -> Result<(Journal, Replay), JournalError> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(JOURNAL_FILE);
        let mut replay = Replay::default();

        // Replay: читаем файл целиком, валидируем по записям.
        let (raw, created) = match std::fs::read(&path) {
            Ok(bytes) => (bytes, false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (Vec::new(), true),
            Err(e) => return Err(e.into()),
        };
        // valid_len — конец последней ЦЕЛОЙ записи; всё за ним — битый
        // хвост (обрыв записи при крахе, мусор, оборванный заголовок).
        let mut valid_len = 0usize;
        let mut entries = Vec::new();
        let mut cursor = 0usize;
        while cursor + HEADER_LEN <= raw.len() {
            let len = u32::from_le_bytes(raw[cursor..cursor + 4].try_into().expect("4 байта есть по условию цикла")) as usize;
            if len == 0 || len > MAX_PAYLOAD_LEN as usize {
                break;
            }
            let frame_end = cursor + HEADER_LEN + len;
            if frame_end > raw.len() {
                break;
            }
            let crc_read = u32::from_le_bytes(raw[cursor + 4..cursor + 8].try_into().expect("4 байта есть по условию цикла"));
            let payload = &raw[cursor + HEADER_LEN..frame_end];
            if crc32(payload) != crc_read {
                break;
            }
            let entry: Entry = match serde_json::from_slice(payload) {
                Ok(e) => e,
                Err(_) => break,
            };
            entries.push(entry);
            cursor = frame_end;
            valid_len = cursor;
        }
        if valid_len != raw.len() {
            replay.truncated_bytes = (raw.len() - valid_len) as u64;
            // Усечение битого хвоста: файл + каталог fsync (SPEC §2.6).
            let file = OpenOptions::new().write(true).open(&path)?;
            file.set_len(valid_len as u64)?;
            file.sync_all()?;
        }
        // fsync каталога при создании файла журнала или усечении хвоста —
        // запись в каталоге должна пережить потерю питания (ревью №4б).
        if created || valid_len != raw.len() {
            fsync_dir(dir)?;
        }

        // Сводим replay: intent->ack по id.
        let mut pending: Vec<Entry> = Vec::new();
        let mut max_seq = 0u64;
        for entry in entries {
            max_seq = max_seq.max(entry.seq);
            match entry.kind {
                EntryKind::Intent => pending.push(entry),
                EntryKind::Ack => {
                    if let Some(id) = &entry.intent_id {
                        if let Some(pos) = pending.iter().position(|p| &p.id == id) {
                            pending.remove(pos);
                        }
                    }
                    replay.transitions.push((entry.axis.clone(), entry.to.clone()));
                }
            }
        }
        replay.orphaned_intents = pending.clone();

        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok((Journal { file, path, seq: max_seq, pending }, replay))
    }

    /// Записать intent (fsync). Возвращает id записи для последующего ack.
    ///
    /// Вызывается ДО эффекта (SPEC §2.6). `#[must_use]`: потерянный id =
    /// ack не будет записан, replay увидит орфанный intent.
    #[must_use = "id нужен для ack; потерянный intent replay трактует как незавершённый переход"]
    pub fn intent(
        &mut self,
        clock: &dyn Clock,
        entropy: &dyn Entropy,
        axis: &str,
        event: &str,
        to: &str,
    ) -> Result<String, JournalError> {
        self.seq += 1;
        let entry = Entry {
            seq: self.seq,
            id: uuid_v4(entropy),
            kind: EntryKind::Intent,
            axis: axis.to_string(),
            event: event.to_string(),
            to: to.to_string(),
            intent_id: None,
            ts_ms: clock.now_ms(),
        };
        self.append(&entry)?;
        self.pending.push(entry.clone());
        Ok(entry.id)
    }

    /// Записать ack для intent (fsync). После ack переход считается
    /// подтверждённым; без него replay восстановит состояние из intent'а.
    pub fn ack(
        &mut self,
        clock: &dyn Clock,
        entropy: &dyn Entropy,
        intent_id: &str,
    ) -> Result<(), JournalError> {
        let pos = self
            .pending
            .iter()
            .position(|p| p.id == intent_id)
            .ok_or_else(|| JournalError::Corrupt(format!("ack по неизвестному intent {intent_id}")))?;
        let intent = self.pending.remove(pos);
        self.seq += 1;
        let entry = Entry {
            seq: self.seq,
            id: uuid_v4(entropy),
            kind: EntryKind::Ack,
            axis: intent.axis,
            event: intent.event,
            to: intent.to,
            intent_id: Some(intent.id),
            ts_ms: clock.now_ms(),
        };
        self.append(&entry)
    }

    /// Текущие незавершённые intent'ы (для диагностики `stardustctl status`).
    pub fn pending(&self) -> &[Entry] {
        &self.pending
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Дописать запись в конец + fsync файла. Каталог fsync'ится на
    /// открытии/усечении (создание/rename), не на каждую запись.
    fn append(&mut self, entry: &Entry) -> Result<(), JournalError> {
        let payload = serde_json::to_vec(entry)
            .map_err(|e| JournalError::Corrupt(format!("запись не сериализуется: {e}")))?;
        if payload.len() > MAX_PAYLOAD_LEN as usize {
            return Err(JournalError::Corrupt(format!(
                "запись длиннее потолка: {} > {MAX_PAYLOAD_LEN}",
                payload.len()
            )));
        }
        let mut frame = Vec::with_capacity(HEADER_LEN + payload.len());
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(&crc32(&payload).to_le_bytes());
        frame.extend_from_slice(&payload);
        self.file.write_all(&frame)?;
        self.file.sync_all()?;
        Ok(())
    }
}

/// fsync каталога (после создания/усечения файла журнала).
fn fsync_dir(dir: &Path) -> Result<(), JournalError> {
    File::open(dir)?.sync_all()?;
    Ok(())
}

/// uuid v4 из seam-энтропии (только метки записей, не секреты).
fn uuid_v4(entropy: &dyn Entropy) -> String {
    let mut b = entropy.fill_16();
    b[6] = (b[6] & 0x0F) | 0x40; // version 4
    b[8] = (b[8] & 0x3F) | 0x80; // variant 10
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::test_seams::{TestClock, TestEntropy};

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("stardust-journal-test-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("tempdir создаётся");
        dir
    }

    #[test]
    fn empty_journal_replays_to_nothing() {
        let dir = tempdir("empty");
        let (_j, replay) = Journal::open(&dir).expect("open");
        assert!(replay.transitions.is_empty());
        assert!(replay.orphaned_intents.is_empty());
        assert_eq!(replay.truncated_bytes, 0);
    }

    #[test]
    fn intent_ack_roundtrip() {
        let dir = tempdir("roundtrip");
        let clock = TestClock::at(1_000);
        let entropy = TestEntropy::new();
        let (mut j, _) = Journal::open(&dir).expect("open");
        let id = j.intent(&clock, &entropy, "auth", "StoredValid", "Authed").expect("intent");
        j.ack(&clock, &entropy, &id).expect("ack");
        drop(j);

        let (_j2, replay) = Journal::open(&dir).expect("reopen");
        assert_eq!(replay.transitions, vec![("auth".to_string(), "Authed".to_string())]);
        assert!(replay.orphaned_intents.is_empty());
        assert_eq!(replay.coord_of("auth"), Some("Authed"));
    }

    #[test]
    fn orphaned_intent_restores_target_without_replaying_effect() {
        let dir = tempdir("orphan");
        let clock = TestClock::at(1_000);
        let entropy = TestEntropy::new();
        let (mut j, _) = Journal::open(&dir).expect("open");
        let id_a = j.intent(&clock, &entropy, "auth", "StoredValid", "Authed").expect("intent a");
        j.ack(&clock, &entropy, &id_a).expect("ack a");
        // Крах между intent и ack: эффект выполнен, ack не записан.
        let _id_b = j.intent(&clock, &entropy, "game", "LaunchRequested", "BuildingPlan").expect("intent b");
        drop(j);

        let (_j2, replay) = Journal::open(&dir).expect("reopen");
        assert_eq!(replay.orphaned_intents.len(), 1);
        assert_eq!(replay.orphaned_intents[0].to, "BuildingPlan");
        // Итоговая координата game — из орфана; эффект повторять нельзя.
        assert_eq!(replay.coord_of("game"), Some("BuildingPlan"));
        assert_eq!(replay.coord_of("auth"), Some("Authed"));
    }

    #[test]
    fn torn_tail_is_truncated_and_replayed() {
        let dir = tempdir("torn");
        let clock = TestClock::at(1_000);
        let entropy = TestEntropy::new();
        let (mut j, _) = Journal::open(&dir).expect("open");
        let id = j.intent(&clock, &entropy, "sync", "Begin", "FetchingManifest").expect("intent");
        j.ack(&clock, &entropy, &id).expect("ack");
        drop(j);

        // Симулируем крах посреди записи: дописываем мусорный хвост.
        let path = dir.join(JOURNAL_FILE);
        let mut f = OpenOptions::new().append(true).open(&path).expect("open for append");
        f.write_all(&[0xDE, 0xAD, 0xBE, 0xEF, 0x42]).expect("append garbage");
        drop(f);

        let meta_before = std::fs::metadata(&path).expect("meta").len();
        let (_j2, replay) = Journal::open(&dir).expect("reopen truncates");
        assert_eq!(
            replay.truncated_bytes, 5,
            "meta_before={meta_before}, transitions={:?}, orphans={}",
            replay.transitions,
            replay.orphaned_intents.len()
        );
        assert_eq!(replay.coord_of("sync"), Some("FetchingManifest"));
        // После усечения журнал снова пишется.
        let (mut j3, _) = Journal::open(&dir).expect("reopen3");
        let id2 = j3.intent(&clock, &entropy, "sync", "ManifestFetched", "Diffing").expect("intent2");
        j3.ack(&clock, &entropy, &id2).expect("ack2");
        drop(j3);
        let (_j4, replay2) = Journal::open(&dir).expect("reopen4");
        assert_eq!(replay2.coord_of("sync"), Some("Diffing"));
    }

    #[test]
    fn corrupt_crc_tail_is_truncated() {
        let dir = tempdir("crc");
        let clock = TestClock::at(1_000);
        let entropy = TestEntropy::new();
        let (mut j, _) = Journal::open(&dir).expect("open");
        let id = j.intent(&clock, &entropy, "game", "LaunchRequested", "BuildingPlan").expect("intent");
        j.ack(&clock, &entropy, &id).expect("ack");
        let id2 = j.intent(&clock, &entropy, "game", "PlanBuilt", "Spawning").expect("intent2");
        j.ack(&clock, &entropy, &id2).expect("ack2");
        drop(j);

        // Портим payload-байт последней записи (ack #2): CRC не сойдётся,
        // replay отрежет хвост ровно на эту запись.
        let path = dir.join(JOURNAL_FILE);
        let mut bytes = std::fs::read(&path).expect("read");
        let last = bytes.len() - 1; // последний байт — внутри payload ack #2
        bytes[last] ^= 0xFF;
        std::fs::write(&path, bytes).expect("write back");

        let (_j2, replay) = Journal::open(&dir).expect("reopen");
        assert!(replay.truncated_bytes > 0);
        // Ack #2 отрезан, но intent #2 цел и читается как орфан: координата
        // — Spawning (цель intent'а), эффект при replay не повторяется.
        assert_eq!(replay.coord_of("game"), Some("Spawning"));
        assert_eq!(replay.orphaned_intents.len(), 1);
        assert_eq!(replay.orphaned_intents[0].to, "Spawning");
    }

    #[test]
    fn ack_unknown_intent_is_error() {
        let dir = tempdir("ack-unknown");
        let clock = TestClock::at(1_000);
        let entropy = TestEntropy::new();
        let (mut j, _) = Journal::open(&dir).expect("open");
        let err = j.ack(&clock, &entropy, "нет-такого").expect_err("ack по чужому id — ошибка");
        assert!(matches!(err, JournalError::Corrupt(_)));
    }
}
