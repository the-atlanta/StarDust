//! Проверки графа машины как тест (SPEC §2.19 №2, §2.23):
//! достижимость, тупики только терминальные, детерминизм, мёртвые рёбра.
//! Красный тест = сломанная спека = красный CI.

use stardust_graph::check;
use stardust_graph::parse_machine;

#[test]
fn canonical_spec_parses_and_passes_all_checks() {
    let spec = stardust_graph::canonical_spec().expect("machine.kdl парсится");
    let errors = check::check_all(&spec);
    assert!(
        errors.is_empty(),
        "проверки графа провалились:\n{}",
        errors.iter().map(|e| format!("  - {e}")).collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn axes_match_spec_2_4() {
    let spec = stardust_graph::canonical_spec().expect("machine.kdl парсится");
    let ids: Vec<&str> = spec.axes.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["auth", "sync", "game", "update"]);

    let auth = spec.axis("auth").expect("ось auth");
    assert_eq!(auth.initial, "Unauthenticated");
    for name in [
        "ValidatingStored",
        "CredentialsEntered",
        "AwaitingTelegram2FA",
        "AwaitingPasswordless",
        "AwaitingResetApproval",
        "Authed",
        "OfflineAuthed",
        "AuthFailed",
    ] {
        assert!(
            auth.states.iter().any(|s| s.name == name),
            "ось auth: нет состояния {name}"
        );
    }

    let sync = spec.axis("sync").expect("ось sync");
    assert_eq!(sync.initial, "NoManifest");
    assert!(sync.states.iter().any(|s| s.name == "Synced" && s.terminal));

    let game = spec.axis("game").expect("ось game");
    assert_eq!(game.initial, "Idle");
    // Ребро восстановления: рестарт UI при живой игре (ревью №4, SPEC §2.6).
    assert!(
        game.edges.iter().any(|e| e.from == "Idle" && e.to == "Awaiting" && e.event == "Reattach"),
        "ось game: нет ребра восстановления Idle -[Reattach]-> Awaiting"
    );

    let update = spec.axis("update").expect("ось update");
    assert!(update.states.iter().any(|s| s.name == "Staged" && s.terminal));
}

// --- Негативные кейсы: каждая проверка действительно ловит своё нарушение. ---

fn check_fails(source: &str, needle: &str) {
    let spec = parse_machine(source).expect("спека для негативного теста парсится");
    let errors = check::check_all(&spec);
    assert!(
        errors.iter().any(|e| e.message.contains(needle)),
        "ожидалась ошибка, содержащая {needle:?}; получено: {:?}",
        errors.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
}

#[test]
fn unreachable_state_is_rejected() {
    check_fails(
        r#"axis "a" {
            initial "Start"
            state "Start"
            state "Lost"
            edge "Start" "Start" on="Stay"
        }"#,
        "недостижимо",
    );
}

#[test]
fn unmarked_dead_end_is_rejected() {
    check_fails(
        r#"axis "a" {
            initial "Start"
            state "Start"
            state "Hole"
            edge "Start" "Hole" on="Fall"
        }"#,
        "тупик",
    );
}

#[test]
fn terminal_dead_end_is_accepted() {
    let spec = parse_machine(
        r#"axis "a" {
            initial "Start"
            state "Start"
            state "Done" terminal=#true
            edge "Start" "Done" on="Finish"
        }"#,
    )
    .expect("парсится");
    assert!(check::check_all(&spec).is_empty());
}

#[test]
fn nondeterminism_is_rejected() {
    check_fails(
        r#"axis "a" {
            initial "Start"
            state "Start"
            state "A"
            state "B"
            edge "Start" "A" on="Same"
            edge "Start" "B" on="Same"
        }"#,
        "недетерминизм",
    );
}

#[test]
fn dead_edge_is_rejected() {
    check_fails(
        r#"axis "a" {
            initial "Start"
            state "Start"
            state "Lost"
            edge "Start" "Start" on="Stay"
            edge "Lost" "Start" on="Back"
        }"#,
        "мёртвое ребро",
    );
}

#[test]
fn duplicate_edges_between_same_states_with_same_event_is_nondeterminism() {
    check_fails(
        r#"axis "a" {
            initial "Start"
            state "Start"
            state "A"
            edge "Start" "A" on="Go"
            edge "Start" "A" on="Go"
        }"#,
        "недетерминизм",
    );
}
