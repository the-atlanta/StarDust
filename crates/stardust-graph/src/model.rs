//! Модель машины: оси, состояния, рёбра — распарсенные из KDL-спеки.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

/// Позиция в исходном KDL (для сообщений об ошибках).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub offset: usize,
    pub len: usize,
}

impl Span {
    pub fn range(&self) -> Range<usize> {
        self.offset..self.offset + self.len
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "байт {}", self.offset)
    }
}

/// Состояние (вершина) внутри оси.
#[derive(Clone, Debug)]
pub struct State {
    pub name: String,
    /// Осознанный тупик: выход — только смена оси снаружи (SPEC §2.4).
    pub terminal: bool,
    pub span: Span,
}

/// Ребро `from -[event]-> to` внутри одной оси.
#[derive(Clone, Debug)]
pub struct Edge {
    pub from: String,
    pub event: String,
    pub to: String,
    pub span: Span,
}

/// Ось машины (Auth/Sync/Game/Update).
#[derive(Clone, Debug)]
pub struct Axis {
    /// Snake-case идентификатор из KDL ("auth"); в Rust превращается в CamelCase.
    pub id: String,
    pub doc: Option<String>,
    pub initial: String,
    pub states: Vec<State>,
    pub edges: Vec<Edge>,
    pub span: Span,
}

impl Axis {
    /// Имя оси в CamelCase для Rust-идентификаторов: `auth` -> `Auth`.
    pub fn camel(&self) -> String {
        snake_to_camel(&self.id)
    }
}

/// Вся машина: набор осей в порядке объявления.
#[derive(Clone, Debug)]
pub struct MachineSpec {
    pub axes: Vec<Axis>,
}

impl MachineSpec {
    pub fn axis(&self, id: &str) -> Option<&Axis> {
        self.axes.iter().find(|a| a.id == id)
    }
}

/// Ошибка спеки: сообщение + позиция (если известна).
#[derive(Clone, Debug)]
pub struct SpecError {
    pub message: String,
    pub span: Option<Span>,
}

impl SpecError {
    pub(crate) fn msg(message: impl Into<String>) -> Self {
        SpecError { message: message.into(), span: None }
    }
    pub(crate) fn at(message: impl Into<String>, span: Span) -> Self {
        SpecError { message: message.into(), span: Some(span) }
    }
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.span {
            Some(s) => write!(f, "{} (позиция {})", self.message, s),
            None => write!(f, "{}", self.message),
        }
    }
}

impl std::error::Error for SpecError {}

/// `foo_bar` -> `FooBar`; одиночное слово -> с заглавной.
pub(crate) fn snake_to_camel(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 1);
    for part in s.split('_') {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.extend(chars);
        }
    }
    out
}

/// Индекс состояния по имени; None если нет такого состояния.
pub(crate) fn state_index(axis: &Axis, name: &str) -> Option<usize> {
    axis.states.iter().position(|s| s.name == name)
}

/// Карта «имя события -> списки рёбер» (для проверки детерминизма).
pub(crate) fn events_of(axis: &Axis) -> BTreeMap<&str, Vec<&Edge>> {
    let mut map: BTreeMap<&str, Vec<&Edge>> = BTreeMap::new();
    for e in &axis.edges {
        map.entry(e.event.as_str()).or_default().push(e);
    }
    map
}
