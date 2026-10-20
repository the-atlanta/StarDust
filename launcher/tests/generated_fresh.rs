//! Freshness-тест: закоммиченный launcher/src/generated.rs обязан побайтово
//! совпадать с выводом codegen по текущей machine.kdl. Рассинхрон кода и
//! спеки невозможен (SPEC §2.5) — этот тест его сторожит.

#[test]
fn generated_rs_matches_spec() {
    let spec = stardust_graph::canonical_spec().expect("machine.kdl парсится");
    let expected = stardust_graph::codegen::generate_rust(&spec);
    let actual = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/generated.rs"))
        .expect("generated.rs читается");
    if actual != expected {
        // Удобный дифф для отладки: первая различная строка.
        for (i, (a, e)) in actual.lines().zip(expected.lines()).enumerate() {
            if a != e {
                panic!(
                    "generated.rs устарел (строка {}):\n  файл: {a}\n  codegen: {e}\n\
                     Регенерация: cargo run -p stardust-graph --bin stardust_graph_gen",
                    i + 1
                );
            }
        }
        panic!(
            "generated.rs устарел (длина {} != {}); регенерация: cargo run -p stardust-graph --bin stardust_graph_gen",
            actual.len(),
            expected.len()
        );
    }
}
