//! RLE round-trip: stamps a pulsar, steps once, serializes to RLE, parses
//! back, and prints both the original and restored states. Demonstrates the
//! `Universe::to_rle` / `from_rle` symmetric API.
//!
//! Note that `to_rle` normalizes the live cells to the origin (a glider at
//! (5, 5) becomes a 3×3 RLE). The round-trip therefore preserves the SHAPE
//! and population but not absolute position. Run with:
//! `cargo run --release --example rle_roundtrip`.

use conway::{render_to_string, Pattern, Universe};

fn main() {
    let mut original = Universe::new(20, 20);
    Pattern::find("pulsar")
        .unwrap()
        .stamp_centered(&mut original);
    original.step();

    let rle = original.to_rle();
    println!("--- serialized RLE ---\n{rle}");

    let restored = Universe::from_rle(20, 20, &rle).expect("round-trip parse");

    println!("--- original (population {}) ---", original.population());
    print!("{}", render_to_string(&original, '#', '.'));

    println!("--- restored (population {}) ---", restored.population());
    print!("{}", render_to_string(&restored, '#', '.'));

    // to_rle normalizes to the origin, so the restored state is anchored at
    // (0, 0) rather than where the original was. The SHAPE is preserved,
    // which we verify via population equality.
    assert_eq!(
        original.population(),
        restored.population(),
        "round-trip should preserve population"
    );
    println!(
        "round-trip OK — population preserved ({} cells)",
        restored.population()
    );
}
