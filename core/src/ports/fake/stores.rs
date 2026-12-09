use super::*;

#[derive(Debug, Clone, Default)]
pub struct InMemoryLocalStore {
    map: Arc<Mutex<HashMap<(String, String), Vec<u8>>>>,
}

impl InMemoryLocalStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl LocalStore for InMemoryLocalStore {
    async fn get(&self, table: &str, key: &str) -> Result<Option<Vec<u8>>> {
        let map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        Ok(map.get(&(table.to_string(), key.to_string())).cloned())
    }

    async fn put(&self, table: &str, key: &str, value: &[u8]) -> Result<()> {
        let mut map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        map.insert((table.to_string(), key.to_string()), value.to_vec());
        Ok(())
    }

    async fn delete(&self, table: &str, key: &str) -> Result<()> {
        let mut map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        map.remove(&(table.to_string(), key.to_string()));
        Ok(())
    }

    async fn list_keys(&self, table: &str, prefix: &str) -> Result<Vec<String>> {
        let map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        let mut out: Vec<String> = map
            .keys()
            .filter(|(t, k)| t == table && k.starts_with(prefix))
            .map(|(_, k)| k.clone())
            .collect();
        out.sort();
        Ok(out)
    }

    async fn incr(&self, table: &str, key: &str) -> Result<u64> {
        let mut map = self.map.lock().expect("InMemoryLocalStore mutex отравлен");
        let slot = map
            .entry((table.to_string(), key.to_string()))
            .or_insert_with(Vec::new);
        let current = if slot.len() == 8 {
            u64::from_be_bytes(slot.as_slice().try_into().expect("len == 8"))
        } else {
            0
        };
        let next = current + 1;
        *slot = next.to_be_bytes().to_vec();
        Ok(next)
    }
}

// ---------- InMemorySecretStore ----------

pub struct InMemorySecretStore {
    map: Mutex<HashMap<String, String>>,
    strength: SecretStoreStrength,
}

impl InMemorySecretStore {
    pub fn new(strength: SecretStoreStrength) -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
            strength,
        }
    }
}

impl Default for InMemorySecretStore {
    fn default() -> Self {
        Self::new(SecretStoreStrength::Strong)
    }
}

#[async_trait]
impl SecretStore for InMemorySecretStore {
    fn strength(&self) -> SecretStoreStrength {
        self.strength
    }

    async fn get(&self, key: &str) -> Result<Option<String>> {
        let map = self.map.lock().expect("InMemorySecretStore mutex отравлен");
        Ok(map.get(key).cloned())
    }

    async fn set(&self, key: &str, value: &str) -> Result<()> {
        let mut map = self.map.lock().expect("InMemorySecretStore mutex отравлен");
        map.insert(key.to_string(), value.to_string());
        Ok(())
    }

    async fn delete(&self, key: &str) -> Result<()> {
        let mut map = self.map.lock().expect("InMemorySecretStore mutex отравлен");
        map.remove(key);
        Ok(())
    }
}
