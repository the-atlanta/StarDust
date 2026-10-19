//! Парсер KDL-спеки машины в [`MachineSpec`].
//!
//! Используем kdl-rs (KDL 2.0); значения могут быть quoted/unquoted,
//! булевы — `#true`/`#false`.

use kdl::{KdlDocument, KdlEntry, KdlNode, KdlValue};

use crate::model::{Axis, Edge, MachineSpec, Span, SpecError, State};

/// Разобрать спеку машины из KDL-текста.
pub fn parse_machine(source: &str) -> Result<MachineSpec, SpecError> {
    let doc: KdlDocument = source
        .parse()
        .map_err(|e| SpecError::msg(format!("KDL-синтаксис: {e}")))?;
    let mut axes = Vec::new();
    for node in doc.nodes() {
        if node.name().value() == "axis" {
            axes.push(parse_axis(node)?);
        } else {
            return Err(SpecError::at(
                format!("неожиданный узел {:?} на верхнем уровне: ожидался `axis`", node.name().value()),
                span_of(node),
            ));
        }
    }
    if axes.is_empty() {
        return Err(SpecError::msg("спека пуста: ни одного узла `axis`"));
    }
    let spec = MachineSpec { axes };
    validate(&spec)?;
    Ok(spec)
}

fn parse_axis(node: &KdlNode) -> Result<Axis, SpecError> {
    let id = arg_string(node, 0, "axis")?;
    let children = node.children().ok_or_else(|| {
        SpecError::at(format!("ось {id:?} без тела (нужны initial/state/edge)"), span_of(node))
    })?;

    let mut doc = None;
    let mut initial = None;
    let mut states = Vec::new();
    let mut edges = Vec::new();

    for child in children.nodes() {
        match child.name().value() {
            "doc" => doc = Some(arg_string(child, 0, "doc")?),
            "initial" => {
                let name = arg_string(child, 0, "initial")?;
                if initial.replace(name.clone()).is_some() {
                    return Err(SpecError::at(
                        format!("ось {id:?}: initial задан дважды"),
                        span_of(child),
                    ));
                }
            }
            "state" => {
                let name = arg_string(child, 0, "state")?;
                let terminal = prop_bool(child, "terminal")?.unwrap_or(false);
                states.push(State { name, terminal, span: span_of(child) });
            }
            "edge" => {
                let from = arg_string(child, 0, "edge")?;
                let to = arg_string(child, 1, "edge")?;
                let event = prop_string(child, "on")?.ok_or_else(|| {
                    SpecError::at(
                        format!("ось {id:?}: ребро {from:?} -> {to:?} без события on=..."),
                        span_of(child),
                    )
                })?;
                edges.push(Edge { from, to, event, span: span_of(child) });
            }
            other => {
                return Err(SpecError::at(
                    format!("ось {id:?}: неожиданный узел {other:?} (ожидался doc/initial/state/edge)"),
                    span_of(child),
                ));
            }
        }
    }

    let initial = initial.ok_or_else(|| {
        SpecError::at(format!("ось {id:?} без initial-состояния"), span_of(node))
    })?;

    Ok(Axis { id, doc, initial, states, edges, span: span_of(node) })
}

/// Структурная валидация спеки (не путать с проверками графа в check.rs):
/// дубликаты, ссылки на несуществующие состояния, корректность имён.
fn validate(spec: &MachineSpec) -> Result<(), SpecError> {
    let mut axis_ids = std::collections::HashSet::new();
    for axis in &spec.axes {
        if !axis_ids.insert(axis.id.clone()) {
            return Err(SpecError::at(format!("ось {:?} объявлена дважды", axis.id), axis.span));
        }
        if !is_snake_id(&axis.id) {
            return Err(SpecError::at(
                format!("ось {:?}: id должен быть snake_case", axis.id),
                axis.span,
            ));
        }

        let mut state_names = std::collections::HashSet::new();
        for s in &axis.states {
            if !is_camel_id(&s.name) {
                return Err(SpecError::at(
                    format!("ось {:?}: состояние {:?} должно быть CamelCase", axis.id, s.name),
                    s.span,
                ));
            }
            if !state_names.insert(s.name.clone()) {
                return Err(SpecError::at(
                    format!("ось {:?}: состояние {:?} объявлено дважды", axis.id, s.name),
                    s.span,
                ));
            }
        }
        if !state_names.contains(&axis.initial) {
            return Err(SpecError::at(
                format!("ось {:?}: initial {:?} не объявлен состоянием", axis.id, axis.initial),
                axis.span,
            ));
        }

        for e in &axis.edges {
            for name in [&e.from, &e.to] {
                if !state_names.contains(name) {
                    return Err(SpecError::at(
                        format!(
                            "ось {:?}: ребро ссылается на необъявленное состояние {:?}",
                            axis.id, name
                        ),
                        e.span,
                    ));
                }
            }
            if !is_camel_id(&e.event) {
                return Err(SpecError::at(
                    format!("ось {:?}: событие {:?} должно быть CamelCase", axis.id, e.event),
                    e.span,
                ));
            }
        }
    }
    Ok(())
}

fn is_snake_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && s.chars().next().is_some_and(|c| c.is_ascii_lowercase())
}

fn is_camel_id(s: &str) -> bool {
    !s.is_empty()
        && s.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && s.chars().all(|c| c.is_ascii_alphanumeric())
}

fn span_of(node: &KdlNode) -> Span {
    let s = node.span();
    Span { offset: s.offset(), len: s.len() }
}

fn entry_string(entry: &KdlEntry, what: &str) -> Result<String, SpecError> {
    match entry.value() {
        KdlValue::String(s) => Ok(s.clone()),
        other => Err(SpecError::at(
            format!("{what}: ожидалась строка, получено {other:?}"),
            Span { offset: entry.span().offset(), len: entry.span().len() },
        )),
    }
}

fn arg_string(node: &KdlNode, index: usize, what: &str) -> Result<String, SpecError> {
    let entry = node.entries().get(index).ok_or_else(|| {
        SpecError::at(
            format!("узел {what:?} без аргумента #{index}"),
            span_of(node),
        )
    })?;
    if entry.name().is_some() {
        return Err(SpecError::at(
            format!("узел {what:?}: аргумент #{index} должен быть позиционным, не свойством"),
            span_of(node),
        ));
    }
    entry_string(entry, what)
}

fn prop_string(node: &KdlNode, name: &str) -> Result<Option<String>, SpecError> {
    // node.get(name) возвращает &KdlValue (без span) — позиция берётся по узлу.
    match node.get(name) {
        Some(KdlValue::String(s)) => Ok(Some(s.clone())),
        Some(other) => Err(SpecError::at(
            format!("свойство {name:?}: ожидалась строка, получено {other:?}"),
            span_of(node),
        )),
        None => Ok(None),
    }
}

fn prop_bool(node: &KdlNode, name: &str) -> Result<Option<bool>, SpecError> {
    match node.get(name) {
        Some(KdlValue::Bool(b)) => Ok(Some(*b)),
        Some(other) => Err(SpecError::at(
            format!("свойство {name:?}: ожидался #true/#false, получено {other:?}"),
            span_of(node),
        )),
        None => Ok(None),
    }
}
