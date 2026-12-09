//! Чистый планировщик синка: манифест + выборы + индекс/наличие на диске →
//! действия. Без сети и без ФС: тестируется property-тестами на генераторах.
//! Исполнитель применяет действия в Task 3b; `BlockConflict` сюда не входит —
//! его отдаёт `resolve_conflicts` отдельно (вызывающий комбинирует).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, ErrorKind, Result};
use crate::modpack::manifest::{ExternalModPolicy, Manifest, ManifestFile};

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

fn hash_ok(file: &ManifestFile, fp: Option<&IndexFingerprint>) -> bool {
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

fn on_platform(file: &ManifestFile, platform_is_client: bool) -> bool {
    use crate::modpack::manifest::FileSide;
    match (platform_is_client, file.side) {
        (true, FileSide::Server) => false,
        (false, FileSide::Client) => false,
        _ => true,
    }
}

/// Чистый план синка. Сначала валидация всех путей — ошибка до любого
/// действия. `BlockConflict` сюда не входит (см. `resolve_conflicts`).
pub fn plan(
    manifest: &Manifest,
    choices: &ModChoices,
    index: &IndexView,
    present_files: &BTreeSet<String>,
    platform_is_client: bool,
) -> Result<Vec<PlanAction>> {
    for file in &manifest.files {
        crate::modpack::manifest::validate_manifest_path(&file.path)?;
    }
    let mut owned: BTreeSet<String> = BTreeSet::new();
    for file in &manifest.files {
        owned.insert(file.path.clone());
        owned.insert(dis_path(&file.path));
    }

    let mut actions = Vec::new();
    let download = |manifest: &Manifest, file: &ManifestFile| PlanAction::Download {
        path: file.path.clone(),
        url: download_url(manifest, file),
        size: file.size,
        blake3: file.blake3.clone(),
        sha1: file.sha1.clone(),
        optional_disabled_absent: false,
    };

    for file in &manifest.files {
        if !on_platform(file, platform_is_client) {
            continue;
        }
        let dis = dis_path(&file.path);
        let fp_enabled = index.get(&file.path);
        let fp_dis = index.get(&dis);
        let present_enabled = present_files.contains(&file.path) || fp_enabled.is_some();
        let present_dis = present_files.contains(&dis) || fp_dis.is_some();
        let enabled = is_enabled(file, choices);

        if enabled {
            if present_enabled {
                match fp_enabled {
                    Some(fp) if hash_ok(file, Some(fp)) => {
                        actions.push(PlanAction::Keep { path: file.path.clone() })
                    }
                    Some(_) if !file.overwrite => {
                        actions.push(PlanAction::SkipUserFile { path: file.path.clone() })
                    }
                    None if !file.overwrite => {
                        actions.push(PlanAction::SkipUserFile { path: file.path.clone() })
                    }
                    _ => actions.push(download(manifest, file)),
                }
            } else if present_dis {
                match fp_dis {
                    Some(fp) if !file.overwrite && !hash_ok(file, Some(fp)) => {
                        actions.push(PlanAction::SkipUserFile { path: dis.clone() })
                    }
                    _ => actions.push(PlanAction::RenameEnable {
                        from: dis.clone(),
                        to: file.path.clone(),
                    }),
                }
            } else {
                actions.push(download(manifest, file));
            }
        } else {
            if present_enabled && present_dis {
                match fp_enabled {
                    Some(fp) if hash_ok(file, Some(fp)) || file.overwrite => {
                        actions.push(PlanAction::DeleteManaged {
                            path: file.path.clone(),
                            expect_blake3: fp.blake3.clone(),
                            expect_sha1: fp.sha1.clone(),
                        })
                    }
                    _ => actions.push(PlanAction::SkipUserFile { path: file.path.clone() }),
                }
            } else if present_enabled {
                match fp_enabled {
                    Some(fp) if !file.overwrite && !hash_ok(file, Some(fp)) => {
                        actions.push(PlanAction::SkipUserFile { path: file.path.clone() })
                    }
                    None if !file.overwrite => {
                        actions.push(PlanAction::SkipUserFile { path: file.path.clone() })
                    }
                    _ => actions.push(PlanAction::RenameDis {
                        from: file.path.clone(),
                        to: dis.clone(),
                    }),
                }
            } else if present_dis {
                // Уже отключён и лежит как .dis: при совпадении хэша — Keep
                // (executor зарегистрирует файл в managed), иначе не трогаем.
                match fp_dis {
                    Some(fp) if hash_ok(file, Some(fp)) => {
                        actions.push(PlanAction::Keep { path: dis.clone() })
                    }
                    _ => actions.push(PlanAction::SkipUserFile { path: dis.clone() }),
                }
            }
            // Отсутствующий выключенный (в т.ч. optional) — ничего: lazy (№10).
        }
    }

    for (path, fp) in index {
        if owned.contains(path) {
            continue;
        }
        actions.push(PlanAction::DeleteManaged {
            path: path.clone(),
            expect_blake3: fp.blake3.clone(),
            expect_sha1: fp.sha1.clone(),
        });
    }
    Ok(actions)
}

pub fn resolve_conflicts(manifest: &Manifest, choices: &ModChoices) -> Vec<PlanAction> {
    let mut actions = Vec::new();
    let enabled_files: Vec<&ManifestFile> = manifest
        .files
        .iter()
        .filter(|f| is_enabled(f, choices))
        .collect();

    for i in 0..enabled_files.len() {
        for j in (i + 1)..enabled_files.len() {
            let (a, b) = (enabled_files[i], enabled_files[j]);
            if a.mod_id == b.mod_id {
                continue;
            }
            let conflict = a.conflicts_with.contains(&b.mod_id)
                || b.conflicts_with.contains(&a.mod_id);
            if conflict {
                actions.push(PlanAction::BlockConflict {
                    mod_id: a.mod_id.clone(),
                    reason: format!("conflict: {} conflicts with {}", a.mod_id, b.mod_id),
                });
            }
        }
    }

    for file in &enabled_files {
        for dep in &file.dependencies {
            let target = manifest.files.iter().find(|f| f.mod_id == dep.mod_id);
            match target {
                None => actions.push(PlanAction::BlockConflict {
                    mod_id: file.mod_id.clone(),
                    reason: format!(
                        "dependency: {} requires missing {}",
                        file.mod_id, dep.mod_id
                    ),
                }),
                Some(target) if !is_enabled(target, choices) => {
                    actions.push(PlanAction::BlockConflict {
                        mod_id: file.mod_id.clone(),
                        reason: format!(
                            "dependency: {} requires disabled {}",
                            file.mod_id, dep.mod_id
                        ),
                    })
                }
                Some(_) => {
                    if let Some(version) = &dep.version {
                        match eval_version_range(&dep.version_range, version) {
                            Ok(true) => {}
                            Ok(false) => actions.push(PlanAction::BlockConflict {
                                mod_id: file.mod_id.clone(),
                                reason: format!(
                                    "dependency: {} requires {} {}, found {}",
                                    file.mod_id, dep.mod_id, dep.version_range, version
                                ),
                            }),
                            Err(_) => actions.push(PlanAction::BlockConflict {
                                mod_id: file.mod_id.clone(),
                                reason: format!(
                                    "dependency: {} bad version range {}",
                                    file.mod_id, dep.version_range
                                ),
                            }),
                        }
                    }
                }
            }
        }
    }
    actions
}

fn bad_range() -> DomainError {
    DomainError::new(ErrorKind::InvalidInput, "manifest.bad_version_range", false)
}

fn parse_version(text: &str) -> Result<Vec<u64>> {
    let text = text.trim().trim_start_matches('v');
    if text.is_empty() {
        return Err(bad_range());
    }
    let mut segments = Vec::new();
    for part in text.split('.') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad_range());
        }
        segments.push(part.parse::<u64>().map_err(|_| bad_range())?);
    }
    Ok(segments)
}

fn cmp_versions(a: &[u64], b: &[u64]) -> std::cmp::Ordering {
    let len = a.len().max(b.len());
    for i in 0..len {
        let av = a.get(i).copied().unwrap_or(0);
        let bv = b.get(i).copied().unwrap_or(0);
        match av.cmp(&bv) {
            std::cmp::Ordering::Equal => continue,
            other => return other,
        }
    }
    std::cmp::Ordering::Equal
}

/// Поддерживаются: точная, `>=v`, `<=v`, `>v`, `<v`, `[a,b]`, `[a,b)`,
/// `(a,b]`, `(a,b)`, пустой/`*` — всегда true. Непарсящийся диапазон —
/// `InvalidInput/manifest.bad_version_range`, не `false`.
pub fn eval_version_range(range: &str, version: &str) -> Result<bool> {
    use std::cmp::Ordering;
    let range = range.trim();
    if range.is_empty() || range == "*" {
        return Ok(true);
    }
    let actual = parse_version(version)?;
    if let Some(rest) = range.strip_prefix(">=") {
        return Ok(cmp_versions(&actual, &parse_version(rest)?) != Ordering::Less);
    }
    if let Some(rest) = range.strip_prefix("<=") {
        return Ok(cmp_versions(&actual, &parse_version(rest)?) != Ordering::Greater);
    }
    if let Some(rest) = range.strip_prefix('>') {
        return Ok(cmp_versions(&actual, &parse_version(rest)?) == Ordering::Greater);
    }
    if let Some(rest) = range.strip_prefix('<') {
        return Ok(cmp_versions(&actual, &parse_version(rest)?) == Ordering::Less);
    }
    let first = range.chars().next().unwrap_or(' ');
    if first == '[' || first == '(' {
        let last = range.chars().last().unwrap_or(' ');
        if last != ']' && last != ')' {
            return Err(bad_range());
        }
        let inner = &range[1..range.len() - 1];
        let parts: Vec<&str> = inner.split(',').collect();
        if parts.len() == 1 {
            return Ok(cmp_versions(&actual, &parse_version(parts[0])?) == Ordering::Equal);
        }
        if parts.len() != 2 {
            return Err(bad_range());
        }
        let lower = parse_version(parts[0])?;
        let upper = parse_version(parts[1])?;
        let lower_ok = if first == '[' {
            cmp_versions(&actual, &lower) != Ordering::Less
        } else {
            cmp_versions(&actual, &lower) == Ordering::Greater
        };
        let upper_ok = if last == ']' {
            cmp_versions(&actual, &upper) != Ordering::Greater
        } else {
            cmp_versions(&actual, &upper) == Ordering::Less
        };
        return Ok(lower_ok && upper_ok);
    }
    Ok(cmp_versions(&actual, &parse_version(range)?) == Ordering::Equal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modpack::manifest::{
        FileSide, LoaderKindDomain, ManifestDependency, ManifestProfile,
    };
    use proptest::prelude::*;

    fn file(mod_id: &str, path: &str, hash: &str) -> ManifestFile {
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

    fn manifest_with(files: Vec<ManifestFile>) -> Manifest {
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

    fn fp(hash: &str) -> IndexFingerprint {
        IndexFingerprint {
            size: 10,
            mtime_ms: 1,
            blake3: Some(hash.to_string()),
            sha1: None,
        }
    }

    fn apply_plan(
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

    fn manifest_strategy() -> impl Strategy<Value = Manifest> {
        prop::collection::vec(file_strategy(), 1..=5usize).prop_map(|mut files| {
            // Уникальные mod_id/path по порядковому индексу.
            for (i, f) in files.iter_mut().enumerate() {
                f.mod_id = format!("mod{i}");
                f.path = format!("mods/mod{i}.jar");
            }
            manifest_with(files)
        })
    }

    fn file_strategy() -> impl Strategy<Value = ManifestFile> {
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

    fn choices_strategy(manifest: &Manifest) -> ModChoices {
        let mut enabled = BTreeMap::new();
        for (i, f) in manifest.files.iter().enumerate() {
            enabled.insert(f.mod_id.clone(), i % 2 == 0);
        }
        ModChoices {
            generation: 1,
            enabled,
        }
    }

    fn index_and_present_strategy(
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

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        #[test]
        fn second_plan_after_apply_is_empty_of_downloads(
            manifest in manifest_strategy(),
        ) {
            let choices = choices_strategy(&manifest);
            let (mut index, mut present) = index_and_present_strategy(&manifest);
            let first = plan(&manifest, &choices, &index, &present, true).unwrap();
            apply_plan(&first, &manifest, &mut present, &mut index);
            let second = plan(&manifest, &choices, &index, &present, true).unwrap();
            let downloads: Vec<_> = second.iter().filter(|a| matches!(a, PlanAction::Download { .. })).collect();
            prop_assert!(downloads.is_empty(), "второй план не должен качать: {downloads:?}");
        }

        #[test]
        fn disabled_absent_optional_is_not_downloaded(
            manifest in manifest_strategy(),
        ) {
            let mut choices = ModChoices::default();
            for f in &manifest.files {
                choices.enabled.insert(f.mod_id.clone(), false);
            }
            let plan = plan(&manifest, &choices, &IndexView::new(), &BTreeSet::new(), true).unwrap();
            let has_download = plan.iter().any(|a| matches!(a, PlanAction::Download { .. }));
            prop_assert!(!has_download);
        }
    }

    #[test]
    fn user_modified_file_never_in_delete_or_overwrite() {
        let mut f = file("mod0", "mods/mod0.jar", "expected");
        f.overwrite = false;
        let manifest = manifest_with(vec![f]);
        let choices = ModChoices::default();
        let mut index = IndexView::new();
        index.insert("mods/mod0.jar".to_string(), fp("user-edited"));
        let present: BTreeSet<String> = ["mods/mod0.jar".to_string()].into_iter().collect();
        let actions = plan(&manifest, &choices, &index, &present, true).unwrap();
        assert!(
            actions.iter().all(|a| !matches!(a, PlanAction::Download { .. } | PlanAction::DeleteManaged { .. } | PlanAction::RenameDis { .. } | PlanAction::RenameEnable { .. })),
            "user-файл (overwrite=false, хэш не совпал) нельзя трогать: {actions:?}"
        );
        assert!(actions.iter().any(|a| matches!(a, PlanAction::SkipUserFile { path } if path == "mods/mod0.jar")));
    }

    #[test]
    fn dis_name_agrees_with_choices_after_apply() {
        let manifest = manifest_with(vec![
            file("mod0", "mods/mod0.jar", "h0"),
            file("mod1", "mods/mod1.jar", "h1"),
            file("mod2", "mods/mod2.jar", "h2"),
        ]);
        let mut choices = ModChoices::default();
        choices.enabled.insert("mod0".to_string(), true);
        choices.enabled.insert("mod1".to_string(), false);
        choices.enabled.insert("mod2".to_string(), false);
        let mut index = IndexView::new();
        index.insert("mods/mod1.jar".to_string(), fp("h1")); // включён, выбор — выкл
        index.insert(dis_path("mods/mod2.jar"), fp("h2")); // уже выключен
        let mut present: BTreeSet<String> = ["mods/mod1.jar".to_string(), dis_path("mods/mod2.jar")].into_iter().collect();
        let actions = plan(&manifest, &choices, &index, &present, true).unwrap();
        apply_plan(&actions, &manifest, &mut present, &mut index);
        assert!(present.contains("mods/mod1.jar.dis"), "mod1 должен уехать в .dis: {present:?}");
        assert!(!present.contains("mods/mod1.jar"));
        assert!(present.contains("mods/mod2.jar.dis"));
        assert!(!present.contains("mods/mod2.jar"));
    }

    #[test]
    fn conflicting_pair_yields_block_conflict() {
        let mut a = file("alpha", "mods/alpha.jar", "ha");
        a.conflicts_with = vec!["beta".to_string()];
        let b = file("beta", "mods/beta.jar", "hb");
        let manifest = manifest_with(vec![a, b]);
        let mut choices = ModChoices::default();
        choices.enabled.insert("alpha".to_string(), true);
        choices.enabled.insert("beta".to_string(), true);
        let conflicts = resolve_conflicts(&manifest, &choices);
        assert_eq!(conflicts.len(), 1);
        match &conflicts[0] {
            PlanAction::BlockConflict { mod_id, reason } => {
                assert!(reason.contains("alpha") && reason.contains("beta"), "reason={reason}");
                assert!(mod_id == "alpha" || mod_id == "beta");
            }
            other => panic!("ожидался BlockConflict, получено {other:?}"),
        }
        // Один выключен — конфликта нет.
        choices.enabled.insert("beta".to_string(), false);
        assert!(resolve_conflicts(&manifest, &choices).is_empty());
    }

    #[test]
    fn dependency_version_out_of_range_blocks() {
        let mut a = file("alpha", "mods/alpha.jar", "ha");
        a.dependencies = vec![ManifestDependency {
            mod_id: "beta".to_string(),
            version_range: ">=2.0".to_string(),
            version: Some("1.0".to_string()),
        }];
        let b = file("beta", "mods/beta.jar", "hb");
        let manifest = manifest_with(vec![a, b]);
        let choices = ModChoices::default();
        let conflicts = resolve_conflicts(&manifest, &choices);
        assert!(
            conflicts.iter().any(|a| matches!(a, PlanAction::BlockConflict { reason, .. } if reason.contains("dependency"))),
            "ожидался BlockConflict dependency: {conflicts:?}"
        );
    }

    #[test]
    fn manifest_path_traversal_rejected_in_planning() {
        for bad_path in ["../evil.jar", "/abs.jar", "mods/../../x.jar", "mods\\x.jar"] {
            let manifest = manifest_with(vec![file("evil", bad_path, "h")]);
            let err = plan(
                &manifest,
                &ModChoices::default(),
                &IndexView::new(),
                &BTreeSet::new(),
                true,
            )
            .unwrap_err();
            assert_eq!(err.kind, ErrorKind::InvalidInput, "path={bad_path}");
        }
    }

    #[test]
    fn eval_version_range_table() {
        assert!(eval_version_range("[1.2,2.0)", "1.9.3").unwrap());
        assert!(!eval_version_range("[1.2,2.0)", "2.0").unwrap());
        assert!(eval_version_range(">=1.21", "1.21.1").unwrap());
        assert!(eval_version_range("", "9.9").unwrap());
        assert!(eval_version_range("*", "0.1").unwrap());
        assert!(!eval_version_range("1.2.3", "1.2.4").unwrap());
        assert!(eval_version_range("(1.0,2.0]", "2.0").unwrap());
        assert!(!eval_version_range("(1.0,2.0]", "1.0").unwrap());
        assert!(eval_version_range("<2", "1.9").unwrap());
        assert!(eval_version_range("<=2", "2.0.0").unwrap());
        assert!(eval_version_range(">1.2", "1.2.1").unwrap());
        let err = eval_version_range("bogus[", "1.0").unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidInput);
        assert_eq!(err.code, "manifest.bad_version_range");
    }

    #[test]
    fn missing_dependency_blocks() {
        let mut a = file("alpha", "mods/alpha.jar", "ha");
        a.dependencies = vec![ManifestDependency {
            mod_id: "ghost".to_string(),
            version_range: String::new(),
            version: None,
        }];
        let manifest = manifest_with(vec![a]);
        let conflicts = resolve_conflicts(&manifest, &ModChoices::default());
        assert!(conflicts.iter().any(|a| matches!(a, PlanAction::BlockConflict { reason, .. } if reason.contains("dependency"))));
    }

    #[test]
    fn profile_type_is_exposed_for_actor_filter() {
        let profile = ManifestProfile {
            profile_id: "perf".to_string(),
            required_tags: vec![],
        };
        assert_eq!(profile.profile_id, "perf");
        let _ = LoaderKindDomain::Fabric;
    }
}
