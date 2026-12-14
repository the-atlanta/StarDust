//! Автоперенос входа старого лаунчера (`%APPDATA%\com.stardust.launcher`)
//! в хранилище ядра. Токен остаётся внутри ядра и никогда не логируется.

use std::path::Path;

use super::tests::legacy_harness;
use crate::ports::fake::FakeHttpClient;

const LEGACY: &str = "/legacy-launcher";

fn seed_session(fs: &crate::ports::fake::FakeFileSystem, profile_id: &str, name: &str, token: &str) {
    fs.seed_file(
        format!("{LEGACY}/session.json"),
        format!(
            r#"{{"profile":{{"id":"{profile_id}","name":"{name}","ban":null}},"token":"{token}"}}"#
        ),
    );
}

#[tokio::test]
async fn imports_legacy_session_without_new_login() {
    let h = legacy_harness(FakeHttpClient::new());
    seed_session(&h.fs, "u9", "LegacySteve", "LEGACY-TOK");
    h.fs.seed_file(
        format!("{LEGACY}/session-token.json"),
        r#"{"token":"LEGACY-TOK","profile_id":"u9"}"#,
    );

    let imported = h.actor.import_legacy_session(Path::new(LEGACY)).await.unwrap();
    assert!(imported, "сессия старого лаунчера должна импортироваться");
    let profile = h.actor.get_session().await.unwrap().expect("сессия есть");
    assert_eq!(profile.username, "LegacySteve");
    assert_eq!(
        h.actor.access_token("launcher").await.unwrap(),
        Some("LEGACY-TOK".to_string())
    );
}

#[tokio::test]
async fn does_not_overwrite_live_session() {
    let h = legacy_harness(FakeHttpClient::new());
    seed_session(&h.fs, "u1", "Steve", "NEW-TOK");
    assert!(h.actor.import_legacy_session(Path::new(LEGACY)).await.unwrap());
    // Второй импорт другого профиля не должен подменять живой вход.
    seed_session(&h.fs, "u9", "Other", "OLD-TOK");
    let imported = h.actor.import_legacy_session(Path::new(LEGACY)).await.unwrap();
    assert!(!imported, "живую сессию не перезаписываем");
    let profile = h.actor.get_session().await.unwrap().unwrap();
    assert_eq!(profile.username, "Steve");
}

#[tokio::test]
async fn missing_or_broken_legacy_files_are_ignored_honestly() {
    let h = legacy_harness(FakeHttpClient::new());
    assert!(!h.actor.import_legacy_session(Path::new(LEGACY)).await.unwrap());
    assert!(h.actor.get_session().await.unwrap().is_none());

    h.fs.seed_file(format!("{LEGACY}/session.json"), b"{not json".to_vec());
    assert!(!h.actor.import_legacy_session(Path::new(LEGACY)).await.unwrap());
    assert!(h.actor.get_session().await.unwrap().is_none());
}

#[tokio::test]
async fn mismatched_token_file_falls_back_to_session_token() {
    let h = legacy_harness(FakeHttpClient::new());
    seed_session(&h.fs, "u9", "LegacySteve", "SESSION-TOK");
    // Токен-файл от другого профиля: старый лаунчер такой не принимал.
    h.fs.seed_file(
        format!("{LEGACY}/session-token.json"),
        r#"{"token":"FOREIGN-TOK","profile_id":"other"}"#,
    );

    assert!(h.actor.import_legacy_session(Path::new(LEGACY)).await.unwrap());
    assert_eq!(
        h.actor.access_token("launcher").await.unwrap(),
        Some("SESSION-TOK".to_string())
    );
}

#[tokio::test]
async fn imports_when_token_only_in_token_file() {
    // Реальный формат старого лаунчера: session.json — только профиль,
    // токен живёт в session-token.json.
    let h = legacy_harness(FakeHttpClient::new());
    h.fs.seed_file(
        format!("{LEGACY}/session.json"),
        r#"{"profile":{"id":"u9","name":"LegacySteve","ban":null}}"#,
    );
    h.fs.seed_file(
        format!("{LEGACY}/session-token.json"),
        r#"{"token":"FILE-TOK","profile_id":"u9"}"#,
    );

    assert!(h.actor.import_legacy_session(Path::new(LEGACY)).await.unwrap());
    assert_eq!(
        h.actor.access_token("launcher").await.unwrap(),
        Some("FILE-TOK".to_string())
    );
}

#[tokio::test]
async fn empty_token_means_no_import() {
    let h = legacy_harness(FakeHttpClient::new());
    seed_session(&h.fs, "u9", "LegacySteve", "");
    h.fs.seed_file(
        format!("{LEGACY}/session-token.json"),
        r#"{"token":"","profile_id":"u9"}"#,
    );
    assert!(!h.actor.import_legacy_session(Path::new(LEGACY)).await.unwrap());
    assert!(h.actor.get_session().await.unwrap().is_none());
}
