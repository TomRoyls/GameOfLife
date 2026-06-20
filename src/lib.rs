//! # conway
//!
//! A pure-Rust Conway's Game of Life engine, CLI, and terminal renderer.
//!
//! ## Module layout
//!
//! - [`engine`] — Pure rules: the `Universe` struct, `step()`, toroidal
//!   neighbor counting, deterministic `random()` seeding.
//! - [`pattern`] — Built-in pattern catalog (block, glider, gosper-gun, …)
//!   defined as ASCII art plus a tolerant parser.
//! - [`rle`] — Golly/LifeWiki-compatible RLE pattern format parser and
//!   writer. Round-trip safe.
//! - [`transform`] — Pure geometric transforms: `rotate_cw`, `rotate_ccw`,
//!   `rotate_180`, `flip_h`, `flip_v`. All re-anchor at the origin.
//! - [`render`] — Pure `render_to_string` plus a thin `TerminalRenderer<W>`
//!   crossterm writer with optional foreground color.
//!
//! ## Design invariants
//!
//! 1. **Pure core.** `engine`, `pattern`, `rle`, and `transform` have no I/O
//!    and no global state. Anything that touches the filesystem or the
//!    terminal lives in `main.rs`.
//! 2. **Toroidal topology.** Edges wrap on both axes; long-running patterns
//!    never silently decay.
//! 3. **O(1) observable metrics.** `population()`, `density()`,
//!    `is_empty()`, and `generation()` are cached; `step()` uses a reused
//!    back-buffer (no per-generation allocation) with a fast interior-path
//!    for neighbor counting.
//! 4. **Seed reproducibility.** `Universe::random` takes a caller-supplied
//!    RNG so simulations are reproducible by seeding `StdRng::seed_from_u64`.
//! 5. **Composition.** `copy_region` + `paste_from` let callers extract and
//!    re-insert sub-regions; `to_rle`/`from_rle` round-trip through the
//!    standard Golly/LifeWiki format.
//! 6. **Custom rules.** `Rule` supports any Life-like Bxx/Sxx automaton via
//!    `step_with_rule`. Named constructors (`conway`, `highlife`, `seeds`,
//!    `day_and_night`, `maze`, `replicator`) cover the most common variants.
//!
//! ## Quick example
//!
//! ```
//! use conway::{Universe, Pattern};
//!
//! let mut u = Universe::new(20, 20);
//! Pattern::find("glider").unwrap().stamp_centered(&mut u);
//! let pop_before = u.population();
//! for _ in 0..4 { u.step(); }
//! // A glider returns to its initial shape (population) after 4 steps.
//! assert_eq!(u.population(), pop_before);
//! ```

pub mod bituniverse;
pub mod engine;
pub mod hashlife;
pub mod pattern;
pub mod rle;
pub mod transform;

#[cfg(not(target_arch = "wasm32"))]
pub mod render;

#[cfg(target_arch = "wasm32")]
pub mod wasm;

pub use bituniverse::BitUniverse;
pub use engine::{Rule, Universe};
pub use hashlife::HashlifeUniverse;
pub use pattern::Pattern;
#[cfg(not(target_arch = "wasm32"))]
pub use render::{render_to_string, TerminalRenderer};
pub use rle::{extract_rule, parse as parse_rle, write as write_rle, RleError};
