use super::*;
use crate::modpack::manifest::{
    FileSide, LoaderKindDomain, ManifestDependency, ManifestProfile,
};
use proptest::prelude::*;

pub(super) fn file(mod_id: &str, path: &str, hash: &str) -> ManifestFile {
    ManifestFile {
        mod_id: mod_id.to_string(),
        path: path.to_string(),
        url: String::new(),
        size: 10,
        blake3: Some(hash.to_string()),
        sha1: None,
        side: FileSide::Both,
        optional: false,
        enabled_by_default: true,
        platform_enabled_by_default: None,
        overwrite: true,
        conflicts_with: Vec::new(),
        dependencies: Vec::new(),
        profiles: Vec::new(),
    }
}

pub(super) fn manifest_with(files: Vec<ManifestFile>) -> Manifest {
    Manifest {
        server_id: "s1".to_string(),
        channel: "stable".to_string(),
        build_key: "b1".to_string(),
        build_name: "Pack".to_string(),
        mc_version: "1.21.1".to_string(),
        loader: LoaderKindDomain::Fabric,
        files,
        profiles: Vec::new(),
        cdn_hosts: vec!["cdn.example".to_string()],
        external_mod_policy: ExternalModPolicy::AuditOnly,
        jvm_policy: None,
    }
}

pub(super) fn fp(hash: &str) -> IndexFingerprint {
    IndexFingerprint {
        size: 10,
        mtime_ms: 1,
        blake3: Some(hash.to_string()),
        sha1: None,
    }
}

pub(super) fn apply_plan(
    actions: &[PlanAction],
    manifest: &Manifest,
    present: &mut BTreeSet<String>,
    index: &mut IndexView,
) {
    for action in actions {
        match action {
            PlanAction::Keep { .. } | PlanAction::SkipUserFile { .. }
            | PlanAction::BlockConflict { .. } | PlanAction::AuditExternal { .. } => {}
            PlanAction::Download { path, size, blake3, sha1, .. } => {
                present.insert(path.clone());
                index.insert(
                    path.clone(),
                    IndexFingerprint {
                        size: *size,
                        mtime_ms: 2,
                        blake3: blake3.clone(),
                        sha1: sha1.clone(),
                    },
                );
            }
            PlanAction::RenameDis { from, to } | PlanAction::RenameEnable { from, to } => {
                present.remove(from);
                present.insert(to.clone());
                if let Some(entry) = index.remove(from) {
                    index.insert(to.clone(), entry);
                }
            }
            PlanAction::DeleteManaged { path, expect_blake3, expect_sha1 } => {
                // Исполнитель удаляет только при совпадении записанного хэша.
                let matches = index.get(path).map(|entry| {
                    entry.blake3 == *expect_blake3 && entry.sha1 == *expect_sha1
                }).unwrap_or(false);
                if matches {
                    present.remove(path);
                    index.remove(path);
                }
            }
        }
    }
    let _ = manifest;
}

pub(super) fn manifest_strategy() -> impl Strategy<Value = Manifest> {
    prop::collection::vec(file_strategy(), 1..=5usize).prop_map(|mut files| {
        // Уникальные mod_id/path по порядковому индексу.
        for (i, f) in files.iter_mut().enumerate() {
            f.mod_id = format!("mod{i}");
            f.path = format!("mods/mod{i}.jar");
        }
        manifest_with(files)
    })
}

pub(super) fn file_strategy() -> impl Strategy<Value = ManifestFile> {
    (
        any::<bool>(),          // optional
        any::<bool>(),          // enabled_by_default
        any::<bool>(),          // overwrite
        any::<u32>().prop_map(|n| format!("hash{n}")),
        prop_oneof![
            Just(FileSide::Client),
            Just(FileSide::Both),
            Just(FileSide::Server)
        ],
    )
        .prop_map(|(optional, enabled_by_default, overwrite, hash, side)| {
            let mut f = file("modX", "mods/modX.jar", &hash);
            f.optional = optional;
            f.enabled_by_default = enabled_by_default;
            f.overwrite = overwrite;
            f.side = side;
            f
        })
}

pub(super) fn choices_strategy(manifest: &Manifest) -> ModChoices {
    let mut enabled = BTreeMap::new();
    for (i, f) in manifest.files.iter().enumerate() {
        enabled.insert(f.mod_id.clone(), i % 2 == 0);
    }
    ModChoices {
        generation: 1,
        enabled,
    }
}

pub(super) fn index_and_present_strategy(
    manifest: &Manifest,
) -> (IndexView, BTreeSet<String>) {
    let mut index = IndexView::new();
    let mut present = BTreeSet::new();
    for f in &manifest.files {
        let use_dis = f.mod_id.len() % 2 == 0;
        let path = if use_dis { dis_path(&f.path) } else { f.path.clone() };
        present.insert(path.clone());
        let hash = f.blake3.clone().unwrap_or_default();
        index.insert(path, fp(&hash));
    }
    (index, present)
}
