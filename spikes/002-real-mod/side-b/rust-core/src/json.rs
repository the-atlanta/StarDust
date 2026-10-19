//! Ручная JSON-сборка телеметрии (без serde — rcj std-only).

pub fn telemetry_json(players: &[String], tps: f64, mspt: f64) -> String {
    let mut out = String::with_capacity(64 + players.len() * 20);
    out.push_str("{\"players\":[");
    for (i, p) in players.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        escape_into(p, &mut out);
        out.push('"');
    }
    out.push_str("],\"tps\":");
    out.push_str(&fmt_f64(tps));
    out.push_str(",\"mspt\":");
    out.push_str(&fmt_f64(mspt));
    out.push('}');
    out
}

fn fmt_f64(v: f64) -> String {
    // GSON печатает 20.0 как "20.0"; Rust {} печатает "20". Приводим к виду A.
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN") {
        s
    } else {
        format!("{s}.0")
    }
}

fn escape_into(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
}
