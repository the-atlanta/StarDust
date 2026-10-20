//! stardust-graph — генератор типстейт-машины из KDL-спеки (SPEC §2.5).
//!
//! Поток: `machine.kdl` -> [`parse::parse_machine`] -> [`check::check_all`]
//! -> [`codegen::generate_rust`] / [`render::render_svg`] / [`render::render_dot`].
//!
//! Проверки графа (достижимость, тупики, детерминизм, мёртвые рёбра)
//! гоняются тестом `tests/graph_checks.rs` — красный тест = спека сломана.

#![forbid(unsafe_code)]

pub mod check;
pub mod codegen;
pub mod model;
pub mod parse;
pub mod render;

pub use model::{Axis, Edge, MachineSpec, SpecError, State};
pub use parse::parse_machine;

/// Канонический путь спеки относительно корня репо.
pub const SPEC_PATH: &str = "docs/machine/machine.kdl";

/// Оси машины: (id, initial) в порядке machine.kdl, вычислено из спеки —
/// единственный источник истины; лаунчер берёт это для рантайм-машины.
pub fn axes_table() -> Vec<(String, String)> {
    // Спека вкомпилирована и проверена тестами: парсинг здесь не падает.
    let spec = canonical_spec().expect("каноническая спека парсится");
    spec.axes.iter().map(|a| (a.id.clone(), a.initial.clone())).collect()
}

/// Каноническая спека машины (вкомпилирована: рассинхрон невозможен).
pub const MACHINE_KDL: &str = include_str!("../../../docs/machine/machine.kdl");

/// Распарсенная каноническая спека.
pub fn canonical_spec() -> Result<MachineSpec, SpecError> {
    parse_machine(MACHINE_KDL)
}
