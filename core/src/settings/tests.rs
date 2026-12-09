use super::*;
use crate::ports::fake::FakeFileSystem;
use std::sync::Arc;

fn test_actor() -> (FakeFileSystem, SettingsActor, PathBuf) {
    let fs = FakeFileSystem::new();
    let path = PathBuf::from(format!(
        "stardust-test-{}-settings.json",
        std::process::id()
    ));
    let arc_fs: Arc<dyn FileSystem> = Arc::new(fs.clone());
    let actor = SettingsActor::spawn(arc_fs, path.clone());
    (fs, actor, path)
}

#[tokio::test]
async fn load_on_empty_dir_returns_default() {
    let (_fs, actor, _path) = test_actor();
    assert_eq!(actor.get().await.unwrap(), Settings::default());
}

#[tokio::test]
async fn save_then_load_roundtrip_leaves_no_tmp() {
    let (fs, actor, path) = test_actor();
    let saved = actor
        .patch(SettingsPatchDomain {
            dynamic_color: Some(false),
            legacy_design: Some(true),
            animations: Some(false),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(actor.get().await.unwrap(), saved);

    // Пересоздание актора на том же хранилище видит сохранённое.
    let arc_fs: Arc<dyn FileSystem> = Arc::new(fs.clone());
    let actor2 = SettingsActor::spawn(arc_fs, path.clone());
    assert_eq!(actor2.get().await.unwrap(), saved);

    let mut keys = fs.keys();
    keys.retain(|k| k == &path || k.as_os_str() == bak_path(&path).as_os_str());
    assert_eq!(keys.len(), 2, "main + .bak, лишних файлов нет: {keys:?}");
    assert!(!fs.has_tmp_keys(), "после записи не должно остаться .tmp-*");
}

#[tokio::test]
async fn corrupt_main_recovers_from_bak() {
    let (fs, actor, path) = test_actor();
    actor
        .patch(SettingsPatchDomain {
            legacy_design: Some(true),
            dynamic_color: Some(false),
            ..Default::default()
        })
        .await
        .unwrap();
    fs.seed_file(&path, "{ not json");
    let got = actor.get().await.unwrap();
    assert!(got.legacy_design);
    assert!(!got.dynamic_color);
}

#[tokio::test]
async fn both_corrupt_is_corrupt_state_not_default() {
    let (fs, actor, path) = test_actor();
    fs.seed_file(&path, "{ not json");
    fs.seed_file(bak_path(&path), "{ also not json");
    let err = actor.get().await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::CorruptState);
    assert_eq!(err.code, "settings.corrupt");
    // Patch поверх битого состояния тоже не затирает его молча дефолтом.
    let err = actor
        .patch(SettingsPatchDomain {
            legacy_design: Some(true),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::CorruptState);
}

#[tokio::test]
async fn v1_flat_json_reads_and_patch_rewrites_as_envelope_schema2() {
    let (fs, actor, path) = test_actor();
    fs.seed_file(&path, r#"{"legacy_design": true}"#);
    let got = actor.get().await.unwrap();
    assert!(got.legacy_design);
    assert!(got.dynamic_color);
    assert!(got.animations);

    actor
        .patch(SettingsPatchDomain {
            animations: Some(false),
            ..Default::default()
        })
        .await
        .unwrap();
    let bytes = fs.file_bytes(&path).unwrap();
    let file: SettingsFile = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(file.schema, SETTINGS_SCHEMA);
    assert!(file.settings.legacy_design);
    assert!(!file.settings.animations);
}

#[tokio::test]
async fn parallel_patches_to_different_fields_both_apply() {
    let (_fs, actor, _path) = test_actor();
    let a = actor.clone();
    let b = actor.clone();
    let (first, second) = tokio::join!(
        a.patch(SettingsPatchDomain {
            legacy_design: Some(true),
            ..Default::default()
        }),
        b.patch(SettingsPatchDomain {
            dynamic_color: Some(false),
            ..Default::default()
        }),
    );
    first.unwrap();
    second.unwrap();
    let got = actor.get().await.unwrap();
    assert!(got.legacy_design);
    assert!(!got.dynamic_color);
}

#[tokio::test]
async fn settings_actor_write_failure_keeps_previous_and_bak() {
    let (fs, actor, path) = test_actor();
    let previous = actor
        .patch(SettingsPatchDomain {
            legacy_design: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();
    let bak_before = fs.file_bytes(&bak_path(&path)).unwrap();

    fs.set_fail_on_write_at_byte(Some(7));
    let err = actor
        .patch(SettingsPatchDomain {
            dynamic_color: Some(false),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::DiskFull);
    fs.set_fail_on_write_at_byte(None);

    assert_eq!(actor.get().await.unwrap(), previous);
    assert_eq!(fs.file_bytes(&bak_path(&path)).unwrap(), bak_before);
    assert!(!fs.has_tmp_keys(), "после фейла не должно остаться .tmp-*");
}

#[tokio::test]
async fn settings_actor_read_only_keeps_previous() {
    let (fs, actor, _path) = test_actor();
    let previous = actor
        .patch(SettingsPatchDomain {
            legacy_design: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();

    fs.set_read_only(true);
    let err = actor
        .patch(SettingsPatchDomain {
            dynamic_color: Some(false),
            ..Default::default()
        })
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::PermissionDenied);
    fs.set_read_only(false);

    assert_eq!(actor.get().await.unwrap(), previous);
    assert!(!fs.has_tmp_keys());
}
