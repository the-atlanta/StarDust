//! stardust-graph-gen — генератор артефактов из docs/machine/machine.kdl:
//!
//!   stardust-graph-gen            # пишет всё в канонические пути
//!   stardust-graph-gen --check    # только проверки графа (CI-режим)
//!
//! Артефакты:
//!   launcher/src/generated.rs     — типстейты + runtime-enum + snapshot;
//!   docs/machine/graph.svg        — рендер графа (самостоятельный SVG);
//!   docs/machine/graph.dot        — Graphviz DOT (на случай установленного dot).

use std::path::PathBuf;

fn repo_root() -> PathBuf {
    // CARGO_MANIFEST_DIR = crates/stardust-graph; корень — два уровня выше.
    let manifest = env!("CARGO_MANIFEST_DIR");
    PathBuf::from(manifest)
        .parent()
        .and_then(|p| p.parent())
        .expect("crates/stardust-graph всегда на два уровня ниже корня репо")
        .to_path_buf()
}

fn main() {
    let check_only = std::env::args().any(|a| a == "--check");

    let spec = stardust_graph::canonical_spec().unwrap_or_else(|e| {
        eprintln!("спека не парсится: {e}");
        std::process::exit(1);
    });

    let errors = stardust_graph::check::check_all(&spec);
    if !errors.is_empty() {
        eprintln!("проверки графа провалились:");
        for e in &errors {
            eprintln!("  - {e}");
        }
        std::process::exit(1);
    }
    for axis in &spec.axes {
        eprintln!("ok: {}", stardust_graph::check::axis_stats(axis));
    }
    if check_only {
        return;
    }

    let root = repo_root();
    let artifacts = [
        (
            root.join("launcher/src/generated.rs"),
            stardust_graph::codegen::generate_rust(&spec),
        ),
        (root.join("docs/machine/graph.svg"), stardust_graph::render::render_svg(&spec)),
        (root.join("docs/machine/graph.dot"), stardust_graph::render::render_dot(&spec)),
    ];
    for (path, content) in artifacts {
        std::fs::write(&path, content).unwrap_or_else(|e| {
            eprintln!("не записать {}: {e}", path.display());
            std::process::exit(1);
        });
        eprintln!("написан {}", path.display());
    }
}
