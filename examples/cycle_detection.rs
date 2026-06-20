//! Cycle detection: stamps several patterns, runs `step_until_cycle` on each,
//! and reports the detected cycle generation along with a `snapshot()` summary.
//! Demonstrates the analysis API (`step_until_cycle`, `snapshot`).
//! Run with: `cargo run --release --example cycle_detection`.

use conway::{Pattern, Universe};

fn main() {
    for name in ["block", "blinker", "toad", "pulsar", "glider", "acorn"] {
        let p = Pattern::find(name).expect("pattern exists");
        let w = p.width().max(15) + 4;
        let h = p.height().max(8) + 4;
        let mut u = Universe::new(w, h);
        p.stamp_centered(&mut u);

        let result = u.step_until_cycle(10_000);
        match result {
            Some(cycle_gen) => {
                println!("{name:<14} cycles at gen {cycle_gen:<6} {}", u.snapshot());
            }
            None => {
                println!("{name:<14} NO CYCLE (10k gens) {}", u.snapshot());
            }
        }
    }
}
