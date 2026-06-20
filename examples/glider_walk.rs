//! Glider walk: stamps a glider, steps 8 generations, prints the universe
//! each step as ASCII. Run with: `cargo run --release --example glider_walk`.

use conway::{render_to_string, Pattern, Universe};

fn main() {
    let mut u = Universe::new(16, 8);
    Pattern::find("glider").unwrap().stamp_centered(&mut u);

    for gen in 0..=8 {
        if gen > 0 {
            u.step();
        }
        println!("--- gen {gen} (population {}) ---", u.population());
        print!("{}", render_to_string(&u, '#', '.'));
    }
}
