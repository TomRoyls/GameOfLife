//! Random soup: seeds a universe with deterministic noise, steps it 20
//! generations, and prints the population at each step. The same seed
//! produces the same output every run, so this doubles as a smoke test of
//! the `Universe::random` reproducibility contract.
//!
//! Run with: `cargo run --release --example random_soup`.

use conway::{render_to_string, Universe};
use rand::rngs::StdRng;
use rand::SeedableRng;

fn main() {
    let seed = 42u64;
    let density = 0.3;

    let mut rng = StdRng::seed_from_u64(seed);
    let mut u = Universe::random(30, 12, density, &mut rng);

    println!(
        "seed={seed} density={density} initial population={}",
        u.population()
    );
    println!("--- gen 0 ---");
    print!("{}", render_to_string(&u, '#', '.'));

    for gen in 1..=20 {
        u.step();
        println!("--- gen {gen} (population {}) ---", u.population());
        if u.is_empty() {
            println!("(universe died out)");
            break;
        }
    }

    if !u.is_empty() {
        println!("--- final state ---");
        print!("{}", render_to_string(&u, '#', '.'));
    }
}
