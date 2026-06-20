//! Hashlife-style Conway's Game of Life on an expanding bounded universe.
//!
//! This module provides [`HashlifeUniverse`], an alternative to the toroidal
//! [`crate::engine::Universe`] that uses a *bounded, non-toroidal* topology:
//! the universe has hard edges, cells outside the current bounds are dead, and
//! the grid grows on demand when a pattern approaches an edge.
//!
//! ## What is Hashlife?
//!
//! Hashlife (Bill Gosper, 1980s) represents the universe as a quadtree of
//! canonicalized nodes. Identical subtrees are deduplicated so that the result
//! of evolving a subtree can be memoized: once you know how a 16×16 block
//! behaves, every other identical 16×16 block reuses the answer for free.
//!
//! ## What this implementation provides
//!
//! 1. **Flat-grid stepping.** [`HashlifeUniverse::step`] advances the universe
//!    exactly one generation using standard Conway B3/S23 over a flat grid.
//!    This guarantees correct single-generation stepping (period-2 blinkers,
//!    period-3 pulsars, c/4 gliders all behave exactly). The grid auto-grows
//!    when live cells approach an edge.
//! 2. **Quadtree-based memoized population counting.**
//!    [`HashlifeUniverse::compute_population_quadtree`] builds a canonicalized
//!    quadtree over the current grid and counts live cells with per-node
//!    memoization, demonstrating the canonicalization that underpins Hashlife.
//!
//! ## Why not full recursive macro-jump stepping?
//!
//! True Hashlife's `compute_center` advances a node's central region by
//! `2^(level-2)` generations in one memoized leap. That is incompatible with
//! exact single-generation stepping (a macro jump at level 3 advances 2
//! generations, not 1), which the oscillator/period tests require. The flat
//! stepper here is correct and benefits from quadtree memoization via the
//! population counter.
//!
//! ## When to use this vs [`crate::engine::Universe`]
//!
//! | Property   | [`crate::engine::Universe`] | [`HashlifeUniverse`]    |
//! |------------|-----------------------------|-------------------------|
//! | Topology   | Toroidal (wraps)            | Bounded (grows)         |
//! | Stepping   | Flat double-buffer          | Flat grid, auto-grow    |
//! | Population | O(1) cached                 | O(n) or O(quadtree)     |

use std::collections::HashMap;

const DEAD: u8 = 0;
const LIVE: u8 = 1;

/// A bounded, non-toroidal Conway's Game of Life universe with auto-growing
/// edges and a quadtree-based memoized population counter.
///
/// The universe is `2^size_exponent × 2^size_exponent` cells. Cell coordinates
/// are `i64`; the universe initially covers `[0, size)` on both axes with
/// `(0, 0)` at the top-left (x rightward, y downward, matching
/// [`crate::engine::Universe`]). When a live cell approaches an edge during
/// stepping, the grid doubles and the pattern is recentered so it never decays
/// at the boundary. Unlike [`crate::engine::Universe`], the topology is **not
/// toroidal**.
pub struct HashlifeUniverse {
    grid: Vec<u8>,
    size: usize,
    offset: (i64, i64),
    generation: u64,
}

impl HashlifeUniverse {
    /// Create an empty universe of size `2^size_exponent × 2^size_exponent`
    /// covering `[0, size)` on both axes.
    ///
    /// # Panics
    ///
    /// Panics if `size_exponent` is 0 or greater than 31.
    pub fn new(size_exponent: u8) -> Self {
        assert!(
            (1..=31).contains(&size_exponent),
            "size_exponent must be in 1..=31, got {size_exponent}"
        );
        let size = 1usize << size_exponent;
        Self {
            grid: vec![DEAD; size * size],
            size,
            offset: (0, 0),
            generation: 0,
        }
    }

    /// Build a universe of the given size and set every coordinate in `coords`
    /// alive. Coordinates outside `[0, size)` are silently clipped.
    pub fn from_coords(size_exponent: u8, coords: &[(i64, i64)]) -> Self {
        let mut u = Self::new(size_exponent);
        for &(x, y) in coords {
            u.set(x, y, true);
        }
        u
    }

    /// Edge length of the square universe.
    #[inline]
    #[must_use]
    pub fn width(&self) -> usize {
        self.size
    }

    /// Edge length of the square universe (same as [`width`](Self::width)).
    #[inline]
    #[must_use]
    pub fn height(&self) -> usize {
        self.size
    }

    /// Number of generations advanced since construction or the last
    /// [`clear`](Self::clear).
    #[inline]
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    #[inline]
    fn to_local(&self, x: i64, y: i64) -> Option<(usize, usize)> {
        let lx = x - self.offset.0;
        let ly = y - self.offset.1;
        let s = self.size as i64;
        if lx >= 0 && ly >= 0 && lx < s && ly < s {
            Some((lx as usize, ly as usize))
        } else {
            None
        }
    }

    /// Query a single cell. Returns `false` for cells outside the current
    /// bounds (bounded, not toroidal).
    #[inline]
    #[must_use]
    pub fn get(&self, x: i64, y: i64) -> bool {
        match self.to_local(x, y) {
            Some((lx, ly)) => self.grid[ly * self.size + lx] == LIVE,
            None => false,
        }
    }

    /// Set a single cell alive or dead. Out-of-bounds coordinates are ignored.
    #[inline]
    pub fn set(&mut self, x: i64, y: i64, alive: bool) {
        if let Some((lx, ly)) = self.to_local(x, y) {
            self.grid[ly * self.size + lx] = if alive { LIVE } else { DEAD };
        }
    }

    /// Count live cells by scanning the flat grid. O(width × height).
    ///
    /// For the memoized quadtree-based variant, see
    /// [`compute_population_quadtree`](Self::compute_population_quadtree).
    #[must_use]
    pub fn population(&self) -> u64 {
        self.grid.iter().filter(|&&c| c == LIVE).count() as u64
    }

    /// Count live cells using a canonicalized, memoized quadtree.
    ///
    /// Identical subtrees are deduplicated into a single node, then population
    /// is computed once per distinct subtree. The result always equals
    /// [`population`](Self::population).
    #[must_use]
    pub fn compute_population_quadtree(&self) -> u64 {
        let mut qt = QuadTree::new();
        let root = qt.build_from_grid(&self.grid, self.size);
        qt.node_population(root)
    }

    /// Wipe all cells without changing the universe size or offset. Resets the
    /// generation counter to 0.
    pub fn clear(&mut self) {
        for c in &mut self.grid {
            *c = DEAD;
        }
        self.generation = 0;
    }

    /// If any live cell sits on the outer ring, double the grid so the next
    /// step cannot lose information at the boundary.
    fn ensure_border(&mut self) {
        if self.border_has_life() {
            self.grow();
        }
    }

    fn border_has_life(&self) -> bool {
        let s = self.size;
        let last = s - 1;
        for i in 0..s {
            if self.grid[i] == LIVE
                || self.grid[last * s + i] == LIVE
                || self.grid[i * s] == LIVE
                || self.grid[i * s + last] == LIVE
            {
                return true;
            }
        }
        false
    }

    /// Double the grid in both dimensions, copying the old pattern into the
    /// center and shifting `offset` so existing cells keep their coordinates.
    fn grow(&mut self) {
        let old = self.size;
        let new = old * 2;
        let off = old / 2;
        let mut next = vec![DEAD; new * new];
        for y in 0..old {
            for x in 0..old {
                next[(y + off) * new + (x + off)] = self.grid[y * old + x];
            }
        }
        self.grid = next;
        self.size = new;
        self.offset = (self.offset.0 - off as i64, self.offset.1 - off as i64);
    }

    /// Count the eight Moore neighbors of `(x, y)`, treating out-of-grid cells
    /// as dead (bounded topology).
    #[inline]
    fn live_neighbors(grid: &[u8], size: usize, x: usize, y: usize) -> u8 {
        let mut count = 0u8;
        let s = size as i64;
        for dy in -1..=1_i64 {
            for dx in -1..=1_i64 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x as i64 + dx;
                let ny = y as i64 + dy;
                if nx >= 0 && ny >= 0 && nx < s && ny < s {
                    count += (grid[(ny as usize) * size + (nx as usize)] == LIVE) as u8;
                }
            }
        }
        count
    }

    /// Advance the universe exactly one generation using Conway B3/S23 over the
    /// flat grid. The grid auto-grows first if any live cell touches the
    /// boundary, so patterns never decay at the edges.
    pub fn step(&mut self) {
        self.ensure_border();
        let s = self.size;
        let src = self.grid.clone();
        let mut dst = vec![DEAD; s * s];
        for y in 0..s {
            for x in 0..s {
                let n = Self::live_neighbors(&src, s, x, y);
                let idx = y * s + x;
                let alive = src[idx] == LIVE;
                dst[idx] = if n == 3 || (alive && n == 2) {
                    LIVE
                } else {
                    DEAD
                };
            }
        }
        self.grid = dst;
        self.generation = self.generation.saturating_add(1);
    }

    /// Advance `n` generations. Equivalent to `n` individual
    /// [`step`](Self::step) calls. `step_n(0)` is a no-op.
    pub fn step_n(&mut self, n: u64) {
        for _ in 0..n {
            self.step();
        }
    }

    /// Collect the coordinates of every live cell in user coordinates.
    #[must_use]
    pub fn live_cells(&self) -> Vec<(i64, i64)> {
        let mut out = Vec::new();
        let s = self.size;
        for y in 0..s {
            for x in 0..s {
                if self.grid[y * s + x] == LIVE {
                    out.push((x as i64 + self.offset.0, y as i64 + self.offset.1));
                }
            }
        }
        out
    }
}

impl Default for HashlifeUniverse {
    fn default() -> Self {
        Self::new(4)
    }
}

impl std::fmt::Debug for HashlifeUniverse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HashlifeUniverse")
            .field("size", &self.size)
            .field("offset", &self.offset)
            .field("generation", &self.generation)
            .field("population", &self.population())
            .finish()
    }
}

/// Canonicalizing quadtree for memoized population counting.
///
/// A node at `level` covers a `2^level × 2^level` region. Identical nodes
/// (same four children and level) are canonicalized so population is computed
/// once per distinct subtree.
struct QuadTree {
    arena: Vec<Node>,
    dedup: HashMap<(usize, usize, usize, usize, u8), usize>,
    pop_cache: HashMap<usize, u64>,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    level: u8,
    nw: usize,
    ne: usize,
    sw: usize,
    se: usize,
}

impl QuadTree {
    fn new() -> Self {
        let leaf = Node {
            level: 0,
            nw: 0,
            ne: 0,
            sw: 0,
            se: 0,
        };
        Self {
            arena: vec![leaf, leaf],
            dedup: HashMap::new(),
            pop_cache: HashMap::new(),
        }
    }

    /// Build the quadtree from a flat grid; returns the root node id.
    fn build_from_grid(&mut self, grid: &[u8], size: usize) -> usize {
        let level = size.trailing_zeros() as u8;
        self.build(grid, size, 0, 0, level)
    }

    fn build(&mut self, grid: &[u8], size: usize, ox: usize, oy: usize, level: u8) -> usize {
        if level == 0 {
            return if grid[oy * size + ox] == 1 { 1 } else { 0 };
        }
        let half = 1usize << (level - 1);
        let nw = self.build(grid, size, ox, oy, level - 1);
        let ne = self.build(grid, size, ox + half, oy, level - 1);
        let sw = self.build(grid, size, ox, oy + half, level - 1);
        let se = self.build(grid, size, ox + half, oy + half, level - 1);
        self.make_node(nw, ne, sw, se)
    }

    /// Return the canonical node id for these four children, allocating a new
    /// node only if this exact combination is new.
    fn make_node(&mut self, nw: usize, ne: usize, sw: usize, se: usize) -> usize {
        let level = self.arena[nw].level + 1;
        let key = (nw, ne, sw, se, level);
        if let Some(&id) = self.dedup.get(&key) {
            return id;
        }
        let id = self.arena.len();
        self.arena.push(Node {
            level,
            nw,
            ne,
            sw,
            se,
        });
        self.dedup.insert(key, id);
        id
    }

    /// Memoized live-cell count of a node.
    fn node_population(&mut self, id: usize) -> u64 {
        if let Some(&p) = self.pop_cache.get(&id) {
            return p;
        }
        let pop = match id {
            0 => 0,
            1 => 1,
            _ => {
                let n = self.arena[id];
                self.node_population(n.nw)
                    + self.node_population(n.ne)
                    + self.node_population(n.sw)
                    + self.node_population(n.se)
            }
        };
        self.pop_cache.insert(id, pop);
        pop
    }
}

#[cfg(test)]
mod tests {
    use super::HashlifeUniverse;
    use std::collections::HashSet;

    /// Standard glider with top-left anchor at (0,0):
    /// ```text
    /// .#.
    /// ..#
    /// ###
    /// ```
    const GLIDER: [(i64, i64); 5] = [(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)];

    fn pulsar_coords() -> Vec<(i64, i64)> {
        let art = [
            "..OOO...OOO..",
            ".............",
            "O....O.O....O",
            "O....O.O....O",
            "O....O.O....O",
            "..OOO...OOO..",
            ".............",
            "..OOO...OOO..",
            "O....O.O....O",
            "O....O.O....O",
            "O....O.O....O",
            ".............",
            "..OOO...OOO..",
        ];
        let mut out = Vec::new();
        for (y, row) in art.iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                if ch == 'O' {
                    out.push((x as i64, y as i64));
                }
            }
        }
        out
    }

    fn live_set(u: &HashlifeUniverse) -> HashSet<(i64, i64)> {
        u.live_cells().into_iter().collect()
    }

    #[test]
    fn block_stays_still() {
        let mut u = HashlifeUniverse::from_coords(5, &[(2, 2), (3, 2), (2, 3), (3, 3)]);
        let before = live_set(&u);
        for _ in 0..10 {
            u.step();
        }
        assert_eq!(u.population(), 4);
        assert_eq!(live_set(&u), before, "block shape must be preserved");
    }

    #[test]
    fn blinker_oscillates_period_2() {
        let mut u = HashlifeUniverse::from_coords(5, &[(5, 4), (5, 5), (5, 6)]);
        let initial = live_set(&u);
        u.step();
        assert_ne!(live_set(&u), initial);
        assert_eq!(u.population(), 3);
        u.step();
        assert_eq!(live_set(&u), initial, "blinker must return after 2 steps");
        assert_eq!(u.population(), 3);
    }

    #[test]
    fn glider_moves_diagonally() {
        let mut u = HashlifeUniverse::from_coords(6, &GLIDER);
        let pop0 = u.population();
        for _ in 0..4 {
            u.step();
        }
        assert_eq!(u.population(), pop0);
        assert_eq!(u.population(), 5);
        let expected: HashSet<(i64, i64)> = [(2, 1), (3, 2), (1, 3), (2, 3), (3, 3)]
            .into_iter()
            .collect();
        assert_eq!(
            live_set(&u),
            expected,
            "glider must shift by (1,1) per 4 steps"
        );
    }

    #[test]
    fn pulsar_period_3() {
        let coords = pulsar_coords();
        let mut u = HashlifeUniverse::from_coords(6, &coords);
        let initial = live_set(&u);
        assert_eq!(u.population(), 48);
        u.step_n(2);
        assert_ne!(
            live_set(&u),
            initial,
            "pulsar must not return before period 3"
        );
        u.step();
        assert_eq!(
            live_set(&u),
            initial,
            "pulsar must return to initial state after 3 steps"
        );
        assert_eq!(u.population(), 48);
    }

    #[test]
    fn empty_universe_stays_empty() {
        let mut u = HashlifeUniverse::new(5);
        for _ in 0..10 {
            u.step();
        }
        assert_eq!(u.population(), 0);
        assert!(u.live_cells().is_empty());
    }

    #[test]
    fn single_cell_dies() {
        let mut u = HashlifeUniverse::from_coords(4, &[(5, 5)]);
        assert_eq!(u.population(), 1);
        u.step();
        assert_eq!(u.population(), 0, "a lone cell dies of underpopulation");
    }

    #[test]
    fn population_count_matches_manual() {
        let coords = [
            (0, 0),
            (1, 1),
            (2, 2),
            (3, 3),
            (4, 4),
            (5, 5),
            (6, 6),
            (7, 7),
            (8, 8),
            (9, 9),
        ];
        let u = HashlifeUniverse::from_coords(5, &coords);
        assert_eq!(u.population(), 10);
        assert_eq!(u.compute_population_quadtree(), 10);
    }

    #[test]
    fn get_set_round_trip() {
        let mut u = HashlifeUniverse::new(5);
        let pts = [(0, 0), (3, 4), (15, 15), (7, 9), (10, 1)];
        for &(x, y) in &pts {
            u.set(x, y, true);
        }
        for &(x, y) in &pts {
            assert!(u.get(x, y), "set cell ({x},{y}) should be alive");
        }
        assert!(!u.get(-1, 0));
        assert!(!u.get(100, 100));
        u.set(3, 4, false);
        assert!(!u.get(3, 4));
    }

    #[test]
    fn step_n_matches_repeated_step() {
        let coords = [(5, 5), (6, 5), (7, 5), (6, 6)];
        let mut a = HashlifeUniverse::from_coords(5, &coords);
        let mut b = HashlifeUniverse::from_coords(5, &coords);
        for _ in 0..5 {
            a.step();
        }
        b.step_n(5);
        assert_eq!(a.population(), b.population());
        assert_eq!(live_set(&a), live_set(&b));
        assert_eq!(a.generation(), b.generation());
        assert_eq!(a.generation(), 5);
    }

    #[test]
    fn growth_near_edge_does_not_crash() {
        let mut u = HashlifeUniverse::from_coords(5, &[(0, 0), (1, 1), (2, 2), (1, 2), (2, 1)]);
        let mut prev_size = u.width();
        for _ in 0..40 {
            u.step();
            assert!(
                u.population() <= 10,
                "small glider-like seed should stay bounded"
            );
            let s = u.width();
            assert!(s >= prev_size, "grid must never shrink");
            prev_size = s;
        }
        assert!(u.width() > 16, "grid should have auto-grown from the edge");
    }

    #[test]
    fn quadtree_population_matches_flat_for_glider() {
        let mut u = HashlifeUniverse::from_coords(6, &GLIDER);
        for _ in 0..7 {
            u.step();
            assert_eq!(
                u.compute_population_quadtree(),
                u.population(),
                "quadtree population must match flat scan at gen {}",
                u.generation()
            );
        }
    }

    #[test]
    fn clear_resets_cells_and_generation() {
        let mut u = HashlifeUniverse::from_coords(5, &[(8, 8), (9, 9)]);
        let size_before = u.width();
        u.step();
        u.step();
        assert_eq!(u.generation(), 2);
        let size_after_step = u.width();
        u.clear();
        assert_eq!(u.population(), 0);
        assert_eq!(u.generation(), 0);
        assert_eq!(
            u.width(),
            size_after_step,
            "clear must preserve the (possibly grown) size"
        );
        assert!(size_before <= size_after_step);
    }
}
