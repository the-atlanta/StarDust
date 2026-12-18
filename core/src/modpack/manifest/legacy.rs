use super::*;
use super::BlockRule;
use super::validate::{check_file_hashes, default_true};

#[derive(Debug, Deserialize)]
struct LegacyLoader {
    minecraft: String,
    kind: String,
    #[serde(default)]
    version: String,
}

#[derive(Debug, Deserialize)]
struct LegacyFile {
    path: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    sha1: String,
    #[serde(default)]
    size: u64,
    #[serde(default = "legacy_side_both")]
    side: String,
    #[serde(default)]
    #[allow(dead_code)]
    kind: String,
    #[serde(default = "default_true")]
    overwrite: bool,
    #[serde(default)]
    optional: bool,
    #[serde(default = "default_true", rename = "enabledByDefault")]
    enabled_by_default: bool,
    #[serde(default, rename = "modId")]
    mod_id: Option<String>,
    #[serde(default, rename = "conflictsWith")]
    conflicts_with: Vec<String>,
    #[serde(default)]
    profiles: Vec<String>,
}

fn legacy_side_both() -> String {
    "both".to_string()
}

#[derive(Debug, Default, Deserialize)]
struct LegacyExternalPolicy {
    #[serde(default, rename = "blockRules")]
    block_rules: Vec<BlockRule>,
    #[serde(default, rename = "purgeExternal")]
    purge_external: bool,
}

#[derive(Debug, Deserialize)]
struct LegacyModProfile {
    key: String,
}

#[derive(Debug, Deserialize)]
struct LegacyManifestRaw {
    #[serde(default, rename = "buildId")]
    build_id: Option<i64>,
    #[serde(default, rename = "name")]
    build_name: String,
    version: String,
    loader: LegacyLoader,
    #[serde(default)]
    files: Vec<LegacyFile>,
    #[serde(default, rename = "externalModPolicy")]
    external_mod_policy: Option<LegacyExternalPolicy>,
    #[serde(default, rename = "modProfiles")]
    mod_profiles: Vec<LegacyModProfile>,
}

/// Маппинг legacy-манифеста Admin API в домен плана. `server_id`/`channel`
/// берутся из запроса (в legacy их нет), build_key — buildId или version.
pub fn parse_legacy_manifest(
    bytes: &[u8],
    key: &InstanceKey,
    channel: &str,
) -> Result<Manifest> {
    let raw: LegacyManifestRaw = serde_json::from_slice(bytes).map_err(|_| {
        DomainError::new(ErrorKind::InvalidInput, "manifest.parse", false)
    })?;
    let loader = match raw.loader.kind.to_lowercase().as_str() {
        "fabric" => LoaderKindDomain::Fabric,
        "neoforge" => LoaderKindDomain::NeoForge,
        other => LoaderKindDomain::Other(other.to_string()),
    };
    let mut cdn_hosts = BTreeSet::new();
    let mut files = Vec::try_with_capacity(raw.files.len()).map_err(|_| {
        DomainError::new(ErrorKind::InvalidInput, "manifest.parse", false)
    })?;
    for legacy in &raw.files {
        if let Ok(parsed) = url::Url::parse(&legacy.url) {
            if let Some(host) = parsed.host_str() {
                cdn_hosts.insert(host.to_string());
            }
        }
        let side = match legacy.side.to_lowercase().as_str() {
            "client" => FileSide::Client,
            "server" => FileSide::Server,
            "both" => FileSide::Both,
            _ => {
                return Err(DomainError::new(
                    ErrorKind::InvalidInput,
                    "manifest.parse",
                    false,
                ))
            }
        };
        files.push(ManifestFile {
            mod_id: legacy
                .mod_id
                .clone()
                .unwrap_or_else(|| legacy.path.clone()),
            path: legacy.path.clone(),
            url: legacy.url.clone(),
            size: legacy.size,
            blake3: None,
            sha1: if legacy.sha1.is_empty() {
                None
            } else {
                Some(legacy.sha1.clone())
            },
            side,
            optional: legacy.optional,
            enabled_by_default: legacy.enabled_by_default,
            platform_enabled_by_default: None,
            overwrite: legacy.overwrite,
            conflicts_with: legacy.conflicts_with.clone(),
            dependencies: Vec::new(),
            profiles: legacy.profiles.clone(),
        });
    }
    // Loader version from the legacy manifest is the only source of
    // `loader_version` for the launch loader installer; dropping it
    // silently fell back to a hard-coded default version.
    let jvm_policy = if raw.loader.version.is_empty() {
        None
    } else {
        let mut map = serde_json::Map::new();
        map.insert(
            "loader_version".to_string(),
            serde_json::Value::String(raw.loader.version.clone()),
        );
        Some(serde_json::Value::Object(map))
    };
    let external_mod_policy = match &raw.external_mod_policy {
        Some(policy) if policy.purge_external => ExternalModPolicy::Purge,
        Some(policy) if !policy.block_rules.is_empty() => ExternalModPolicy::Block,
        _ => ExternalModPolicy::AuditOnly,
    };
    let manifest = Manifest {
        server_id: key.server_id.clone(),
        channel: channel.to_string(),
        build_key: raw
            .build_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| raw.version.clone()),
        build_name: raw.build_name.clone(),
        mc_version: raw.loader.minecraft.clone(),
        loader,
        files,
        profiles: raw
            .mod_profiles
            .iter()
            .map(|p| ManifestProfile {
                profile_id: p.key.clone(),
                required_tags: Vec::new(),
            })
            .collect(),
        cdn_hosts: cdn_hosts.into_iter().collect(),
        external_mod_policy,
        block_rules: raw.external_mod_policy.as_ref().map(|p| p.block_rules.clone()).unwrap_or_default(),
        jvm_policy,
    };
    check_file_hashes(&manifest)?;
    Ok(manifest)
}

// ---------- Кэш и fetcher ----------

