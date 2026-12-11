use super::*;
use crate::ports::idgen::DeterministicIdGen;

#[test]
fn weighted_progress_is_monotonic_and_clamped() {
    let mut progress = WeightedProgress::new(&[1, 3, 6]);
    assert!((progress.advance_to(0) - 0.1).abs() < 1e-9);
    assert!((progress.advance_to(1) - 0.4).abs() < 1e-9);
    // Назад не идём.
    assert!((progress.advance_to(0) - 0.4).abs() < 1e-9);
    assert_eq!(progress.advance_to(2), 1.0);
    assert_eq!(progress.advance_to(99), 1.0);
}

#[tokio::test]
async fn registry_replays_and_reports_busy() {
    let registry = OperationRegistry::new(Arc::new(DeterministicIdGen::new(7)));
    let op = registry.register("auth-login");
    assert_eq!(registry.busy_kinds(), vec!["auth-login".to_string()]);
    registry.set_phase(&op, "auth.polling", 0.25);
    registry.set_phase(&op, "auth.polling", 0.1); // монотонность
    let snap = registry.snapshot(&op).unwrap();
    assert_eq!(snap.progress, 0.25);

    let mut rx = registry.subscribe(&op, 0).unwrap();
    assert_eq!(rx.recv().await.unwrap().seq, 0);
    assert_eq!(rx.recv().await.unwrap().phase, "auth.polling");
    assert_eq!(rx.recv().await.unwrap().seq, 2);

    registry.finish(&op, "succeeded", None);
    let last = rx.recv().await.unwrap();
    assert_eq!(last.state, "succeeded");
    assert_eq!(last.progress, 1.0);
    assert!(registry.busy_kinds().is_empty());

    assert!(registry.subscribe("missing", 0).is_err());
}

#[tokio::test]
async fn progress_bytes_and_eta_emerge_after_samples() {
    let registry = OperationRegistry::new(Arc::new(DeterministicIdGen::new(11)));
    let op = registry.register("sync");
    registry.set_progress(&op, "sync.downloading", 0.2, Some(0), Some(1000));
    let first = registry.snapshot(&op).unwrap();
    assert_eq!(first.downloaded_bytes, Some(0));
    assert_eq!(first.total_bytes, Some(1000));
    assert_eq!(first.eta_secs, None, "первая выборка не даёт ETA");

    tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    registry.set_progress(&op, "sync.downloading", 0.7, Some(500), Some(1000));
    let second = registry.snapshot(&op).unwrap();
    assert_eq!(second.downloaded_bytes, Some(500));
    assert!(second.eta_secs.is_some(), "ETA по EMA-скорости: {second:?}");

    registry.set_progress(&op, "sync.downloading", 1.0, Some(1000), Some(1000));
    let done = registry.snapshot(&op).unwrap();
    assert_eq!(done.eta_secs, Some(0));
}

#[test]
fn set_hint_updates_snapshot_and_seq_once() {
    let registry = OperationRegistry::new(Arc::new(DeterministicIdGen::new(21)));
    let op = registry.register("auth");
    registry.set_hint(&op, Some("Подтвердите вход в Telegram".to_string()));
    let snap = registry.snapshot(&op).unwrap();
    assert_eq!(snap.hint.as_deref(), Some("Подтвердите вход в Telegram"));
    let seq_after_first = snap.seq;
    registry.set_hint(&op, Some("Подтвердите вход в Telegram".to_string()));
    let snap2 = registry.snapshot(&op).unwrap();
    assert_eq!(snap2.seq, seq_after_first, "одинаковый hint не плодит событий");
}

#[test]
fn set_challenge_id_updates_snapshot_once() {
    let registry = OperationRegistry::new(Arc::new(DeterministicIdGen::new(41)));
    let op = registry.register("auth.password_reset");
    registry.set_challenge_id(&op, "reset-42".to_string());
    let snap = registry.snapshot(&op).unwrap();
    assert_eq!(snap.challenge_id.as_deref(), Some("reset-42"));
    let seq_after_first = snap.seq;
    registry.set_challenge_id(&op, "другой".to_string());
    let snap2 = registry.snapshot(&op).unwrap();
    assert_eq!(snap2.challenge_id.as_deref(), Some("reset-42"), "первый challenge не перезаписывается");
    assert_eq!(snap2.seq, seq_after_first, "повтор не плодит событий");
}
