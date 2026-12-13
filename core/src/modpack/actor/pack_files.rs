use super::*;

impl GameDirActor {
    /// Значок пака (`<путь>.icon.png`); пусто, если его нет.
    pub async fn pack_icon(&self, key: &InstanceKey, path: &str) -> Vec<u8> {
        let icon = self.paths.instance_dir(key).join(format!("{path}.icon.png"));
        self.fs.read(&icon).await.unwrap_or_default()
    }

    /// Файлы shaderpacks//resourcepacks/ на диске инстанса (включая
    /// поставленные вручную/через Modrinth вне манифеста).
    pub async fn list_pack_files_on_disk(&self, key: &InstanceKey) -> Vec<PackFileOnDisk> {
        let base = self.paths.instance_dir(key);
        let mut out = Vec::new();
        for dir in ["shaderpacks", "resourcepacks"] {
            let Ok(names) = self.fs.read_dir(&base.join(dir)).await else {
                continue;
            };
            for name in names {
                // Значки, настройки Iris и недокачанное — не паки.
                let lower = name.to_ascii_lowercase();
                if name.starts_with('.') || [".icon.png", ".txt", ".download-"].iter().any(|s| lower.ends_with(s)) {
                    continue;
                }
                let full = base.join(dir).join(&name);
                if let Ok(Some(meta)) = self.fs.metadata(&full).await {
                    if !meta.is_dir {
                        out.push(PackFileOnDisk {
                            kind: dir.to_string(),
                            path: format!("{dir}/{name}"),
                            size_bytes: meta.size,
                        });
                    }
                }
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }
}
