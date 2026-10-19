//! Сгенерированный скелет компилируется как модуль: ловим баги кодогена
//! до того, как generated.rs попадёт в launcher.

mod generated {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../launcher/src/generated.rs"));
}

use generated::*;

#[test]
fn machine_starts_at_all_initial() {
    let m = Machine::new();
    assert_eq!(m.auth_coord(), auth::Coord::INITIAL);
    assert_eq!(m.sync_coord(), sync::Coord::INITIAL);
    assert_eq!(m.game_coord(), game::Coord::INITIAL);
    assert_eq!(m.update_coord(), update::Coord::INITIAL);
    assert_eq!(m.snapshot(), MachineSnapshot::INITIAL);
}

/// Compile-time гарантия §2.4: `launch()` существует у готовой машины.
/// Функция никогда не вызывается — проверяется только то, что она типизируется.
#[allow(dead_code)]
fn launch_available_when_ready<U: update::State>(
    m: Machine<auth::states::Authed, sync::states::Synced, game::states::Idle, U>,
) -> Machine<auth::states::Authed, sync::states::Synced, game::states::BuildingPlan, U> {
    m.launch()
}

#[test]
fn flat_coord_roundtrip() {
    for kind in CoordKind::ALL {
        let _ = kind.as_str();
    }
    assert_eq!(MachineCoord::AuthAuthed.kind(), CoordKind::Auth);
    assert_eq!(MachineCoord::AuthAuthed.coord(), "Authed");
    assert_eq!(MachineCoord::AuthAuthed.as_str(), "auth/Authed");
    assert_eq!(auth::Coord::from_str("Authed"), Some(auth::Coord::Authed));
    assert_eq!(auth::Coord::from_str("Nope"), None);
}

#[test]
fn rehydrate_gives_typed_variant_back() {
    let hydrated = MachineCoord::GameAwaiting.rehydrate();
    assert_eq!(hydrated.coordinate(), MachineCoord::GameAwaiting);
    match hydrated {
        HydratedMachine::GameAwaiting(m) => {
            assert_eq!(m.game_coord(), game::Coord::Awaiting);
            assert_eq!(m.auth_coord(), auth::Coord::Unauthenticated);
        }
        other => panic!("ожидался GameAwaiting, получено {:?}", other.coordinate()),
    }
}

#[test]
fn snapshot_serializes_as_axis_coords() {
    let snap = MachineSnapshot {
        auth: auth::Coord::Authed,
        sync: sync::Coord::Synced,
        game: game::Coord::Awaiting,
        update: update::Coord::Unchecked,
    };
    let json = serde_json::to_string(&snap).expect("snapshot сериализуется");
    assert_eq!(
        json,
        r#"{"auth":"Authed","sync":"Synced","game":"Awaiting","update":"Unchecked"}"#
    );
    let coords: Vec<String> = snap.coords().iter().map(|c| c.as_str().to_string()).collect();
    assert_eq!(
        coords,
        ["auth/Authed", "sync/Synced", "game/Awaiting", "update/Unchecked"]
    );
}
