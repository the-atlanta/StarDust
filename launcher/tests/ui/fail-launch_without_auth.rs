//! Запуск без Authed (SPEC §2.4): метода launch() у такой машины нет.

#[allow(dead_code)]
mod generated {
    include!(env!("STUB_GENERATED_RS"));
}

use generated::*;

fn this_must_not_compile() {
    let m: Machine<auth::states::Unauthenticated, sync::states::Synced, game::states::Idle, update::states::Unchecked> =
        Machine::new();
    let _ = m.launch();
}
