//! Pure-logic Conway's Game of Life rules engine.
//!
//! No I/O, no randomness, no global state. Rendering, animation, and CLI
//! layers are thin shells over this core, which makes the rules trivially
//! testable and portable to other front-ends.

use std::fmt;

use rand::Rng;

/// A cellular automaton rule in Bxx/Sxx notation: which neighbor counts cause
/// birth (dead → alive) and which cause survival (alive → alive). Index 0-8
/// corresponds to the neighbor count; `true` means the transition happens.
///
/// Standard Conway Life is B3/S23: a dead cell with exactly 3 live neighbors
/// is born, a live cell with 2 or 3 live neighbors survives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rule {
    pub birth: [bool; 9],
    pub survival: [bool; 9],
}

impl Rule {
    /// Standard Conway Life: B3/S23. Uses direct array construction
    /// (not `parse`) so callers can invoke it in hot loops without
    /// paying the string-parsing cost on every call.
    pub const fn conway() -> Self {
        Self {
            birth: [false, false, false, true, false, false, false, false, false],
            survival: [false, false, true, true, false, false, false, false, false],
        }
    }

    /// HighLife: B36/S23. Known for its replicator patterns.
    pub fn highlife() -> Self {
        Self::parse("B36/S23").unwrap()
    }

    /// Seeds: B2/S. Every cell dies each generation; only births from
    /// exactly 2 neighbors. Produces chaotic, expanding patterns.
    pub fn seeds() -> Self {
        Self::parse("B2/S").unwrap()
    }

    /// Day & Night: B3678/S34678. Symmetric under on/off inversion.
    pub fn day_and_night() -> Self {
        Self::parse("B3678/S34678").unwrap()
    }

    /// Maze: B3/S12345. Generates maze-like wall structures.
    pub fn maze() -> Self {
        Self::parse("B3/S12345").unwrap()
    }

    /// Replicator: B1357/S1357. Every pattern self-replicates.
    pub fn replicator() -> Self {
        Self::parse("B1357/S1357").unwrap()
    }

    /// Parse a Bxx/Sxx rule string (case-insensitive). `B` lists the neighbor
    /// counts that cause birth, `S` lists those that cause survival.
    /// Digits are 0-8. Example: `"B36/S23"` is HighLife.
    pub fn parse(s: &str) -> Result<Self, String> {
        let lower = s.to_ascii_lowercase();
        let parts: Vec<&str> = lower.split('/').collect();
        if parts.len() != 2 {
            return Err(format!("rule must have format Bxx/Sxx, got {s:?}"));
        }
        let (b_part, s_part) = if parts[0].starts_with('b') && parts[1].starts_with('s') {
            (parts[0], parts[1])
        } else if parts[0].starts_with('s') && parts[1].starts_with('b') {
            (parts[1], parts[0])
        } else {
            return Err(format!("rule must start with B and S sections, got {s:?}"));
        };
        let mut birth = [false; 9];
        let mut survival = [false; 9];
        for c in b_part[1..].chars() {
            let n = c
                .to_digit(10)
                .ok_or_else(|| format!("invalid digit in B section: {c}"))?
                as usize;
            if n > 8 {
                return Err(format!("neighbor count {n} out of range 0-8"));
            }
            birth[n] = true;
        }
        for c in s_part[1..].chars() {
            let n = c
                .to_digit(10)
                .ok_or_else(|| format!("invalid digit in S section: {c}"))?
                as usize;
            if n > 8 {
                return Err(format!("neighbor count {n} out of range 0-8"));
            }
            survival[n] = true;
        }
        Ok(Self { birth, survival })
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("B")?;
        for (i, &v) in self.birth.iter().enumerate() {
            if v {
                write!(f, "{i}")?;
            }
        }
        f.write_str("/S")?;
        for (i, &v) in self.survival.iter().enumerate() {
            if v {
                write!(f, "{i}")?;
            }
        }
        Ok(())
    }
}

impl Default for Rule {
    fn default() -> Self {
        Self::conway()
    }
}

/// A toroidal 2D universe of boolean cells stored row-major.
///
/// Topology wraps on both axes: a glider that exits the right edge re-enters
/// on the left. Without wrap, edge cells would silently lose neighbors and
/// long-running patterns would decay even when they shouldn't.
///
/// Internally the universe keeps a reusable back-buffer so that `step()`
/// avoids per-generation allocation, plus a cached live-cell count so that
/// `population()` and `is_empty()` are O(1). The back-buffer is scratch
/// space and is excluded from `PartialEq`/`Debug` so that equality reflects
/// only the visible cell state.
pub struct Universe {
    width: usize,
    height: usize,
    cells: Vec<bool>,
    // Reused allocation for double-buffered step(); always same length as `cells`.
    back_buffer: Vec<bool>,
    // Cached live-cell count; updated by every mutation that can change it.
    population: usize,
    // How many times `step()` has advanced the universe. Cleared by `clear()`,
    // unaffected by `stamp`/`set`. Excluded from PartialEq/Debug/hash_value
    // (it's metadata, not observable cell state), matching the back-buffer.
    generation: u64,
}

impl Universe {
    /// Create an empty universe. Panics on zero-sized dimensions.
    pub fn new(width: usize, height: usize) -> Self {
        assert!(
            width > 0 && height > 0,
            "universe must have positive dimensions, got width={width} height={height}"
        );
        let size = width * height;
        Self {
            width,
            height,
            cells: vec![false; size],
            back_buffer: vec![false; size],
            population: 0,
            generation: 0,
        }
    }

    /// Build from an explicit cell vector. Length must equal `width * height`.
    pub fn from_cells(width: usize, height: usize, cells: Vec<bool>) -> Self {
        assert!(width > 0 && height > 0);
        assert_eq!(cells.len(), width * height);
        let population = cells.iter().filter(|c| **c).count();
        let back_buffer = vec![false; cells.len()];
        Self {
            width,
            height,
            cells,
            back_buffer,
            population,
            generation: 0,
        }
    }

    /// Build from a Golly/LifeWiki RLE document. The pattern's coordinates
    /// are stamped at the top-left corner `(0, 0)` of a fresh universe;
    /// out-of-bounds cells are clipped silently (same as `stamp`).
    ///
    /// Engine depends on the pure `rle` parser only; no I/O is performed.
    pub fn from_rle(
        width: usize,
        height: usize,
        rle_text: &str,
    ) -> Result<Self, crate::rle::RleError> {
        let coords = crate::rle::parse(rle_text)?;
        let mut u = Universe::new(width, height);
        u.stamp(&coords, 0, 0);
        Ok(u)
    }

    /// Build a universe sized exactly to fit an RLE pattern, plus `margin`
    /// dead cells of padding on every side. The padding matters because the
    /// topology is toroidal: with `margin = 0` the pattern's live cells
    /// immediately wrap around and self-interact, which usually isn't what
    /// you want when loading a pattern to watch it evolve naturally.
    ///
    /// Empty patterns produce a `(2*margin + 1)²` universe so the result is
    /// always usable (Universe forbids zero dimensions).
    pub fn from_rle_with_margin(
        rle_text: &str,
        margin: usize,
    ) -> Result<Self, crate::rle::RleError> {
        let coords = crate::rle::parse(rle_text)?;
        let (width, height) = if coords.is_empty() {
            (2 * margin + 1, 2 * margin + 1)
        } else {
            let max_x = coords.iter().map(|&(x, _)| x).max().unwrap();
            let max_y = coords.iter().map(|&(_, y)| y).max().unwrap();
            (max_x + 1 + 2 * margin, max_y + 1 + 2 * margin)
        };
        let mut u = Universe::new(width, height);
        u.stamp(&coords, margin, margin);
        Ok(u)
    }

    /// Serialize the live cells to a Golly/LifeWiki RLE document. Cells are
    /// translated to the origin first so the output is compact (a glider at
    /// (5, 5) is saved as a 3×3 grid, not an 8×8 grid of mostly emptiness).
    /// Symmetric with [`from_rle`](Self::from_rle); round-tripping a pattern
    /// through `to_rle` then `from_rle` reproduces the shape at (0, 0).
    pub fn to_rle(&self) -> String {
        let mut coords = self.live_coords();
        if let Some((min_x, min_y, _, _)) = self.bounding_box() {
            for c in &mut coords {
                c.0 -= min_x;
                c.1 -= min_y;
            }
        }
        crate::rle::write(&coords)
    }

    /// Seed every cell independently alive with probability `density`.
    ///
    /// `density` must be in `[0.0, 1.0]`. The caller supplies the RNG so that
    /// simulations are reproducible: pass a `StdRng::seed_from_u64(n)` for
    /// deterministic tests, or `rand::thread_rng()` for one-shot runs.
    pub fn random<R: Rng>(width: usize, height: usize, density: f64, rng: &mut R) -> Self {
        assert!(width > 0 && height > 0);
        assert!(
            (0.0..=1.0).contains(&density),
            "density must be in [0.0, 1.0], got {density}"
        );
        let size = width * height;
        let mut cells = Vec::with_capacity(size);
        let mut population = 0usize;
        for _ in 0..size {
            let alive = rng.gen_bool(density);
            if alive {
                population += 1;
            }
            cells.push(alive);
        }
        Self {
            width,
            height,
            cells,
            back_buffer: vec![false; size],
            population,
            generation: 0,
        }
    }

    #[inline]
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    #[inline]
    #[must_use]
    pub fn height(&self) -> usize {
        self.height
    }

    #[inline]
    pub fn cells(&self) -> &[bool] {
        &self.cells
    }

    /// Live cell count. O(1) — maintained incrementally across mutations.
    #[inline]
    #[must_use]
    pub fn population(&self) -> usize {
        self.population
    }

    /// Dead cell count. O(1) — complement of `population()`.
    #[inline]
    pub fn count_dead(&self) -> usize {
        self.total_cells() - self.population
    }

    /// Number of times `step()` has been called since construction or the
    /// last `clear()`. Saturates at `u64::MAX` rather than overflowing.
    /// Unaffected by `stamp`/`set`/`from_rle` (those modify cells without
    /// advancing time). Excluded from `PartialEq`/`hash_value`.
    #[inline]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Total number of cells (width × height). O(1).
    #[inline]
    pub fn total_cells(&self) -> usize {
        self.width * self.height
    }

    /// Fraction of cells that are alive, in `[0.0, 1.0]`. O(1) via the cached
    /// population. Useful for monitoring how "full" the universe is over time
    /// without a separate `population() as f64 / (width * height) as f64`
    /// computation at every call site.
    #[must_use]
    pub fn density(&self) -> f64 {
        let total = self.total_cells() as u64;
        self.population as f64 / total.max(1) as f64
    }

    /// Count the eight Moore neighbors of `(x, y)` that are alive, with
    /// toroidal wrapping at the edges. Public mirror of the private
    /// `live_neighbors` used internally by `step()`. Useful for custom rule
    /// implementations, analysis tools, and debugging.
    #[inline]
    pub fn count_live_neighbors(&self, x: usize, y: usize) -> u8 {
        debug_assert!(x < self.width && y < self.height);
        self.live_neighbors(x, y)
    }

    /// Compact one-line summary of the universe state: generation,
    /// population, density, bounding box, and hash. Useful for logging,
    /// monitoring long-running simulations, and CI snapshot comparison.
    ///
    /// Format: `gen=42 pop=156 density=0.156 bbox=8x6@(2,1) hash=a1b2c3d4`
    pub fn snapshot(&self) -> String {
        let bb = self
            .bounding_box()
            .map(|(x, y, w, h)| format!("{w}x{h}@({x},{y})"))
            .unwrap_or_else(|| "none".to_string());
        format!(
            "gen={} pop={} density={:.3} bbox={} hash={:016x}",
            self.generation(),
            self.population(),
            self.density(),
            bb,
            self.hash_value()
        )
    }

    /// Render the universe as ASCII art using the given glyphs. Convenience
    /// method delegating to `render::render_to_string` so callers don't need
    /// to import the render module separately.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn render(&self, alive: char, dead: char) -> String {
        crate::render::render_to_string(self, alive, dead)
    }

    /// Extract a rectangular sub-region as a new `Universe`. The region is
    /// anchored at `(x, y)` with dimensions `w × h`. Cells that fall outside
    /// the source universe are clipped silently (same semantics as `stamp`).
    /// If the anchor is completely outside the source, or `w`/`h` are zero,
    /// the result is a minimum 1×1 empty universe.
    ///
    /// The returned universe starts at generation 0 with a fresh back-buffer.
    pub fn copy_region(&self, x: usize, y: usize, w: usize, h: usize) -> Universe {
        if x >= self.width || y >= self.height || w == 0 || h == 0 {
            return Universe::new(1, 1);
        }
        let avail_w = self.width - x;
        let avail_h = self.height - y;
        let clipped_w = w.min(avail_w);
        let clipped_h = h.min(avail_h);

        let mut result = Universe::new(clipped_w, clipped_h);
        for dy in 0..clipped_h {
            for dx in 0..clipped_w {
                if self.cells[(y + dy) * self.width + (x + dx)] {
                    result.set(dx, dy, true);
                }
            }
        }
        result
    }

    /// Stamp all live cells from `other` into `self` at anchor `(x, y)`.
    /// Cells that fall outside `self` are clipped silently. Only alive cells
    /// are written — dead cells in `other` do NOT erase live cells in `self`.
    /// Complement of [`copy_region`](Self::copy_region).
    pub fn paste_from(&mut self, other: &Universe, x: usize, y: usize) {
        for dy in 0..other.height {
            for dx in 0..other.width {
                if other.cells[dy * other.width + dx] {
                    let px = x.saturating_add(dx);
                    let py = y.saturating_add(dy);
                    if px < self.width && py < self.height {
                        self.set(px, py, true);
                    }
                }
            }
        }
    }

    /// Iterator over every cell as `(x, y, is_alive)`, row-major.
    ///
    /// Equivalent to nesting `for y in 0..height { for x in 0..width { ... } }`
    /// but usable with `for` and adapter chains. Zero allocation.
    pub fn cells_iter(&self) -> impl Iterator<Item = (usize, usize, bool)> + '_ {
        (0..self.height).flat_map(move |y| {
            let w = self.width;
            (0..w).map(move |x| (x, y, self.cells[y * w + x]))
        })
    }

    /// Collect the coordinates of every live cell into a `Vec`. Convenient
    /// for snapshotting state, computing bounding boxes, or feeding `stamp`
    /// to copy a region into another universe. Returns an empty vec when
    /// the universe is empty.
    pub fn live_coords(&self) -> Vec<(usize, usize)> {
        self.cells_iter()
            .filter_map(|(x, y, alive)| alive.then_some((x, y)))
            .collect()
    }

    /// Tight bounding box of the live cells, returned as
    /// `(min_x, min_y, width, height)`. `None` when the universe is empty.
    /// Width and height are inclusive counts (a single live cell at (5, 3)
    /// yields `(5, 3, 1, 1)`).
    pub fn bounding_box(&self) -> Option<(usize, usize, usize, usize)> {
        let mut min_x = self.width;
        let mut max_x = 0;
        let mut min_y = self.height;
        let mut max_y = 0;
        let mut any = false;
        for (x, y, alive) in self.cells_iter() {
            if alive {
                any = true;
                if x < min_x {
                    min_x = x;
                }
                if x > max_x {
                    max_x = x;
                }
                if y < min_y {
                    min_y = y;
                }
                if y > max_y {
                    max_y = y;
                }
            }
        }
        if !any {
            return None;
        }
        Some((min_x, min_y, max_x - min_x + 1, max_y - min_y + 1))
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        debug_assert!(x < self.width && y < self.height);
        self.cells[y * self.width + x]
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, alive: bool) {
        debug_assert!(x < self.width && y < self.height);
        let idx = y * self.width + x;
        // No-op writes must not perturb the cached population.
        if self.cells[idx] != alive {
            self.cells[idx] = alive;
            if alive {
                self.population += 1;
            } else {
                self.population -= 1;
            }
        }
    }

    /// Flip a cell's state: alive → dead, dead → alive. More ergonomic than
    /// `set(x, y, !get(x, y))` for interactive editors and mouse-click toggles.
    #[inline]
    pub fn toggle(&mut self, x: usize, y: usize) {
        let alive = self.get(x, y);
        self.set(x, y, !alive);
    }

    /// Count the eight Moore neighbors with toroidal wrap.
    ///
    /// Interior cells (not on any edge) take a fast path that uses direct
    /// unsigned indexing — no modulus, no isize casts, no nested loop.
    /// Boundary cells fall through to the toroidal-wrap path that double-adds
    /// the dimension before modulo to handle the wrap correctly.
    #[inline]
    fn live_neighbors(&self, x: usize, y: usize) -> u8 {
        let w = self.width;
        let h = self.height;

        // Fast path: interior cells avoid all wrapping arithmetic. The bounds
        // check (x > 0 && y > 0 && x+1 < w && y+1 < h) guarantees every
        // neighbor index is in-bounds without underflow/overflow.
        if x > 0 && y > 0 && x + 1 < w && y + 1 < h {
            let i = y * w + x;
            let c = self.cells.as_slice();
            c[i - w - 1] as u8
                + c[i - w] as u8
                + c[i - w + 1] as u8
                + c[i - 1] as u8
                + c[i + 1] as u8
                + c[i + w - 1] as u8
                + c[i + w] as u8
                + c[i + w + 1] as u8
        } else {
            self.live_neighbors_wrapped(x, y, w, h)
        }
    }

    /// Slow path for boundary cells: compute all eight neighbors with toroidal
    /// wrapping. Uses isize double-add-modulo so negative offsets land on the
    /// opposite edge instead of underflowing.
    #[inline(never)]
    fn live_neighbors_wrapped(&self, x: usize, y: usize, w: usize, h: usize) -> u8 {
        let mut count = 0u8;
        let w = w as isize;
        let h = h as isize;
        let xi = x as isize;
        let yi = y as isize;
        for dy in -1..=1isize {
            for dx in -1..=1isize {
                if dx == 0 && dy == 0 {
                    continue;
                }
                // Double-add modulo: handles negative correctly without branching.
                let nx = ((xi + dx + w) % w) as usize;
                let ny = ((yi + dy + h) % h) as usize;
                if self.cells[ny * self.width + nx] {
                    count += 1;
                }
            }
        }
        count
    }

    /// Advance one generation in place using standard Conway B3/S23.
    /// Delegates to `step_with_rule(&Rule::conway())` — single source of
    /// truth for the stepping algorithm.
    #[inline]
    pub fn step(&mut self) {
        self.step_with_rule(&Rule::conway());
    }

    /// Advance one generation in place using a custom rule.
    ///
    /// Same as `step()` but uses the provided `Rule` instead of the hardcoded
    /// B3/S23. Useful for exploring Life variants like HighLife (B36/S23) or
    /// Day & Night (B3678/S34678).
    pub fn step_with_rule(&mut self, rule: &Rule) {
        self.back_buffer.fill(false);
        let mut new_pop = 0usize;
        for y in 0..self.height {
            let row = y * self.width;
            for x in 0..self.width {
                let n = self.live_neighbors(x, y) as usize;
                let idx = row + x;
                let alive = self.cells[idx];
                let next = if alive {
                    rule.survival[n]
                } else {
                    rule.birth[n]
                };
                // back_buffer was zeroed by fill(false); only write true cells.
                if next {
                    self.back_buffer[idx] = true;
                    new_pop += 1;
                }
            }
        }
        std::mem::swap(&mut self.cells, &mut self.back_buffer);
        self.population = new_pop;
        self.generation = self.generation.saturating_add(1);
    }

    /// Advance `n` generations in place. Equivalent to calling `step()`
    /// `n` times but more readable at call sites like `u.step_n(15)` for
    /// asserting an oscillator's period. `step_n(0)` is a no-op.
    pub fn step_n(&mut self, n: u32) {
        for _ in 0..n {
            self.step();
        }
    }

    /// Step until a previously-seen cell configuration recurs, or
    /// `max_generations` is reached — whichever comes first.
    ///
    /// Uses `hash_value()` to detect revisited states, so it catches still
    /// lifes (period 1), blinkers (period 2), pulsars (period 3), and any
    /// higher-period oscillator or spaceship track on a toroidal grid.
    ///
    /// Returns `Some(gen)` where `gen` is the generation at which the cycle
    /// closed (the FIRST repeat), or `None` if `max_generations` was reached
    /// without a repeat. The universe is left at the repeated state.
    ///
    /// Memory cost is one `u64` hash per unique generation seen, bounded by
    /// `max_generations`. For long-running methuselahs that never cycle
    /// within the budget, prefer `step_n` instead.
    pub fn step_until_cycle(&mut self, max_generations: u64) -> Option<u64> {
        let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::new();
        seen.insert(self.hash_value());
        while self.generation < max_generations {
            self.step();
            let h = self.hash_value();
            if !seen.insert(h) {
                return Some(self.generation);
            }
        }
        None
    }

    /// Stamp a pattern given as relative coordinates from an anchor.
    /// Cells falling outside the universe are clipped silently.
    pub fn stamp(&mut self, pattern: &[(usize, usize)], anchor_x: usize, anchor_y: usize) {
        for &(dx, dy) in pattern {
            // saturating add avoids overflow panic if anchor is near usize::MAX.
            let x = anchor_x.saturating_add(dx);
            let y = anchor_y.saturating_add(dy);
            if x < self.width && y < self.height {
                self.set(x, y, true);
            }
        }
    }

    /// Build a universe sized to fit an ASCII-art pattern exactly. `O`/`#`
    /// are live, any other char is dead. Result dimensions are
    /// `(max_line_width, line_count)`, so the art fills the universe edge
    /// to edge (toroidal wrap will affect evolution immediately).
    pub fn from_art(art: &str) -> Self {
        let max_w = art.lines().map(str::len).max().unwrap_or(1).max(1);
        let h = art.lines().count().max(1);
        let mut u = Universe::new(max_w, h);
        u.stamp_art(art, 0, 0);
        u
    }

    /// Like `from_art` but adds `padding` dead cells on every side. The
    /// padding prevents toroidal wrap from immediately interfering with the
    /// pattern — useful when the art is meant to evolve naturally.
    pub fn from_art_padded(art: &str, padding: usize) -> Self {
        let art_w = art.lines().map(str::len).max().unwrap_or(1).max(1);
        let art_h = art.lines().count().max(1);
        let w = art_w + 2 * padding;
        let h = art_h + 2 * padding;
        let mut u = Universe::new(w, h);
        u.stamp_art(art, padding, padding);
        u
    }

    /// Stamp ASCII art directly: `O`/`#` are live, any other char is dead.
    /// Same glyph convention as the built-in `Pattern` catalog. Lets callers
    /// define patterns inline without registering a `Pattern` struct.
    pub fn stamp_art(&mut self, art: &str, anchor_x: usize, anchor_y: usize) {
        let coords = crate::pattern::parse_art(art);
        self.stamp(&coords, anchor_x, anchor_y);
    }

    /// True iff no live cells remain. O(1) via the cached population.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.population == 0
    }

    /// Wipe all cells without changing the universe dimensions. Reuses the
    /// existing cell and back-buffer allocations, so it's cheaper than
    /// `*u = Universe::new(u.width(), u.height())` and lets the cached
    /// population drop to 0 in O(1) bookkeeping after the fill.
    pub fn clear(&mut self) {
        self.cells.fill(false);
        self.back_buffer.fill(false);
        self.population = 0;
        self.generation = 0;
    }

    /// Change the universe dimensions at runtime. Cells that fall outside
    /// the new bounds are clipped silently. New cells (when growing) start
    /// dead. Re-allocates the cell and back-buffer vectors to match the new
    /// dimensions and recounts the population.
    pub fn resize(&mut self, new_width: usize, new_height: usize) {
        assert!(
            new_width > 0 && new_height > 0,
            "universe must have positive dimensions, got {new_width}×{new_height}"
        );
        if new_width == self.width && new_height == self.height {
            return;
        }
        let mut new_cells = vec![false; new_width * new_height];
        let copy_w = self.width.min(new_width);
        let copy_h = self.height.min(new_height);
        for y in 0..copy_h {
            let src_start = y * self.width;
            let dst_start = y * new_width;
            new_cells[dst_start..dst_start + copy_w]
                .copy_from_slice(&self.cells[src_start..src_start + copy_w]);
        }
        self.population = new_cells.iter().filter(|c| **c).count();
        self.width = new_width;
        self.height = new_height;
        self.cells = new_cells;
        self.back_buffer = vec![false; new_width * new_height];
    }

    /// Best-effort 64-bit fingerprint of the observable universe state.
    ///
    /// Combines width, height, and the cell bytes via the default hasher so
    /// callers can cheaply detect "same observable state" without comparing
    /// whole cell vectors. Two universes that compare `==` always produce the
    /// same `hash_value`; the converse is probabilistic (collisions are
    /// possible but astronomically unlikely). Excludes the back-buffer
    /// scratch space, matching `PartialEq`.
    #[must_use]
    pub fn hash_value(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.width.hash(&mut h);
        self.height.hash(&mut h);
        self.cells.hash(&mut h);
        h.finish()
    }
}

impl Clone for Universe {
    fn clone(&self) -> Self {
        Self {
            width: self.width,
            height: self.height,
            cells: self.cells.clone(),
            // No need to copy stale scratch state; a fresh empty buffer is fine.
            back_buffer: vec![false; self.cells.len()],
            population: self.population,
            generation: self.generation,
        }
    }
}

impl PartialEq for Universe {
    fn eq(&self, other: &Self) -> bool {
        // back_buffer and generation are metadata, not observable cell state.
        self.width == other.width && self.height == other.height && self.cells == other.cells
    }
}

impl Eq for Universe {}

impl Default for Universe {
    fn default() -> Self {
        Self::new(1, 1)
    }
}

impl fmt::Display for Universe {
    /// Render as ASCII art using the default glyphs: `█` for live, space
    /// for dead. Lets callers do `println!("{u}")` for a quick visual dump
    /// without importing the render module or choosing glyphs.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for y in 0..self.height {
            let row_start = y * self.width;
            let row = &self.cells[row_start..row_start + self.width];
            for &cell in row {
                f.write_str(if cell { "█" } else { " " })?;
            }
            f.write_str("\n")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Universe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Universe")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("population", &self.population)
            .field("generation", &self.generation)
            .field("cells", &self.cells)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live_coords(u: &Universe) -> std::collections::HashSet<(usize, usize)> {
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
    fn new_universe_is_empty() {
        let u = Universe::new(5, 5);
        assert_eq!(u.population(), 0);
        assert!(u.is_empty());
    }

    #[test]
    fn empty_stays_empty_after_step() {
        let mut u = Universe::new(10, 10);
        u.step();
        assert!(u.is_empty());
    }

    #[test]
    fn single_cell_dies_of_loneliness() {
        let mut u = Universe::new(5, 5);
        u.set(2, 2, true);
        u.step();
        assert_eq!(u.population(), 0);
    }

    #[test]
    fn block_is_still_life() {
        // ##
        // ##
        let mut u = Universe::new(6, 6);
        u.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 2, 2);
        let before = live_coords(&u);
        u.step();
        assert_eq!(live_coords(&u), before);
    }

    #[test]
    fn blinker_oscillates_with_period_2() {
        // ###
        let mut u = Universe::new(5, 5);
        u.stamp(&[(0, 0), (1, 0), (2, 0)], 1, 2);
        u.step();
        let vertical: std::collections::HashSet<_> = [(2, 1), (2, 2), (2, 3)].into_iter().collect();
        assert_eq!(live_coords(&u), vertical);
        u.step();
        let horizontal: std::collections::HashSet<_> =
            [(1, 2), (2, 2), (3, 2)].into_iter().collect();
        assert_eq!(live_coords(&u), horizontal);
    }

    #[test]
    fn overcrowding_kills_with_four_neighbors() {
        let mut u = Universe::new(5, 5);
        u.set(2, 2, true);
        u.set(1, 1, true);
        u.set(3, 1, true);
        u.set(1, 3, true);
        u.set(3, 3, true);
        u.step();
        assert!(!u.get(2, 2));
    }

    #[test]
    fn dead_cell_with_three_neighbors_is_born() {
        let mut u = Universe::new(5, 5);
        u.set(1, 1, true);
        u.set(3, 1, true);
        u.set(1, 3, true);
        u.step();
        assert!(u.get(2, 2));
    }

    #[test]
    fn toroidal_wrap_neighbors_edge_cells() {
        let mut u = Universe::new(5, 5);
        u.set(2, 0, true);
        u.set(2, 4, true);
        u.step();
        assert!(!u.get(2, 0));
    }

    #[test]
    fn glider_translates_by_one_one_after_four_steps() {
        // .#.
        // ..#
        // ###
        let mut u = Universe::new(20, 20);
        u.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 5, 5);
        let pop0 = u.population();
        for _ in 0..4 {
            u.step();
        }
        assert_eq!(u.population(), pop0);
        let mut expected = Universe::new(20, 20);
        expected.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 6, 6);
        assert_eq!(live_coords(&u), live_coords(&expected));
    }

    #[test]
    fn stamp_clips_outside_bounds() {
        let mut u = Universe::new(4, 4);
        u.stamp(&[(0, 0), (1, 0), (5, 5)], 3, 3);
        assert!(u.get(3, 3));
        assert_eq!(u.population(), 1);
    }

    #[test]
    fn from_cells_validates_length() {
        let result = std::panic::catch_unwind(|| Universe::from_cells(3, 3, vec![false; 8]));
        assert!(result.is_err());
    }

    #[test]
    fn from_rle_stamps_pattern_at_origin() {
        let u = Universe::from_rle(20, 20, "x = 3, y = 3\nbo$2bo$3o!").unwrap();
        let mut expected = Universe::new(20, 20);
        expected.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 0, 0);
        assert_eq!(u, expected);
        assert_eq!(u.population(), 5);
    }

    #[test]
    fn from_rle_clips_out_of_bounds_cells_silently() {
        let u = Universe::from_rle(2, 2, "x = 3, y = 3\n3o$3o$3o!").unwrap();
        assert_eq!(u.population(), 4);
    }

    #[test]
    fn from_rle_propagates_parse_errors() {
        let result = Universe::from_rle(10, 10, "not valid RLE");
        assert!(result.is_err());
    }

    #[test]
    fn from_rle_empty_body_yields_empty_universe() {
        let u = Universe::from_rle(5, 5, "x = 0, y = 0\n!\n").unwrap();
        assert_eq!(u.population(), 0);
        assert!(u.is_empty());
    }

    #[test]
    fn to_rle_then_from_rle_round_trips_pattern_shape() {
        // A glider stamped at (5, 5) should serialize to a 3×3 RLE and
        // deserialize back to the same glider at (0, 0).
        let mut original = Universe::new(20, 20);
        original.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 5, 5);
        let rle = original.to_rle();
        let restored = Universe::from_rle(20, 20, &rle).unwrap();

        let mut expected = Universe::new(20, 20);
        expected.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 0, 0);
        assert_eq!(restored, expected);
    }

    #[test]
    fn to_rle_for_empty_universe_yields_empty_pattern() {
        let u = Universe::new(10, 10);
        let rle = u.to_rle();
        let restored = Universe::from_rle(10, 10, &rle).unwrap();
        assert_eq!(restored, u);
        assert!(restored.is_empty());
    }

    #[test]
    fn population_cache_matches_naive_count_after_set() {
        let mut u = Universe::new(6, 6);
        u.set(0, 0, true);
        u.set(5, 5, true);
        u.set(3, 2, true);
        let naive = u.cells().iter().filter(|c| **c).count();
        assert_eq!(u.population(), naive);
        assert_eq!(u.population(), 3);
    }

    #[test]
    fn population_cache_decrements_on_clear() {
        let mut u = Universe::new(5, 5);
        u.set(1, 1, true);
        u.set(2, 2, true);
        assert_eq!(u.population(), 2);
        u.set(1, 1, false);
        assert_eq!(u.population(), 1);
        u.set(2, 2, false);
        assert_eq!(u.population(), 0);
        assert!(u.is_empty());
    }

    #[test]
    fn set_with_same_value_is_a_noop_for_population() {
        let mut u = Universe::new(4, 4);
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
    fn population_after_step_matches_naive_recount() {
        let mut u = Universe::new(10, 10);
        u.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 3, 3);
        for _ in 0..10 {
            u.step();
            let naive = u.cells().iter().filter(|c| **c).count();
            assert_eq!(u.population(), naive, "population cache drifted after step");
        }
    }

    #[test]
    fn population_cache_works_after_from_cells() {
        let cells = vec![true, false, true, false, true, false, true, false, true];
        let u = Universe::from_cells(3, 3, cells);
        assert_eq!(u.population(), 5);
        assert!(!u.is_empty());
    }

    #[test]
    fn double_buffered_step_is_stable_across_many_iterations() {
        let mut u = Universe::new(5, 5);
        u.stamp(&[(0, 0), (1, 0), (2, 0)], 1, 2);
        let initial_pop = u.population();
        for i in 0..100 {
            u.step();
            assert_eq!(
                u.population(),
                initial_pop,
                "population drifted at iter {i}"
            );
        }
    }

    #[test]
    fn equality_ignores_back_buffer_state() {
        // A stepped-universe has a dirty back_buffer; a freshly-stamped one
        // does not. Visible state identical ⇒ must compare equal.
        let mut b = Universe::new(6, 6);
        b.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 2, 2);
        b.step(); // block is a still life: cells unchanged, back_buffer now dirty

        let mut c = Universe::new(6, 6);
        c.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 2, 2);

        assert_eq!(b, c);
    }

    #[test]
    fn clone_does_not_copy_back_buffer_but_remains_usable() {
        let mut u = Universe::new(5, 5);
        u.set(1, 1, true);
        u.step();
        let cloned = u.clone();
        assert_eq!(u, cloned);
        let mut cloned2 = cloned;
        cloned2.step();
    }

    #[test]
    fn debug_format_excludes_back_buffer() {
        let u = Universe::new(2, 2);
        let s = format!("{u:?}");
        assert!(s.contains("width"), "Debug should show width: {s}");
        assert!(
            s.contains("population"),
            "Debug should show population: {s}"
        );
        assert!(
            !s.contains("back_buffer"),
            "Debug should hide back_buffer: {s}"
        );
    }

    #[test]
    fn random_with_zero_density_is_empty() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;
        let mut rng = StdRng::seed_from_u64(1);
        let u = Universe::random(20, 20, 0.0, &mut rng);
        assert_eq!(u.population(), 0);
        assert!(u.is_empty());
    }

    #[test]
    fn random_with_full_density_fills_universe() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;
        let mut rng = StdRng::seed_from_u64(2);
        let u = Universe::random(8, 8, 1.0, &mut rng);
        assert_eq!(u.population(), 64);
        assert!(!u.is_empty());
    }

    #[test]
    fn random_is_reproducible_with_same_seed() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;
        let make = |seed| {
            let mut rng = StdRng::seed_from_u64(seed);
            Universe::random(12, 12, 0.5, &mut rng)
        };
        let a = make(42);
        let b = make(42);
        assert_eq!(a, b, "same seed must yield identical universes");
        assert_eq!(a.population(), b.population());

        let c = make(43);
        // Different seed almost certainly produces different state on a 12x12
        // at p=0.5 — probability of collision is astronomically small.
        assert_ne!(a, c, "different seed should yield different universe");
    }

    #[test]
    fn random_density_around_half_gives_population_around_half() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;
        let mut rng = StdRng::seed_from_u64(7);
        let u = Universe::random(50, 50, 0.5, &mut rng);
        let pop = u.population();
        // Expected 1250; allow ±15% for RNG noise.
        assert!(
            (1000..=1500).contains(&pop),
            "density 0.5 on 2500 cells gave pop {pop}, expected ~1250"
        );
    }

    #[test]
    fn random_population_cache_matches_naive_count() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;
        let mut rng = StdRng::seed_from_u64(99);
        let u = Universe::random(10, 10, 0.3, &mut rng);
        let naive = u.cells().iter().filter(|c| **c).count();
        assert_eq!(u.population(), naive);
    }

    #[test]
    fn random_panics_on_out_of_range_density() {
        use rand::rngs::StdRng;
        use rand::SeedableRng;
        for bad in [-0.01, 1.01, -1.0, 2.0] {
            // AssertUnwindSafe: we don't care about RNG state after a panic;
            // we just want to assert the constructor rejects bad densities.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut rng = StdRng::seed_from_u64(0);
                Universe::random(5, 5, bad, &mut rng);
            }));
            assert!(result.is_err(), "density {bad} should have panicked");
        }
    }

    fn stamp_centered_by_name(name: &str, w: usize, h: usize) -> Universe {
        use crate::pattern::Pattern;
        let p = Pattern::find(name).expect("known pattern");
        let mut u = Universe::new(w, h);
        p.stamp_centered(&mut u);
        u
    }

    fn assert_period(name: &str, period: usize, w: usize, h: usize) {
        let mut u = stamp_centered_by_name(name, w, h);
        let initial = live_coords(&u);
        for i in 0..period {
            u.step();
            if i + 1 < period {
                assert_ne!(
                    live_coords(&u),
                    initial,
                    "{name} must not return to initial state before period {period} (at step {})",
                    i + 1
                );
            }
        }
        assert_eq!(
            live_coords(&u),
            initial,
            "{name} must return to initial state after exactly {period} steps"
        );
    }

    #[test]
    fn toad_is_period_2_oscillator() {
        assert_period("toad", 2, 10, 10);
    }

    #[test]
    fn beacon_is_period_2_oscillator() {
        assert_period("beacon", 2, 10, 10);
    }

    #[test]
    fn pulsar_is_period_3_oscillator() {
        assert_period("pulsar", 3, 25, 25);
    }

    #[test]
    fn blinker_is_period_2_oscillator_via_pattern() {
        assert_period("blinker", 2, 8, 8);
    }

    #[test]
    fn block_is_still_life_via_pattern() {
        assert_period("block", 1, 8, 8);
    }

    #[test]
    fn beehive_is_still_life() {
        assert_period("beehive", 1, 8, 8);
    }

    #[test]
    fn loaf_is_still_life() {
        assert_period("loaf", 1, 8, 8);
    }

    #[test]
    fn boat_is_still_life() {
        assert_period("boat", 1, 8, 8);
    }

    #[test]
    fn ship_is_still_life() {
        assert_period("ship", 1, 8, 8);
    }

    #[test]
    fn tub_is_still_life() {
        assert_period("tub", 1, 8, 8);
    }

    #[test]
    fn pond_is_still_life() {
        assert_period("pond", 1, 8, 8);
    }

    #[test]
    fn cells_iter_yields_every_cell_in_row_major_order() {
        let mut u = Universe::new(3, 2);
        u.set(1, 0, true);
        u.set(0, 1, true);
        let collected: Vec<(usize, usize, bool)> = u.cells_iter().collect();
        assert_eq!(
            collected,
            vec![
                (0, 0, false),
                (1, 0, true),
                (2, 0, false),
                (0, 1, true),
                (1, 1, false),
                (2, 1, false),
            ]
        );
    }

    #[test]
    fn cells_iter_count_matches_width_times_height() {
        let u = Universe::new(7, 5);
        assert_eq!(u.cells_iter().count(), 35);
    }

    #[test]
    fn cells_iter_live_count_matches_population() {
        let mut u = Universe::new(10, 10);
        u.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 3, 3);
        let live = u.cells_iter().filter(|&(_, _, a)| a).count();
        assert_eq!(live, u.population());
    }

    #[test]
    fn cells_iter_minimum_universe_yields_exactly_one_cell() {
        let u = Universe::new(1, 1);
        assert_eq!(u.cells_iter().count(), 1);
    }

    #[test]
    fn hash_value_is_equal_for_equal_universes() {
        let mk = |seed: u64| {
            use rand::SeedableRng;
            let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
            Universe::random(10, 10, 0.4, &mut rng)
        };
        assert_eq!(mk(1).hash_value(), mk(1).hash_value());
        assert_eq!(mk(99).hash_value(), mk(99).hash_value());
    }

    #[test]
    fn hash_value_differs_for_different_universes() {
        // Statistical: 10×10 at p=0.4 has ~2^100 plausible states; collision
        // between two random draws is astronomically unlikely.
        use rand::SeedableRng;
        let mk = |seed: u64| {
            let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
            Universe::random(10, 10, 0.4, &mut rng)
        };
        assert_ne!(mk(1).hash_value(), mk(2).hash_value());
    }

    #[test]
    fn hash_value_changes_after_step() {
        let mut u = Universe::new(5, 5);
        u.stamp(&[(0, 0), (1, 0), (2, 0)], 1, 2);
        let h0 = u.hash_value();
        u.step();
        let h1 = u.hash_value();
        assert_ne!(h0, h1, "hash must change when state changes");
        u.step();
        let h2 = u.hash_value();
        assert_eq!(
            h0, h2,
            "blinker's hash must return to initial after 2 steps"
        );
    }

    #[test]
    fn hash_value_excludes_back_buffer() {
        // Two universes with same cells but different back_buffer history
        // (one stepped, one fresh) must hash equally — matching PartialEq.
        let mk_block = || {
            let mut u = Universe::new(8, 8);
            u.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 3, 3);
            u
        };
        let mut a = mk_block();
        let b = mk_block();
        a.step(); // Block is still life: cells unchanged, back_buffer now dirty.
        assert_eq!(a.hash_value(), b.hash_value());
    }

    #[test]
    fn from_rle_with_margin_zero_fits_tightly() {
        // Glider is 3×3; margin 0 → universe exactly 3×3 (cells touch edges).
        let u = Universe::from_rle_with_margin("x = 3, y = 3\nbo$2bo$3o!", 0).unwrap();
        assert_eq!(u.width(), 3);
        assert_eq!(u.height(), 3);
        assert_eq!(u.population(), 5);
    }

    #[test]
    fn from_rle_with_margin_adds_padding_on_all_sides() {
        // margin 2 on a 3×3 pattern → 7×7 universe, pattern anchored at (2,2).
        let u = Universe::from_rle_with_margin("x = 3, y = 3\nbo$2bo$3o!", 2).unwrap();
        assert_eq!(u.width(), 7);
        assert_eq!(u.height(), 7);
        // Top-left live cell should be at (2,2), not (0,0) or (1,0).
        // The glider's first live cell in art is at (1,0); with anchor (2,2)
        // that becomes (3,2). The cells at row 0/1 and column 0/1 must be dead.
        for y in 0..2 {
            for x in 0..u.width() {
                assert!(!u.get(x, y), "padding row {y} should be all dead");
            }
        }
        for x in 0..2 {
            for y in 0..u.height() {
                assert!(!u.get(x, y), "padding col {x} should be all dead");
            }
        }
    }

    #[test]
    fn from_rle_with_margin_handles_empty_pattern() {
        let u = Universe::from_rle_with_margin("x = 0, y = 0\n!\n", 3).unwrap();
        // Empty pattern with margin 3 → (2*3+1)² = 7×7 universe, all dead.
        assert_eq!(u.width(), 7);
        assert_eq!(u.height(), 7);
        assert!(u.is_empty());
    }

    #[test]
    fn from_rle_with_margin_propagates_parse_errors() {
        let result = Universe::from_rle_with_margin("not valid RLE", 0);
        assert!(result.is_err());
    }

    #[test]
    fn clear_wipes_cells_without_changing_dimensions() {
        let mut u = Universe::new(6, 4);
        u.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 2, 2);
        assert_eq!(u.population(), 4);
        let (w, h) = (u.width(), u.height());
        u.clear();
        assert_eq!(u.width(), w, "clear must preserve width");
        assert_eq!(u.height(), h, "clear must preserve height");
        assert_eq!(u.population(), 0);
        assert!(u.is_empty());
    }

    #[test]
    fn clear_is_idempotent() {
        let mut u = Universe::new(5, 5);
        u.set(1, 1, true);
        u.clear();
        let after_one = u.population();
        u.clear();
        u.clear();
        assert_eq!(u.population(), after_one);
        assert_eq!(u.population(), 0);
    }

    #[test]
    fn clear_after_step_reuses_buffers_correctly() {
        // A cleared universe must be usable for fresh stepping — the back_buffer
        // being zeroed means a subsequent step produces an empty next state.
        let mut u = Universe::new(5, 5);
        u.stamp(&[(0, 0), (1, 0), (2, 0)], 1, 2);
        u.step();
        u.clear();
        assert!(u.is_empty());
        u.step();
        assert!(u.is_empty(), "empty universe must stay empty after step");
    }

    #[test]
    fn step_n_returns_pulsar_to_initial_state_at_period_3() {
        let mut u = stamp_centered_by_name("pulsar", 25, 25);
        let initial = live_coords(&u);
        u.step_n(3);
        assert_eq!(
            live_coords(&u),
            initial,
            "pulsar must return after step_n(3)"
        );
        let mut u2 = stamp_centered_by_name("pulsar", 25, 25);
        u2.step_n(2);
        assert_ne!(
            live_coords(&u2),
            initial,
            "pulsar must NOT return after step_n(2)"
        );
    }

    #[test]
    fn live_coords_returns_empty_for_empty_universe() {
        let u = Universe::new(10, 10);
        assert!(u.live_coords().is_empty());
    }

    #[test]
    fn live_coords_matches_set_population() {
        let mut u = Universe::new(8, 8);
        u.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 3, 3);
        let coords = u.live_coords();
        assert_eq!(coords.len(), u.population());
        assert_eq!(coords.len(), 4);
    }

    #[test]
    fn live_coords_can_be_stamped_into_another_universe() {
        use crate::pattern::Pattern;
        let mut src = Universe::new(20, 20);
        Pattern::find("glider").unwrap().stamp_centered(&mut src);
        let coords = src.live_coords();

        let mut dst = Universe::new(20, 20);
        dst.stamp(&coords, 0, 0);
        assert_eq!(dst.population(), src.population());
    }

    #[test]
    fn bounding_box_is_none_for_empty_universe() {
        let u = Universe::new(10, 10);
        assert_eq!(u.bounding_box(), None);
    }

    #[test]
    fn bounding_box_of_single_cell_is_one_by_one() {
        let mut u = Universe::new(10, 10);
        u.set(5, 3, true);
        assert_eq!(u.bounding_box(), Some((5, 3, 1, 1)));
    }

    #[test]
    fn bounding_box_uses_inclusive_dimensions() {
        let mut u = Universe::new(10, 10);
        u.set(2, 4, true);
        u.set(7, 6, true);
        // min=(2,4), max=(7,6); width=7-2+1=6, height=6-4+1=3.
        assert_eq!(u.bounding_box(), Some((2, 4, 6, 3)));
    }

    #[test]
    fn bounding_box_tracks_pattern_after_step() {
        // A glider at (5,5) moves to (6,6) after 4 steps; its bounding box
        // origin must translate accordingly while size stays 3×3.
        let mut u = Universe::new(20, 20);
        u.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 5, 5);
        let before = u.bounding_box().unwrap();
        u.step_n(4);
        let after = u.bounding_box().unwrap();
        assert_eq!(after.2, before.2, "width must stay constant");
        assert_eq!(after.3, before.3, "height must stay constant");
        assert_eq!(after.0, before.0 + 1, "glider moves +1 in x");
        assert_eq!(after.1, before.1 + 1, "glider moves +1 in y");
    }

    #[test]
    fn generation_starts_at_zero_for_all_constructors() {
        assert_eq!(Universe::new(5, 5).generation(), 0);
        assert_eq!(Universe::from_cells(3, 3, vec![true; 9]).generation(), 0);
        assert_eq!(
            Universe::from_rle(5, 5, "x = 3, y = 3\nbo$2bo$3o!")
                .unwrap()
                .generation(),
            0
        );
    }

    #[test]
    fn generation_increments_by_one_per_step() {
        let mut u = Universe::new(5, 5);
        assert_eq!(u.generation(), 0);
        u.step();
        assert_eq!(u.generation(), 1);
        u.step();
        assert_eq!(u.generation(), 2);
    }

    #[test]
    fn step_n_increments_generation_by_n() {
        let mut u = Universe::new(20, 20);
        u.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 5, 5);
        assert_eq!(u.generation(), 0);
        u.step_n(15);
        assert_eq!(u.generation(), 15);
    }

    #[test]
    fn clear_resets_generation_to_zero() {
        let mut u = Universe::new(5, 5);
        u.step_n(10);
        assert_eq!(u.generation(), 10);
        u.clear();
        assert_eq!(u.generation(), 0);
    }

    #[test]
    fn stamp_and_set_do_not_advance_generation() {
        let mut u = Universe::new(10, 10);
        u.stamp(&[(0, 0), (1, 0)], 3, 3);
        assert_eq!(u.generation(), 0, "stamp must not advance generation");
        u.set(5, 5, true);
        assert_eq!(u.generation(), 0, "set must not advance generation");
    }

    #[test]
    fn equality_ignores_generation() {
        let mk = || {
            let mut u = Universe::new(5, 5);
            u.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 1, 1);
            u
        };
        let mut a = mk();
        let mut b = mk();
        a.step_n(3);
        b.step_n(7);
        // Same cells (block is still life), different generation counts.
        assert_ne!(a.generation(), b.generation());
        assert_eq!(a, b, "PartialEq must ignore generation");
    }

    #[test]
    fn density_is_zero_for_empty_universe() {
        let u = Universe::new(10, 10);
        assert_eq!(u.density(), 0.0);
    }

    #[test]
    fn density_is_one_for_full_universe() {
        let u = Universe::from_cells(3, 3, vec![true; 9]);
        assert_eq!(u.density(), 1.0);
    }

    #[test]
    fn density_matches_population_over_total() {
        let mut u = Universe::new(4, 5);
        u.set(0, 0, true);
        u.set(1, 1, true);
        u.set(2, 2, true);
        let expected = 3.0 / 20.0;
        assert!((u.density() - expected).abs() < f64::EPSILON);
    }

    #[test]
    fn copy_region_extracts_correct_sub_area() {
        // 4x4 source with a block in the middle:
        // ....
        // .##.
        // .##.
        // ....
        let mut src = Universe::new(4, 4);
        src.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 1, 1);
        let region = src.copy_region(1, 1, 2, 2);
        assert_eq!(region.width(), 2);
        assert_eq!(region.height(), 2);
        assert_eq!(region.population(), 4);
        assert!(region.get(0, 0));
        assert!(region.get(1, 0));
        assert!(region.get(0, 1));
        assert!(region.get(1, 1));
    }

    #[test]
    fn copy_region_clips_when_region_extends_past_edge() {
        let mut src = Universe::new(5, 5);
        src.set(3, 3, true);
        src.set(4, 4, true);
        // Request 10x10 starting at (3,3); only 2x2 fits.
        let region = src.copy_region(3, 3, 10, 10);
        assert_eq!(region.width(), 2);
        assert_eq!(region.height(), 2);
        assert_eq!(region.population(), 2);
    }

    #[test]
    fn copy_region_returns_minimum_when_anchor_outside() {
        let src = Universe::new(5, 5);
        let region = src.copy_region(10, 10, 3, 3);
        assert_eq!(region.width(), 1);
        assert_eq!(region.height(), 1);
        assert!(region.is_empty());
    }

    #[test]
    fn copy_region_zero_dimensions_yields_minimum() {
        let src = Universe::new(5, 5);
        let region = src.copy_region(0, 0, 0, 5);
        assert_eq!(region.width(), 1);
        assert_eq!(region.height(), 1);
    }

    #[test]
    fn copy_region_result_starts_at_generation_zero() {
        let mut src = Universe::new(10, 10);
        src.set(5, 5, true);
        src.step_n(50);
        assert_eq!(src.generation(), 50);
        let region = src.copy_region(0, 0, 5, 5);
        assert_eq!(
            region.generation(),
            0,
            "copy_region must produce fresh universe"
        );
    }

    #[test]
    fn paste_from_copies_live_cells_at_anchor() {
        let mut src = Universe::new(3, 3);
        src.set(1, 1, true);
        src.set(2, 2, true);
        let mut dst = Universe::new(10, 10);
        dst.paste_from(&src, 4, 5);
        assert!(dst.get(5, 6));
        assert!(dst.get(6, 7));
        assert!(!dst.get(4, 5));
        assert_eq!(dst.population(), 2);
    }

    #[test]
    fn paste_from_does_not_erase_existing_cells() {
        let mut src = Universe::new(3, 3);
        src.set(1, 1, true);
        let mut dst = Universe::new(10, 10);
        dst.set(5, 5, true);
        dst.set(0, 0, true);
        dst.paste_from(&src, 4, 4);
        assert!(dst.get(5, 5), "pre-existing cell must survive");
        assert!(dst.get(0, 0), "unrelated cell must survive");
        assert_eq!(dst.population(), 2);
    }

    #[test]
    fn paste_from_clips_out_of_bounds_cells() {
        let mut src = Universe::new(5, 5);
        src.set(0, 0, true);
        src.set(4, 4, true);
        let mut dst = Universe::new(3, 3);
        dst.paste_from(&src, 0, 0);
        // (0,0) fits; (4,4) clips because 4 >= 3 in both axes.
        assert!(dst.get(0, 0));
        assert_eq!(dst.population(), 1);
    }

    #[test]
    fn paste_from_empty_source_is_noop() {
        let src = Universe::new(5, 5);
        let mut dst = Universe::new(5, 5);
        dst.set(2, 2, true);
        dst.paste_from(&src, 0, 0);
        assert_eq!(
            dst.population(),
            1,
            "empty source must not change destination"
        );
    }

    #[test]
    fn copy_region_then_paste_from_roundtrips_pattern() {
        let mut original = Universe::new(10, 10);
        original.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 3, 3);
        let region = original.copy_region(2, 2, 6, 6);
        let mut restored = Universe::new(10, 10);
        restored.paste_from(&region, 2, 2);
        assert_eq!(restored, original);
    }

    #[test]
    fn step_until_cycle_detects_still_life_immediately() {
        // A block is a still life: its state at gen 0 equals gen 1.
        // step_until_cycle should detect the repeat at gen 1.
        let mut u = Universe::new(8, 8);
        u.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 3, 3);
        let cycle_gen = u.step_until_cycle(100).unwrap();
        assert_eq!(cycle_gen, 1, "still life must cycle at gen 1");
    }

    #[test]
    fn step_until_cycle_detects_blinker_at_period_2() {
        // Blinker oscillates between horizontal and vertical; its gen-2 state
        // equals gen-0. step_until_cycle should detect at gen 2.
        let mut u = Universe::new(5, 5);
        u.stamp(&[(0, 0), (1, 0), (2, 0)], 1, 2);
        let cycle_gen = u.step_until_cycle(100).unwrap();
        assert_eq!(cycle_gen, 2, "blinker must cycle at gen 2");
    }

    #[test]
    fn step_until_cycle_detects_empty_universe_immediately() {
        // Empty universe stays empty: gen-1 hash == gen-0 hash.
        let mut u = Universe::new(5, 5);
        let cycle_gen = u.step_until_cycle(100).unwrap();
        assert_eq!(cycle_gen, 1, "empty universe must cycle at gen 1");
    }

    #[test]
    fn step_until_cycle_returns_none_when_budget_exhausted() {
        // A glider on a LARGE toroidal grid has an enormous cycle length
        // (it must traverse the whole grid before repeating). With a small
        // budget, step_until_cycle should return None.
        let mut u = Universe::new(50, 50);
        u.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 5, 5);
        let result = u.step_until_cycle(10);
        assert!(
            result.is_none(),
            "glider on 50x50 should not cycle within 10 gens"
        );
    }

    #[test]
    fn count_live_neighbors_for_isolated_cell_is_zero() {
        let mut u = Universe::new(5, 5);
        u.set(2, 2, true);
        assert_eq!(u.count_live_neighbors(2, 2), 0);
        assert_eq!(u.count_live_neighbors(0, 0), 0);
        assert_eq!(u.count_live_neighbors(1, 1), 1);
    }

    #[test]
    fn count_live_neighbors_for_block_center_counts_two() {
        let mut u = Universe::new(6, 6);
        u.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 2, 2);
        // Each block cell has 3 live neighbors (the other 3 in the block).
        assert_eq!(u.count_live_neighbors(2, 2), 3);
        assert_eq!(u.count_live_neighbors(3, 2), 3);
    }

    #[test]
    fn count_live_neighbors_wraps_toroidally() {
        let mut u = Universe::new(5, 5);
        u.set(0, 0, true);
        u.set(4, 4, true);
        // (0,0)'s neighbors include (4,4) via toroidal wrap (diagonal).
        assert_eq!(
            u.count_live_neighbors(0, 0),
            1,
            "(4,4) wraps to be a neighbor of (0,0)"
        );
    }

    #[test]
    fn rule_conway_matches_default_step() {
        // step() uses hardcoded B3/S23; step_with_rule(conway()) must produce
        // identical results for a glider over 20 generations.
        let mk = || {
            let mut u = Universe::new(20, 20);
            u.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 5, 5);
            u
        };
        let rule = Rule::conway();
        let mut a = mk();
        let mut b = mk();
        for _ in 0..20 {
            a.step();
            b.step_with_rule(&rule);
        }
        assert_eq!(a, b, "conway rule must match default step()");
    }

    #[test]
    fn rule_parse_accepts_standard_notation() {
        let r = Rule::parse("B3/S23").unwrap();
        assert_eq!(r, Rule::conway());
        let hl = Rule::parse("B36/S23").unwrap();
        assert!(hl.birth[3] && hl.birth[6]);
        assert!(hl.survival[2] && hl.survival[3]);
        assert!(!hl.birth[2]);
    }

    #[test]
    fn rule_parse_is_case_insensitive_and_order_tolerant() {
        assert!(Rule::parse("b3/s23").is_ok());
        assert!(
            Rule::parse("S23/B3").is_ok(),
            "S/B order should be accepted"
        );
        assert!(Rule::parse("B3S23").is_err(), "missing slash must error");
    }

    #[test]
    fn rule_parse_rejects_invalid_input() {
        assert!(Rule::parse("B9/S23").is_err(), "9 is out of range");
        assert!(Rule::parse("Bx/S23").is_err(), "non-digit in B section");
        assert!(Rule::parse("garbage").is_err());
        assert!(Rule::parse("").is_err());
    }

    #[test]
    fn rule_display_roundtrips_through_parse() {
        let rules = [
            "B3/S23",
            "B36/S23",
            "B3678/S34678",
            "B2/S",
            "B3/S12345",
            "B1357/S1357",
        ];
        for r in rules {
            let parsed = Rule::parse(r).unwrap();
            let displayed = parsed.to_string();
            let reparsed = Rule::parse(&displayed).unwrap();
            assert_eq!(parsed, reparsed, "roundtrip failed for {r}");
        }
    }

    #[test]
    fn rule_named_constructors_match_expected_strings() {
        assert_eq!(Rule::conway().to_string(), "B3/S23");
        assert_eq!(Rule::highlife().to_string(), "B36/S23");
        assert_eq!(Rule::seeds().to_string(), "B2/S");
        assert_eq!(Rule::day_and_night().to_string(), "B3678/S34678");
        assert_eq!(Rule::maze().to_string(), "B3/S12345");
        assert_eq!(Rule::replicator().to_string(), "B1357/S1357");
    }

    #[test]
    fn snapshot_contains_all_expected_fields() {
        let mut u = Universe::new(10, 10);
        u.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 3, 3);
        let s = u.snapshot();
        assert!(s.starts_with("gen=0 "), "snapshot must start with gen=0");
        assert!(s.contains("pop=4 "), "snapshot must contain pop=4");
        assert!(
            s.contains("density=0.040 "),
            "snapshot must contain density"
        );
        assert!(s.contains("bbox=2x2"), "snapshot must contain bounding box");
        assert!(s.contains("hash="), "snapshot must contain hash field");
    }

    #[test]
    fn snapshot_for_empty_universe_shows_none_bbox() {
        let u = Universe::new(10, 10);
        let s = u.snapshot();
        assert!(
            s.contains("bbox=none"),
            "empty universe must show bbox=none"
        );
        assert!(s.contains("pop=0 "), "empty universe must show pop=0");
    }

    #[test]
    fn snapshot_changes_after_step() {
        let mut u = Universe::new(10, 10);
        u.stamp(&[(0, 0), (1, 0), (2, 0)], 3, 4);
        let before = u.snapshot();
        u.step();
        let after = u.snapshot();
        assert_ne!(before, after, "snapshot must change after step");
        assert!(after.contains("gen=1 "), "generation must increment");
    }

    #[test]
    fn toggle_dead_cell_makes_it_alive() {
        let mut u = Universe::new(5, 5);
        assert!(!u.get(2, 2));
        u.toggle(2, 2);
        assert!(u.get(2, 2));
        assert_eq!(u.population(), 1);
    }

    #[test]
    fn toggle_alive_cell_makes_it_dead() {
        let mut u = Universe::new(5, 5);
        u.set(2, 2, true);
        u.toggle(2, 2);
        assert!(!u.get(2, 2));
        assert_eq!(u.population(), 0);
    }

    #[test]
    fn toggle_twice_returns_to_original() {
        let mut u = Universe::new(5, 5);
        let original = u.population();
        u.toggle(1, 1);
        u.toggle(1, 1);
        assert_eq!(u.population(), original);
    }

    #[test]
    fn stamp_art_places_live_cells_at_anchor() {
        let mut u = Universe::new(10, 10);
        u.stamp_art(".O.\n..O\nOOO", 3, 3);
        // Glider at anchor (3,3): (4,3), (5,4), (3,5), (4,5), (5,5).
        assert!(u.get(4, 3));
        assert!(u.get(5, 4));
        assert!(u.get(3, 5));
        assert!(u.get(4, 5));
        assert!(u.get(5, 5));
        assert_eq!(u.population(), 5);
    }

    #[test]
    fn stamp_art_ignores_non_live_chars() {
        let mut u = Universe::new(5, 5);
        u.stamp_art("O#.\n.X.", 0, 0);
        assert_eq!(u.population(), 2);
        assert!(u.get(0, 0));
        assert!(u.get(1, 0));
    }

    #[test]
    fn stamp_art_clips_outside_bounds() {
        let mut u = Universe::new(3, 3);
        u.stamp_art("OOO\nOOO\nOOO\nOOO", 0, 0);
        assert_eq!(u.population(), 9, "only 3x3 fits in 3x3 universe");
    }

    #[test]
    fn from_art_sizes_to_fit_pattern() {
        let u = Universe::from_art(".O.\n..O\nOOO");
        assert_eq!(u.width(), 3);
        assert_eq!(u.height(), 3);
        assert_eq!(u.population(), 5);
    }

    #[test]
    fn from_art_handles_ragged_lines() {
        let u = Universe::from_art("OOO\nO");
        assert_eq!(u.width(), 3, "width is longest line");
        assert_eq!(u.height(), 2);
        assert_eq!(u.population(), 4);
    }

    #[test]
    fn from_art_empty_yields_minimum_universe() {
        let u = Universe::from_art("");
        assert_eq!(u.width(), 1);
        assert_eq!(u.height(), 1);
        assert!(u.is_empty());
    }

    #[test]
    fn from_art_padded_adds_margin_on_all_sides() {
        let u = Universe::from_art_padded("OO\nOO", 3);
        assert_eq!(u.width(), 8); // 2 + 2*3
        assert_eq!(u.height(), 8);
        assert_eq!(u.population(), 4);
        for y in 0..3 {
            for x in 0..u.width() {
                assert!(!u.get(x, y), "top padding must be dead");
            }
        }
    }

    #[test]
    fn from_art_padded_zero_matches_from_art() {
        let a = Universe::from_art(".O.\n..O\nOOO");
        let b = Universe::from_art_padded(".O.\n..O\nOOO", 0);
        assert_eq!(a, b);
    }

    #[test]
    fn toggle_then_step_preserves_population_for_block() {
        let mut u = Universe::new(8, 8);
        u.stamp(&[(0, 0), (1, 0), (0, 1), (1, 1)], 3, 3);
        u.toggle(3, 3);
        u.toggle(3, 3);
        u.toggle(4, 3);
        u.toggle(4, 3);
        u.toggle(3, 4);
        u.toggle(3, 4);
        u.toggle(4, 4);
        u.toggle(4, 4);
        assert_eq!(u.population(), 4);
        u.step();
        assert_eq!(
            u.population(),
            4,
            "block must survive after toggle roundtrip"
        );
    }

    #[test]
    fn snapshot_for_full_universe_shows_correct_density() {
        let u = Universe::from_cells(3, 3, vec![true; 9]);
        let s = u.snapshot();
        assert!(
            s.contains("density=1.000"),
            "full universe must show density 1.000: {s}"
        );
    }

    #[test]
    fn count_dead_complements_population() {
        let mut u = Universe::new(5, 5);
        u.set(0, 0, true);
        u.set(1, 1, true);
        u.set(2, 2, true);
        assert_eq!(u.count_dead(), 22); // 25 - 3
        assert_eq!(u.count_dead() + u.population(), 25);
    }

    #[test]
    fn resize_grow_preserves_existing_cells() {
        let mut u = Universe::from_art("OO\nOO");
        u.resize(5, 5);
        assert_eq!(u.width(), 5);
        assert_eq!(u.height(), 5);
        assert!(u.get(0, 0) && u.get(1, 0) && u.get(0, 1) && u.get(1, 1));
        assert_eq!(u.population(), 4);
    }

    #[test]
    fn resize_shrink_clips_outside_cells() {
        let mut u = Universe::new(5, 5);
        u.set(0, 0, true);
        u.set(4, 4, true);
        u.resize(3, 3);
        assert_eq!(u.width(), 3);
        assert_eq!(u.height(), 3);
        assert!(u.get(0, 0), "(0,0) must survive shrink");
        assert_eq!(u.population(), 1, "(4,4) must be clipped");
    }

    #[test]
    fn resize_same_dimensions_is_noop() {
        let mut u = Universe::new(5, 5);
        u.set(2, 2, true);
        let pop_before = u.population();
        u.resize(5, 5);
        assert_eq!(u.population(), pop_before);
        assert!(u.get(2, 2));
    }

    #[test]
    fn resize_preserves_generation_count() {
        let mut u = Universe::new(5, 5);
        u.step_n(10);
        assert_eq!(u.generation(), 10);
        u.resize(8, 8);
        assert_eq!(u.generation(), 10, "resize must not reset generation");
    }

    #[test]
    fn step_with_rule_highlife_allows_birth_at_six() {
        // Under HighLife (B36/S23), a dead cell with 6 live neighbors is born.
        // Under standard Life, it stays dead. Verify the difference.
        let mk = || {
            let mut u = Universe::new(5, 5);
            u.set(1, 1, true);
            u.set(2, 1, true);
            u.set(3, 1, true);
            u.set(1, 2, true);
            u.set(3, 2, true);
            u.set(1, 3, true);
            u
        };
        // (2,2) has neighbors at (1,1),(2,1),(3,1),(1,2),(3,2),(1,3) = 6 live.
        let mut conway_u = mk();
        conway_u.step();
        assert!(
            !conway_u.get(2, 2),
            "Conway should NOT birth with 6 neighbors"
        );

        let mut highlife_u = mk();
        highlife_u.step_with_rule(&Rule::parse("B36/S23").unwrap());
        assert!(
            highlife_u.get(2, 2),
            "HighLife should birth with 6 neighbors"
        );
    }

    #[test]
    fn step_n_matches_n_individual_steps_for_glider_translation() {
        // A glider moves by (1, 1) every 4 steps; step_n(4) must produce the
        // same state as four individual step() calls.
        let mut a = stamp_centered_by_name("glider", 20, 20);
        let mut b = a.clone();
        a.step_n(4);
        for _ in 0..4 {
            b.step();
        }
        assert_eq!(live_coords(&a), live_coords(&b));
    }

    #[test]
    fn diehard_dies_after_exactly_130_generations() {
        // 7-cell methuselah that vanishes after exactly 130 generations on an
        // infinite grid. Toroidal topology perturbs this if the active region
        // wraps, so we use a roomy universe to keep edges far away.
        let mut u = stamp_centered_by_name("diehard", 60, 30);
        for i in 0..129 {
            u.step();
            assert!(
                !u.is_empty(),
                "diehard should still be alive at gen {}",
                i + 1
            );
        }
        u.step();
        assert!(
            u.is_empty(),
            "diehard should be empty at gen 130, got pop {}",
            u.population()
        );
    }

    #[test]
    fn pre_pulsar_evolves_on_first_step() {
        // Without a canonical reference image we can't assert exact shape, but
        // any live pattern must change after a step unless it's a still life.
        // Pre-pulsar is not a still life, so it must differ.
        let mut pre = stamp_centered_by_name("pre-pulsar", 20, 20);
        let initial = live_coords(&pre);
        pre.step();
        assert_ne!(
            live_coords(&pre),
            initial,
            "pre-pulsar must change after one step"
        );
    }

    #[test]
    fn step_is_deterministic_given_same_initial_state() {
        let mut a = stamp_centered_by_name("glider", 20, 20);
        let mut b = a.clone();
        for _ in 0..20 {
            a.step();
            b.step();
            assert_eq!(a, b, "deterministic step diverged");
        }
    }

    #[test]
    fn set_then_get_roundtrips_at_every_position() {
        let mut u = Universe::new(7, 5);
        for y in 0..u.height() {
            for x in 0..u.width() {
                u.set(x, y, true);
                assert!(u.get(x, y));
                u.set(x, y, false);
                assert!(!u.get(x, y));
            }
        }
        assert_eq!(u.population(), 0);
    }
}
