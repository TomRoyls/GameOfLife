//! Custom rules: runs the same seed under three different CA rules
//! (Conway B3/S23, HighLife B36/S23, Seeds B2/S) and prints the
//! population after 10 generations. Demonstrates the `Rule` API
//! (`step_with_rule`, named constructors, Display). Run with:
//! `cargo run --release --example custom_rules`.

use conway::{Rule, Universe};

fn main() {
    let rules = [
        ("Conway", Rule::conway()),
        ("HighLife", Rule::highlife()),
        ("Seeds", Rule::seeds()),
    ];

    for (name, rule) in rules {
        let mut u = Universe::new(20, 8);
        u.stamp_art("OOO\nO.O\nOOO", 8, 2);

        println!("=== {name} ({rule}) ===");
        println!("gen 0: {}", u.snapshot());

        for gen in 1..=10 {
            u.step_with_rule(&rule);
            if gen <= 3 || gen == 10 {
                println!("gen {gen}: {}", u.snapshot());
            }
        }
        println!();
    }
}
