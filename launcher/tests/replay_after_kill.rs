//! Интеграционный тест M0: replay после kill в случайной точке.
//!
//! Симулируем жёсткое убийство процесса (kill -9): записываем серию
//! переходов через журнал, обрываемся в случайной точке (детерминированно
//! через TestEntropy), перечитываем журнал — координаты машины должны
//! соответствовать последнему подтверждённому состоянию (или орфанному
//! intent'у, если крах был между intent и ack).

use std::path::PathBuf;
use std::sync::Arc;

use stardust_machine::clock::test_seams::{TestClock, TestEntropy};
use stardust_machine::Machine;

fn axes() -> Vec<(String, String)> {
    stardust_graph::axes_table()
}

fn tempdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "stardust-replay-test-{}-{}",
        tag,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Полный сценарий переходов: (ось, событие, цель).
const SCRIPT: &[(&str, &str, &str)] = &[
    ("auth", "BootWithToken", "ValidatingStored"),
    ("auth", "StoredValid", "Authed"),
    ("sync", "Begin", "FetchingManifest"),
    ("sync", "ManifestFetched", "Diffing"),
    ("sync", "Diffed", "PlanReady"),
    ("sync", "AcceptPlan", "Downloading"),
    ("sync", "DownloadsDone", "Verifying"),
    ("sync", "Verified", "Applying"),
    ("sync", "Applied", "Synced"),
    ("game", "LaunchRequested", "BuildingPlan"),
    ("game", "PlanBuilt", "Spawning"),
    ("game", "Spawned", "Awaiting"),
    ("game", "GameExited", "Exited"),
    ("game", "Acknowledge", "Idle"),
];

#[test]
fn replay_after_kill_at_every_point() {
    // «Случайная точка» детерминированно = КАЖДАЯ точка: крах после k-го
    // перехода для всех k от 0 до SCRIPT.len(), плюс крах между intent
    // и ack для каждого перехода.
    for k in 0..=SCRIPT.len() {
        replay_after_k_commits(k);
        replay_after_intent_without_ack(k);
    }
}

/// Крах после k подтверждённых переходов.
fn replay_after_k_commits(k: usize) {
    let dir = tempdir(&format!("commit-{k}"));
    let clock = Arc::new(TestClock::at(1_000));
    let entropy = Arc::new(TestEntropy::new());
    {
        let (mut m, _boot) = Machine::boot(&dir, &axes(), clock.clone(), entropy.clone())
            .expect("boot");
        for (axis, event, to) in &SCRIPT[..k] {
            m.begin_transition(axis, event, to).expect("begin").commit().expect("commit");
        }
        // «kill -9»: drop без чистого выхода.
    }
    let (m, boot) = Machine::boot(&dir, &axes(), clock, entropy).expect("reboot");
    // Координаты = последний переход каждой оси в SCRIPT[..k].
    for axis in ["auth", "sync", "game", "update"] {
        let expected = SCRIPT[..k]
            .iter()
            .rev()
            .find(|(a, _, _)| *a == axis)
            .map(|(_, _, to)| *to);
        let initial = axes().iter().find(|(id, _)| id == axis).expect("ось").1.clone();
        assert_eq!(
            m.coord(axis),
            Some(expected.unwrap_or(&initial)),
            "k={k}: ось {axis}"
        );
    }
    assert!(boot.replay.orphaned_intents.is_empty(), "k={k}: орфанов быть не должно");
}

/// Крах между k-м intent и его ack: целевая координата восстанавливается,
/// эффект НЕ повторяется (SPEC §2.6).
fn replay_after_intent_without_ack(k: usize) {
    if k >= SCRIPT.len() {
        return;
    }
    let dir = tempdir(&format!("intent-{k}"));
    let clock = Arc::new(TestClock::at(1_000));
    let entropy = Arc::new(TestEntropy::new());
    let (axis, event, to) = SCRIPT[k];
    {
        let (mut m, _boot) = Machine::boot(&dir, &axes(), clock.clone(), entropy.clone())
            .expect("boot");
        for (a, e, t) in &SCRIPT[..k] {
            m.begin_transition(a, e, t).expect("begin").commit().expect("commit");
        }
        let t = m.begin_transition(axis, event, to).expect("begin");
        drop(t); // крах: intent записан, ack — нет
    }
    let (m, boot) = Machine::boot(&dir, &axes(), clock, entropy).expect("reboot");
    assert_eq!(boot.replay.orphaned_intents.len(), 1, "k={k}");
    assert_eq!(m.coord(axis), Some(to), "k={k}: ось {axis} восстановлена из intent");
}
