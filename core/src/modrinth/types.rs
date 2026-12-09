use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackKind {
    Shader,
    ResourcePack,
}

impl PackKind {
    pub fn proxy_segment(&self) -> &'static str {
        match self {
            PackKind::Shader => "shaders",
            PackKind::ResourcePack => "resourcepacks",
        }
    }

    pub fn project_type(&self) -> &'static str {
        match self {
            PackKind::Shader => "shader",
            PackKind::ResourcePack => "resourcepack",
        }
    }

    pub fn dir_name(&self) -> &'static str {
        match self {
            PackKind::Shader => "shaderpacks",
            PackKind::ResourcePack => "resourcepacks",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModrinthMode {
    Legacy,
    New,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PackSearchHit {
    pub project_id: String,
    #[serde(default)]
    pub slug: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default)]
    pub downloads: u64,
    #[serde(default)]
    pub follows: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct PackHashes {
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub sha512: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PackFile {
    pub url: String,
    pub filename: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub hashes: PackHashes,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PackVersion {
    pub id: String,
    #[serde(default)]
    pub version_number: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub files: Vec<PackFile>,
}

impl PackVersion {
    /// Primary-файл, иначе первый с URL (как в mods.rs старого admin-сервера).
    pub fn primary_file(&self) -> Option<&PackFile> {
        self.files
            .iter()
            .find(|f| f.primary && !f.url.is_empty())
            .or_else(|| self.files.iter().find(|f| !f.url.is_empty()))
    }
}


#[derive(Debug, Deserialize)]
pub(super) struct SearchResponse {
    pub(super) hits: Vec<PackSearchHit>,
}
