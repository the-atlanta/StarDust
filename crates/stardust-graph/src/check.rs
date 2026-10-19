//! Проверки графа машины (SPEC §2.19 №2):
//! - достижимость всех состояний из initial;
//! - тупики — только помеченные terminal;
//! - детерминизм: нет двух рёбер с одним событием из одного состояния;
//! - нет мёртвых рёбер: каждое ребро достижимо из initial (вместе со
//!   структурной валидацией парсера это гарантирует и листовую достижимость).
//!
//! Гоняется как тест codegen-крейта (SPEC §2.23: petgraph-проверки как тест).

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use crate::model::{events_of, state_index, Axis, SpecError};

/// Прогнать все проверки по всем осям; вернуть все нарушения разом.
pub fn check_all(spec: &crate::model::MachineSpec) -> Vec<SpecError> {
    let mut errors = Vec::new();
    for axis in &spec.axes {
        errors.extend(check_reachability(axis));
        errors.extend(check_dead_ends(axis));
        errors.extend(check_determinism(axis));
        errors.extend(check_dead_edges(axis));
    }
    errors
}

/// Утверждение для тестов/CLI: паникует с полным списком нарушений.
pub fn assert_valid(spec: &crate::model::MachineSpec) {
    let errors = check_all(spec);
    if !errors.is_empty() {
        let mut msg = String::from("проверки графа машины провалились:\n");
        for e in &errors {
            msg.push_str(&format!("  - {e}\n"));
        }
        panic!("{msg}");
    }
}

/// BFS-достижимость из initial по всем рёбрам (без учёта событий).
fn reachable(axis: &Axis) -> HashSet<usize> {
    let mut seen = HashSet::new();
    let Some(start) = state_index(axis, &axis.initial) else {
        return seen; // невалидный initial ловится парсером
    };
    let mut queue = VecDeque::from([start]);
    seen.insert(start);
    while let Some(cur) = queue.pop_front() {
        for e in &axis.edges {
            if let Some(from) = state_index(axis, &e.from) {
                if from == cur {
                    if let Some(to) = state_index(axis, &e.to) {
                        if seen.insert(to) {
                            queue.push_back(to);
                        }
                    }
                }
            }
        }
    }
    seen
}

fn check_reachability(axis: &Axis) -> Vec<SpecError> {
    let reach = reachable(axis);
    axis.states
        .iter()
        .enumerate()
        .filter(|(i, _)| !reach.contains(i))
        .map(|(_, s)| {
            SpecError::at(
                format!(
                    "ось {:?}: состояние {:?} недостижимо из initial {:?}",
                    axis.id, s.name, axis.initial
                ),
                s.span,
            )
        })
        .collect()
}

fn check_dead_ends(axis: &Axis) -> Vec<SpecError> {
    let has_outgoing: BTreeSet<&str> = axis.edges.iter().map(|e| e.from.as_str()).collect();
    axis.states
        .iter()
        .filter(|s| !s.terminal && !has_outgoing.contains(s.name.as_str()))
        .map(|s| {
            SpecError::at(
                format!(
                    "ось {:?}: тупик {:?} не помечен terminal=true",
                    axis.id, s.name
                ),
                s.span,
            )
        })
        .collect()
}

fn check_determinism(axis: &Axis) -> Vec<SpecError> {
    let mut errors = Vec::new();
    // (from, event) -> первое ребро; второе с той же парой — нарушение.
    let mut seen: BTreeMap<(&str, &str), &crate::model::Edge> = BTreeMap::new();
    for e in &axis.edges {
        let key = (e.from.as_str(), e.event.as_str());
        if let Some(first) = seen.get(&key) {
            errors.push(SpecError::at(
                format!(
                    "ось {:?}: недетерминизм — из {:?} по событию {:?} два рёбра: -> {:?} и -> {:?}",
                    axis.id, e.from, e.event, first.to, e.to
                ),
                e.span,
            ));
        } else {
            seen.insert(key, e);
        }
    }
    errors
}

fn check_dead_edges(axis: &Axis) -> Vec<SpecError> {
    let reach = reachable(axis);
    axis.edges
        .iter()
        .filter(|e| {
            state_index(axis, &e.from).is_some_and(|i| !reach.contains(&i))
        })
        .map(|e| {
            SpecError::at(
                format!(
                    "ось {:?}: мёртвое ребро {:?} -[{:?}]-> {:?}: {:?} недостижимо из initial",
                    axis.id, e.from, e.event, e.to, e.from
                ),
                e.span,
            )
        })
        .collect()
}

/// Сводка по оси для CLI/отладки: число состояний, рёбер, событий.
pub fn axis_stats(axis: &Axis) -> String {
    let events = events_of(axis);
    format!(
        "ось {:?}: {} состояний (initial {:?}, терминальных {}), {} рёбер, {} событий",
        axis.id,
        axis.states.len(),
        axis.initial,
        axis.states.iter().filter(|s| s.terminal).count(),
        axis.edges.len(),
        events.len(),
    )
}
