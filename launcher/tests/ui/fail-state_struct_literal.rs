//! Состояние нельзя сконструировать снаружи модуля: приватное поле.

#[allow(dead_code)]
mod generated {
    include!(env!("STUB_GENERATED_RS"));
}

use generated::*;

fn this_must_not_compile() {
    let _s = auth::states::Authed(());
}
