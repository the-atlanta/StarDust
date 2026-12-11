use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoaderKindDomain {
    Fabric,
    NeoForge,
    Other(String),
}

impl LoaderKindDomain {
    pub fn as_str(&self) -> &str {
        match self {
            LoaderKindDomain::Fabric => "fabric",
            LoaderKindDomain::NeoForge => "neoforge",
            LoaderKindDomain::Other(other) => other,
        }
    }
}

impl Serialize for LoaderKindDomain {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LoaderKindDomain {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "fabric" => LoaderKindDomain::Fabric,
            "neoforge" => LoaderKindDomain::NeoForge,
            other => LoaderKindDomain::Other(other.to_string()),
        })
    }
}

impl Default for LoaderKindDomain {
    fn default() -> Self {
        LoaderKindDomain::Other(String::new())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileSide {
    Client,
    Server,
    Both,
}

impl Default for FileSide {
    fn default() -> Self {
        FileSide::Both
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExternalModPolicy {
    AuditOnly,
    Block,
    Purge,
}

impl Default for ExternalModPolicy {
    fn default() -> Self {
        ExternalModPolicy::AuditOnly
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestDependency {
    pub mod_id: String,
    #[serde(default)]
    pub version_range: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestFile {
    pub mod_id: String,
    pub path: String,
    /// Прямой URL файла (legacy Admin API отдаёт per-file `/files/<sha1>`).
    /// Пусто в New-контракте без URL — тогда planner строит CDN-URL.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    #[serde(default)]
    pub side: FileSide,
    #[serde(default)]
    pub optional: bool,
    #[serde(default)]
    pub enabled_by_default: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_enabled_by_default: Option<bool>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub conflicts_with: Vec<String>,
    #[serde(default)]
    pub dependencies: Vec<ManifestDependency>,
    #[serde(default)]
    pub profiles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestProfile {
    pub profile_id: String,
    #[serde(default)]
    pub required_tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub build_key: String,
    #[serde(default)]
    pub build_name: String,
    #[serde(default)]
    pub mc_version: String,
    #[serde(default)]
    pub loader: LoaderKindDomain,
    #[serde(default)]
    pub files: Vec<ManifestFile>,
    #[serde(default)]
    pub profiles: Vec<ManifestProfile>,
    #[serde(default)]
    pub cdn_hosts: Vec<String>,
    #[serde(default)]
    pub external_mod_policy: ExternalModPolicy,
    /// Запрещённые чужие моды для `Block`; пусто — запрещены все.
    #[serde(default)]
    pub block_rules: Vec<BlockRule>,
    #[serde(default)]
    pub jvm_policy: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockRule {
    #[serde(default, alias = "nameSubstring")]
    pub name_substring: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
}

impl BlockRule {
    pub fn matches(&self, file_name: &str, sha256_hex: &str) -> bool {
        let by_name = self.name_substring.as_deref().is_some_and(|part| {
            !part.is_empty() && file_name.to_lowercase().contains(&part.to_lowercase())
        });
        by_name || self.sha256.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(sha256_hex))
    }
}

#[cfg(test)]
mod block_rule_tests {
    use super::BlockRule;

    #[test]
    fn rule_matches_name_or_hash_only() {
        let rules = [
            BlockRule { name_substring: Some("tweakeroo".into()), sha256: None },
            BlockRule { name_substring: None, sha256: Some("ABC".into()) },
        ];
        let hit = |name: &str, hash: &str| rules.iter().any(|r| r.matches(name, hash));
        assert!(hit("Tweakeroo-1.0.jar", "00"));
        assert!(hit("x.jar", "abc"));
        assert!(!hit("my-own-mod.jar", "00"));
    }
}
