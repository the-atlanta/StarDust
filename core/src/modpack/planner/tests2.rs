use super::*;
use super::tests::*;
use crate::modpack::manifest::{
    FileSide, LoaderKindDomain, ManifestDependency, ManifestProfile,
};
use proptest::prelude::*;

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
