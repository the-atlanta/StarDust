//! Позитивный контроль: launch() у (Authed, Synced, Idle, _) существует
//! и типизируется; runtime-координаты и rehydrate работают.

#[allow(dead_code)]
mod generated {
    include!(env!("STUB_GENERATED_RS"));
}

use generated::*;

#[allow(dead_code)]
fn positive_control<U: update::State>(
    m: Machine<auth::states::Authed, sync::states::Synced, game::states::Idle, U>,
) -> Machine<auth::states::Authed, sync::states::Synced, game::states::BuildingPlan, U> {
    m.launch()
}

#[allow(dead_code)]
fn coords_roundtrip() {
    assert_eq!(MachineCoord::AuthAuthed.as_str(), "auth/Authed");
    assert_eq!(auth::Coord::from_str("Authed"), Some(auth::Coord::Authed));
    let m = Machine::new();
    assert_eq!(m.snapshot(), MachineSnapshot::INITIAL);
    let h = MachineCoord::GameAwaiting.rehydrate();
    assert_eq!(h.coordinate(), MachineCoord::GameAwaiting);
}
