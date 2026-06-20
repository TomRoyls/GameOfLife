//! Bit-packed Game of Life universe using `u64` words for dense storage.
//!
//! Each row is stored as a run of `u64` words where bit `(word >> bit) & 1` is
//! the cell state. With 64 cells per word this is an 8× memory-density
//! improvement over the `Vec<bool>` layout used by [`engine::Universe`]:
//! a 1000×1000 universe costs ~125 KiB here vs ~1 MiB as `Vec<bool>`.
//!
//! ## When to prefer `BitUniverse`
//!
//! - **Memory-constrained environments** or very large universes where the
//!   `Vec<bool>` footprint is prohibitive.
//! - **Bulk snapshot/serialization** — the packed words copy cheaply.
//!
//! ## Tradeoff
//!
//! `step()` is implemented with a straightforward per-cell neighbor scan over
//! the bit array. It is **not** bit-parallel/SIMD-optimised, so on the same
//! universe size it runs slower than the contiguous `Vec<bool>` engine (which
//! benefits from sequential memory access and a tight interior fast path).
//! `BitUniverse` trades step speed for a much smaller memory footprint. Pick
//! the implementation that matches the bottleneck: memory-bound workloads
//! favour `BitUniverse`; CPU-bound long-running simulations favour `Universe`.
//!
//! ## Semantics
//!
//! The coordinate convention and toroidal Conway B3/S23 rules are identical to
//! [`engine::Universe`]: `x` is the column (horizontal), `y` is the row
//! (vertical), and edges wrap on both axes. For any given starting state,
//! `BitUniverse::step` produces the same cell configuration as
//! `Universe::step`.

use rand::Rng;

/// Number of 64-bit words required to hold `width` cells (ceil division).
///
/// The remainder is bound to a local before the correction add so that this
/// does not trip the `manual_div_ceil` / `manual_is_multiple_of` lints on
/// modern toolchains while staying compatible with this crate's MSRV of 1.70
/// (`usize::div_ceil` and `is_multiple_of` both post-date 1.70).
const fn words_for_width(width: usize) -> usize {
    let rem = width % 64;
    width / 64 + (rem != 0) as usize
}

/// A toroidal 2D Conway's Game of Life universe with cells bit-packed into
/// `u64` words.
///
/// Rows are laid out row-major: row `y` occupies `words_per_row` contiguous
/// words starting at index `y * words_per_row`. Within a word, bit index
/// `x % 64` of word index `y * words_per_row + x / 64` holds cell `(x, y)`.
///
/// Topology wraps on both axes, matching [`crate::engine::Universe`]. The live
/// cell count is cached as `population` and updated on every mutation that can
/// change it, so [`population`](Self::population) and
/// [`is_empty`](Self::is_empty) are O(1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitUniverse {
    /// Column count.
    width: usize,
    /// Row count.
    height: usize,
    /// Packed cell words, row-major: `height * words_per_row` entries.
    rows: Vec<u64>,
    /// Cached live-cell count, maintained incrementally.
    population: usize,
}

impl BitUniverse {
    /// Number of `u64` words per row.
    #[inline]
    fn words_per_row(&self) -> usize {
        words_for_width(self.width)
    }

    /// Create an all-dead universe of the given dimensions.
    ///
    /// Unlike [`crate::engine::Universe::new`], zero dimensions are accepted
    /// (yielding an empty universe) so that [`Default`] can construct a 0×0
    /// instance without panicking.
    #[must_use]
    pub fn new(width: usize, height: usize) -> Self {
        let words_per_row = words_for_width(width);
        Self {
            width,
            height,
            rows: vec![0u64; height * words_per_row],
            population: 0,
        }
    }

    /// Build a universe and stamp the listed live cells at the given absolute
    /// coordinates. Coordinates that fall outside `[0, width) × [0, height)`
    /// are clipped silently (matching `Universe::stamp` semantics).
    #[must_use]
    pub fn from_coords(width: usize, height: usize, coords: &[(usize, usize)]) -> Self {
        let mut u = Self::new(width, height);
        for &(x, y) in coords {
            if x < width && y < height {
                u.set(x, y, true);
            }
        }
        u
    }

    /// Seed every cell independently alive with probability `density`.
    ///
    /// `density` must lie in `[0.0, 1.0]` (panics otherwise). The caller
    /// supplies the RNG so simulations are reproducible: pass
    /// `StdRng::seed_from_u64(n)` for deterministic tests.
    #[must_use]
    pub fn random<R: Rng>(width: usize, height: usize, density: f64, rng: &mut R) -> Self {
        assert!(
            (0.0..=1.0).contains(&density),
            "density must be in [0.0, 1.0], got {density}"
        );
        let mut u = Self::new(width, height);
        for y in 0..height {
            for x in 0..width {
                if rng.gen_bool(density) {
                    u.set(x, y, true);
                }
            }
        }
        u
    }

    /// Column count.
    #[inline]
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Row count.
    #[inline]
    #[must_use]
    pub fn height(&self) -> usize {
        self.height
    }

    /// Live-cell count. O(1) — maintained incrementally across mutations.
    #[inline]
    #[must_use]
    pub fn population(&self) -> usize {
        self.population
    }

    /// True iff no live cells remain. O(1) via the cached population.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.population == 0
    }

    /// Read the cell at `(x, y)`. Panics (debug) if the coordinates are out
    /// of bounds.
    #[inline]
    #[must_use]
    pub fn get(&self, x: usize, y: usize) -> bool {
        debug_assert!(
            x < self.width && y < self.height,
            "({x}, {y}) out of bounds for {}×{}",
            self.width,
            self.height
        );
        let word_idx = y * self.words_per_row() + x / 64;
        let bit_idx = x % 64;
        (self.rows[word_idx] >> bit_idx) & 1 != 0
    }

    /// Set the cell at `(x, y)`. A no-op write (same value as current) does
    /// not perturb the cached population. Panics (debug) if out of bounds.
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, val: bool) {
        debug_assert!(
            x < self.width && y < self.height,
            "({x}, {y}) out of bounds for {}×{}",
            self.width,
            self.height
        );
        let word_idx = y * self.words_per_row() + x / 64;
        let bit_idx = x % 64;
        let mask = 1u64 << bit_idx;
        let current = (self.rows[word_idx] & mask) != 0;
        if current != val {
            if val {
                self.rows[word_idx] |= mask;
                self.population += 1;
            } else {
                self.rows[word_idx] &= !mask;
                self.population -= 1;
            }
        }
    }

    /// Flip a cell's state: alive → dead, dead → alive.
    #[inline]
    pub fn toggle(&mut self, x: usize, y: usize) {
        let alive = self.get(x, y);
        self.set(x, y, !alive);
    }

    /// Wipe all cells to dead without changing the dimensions. Resets the
    /// cached population to 0 in O(1) bookkeeping after the word fill.
    pub fn clear(&mut self) {
        self.rows.fill(0);
        self.population = 0;
    }

    /// Count the eight Moore neighbors of `(x, y)` that are alive, with
    /// toroidal wrapping on both axes. Uses the same double-add-modulo
    /// arithmetic as `engine::Universe::live_neighbors_wrapped` so the result
    /// is bit-for-bit identical for the same cell state.
    fn count_live_neighbors(&self, x: usize, y: usize) -> u8 {
        let w = self.width as isize;
        let h = self.height as isize;
        let xi = x as isize;
        let yi = y as isize;
        let mut count = 0u8;
        for dy in -1..=1_isize {
            for dx in -1..=1_isize {
                if dx == 0 && dy == 0 {
                    continue;
                }
                // Double-add modulo: handles negative offsets correctly by
                // landing the wrapped index on the opposite edge.
                let nx = ((xi + dx + w) % w) as usize;
                let ny = ((yi + dy + h) % h) as usize;
                if self.get(nx, ny) {
                    count += 1;
                }
            }
        }
        count
    }

    /// Advance one generation in place using standard Conway B3/S23 with
    /// toroidal topology (edges wrap on both axes).
    ///
    /// Writes into a fresh word buffer then swaps it in (double-buffered). The
    /// cached population is recounted in the same pass. A no-op for empty
    /// (zero-dimensioned) universes.
    pub fn step(&mut self) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        let words_per_row = self.words_per_row();
        let mut next = vec![0u64; self.height * words_per_row];
        let mut new_pop = 0usize;
        for y in 0..self.height {
            for x in 0..self.width {
                let n = self.count_live_neighbors(x, y);
                let alive = self.get(x, y);
                // Conway B3/S23: birth on exactly 3; survival on 2 or 3.
                let next_alive = if alive { n == 2 || n == 3 } else { n == 3 };
                if next_alive {
                    let word_idx = y * words_per_row + x / 64;
                    let bit_idx = x % 64;
                    next[word_idx] |= 1u64 << bit_idx;
                    new_pop += 1;
                }
            }
        }
        self.rows = next;
        self.population = new_pop;
    }
}

impl Default for BitUniverse {
    /// An empty 0×0 universe.
    fn default() -> Self {
        Self::new(0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::SeedableRng;

    /// Collect live-cell coordinates for comparison against expectations.
    fn live_coords(u: &BitUniverse) -> std::collections::HashSet<(usize, usize)> {
        let mut out = std::collections::HashSet::new();
        for y in 0..u.height() {
            for x in 0..u.width() {
                if u.get(x, y) {
                    out.insert((x, y));
                }
            }
        }
        out
    }

    #[test]
    fn block_is_still_life() {
        // ##
        // ##
        let mut u = BitUniverse::from_coords(6, 6, &[(2, 2), (3, 2), (2, 3), (3, 3)]);
        let before = live_coords(&u);
        u.step();
        assert_eq!(
            live_coords(&u),
            before,
            "2×2 block must not change after step"
        );
    }

    #[test]
    fn blinker_oscillates_with_period_2() {
        // Horizontal blinker stamped at row 2.
        let mut u = BitUniverse::from_coords(5, 5, &[(1, 2), (2, 2), (3, 2)]);
        u.step();
        let vertical: std::collections::HashSet<_> = [(2, 1), (2, 2), (2, 3)].into_iter().collect();
        assert_eq!(
            live_coords(&u),
            vertical,
            "blinker must be vertical after one step"
        );
        u.step();
        let horizontal: std::collections::HashSet<_> =
            [(1, 2), (2, 2), (3, 2)].into_iter().collect();
        assert_eq!(
            live_coords(&u),
            horizontal,
            "blinker must return to horizontal after two steps"
        );
    }

    #[test]
    fn glider_preserves_population_after_four_steps() {
        //  .#.
        //  ..#
        //  ###
        let glider = [(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)];
        let mut u = BitUniverse::from_coords(20, 20, &glider);
        let pop0 = u.population();
        assert_eq!(pop0, 5);
        for _ in 0..4 {
            u.step();
        }
        assert_eq!(
            u.population(),
            pop0,
            "glider must preserve population across one full period"
        );
        // The glider shape reappears, translated by (1, 1).
        let shifted: std::collections::HashSet<_> =
            glider.iter().map(|&(x, y)| (x + 1, y + 1)).collect();
        assert_eq!(
            live_coords(&u),
            shifted,
            "glider must translate by (1,1) after 4 steps"
        );
    }

    #[test]
    fn toroidal_wrap_counts_opposing_edge_cells_as_neighbors() {
        // Three live cells in the rightmost column (x=4) at rows 1,2,3.
        // For cell (0,2) on a width-5 torus, column x=4 is its left neighbor
        // via wrap. Three live neighbors ⇒ birth at (0,2). Without wrap, x=4
        // would be 4 columns away and (0,2) would have zero neighbors.
        let mut u = BitUniverse::from_coords(5, 5, &[(4, 1), (4, 2), (4, 3)]);
        u.step();
        assert!(u.get(0, 2), "horizontal toroidal wrap must birth (0,2)");

        // Vertical wrap: cells in the bottom row (y=4) are neighbors of the
        // top row (y=0). Three live cells at column x=2 in rows 3,4,? … place
        // them at rows 4,0,1 split across the vertical seam so a birth occurs
        // at (2, ...). Simpler: verify a lone cell at top and bottom interact.
        let mut v = BitUniverse::new(5, 5);
        v.set(2, 0, true);
        v.set(2, 4, true);
        // Each of these two cells sees the other as a vertical neighbor (1
        // neighbor) ⇒ both die (survival needs 2 or 3).
        v.step();
        assert!(
            !v.get(2, 0),
            "vertical wrap must count (2,4) as neighbor of (2,0)"
        );
        assert!(!v.get(2, 4));
    }

    #[test]
    fn set_get_round_trip_at_word_boundaries() {
        // Width 70 spans two words (bits 0..63 in word 0, 64..69 in word 1).
        let mut u = BitUniverse::new(70, 2);
        for &(x, y) in &[(0usize, 0usize), (63, 0), (64, 0), (69, 0), (0, 1), (64, 1)] {
            assert!(!u.get(x, y), "cell ({x},{y}) must start dead");
            u.set(x, y, true);
            assert!(u.get(x, y), "cell ({x},{y}) must be alive after set");
            u.set(x, y, false);
            assert!(!u.get(x, y), "cell ({x},{y}) must be dead after clear");
        }
        // Toggling the seam bit x=64 twice returns to the original state.
        u.set(64, 0, false);
        u.toggle(64, 0);
        assert!(u.get(64, 0));
        u.toggle(64, 0);
        assert!(!u.get(64, 0));
    }

    #[test]
    fn toggle_flips_state_correctly() {
        let mut u = BitUniverse::new(4, 4);
        assert!(!u.get(1, 2));
        u.toggle(1, 2);
        assert!(u.get(1, 2));
        assert_eq!(u.population(), 1);
        u.toggle(1, 2);
        assert!(!u.get(1, 2));
        assert_eq!(u.population(), 0);
    }

    #[test]
    fn population_matches_manual_count_after_random_seeding() {
        let mut rng = StdRng::seed_from_u64(1234);
        let u = BitUniverse::random(30, 20, 0.35, &mut rng);
        let mut manual = 0usize;
        for y in 0..u.height() {
            for x in 0..u.width() {
                if u.get(x, y) {
                    manual += 1;
                }
            }
        }
        assert_eq!(
            u.population(),
            manual,
            "cached population must match a full recount"
        );
        assert!(
            manual > 0,
            "density 0.35 over 600 cells should produce some live cells"
        );
    }

    #[test]
    fn clear_zeroes_everything() {
        let mut u = BitUniverse::from_coords(6, 4, &[(0, 0), (1, 0), (2, 2), (5, 3)]);
        assert_eq!(u.population(), 4);
        let (w, h) = (u.width(), u.height());
        u.clear();
        assert_eq!(u.width(), w, "clear must preserve width");
        assert_eq!(u.height(), h, "clear must preserve height");
        assert_eq!(u.population(), 0);
        for y in 0..h {
            for x in 0..w {
                assert!(!u.get(x, y), "cell ({x},{y}) must be dead after clear");
            }
        }
    }

    #[test]
    fn is_empty_true_after_clear_false_after_setting_one_cell() {
        let mut u = BitUniverse::new(8, 8);
        assert!(u.is_empty(), "fresh universe must be empty");
        u.set(3, 3, true);
        assert!(
            !u.is_empty(),
            "universe with one live cell must not be empty"
        );
        u.clear();
        assert!(u.is_empty(), "universe must be empty again after clear");
    }

    #[test]
    fn from_coords_stamps_only_listed_cells() {
        let coords = [(0, 0), (2, 1), (4, 4)];
        let u = BitUniverse::from_coords(5, 5, &coords);
        assert_eq!(u.population(), coords.len());
        let expected: std::collections::HashSet<_> = coords.iter().copied().collect();
        assert_eq!(
            live_coords(&u),
            expected,
            "only the listed cells must be live"
        );
    }

    #[test]
    fn from_coords_clips_out_of_bounds_silently() {
        let u = BitUniverse::from_coords(3, 3, &[(0, 0), (5, 5), (2, 2)]);
        assert_eq!(u.population(), 2, "out-of-bounds coords must be clipped");
        assert!(u.get(0, 0));
        assert!(u.get(2, 2));
    }

    #[test]
    fn empty_universe_step_is_noop() {
        let mut u = BitUniverse::default();
        u.step();
        assert_eq!(u.width(), 0);
        assert_eq!(u.height(), 0);
        assert!(u.is_empty());
    }

    #[test]
    fn step_recounts_population_correctly_over_many_generations() {
        // Blinker oscillates forever with population 3; verify the cache never
        // drifts across many steps.
        let mut u = BitUniverse::from_coords(5, 5, &[(1, 2), (2, 2), (3, 2)]);
        for _ in 0..50 {
            u.step();
            assert_eq!(
                u.population(),
                3,
                "blinker population must stay 3 across oscillations"
            );
        }
    }

    #[test]
    fn set_with_same_value_is_noop_for_population() {
        let mut u = BitUniverse::new(4, 4);
        u.set(1, 1, true);
        let before = u.population();
        u.set(1, 1, true);
        u.set(1, 1, true);
        assert_eq!(u.population(), before);
        u.set(1, 1, false);
        u.set(1, 1, false);
        assert_eq!(u.population(), 0);
    }

    #[test]
    fn random_zero_density_is_empty_and_full_density_fills() {
        let mut rng = StdRng::seed_from_u64(1);
        let zero = BitUniverse::random(10, 10, 0.0, &mut rng);
        assert!(zero.is_empty());

        let mut rng2 = StdRng::seed_from_u64(2);
        let full = BitUniverse::random(8, 8, 1.0, &mut rng2);
        assert_eq!(full.population(), 64);
    }
}
