// Базовая точка: пустой Rust-бинарь, спит. RSS минимально возможного процесса.
#[path = "../common.rs"]
mod common;
use common::*;

fn main() {
    print_stats("baseline");
    idle_phase();
}
