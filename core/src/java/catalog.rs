//! Каталог managed-Java: данные вендоров (URL — данные, не логика).
//! Temurin обязателен решением владельца; второй вендор provisional
//! Corretto до прогона матрицы (docs/research/java-vendor-matrix.md).
//! `sha256 = ""` означает «не запинен»: запинить при заполнении матрицы.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JavaVendor {
    Temurin,
    Corretto,
    Microsoft,
    Zulu,
}

impl JavaVendor {
    pub fn dir_name(&self) -> &'static str {
        match self {
            JavaVendor::Temurin => "temurin",
            JavaVendor::Corretto => "corretto",
            JavaVendor::Microsoft => "microsoft",
            JavaVendor::Zulu => "zulu",
        }
    }

    pub fn from_dir_name(name: &str) -> Option<Self> {
        match name {
            "temurin" => Some(JavaVendor::Temurin),
            "corretto" => Some(JavaVendor::Corretto),
            "microsoft" => Some(JavaVendor::Microsoft),
            "zulu" => Some(JavaVendor::Zulu),
            _ => None,
        }
    }
}

/// Стартовый managed-набор: Temurin (обязателен) + Corretto (provisional,
/// см. docs/research/java-vendor-matrix.md).
pub const MANAGED_VENDORS: [JavaVendor; 2] = [JavaVendor::Temurin, JavaVendor::Corretto];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaCatalogEntry {
    pub vendor: JavaVendor,
    pub major: u32,
    pub download_url: String,
    pub sha256: String,
    pub known_bad_versions: Vec<String>,
}

fn temurin_url(major: u32, os: &str, arch: &str) -> String {
    let os = if os == "macos" { "mac" } else { os };
    // Adoptium binary API: /v3/binary/latest/{feature}/{release_type}/… —
    // the release type is its own segment ("25/ga/…"); "25-ga/…" 404s.
    format!(
        "https://api.adoptium.net/v3/binary/latest/{major}/ga/{os}/{arch}/jdk/hotspot/normal/eclipse"
    )
}

fn corretto_url(major: u32, os: &str, arch: &str) -> String {
    match os {
        "windows" => {
            format!("https://corretto.aws/downloads/latest/amazon-corretto-{major}-{arch}-jdk.zip")
        }
        "macos" => {
            format!("https://corretto.aws/downloads/latest/amazon-corretto-{major}-{arch}-macosx.tar.gz")
        }
        _ => {
            format!("https://corretto.aws/downloads/latest/amazon-corretto-{major}-{arch}-linux-jdk.tar.gz")
        }
    }
}

pub fn catalog(os: &str, arch: &str) -> Vec<JavaCatalogEntry> {
    let mut out = Vec::new();
    for vendor in MANAGED_VENDORS {
        for major in [8u32, 17, 21, 25] {
            let download_url = match vendor {
                JavaVendor::Temurin => temurin_url(major, os, arch),
                JavaVendor::Corretto => corretto_url(major, os, arch),
                JavaVendor::Microsoft | JavaVendor::Zulu => continue,
            };
            out.push(JavaCatalogEntry {
                vendor,
                major,
                download_url,
                sha256: String::new(),
                known_bad_versions: Vec::new(),
            });
        }
    }
    out
}

pub fn current_os_arch() -> (&'static str, &'static str) {
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        other => other,
    };
    (os, arch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_two_managed_vendors_all_majors() {
        assert_eq!(MANAGED_VENDORS[0], JavaVendor::Temurin);
        let entries = catalog("macos", "aarch64");
        assert_eq!(entries.len(), 8);
        for vendor in MANAGED_VENDORS {
            for major in [8, 17, 21, 25] {
                assert!(
                    entries.iter().any(|e| e.vendor == vendor && e.major == major),
                    "{vendor:?} major {major} отсутствует"
                );
            }
        }
        let temurin21 = entries
            .iter()
            .find(|e| e.vendor == JavaVendor::Temurin && e.major == 21)
            .unwrap();
        assert!(temurin21.download_url.contains("api.adoptium.net"), "{}", temurin21.download_url);
        assert!(temurin21.download_url.contains("/mac/"), "macos нормализуется в mac: {}", temurin21.download_url);
        assert_eq!(
            temurin21.download_url,
            "https://api.adoptium.net/v3/binary/latest/21/ga/mac/aarch64/jdk/hotspot/normal/eclipse"
        );
        let temurin25 = entries
            .iter()
            .find(|e| e.vendor == JavaVendor::Temurin && e.major == 25)
            .unwrap();
        assert_eq!(
            temurin25.download_url,
            "https://api.adoptium.net/v3/binary/latest/25/ga/mac/aarch64/jdk/hotspot/normal/eclipse"
        );
    }
}
