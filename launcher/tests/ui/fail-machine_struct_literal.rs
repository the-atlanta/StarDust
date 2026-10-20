//! Машину нельзя сконструировать литералом: поля приватны (sealed).

#[allow(dead_code)]
mod generated {
    include!(env!("STUB_GENERATED_RS"));
}

use generated::*;

fn this_must_not_compile() {
    use std::marker::PhantomData;
    let _m: Machine<auth::states::Unauthenticated, sync::states::NoManifest, game::states::Idle, update::states::Unchecked> =
        Machine { _marker: PhantomData, _sealed: generated::sealed_data::MachineData };
}
