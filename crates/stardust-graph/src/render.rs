//! Рендер графа машины: Graphviz DOT + самостоятельный SVG (SPEC §2.5).
//!
//! dot-файл — на случай установленного graphviz; SVG генерируем сами
//! (оси — слои слева направо, состояния внутри оси — вертикальный столбец
//! в порядке объявления), чтобы `graph.svg` существовал без внешних
//! зависимостей. Стиль детерминирован, одинаков на любой машине.

use std::fmt::Write as _;

use crate::model::{Axis, MachineSpec};

// Геометрия SVG (px).
const NODE_W: f64 = 190.0;
const NODE_H: f64 = 34.0;
const LAYER_GAP: f64 = 110.0;
const ROW_GAP: f64 = 30.0;
const MARGIN: f64 = 24.0;
/// Боковой padding под дуги длинных рёбер (вынос до ~52 px от кромки оси).
const EDGE_PAD: f64 = 60.0;
const LAYER_TITLE_H: f64 = 26.0;

const FONT: &str = "font-family='monospace' font-size='13'";
const FONT_SMALL: &str = "font-family='monospace' font-size='10'";

const AXIS_COLORS: [(&str, &str); 4] = [
    ("#dbeafe", "#1e40af"), // auth — синий
    ("#dcfce7", "#166534"), // sync — зелёный
    ("#fef3c7", "#92400e"), // game — янтарный
    ("#fce7f3", "#9d174d"), // update — розовый
];

/// Graphviz DOT представление всей машины (по субграфу на ось).
pub fn render_dot(spec: &MachineSpec) -> String {
    let mut out = String::from(
        "digraph stardust_machine {\n  rankdir=LR;\n  node [shape=box, style=rounded];\n",
    );
    for axis in &spec.axes {
        let _ = writeln!(out, "  subgraph cluster_{} {{", axis.id);
        let _ = writeln!(out, "    label=\"{}\";", axis.id);
        for s in &axis.states {
            let extra = if s.terminal { ", peripheries=2" } else { "" };
            let _ = writeln!(out, "    \"{}::{}\" [label=\"{}\"{}];", axis.id, s.name, s.name, extra);
        }
        for e in &axis.edges {
            let _ = writeln!(
                out,
                "    \"{}::{}\" -> \"{}::{}\" [label=\"{}\"];",
                axis.id, e.from, axis.id, e.to, e.event
            );
        }
        out.push_str("  }\n");
    }
    out.push_str("}\n");
    out
}

struct Layout<'a> {
    axis: &'a Axis,
    x: f64,
    color_fill: &'static str,
    color_stroke: &'static str,
}

/// Самостоятельный SVG-рендер всей машины.
pub fn render_svg(spec: &MachineSpec) -> String {
    let layouts: Vec<Layout> = spec
        .axes
        .iter()
        .enumerate()
        .map(|(i, axis)| Layout {
            axis,
            x: MARGIN + EDGE_PAD + i as f64 * (NODE_W + LAYER_GAP),
            color_fill: AXIS_COLORS[i % AXIS_COLORS.len()].0,
            color_stroke: AXIS_COLORS[i % AXIS_COLORS.len()].1,
        })
        .collect();

    let max_states = spec.axes.iter().map(|a| a.states.len()).max().unwrap_or(0);
    let width =
        MARGIN * 2.0 + EDGE_PAD * 2.0 + spec.axes.len() as f64 * (NODE_W + LAYER_GAP) - LAYER_GAP;
    let height =
        MARGIN * 2.0 + LAYER_TITLE_H + max_states as f64 * (NODE_H + ROW_GAP) + 14.0;

    let mut svg = String::new();
    let _ = writeln!(
        svg,
        "<svg xmlns='http://www.w3.org/2000/svg' width='{width:.0}' height='{height:.0}' viewBox='0 0 {width:.0} {height:.0}'>"
    );
    // Маркер стрелки.
    svg.push_str(
        "<defs><marker id='arrow' viewBox='0 0 10 10' refX='9' refY='5' \
         markerWidth='7' markerHeight='7' orient='auto-start-reverse'>\
         <path d='M 0 0 L 10 5 L 0 10 z' fill='#555'/></marker></defs>\n",
    );
    let _ = writeln!(
        svg,
        "<rect width='{width:.0}' height='{height:.0}' fill='#fafafa'/>"
    );

    // Рёбра — под вершинами.
    for layout in &layouts {
        for (index, e) in layout.axis.edges.iter().enumerate() {
            svg.push_str(&edge_svg(spec, layout, e, index));
        }
    }
    // Вершины и заголовки осей.
    for layout in &layouts {
        let cx = layout.x + NODE_W / 2.0;
        let _ = writeln!(
            svg,
            "<text x='{cx:.0}' y='{:.0}' text-anchor='middle' {FONT} fill='{}' font-weight='bold'>{}</text>",
            MARGIN + 6.0,
            layout.color_stroke,
            xml_escape(&layout.axis.id),
        );
        for (i, s) in layout.axis.states.iter().enumerate() {
            let y = node_y(i);
            let dash = if s.terminal { " stroke-dasharray='5 3'" } else { "" };
            let _ = writeln!(
                svg,
                "<rect x='{:.0}' y='{y:.0}' width='{NODE_W:.0}' height='{NODE_H:.0}' rx='7' fill='{}' stroke='{}' stroke-width='1.5'{dash}/>",
                layout.x,
                layout.color_fill,
                layout.color_stroke,
            );
            let label = if s.name == layout.axis.initial {
                format!("{} ●", s.name)
            } else if s.terminal {
                format!("{} ◼", s.name)
            } else {
                s.name.clone()
            };
            let _ = writeln!(
                svg,
                "<text x='{cx:.0}' y='{:.0}' text-anchor='middle' {FONT} fill='#111'>{}</text>",
                y + NODE_H / 2.0 + 4.5,
                xml_escape(&label),
            );
        }
    }
    // Легенда.
    let ly = height - 10.0;
    let _ = writeln!(
        svg,
        "<text x='{MARGIN:.0}' y='{ly:.0}' {FONT_SMALL} fill='#666'>● initial · ◼ terminal (выход — смена оси снаружи)</text>"
    );
    svg.push_str("</svg>\n");
    svg
}

fn node_y(index: usize) -> f64 {
    MARGIN + LAYER_TITLE_H + index as f64 * (NODE_H + ROW_GAP)
}

/// Центр вершины `state` на оси `axis` — для концов рёбер. Возвращает
/// (x_центра, y_центра, индекс_строки). Спека провалидирована до рендера:
/// ось и состояние существуют.
fn node_center(spec: &MachineSpec, axis_id: &str, state: &str) -> (f64, f64, usize) {
    let axis_index = spec
        .axes
        .iter()
        .position(|a| a.id == axis_id)
        .expect("ось есть после валидации");
    let axis = &spec.axes[axis_index];
    let state_index = axis
        .states
        .iter()
        .position(|s| s.name == state)
        .expect("состояние есть после валидации");
    let x = MARGIN + EDGE_PAD + axis_index as f64 * (NODE_W + LAYER_GAP) + NODE_W / 2.0;
    let y = node_y(state_index) + NODE_H / 2.0;
    (x, y, state_index)
}

/// Ребро внутри оси: соседние состояния — прямая по центру, длинные —
/// дуга с выносом вбок (сторона и дорожка чередуются по индексу ребра),
/// чтобы не проходить сквозь промежуточные вершины и не сливаться.
fn edge_svg(spec: &MachineSpec, layout: &Layout<'_>, e: &crate::model::Edge, index: usize) -> String {
    let (xc, y1, from_i) = node_center(spec, &layout.axis.id, &e.from);
    let (_, y2, to_i) = node_center(spec, &layout.axis.id, &e.to);
    let span = from_i.abs_diff(to_i);

    let mut out = String::new();
    if span == 0 {
        // Петля (self-edge) — полукруг справа от вершины.
        let xr = xc + NODE_W / 2.0;
        let _ = writeln!(
            out,
            "<path d='M {xr:.0} {:.0} C {:.0} {:.0} {:.0} {:.0} {xr:.0} {:.0}' fill='none' stroke='#555' marker-end='url(#arrow)'/>",
            y1 - 8.0,
            xr + 22.0,
            y1 - 20.0,
            xr + 22.0,
            y1 + 20.0,
            y1 + 8.0
        );
        let _ = writeln!(
            out,
            "<text x='{:.0}' y='{y1:.0}' text-anchor='start' {FONT_SMALL} fill='#444'>{}</text>",
            xr + 26.0,
            xml_escape(&e.event)
        );
        return out;
    }

    let mid_y = (y1 + y2) / 2.0;
    if span == 1 {
        // Соседи: прямая между кромками вершин (верх/низ).
        let (ya, yb) = if y2 > y1 {
            (y1 + NODE_H / 2.0, y2 - NODE_H / 2.0)
        } else {
            (y1 - NODE_H / 2.0, y2 + NODE_H / 2.0)
        };
        let _ = writeln!(
            out,
            "<path d='M {xc:.0} {ya:.0} L {xc:.0} {yb:.0}' fill='none' stroke='#555' stroke-width='1.2' marker-end='url(#arrow)'/>"
        );
        let _ = writeln!(
            out,
            "<text x='{:.0}' y='{:.0}' text-anchor='start' {FONT_SMALL} fill='#444'>{}</text>",
            xc + 6.0,
            mid_y + 3.0,
            xml_escape(&e.event)
        );
        return out;
    }

    // Длинное ребро: дуга с выносом вбок от торцов вершин.
    let side = if index % 2 == 0 { 1.0 } else { -1.0 };
    let lane = (index / 2) % 3;
    let off = side * (NODE_W / 2.0 + 16.0 + lane as f64 * 18.0);
    let x1e = xc + side * NODE_W / 2.0;
    let x2e = x1e;
    let arc_x = xc + off;
    let _ = writeln!(
        out,
        "<path d='M {x1e:.0} {y1:.0} C {arc_x:.0} {y1:.0} {arc_x:.0} {y2:.0} {x2e:.0} {y2:.0}' fill='none' stroke='#555' stroke-width='1.2' marker-end='url(#arrow)'/>"
    );
    let (anchor, lx) = if side > 0.0 { ("start", arc_x + 4.0) } else { ("end", arc_x - 4.0) };
    let _ = writeln!(
        out,
        "<text x='{lx:.0}' y='{:.0}' text-anchor='{anchor}' {FONT_SMALL} fill='#444'>{}</text>",
        mid_y + 3.0,
        xml_escape(&e.event)
    );
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
