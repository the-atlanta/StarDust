use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModChoices {
    pub generation: u64,
    pub enabled: BTreeMap<String, bool>,
}

impl Default for ModChoices {
    fn default() -> Self {
        Self {
            generation: 0,
            enabled: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexFingerprint {
    pub size: u64,
    pub mtime_ms: i64,
    pub blake3: Option<String>,
    pub sha1: Option<String>,
}

pub type IndexView = BTreeMap<String /*path*/, IndexFingerprint>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum PlanAction {
    Keep { path: String },
    Download {
        path: String,
        url: String,
        size: u64,
        blake3: Option<String>,
        sha1: Option<String>,
        optional_disabled_absent: bool,
    },
    RenameDis { from: String, to: String },
    RenameEnable { from: String, to: String },
    DeleteManaged {
        path: String,
        expect_blake3: Option<String>,
        expect_sha1: Option<String>,
    },
    SkipUserFile { path: String },
    BlockConflict { mod_id: String, reason: String },
    AuditExternal { path: String, policy: ExternalModPolicy },
}

pub fn is_enabled(file: &ManifestFile, choices: &ModChoices) -> bool {
    choices
        .enabled
        .get(&file.mod_id)
        .copied()
        .unwrap_or_else(|| file.platform_enabled_by_default.unwrap_or(file.enabled_by_default))
}

pub fn dis_path(path: &str) -> String {
    format!("{path}.dis")
}

pub(super) fn hash_ok(file: &ManifestFile, fp: Option<&IndexFingerprint>) -> bool {
    let Some(fp) = fp else { return false };
    if let Some(expected) = file.blake3.as_deref().filter(|s| !s.is_empty()) {
        if fp.blake3.as_deref() != Some(expected) {
            return false;
        }
    }
    if let Some(expected) = file.sha1.as_deref().filter(|s| !s.is_empty()) {
        if fp.sha1.as_deref() != Some(expected) {
            return false;
        }
    }
    true
}

pub(crate) fn download_url(manifest: &Manifest, file: &ManifestFile) -> String {
    // Per-file URL (legacy `/files/<sha1>`) важнее CDN-конструкции.
    if !file.url.is_empty() {
        return file.url.clone();
    }
    match manifest.cdn_hosts.first() {
        Some(host) => format!("https://{host}/{}", file.path),
        None => file.path.clone(),
    }
}

pub(super) fn on_platform(file: &ManifestFile, platform_is_client: bool) -> bool {
    use crate::modpack::manifest::FileSide;
    match (platform_is_client, file.side) {
        (true, FileSide::Server) => false,
        (false, FileSide::Client) => false,
        _ => true,
    }
}
