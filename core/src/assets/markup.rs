//! Разметка скина (лицо, пальцы: `crates/skin-cli/README.md`), которую ядро
//! отдаёт вместе со скином. Источник пока только локальный файл
//! `<data_dir>/skin-markup/<ник>.skinmarkup.json`: на бэкенде хранить негде.

use super::LiveAssets;

const MAX_MARKUP_BYTES: usize = 16 * 1024;

impl LiveAssets {
    /// `None`, если файла нет или это не разметка версии 1.
    pub async fn skin_markup(&self, username: &str) -> Option<Vec<u8>> {
        let valid = (1..=16).contains(&username.len())
            && username.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !valid {
            return None;
        }
        let path = self
            .paths
            .root
            .join("skin-markup")
            .join(format!("{username}.skinmarkup.json"));
        let bytes = self.fs.read(&path).await.ok()?;
        if bytes.len() > MAX_MARKUP_BYTES {
            return None;
        }
        let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        (value.get("version")?.as_u64()? == 1).then_some(bytes)
    }
}
