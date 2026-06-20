# conway

Terminal Conway's Game of Life in Rust, built around a pure-functional rules core
with a thin crossterm rendering shell.

## Quick start

```sh
cargo run --release -- --pattern glider
```

Controls (while running):

| Key          | Action                                       |
|--------------|----------------------------------------------|
| `Space`      | Pause / resume the simulation                |
| `n` / `→`    | Single-step one generation (when paused)     |
| `+` / `=`    | Speed up (shorter tick, floor 10ms)          |
| `-` / `_`    | Slow down (longer tick, ceiling 1000ms)      |
| `r`          | Reset to the seed pattern                    |
| `c`          | Clear the universe (all dead)                |
| `?` / `h`    | Toggle an in-app help overlay                |
| `q` / `Esc`  | Quit                                         |
| `Ctrl-C`     | Quit (works even when paused)                |

## Patterns

Run `cargo run -- --list` to see them all (grouped by category), or
`cargo run -- --list --category oscillator` to filter. Highlights:

| Pattern          | Type        | Notes                                                |
|------------------|-------------|------------------------------------------------------|
| `glider`         | spaceship   | Smallest spaceship; moves diagonally at c/4.         |
| `lwss`           | spaceship   | Lightweight spaceship; horizontal at c/2.            |
| `pulsar`         | oscillator  | Period-3 on 48 cells.                                |
| `gosper-gun`     | gun         | Emits a glider every 30 generations.                 |
| `acorn`          | methuselah  | 7 cells → 5206 generations to stabilize.             |
| `rpentomino`     | methuselah  | 5 cells → 1103 generations to stabilize.             |
| `diehard`        | methuselah  | 7 cells → vanishes after exactly 130 generations.    |
| `herschel`       | methuselah  | 7 cells → 128 generations; key signal in Life logic. |
| `pre-pulsar`     | predecessor | Evolves into the pulsar in one generation.           |

Categories: `still-life` (block, beehive, loaf, boat, ship, tub, pond),
`oscillator` (blinker, toad, beacon, pulsar), `spaceship` (glider, lwss),
`gun` (gosper-gun), `methuselah` (acorn, rpentomino, diehard, herschel),
`predecessor` (pre-pulsar).

## CLI options

```
-p, --pattern <NAME>     Pattern to seed (default: glider)
-W, --width <N>          Universe width in cells (default: 60)
-H, --height <N>         Universe height in cells (default: 20)
-s, --speed-ms <MS>      Milliseconds between generations (default: 80)
-g, --generations <N>    Stop after N generations; 0 = forever (default: 0)
    --alive <CHAR>       Glyph for live cells (default: █)
    --dead <CHAR>        Glyph for dead cells (default: space)
    --list               List patterns and exit
    --random             Seed every cell alive with probability --density
    --density <F>        Per-cell alive probability for --random (default: 0.3)
    --load <PATH>        Load an RLE file (auto-detects rule= from header unless --rule is set)
    --save <PATH>        Save the final live cells to an RLE file on exit
    --rotate <DEG>       Rotate the seed 0/90/180/270° clockwise (default: 0)
    --flip <AXIS>        Flip the seed: "h", "v", or "hv" (default: none)
    --seed <N>           Reproducible random seed (only meaningful with --random)
    --color-alive <NAME> Foreground color for live cells (e.g. "green", "bright-cyan")
    --validate <PATH>    Parse an RLE file, print population + bounding box, exit
    --category <NAME>    Filter --list to one category (still-life|oscillator|spaceship|gun|methuselah|predecessor)
    --rule <RULE>        Cellular automaton rule in Bxx/Sxx notation (default: B3/S23)
```

Seed precedence: `--random` > `--load` > `--pattern`.
Transforms (`--rotate`, `--flip`) apply to non-random seeds in order: rotate, then flip.

Examples:

```sh
cargo run --release -- --pattern gosper-gun --width 80 --height 40 --speed-ms 40
cargo run --release -- --pattern acorn --width 80 --height 40 --generations 6000
cargo run --release -- --pattern pulsar --alive O --dead .
cargo run --release -- --random --density 0.25 --width 100 --height 40
cargo run --release -- --load my-pattern.rle --width 80 --height 30 --save out.rle
cargo run --release -- --pattern glider --rotate 90 --flip h
cargo run --release -- --random --seed 42 --density 0.3 --width 80 --height 30
cargo run --release -- --pattern pulsar --color-alive bright-cyan
cargo run --release -- --validate downloaded-pattern.rle
cargo run --release -- --list --category oscillator
cargo run --release -- --random --density 0.4 --rule B36/S23  # HighLife
cargo run --release -- --pattern glider --rule B2/S            # Seeds
```

The RLE format is compatible with [Golly](https://golly.sourceforge.net/) and
[LifeWiki](https://conwaylife.com/wiki/) so patterns can be exchanged freely.

## Architecture

The project is deliberately layered so the simulation logic has no I/O
dependencies and is fully unit-testable.

```
src/
├── engine.rs    Pure rules: Universe struct, step(), neighbor counting, random
├── pattern.rs   Pattern definitions as ASCII art + parser
├── rle.rs       RLE pattern format parser/writer (Golly-compatible)
├── transform.rs Pure geometric transforms: rotate_cw/ccw/180, flip_h/v
├── render.rs    Pure render_to_string() + thin TerminalRenderer<W> writer
├── cli.rs       clap-derive CLI definition (help text comes from these docs)
├── lib.rs       Re-exports for library use
└── main.rs      Terminal setup, animation loop, event polling, save/load glue
```

### Design choices

- **Toroidal topology.** Edges wrap on both axes so gliders don't decay when
  they cross the boundary. This keeps long-running patterns stable.
- **Pure core + thin shell.** `engine`, `pattern`, and `rle` have no I/O.
  `render` splits a pure `render_to_string` from a `TerminalRenderer<W: Write>`
  that only emits crossterm cursor/write commands. The main loop owns raw-mode
  setup and event polling.
- **Terminal guard via `Drop`.** Raw mode, alt screen, and cursor hide are
  restored unconditionally on function exit, including panic paths.
- **`event::poll(sleep)` as both timer and input drain.** Avoids a separate
  sleep + poll pair; the loop is responsive to quit keys without busy-waiting.
- **Double-buffered step + cached population.** `Universe::step()` writes into
  a reused back-buffer (no per-generation allocation) and recounts the live
  population in the same pass, so `population()` and `is_empty()` are O(1).
- **RLE interop.** Patterns can be loaded from and saved to the standard RLE
  format, with cells normalized to the origin on save for compact files.

### Custom rules

The `--rule` flag accepts any Life-like rule in Bxx/Sxx notation:

| Rule           | Notation          | Description                              |
|----------------|-------------------|------------------------------------------|
| Conway Life    | `B3/S23`          | Standard Conway's Game of Life (default) |
| HighLife       | `B36/S23`         | Adds replicator patterns                 |
| Day & Night    | `B3678/S34678`    | Symmetric on/off dynamics                |
| Seeds          | `B2/S`            | Every cell dies each generation          |
| Maze           | `B3/S12345`       | Generates maze-like structures           |
| Replicator     | `B1357/S1357`     | Every pattern self-replicates            |

### Tests

```sh
cargo test
```

251 tests covering: still lifes (block, beehive, loaf, boat, ship, tub,
pond), oscillators (blinker, toad, beacon, pulsar), spaceships, toroidal
wrap, stamping/clipping (coords, ASCII art, paste_from), pattern parsing &
categorization, RLE parse/write round-trips, fuzz-style parser robustness
(arbitrary bytes, huge counts, large coords), random seeding determinism,
reproducible-seed contract, population-cache consistency, double-buffered
step stability, generation tracking, DRY step() delegation to
step_with_rule, neighbor-count fast-path optimization, custom CA rules
(Conway, HighLife, Seeds, Day&Night, Maze, Replicator) with parser +
named constructors + Hash derive, cell toggle, snapshot summaries,
key-handler dispatch, terminal dimension validation, geometric transforms
(rotate/flip invariants), color/rotate/flip/category/rule CLI parsers with
full coverage of every documented color name, `--validate` RLE file
checks, categorized `--list` formatting with filter support,
typo-suggestion heuristic, renderer color-path output, region extraction
(`copy_region`), universe composition (`paste_from`), cycle detection
(`step_until_cycle`), density/bounding-box/hash/generation analysis APIs,
and integration tests exercising the full public API end-to-end.

### Benchmarks

```sh
cargo bench --bench step
cargo bench --bench render
```

Criterion benchmarks at 20×20, 100×100, and 500×500 sizes provide a stable
baseline for measuring the impact of future performance work (bit-packed
storage, incremental rendering, etc.).

### Examples

```sh
cargo run --release --example glider_walk       # 8 generations of a glider
cargo run --release --example rle_roundtrip     # pulsar → RLE → universe
cargo run --release --example random_soup       # seeded random soup, 20 steps
cargo run --release --example cycle_detection   # detect cycle period for 6 patterns
cargo run --release --example custom_rules      # Conway vs HighLife vs Seeds
```

`glider_walk` stamps a glider and prints the universe each step — a minimal
demonstration of the library API without the TUI. `rle_roundtrip` shows the
`Universe::to_rle` / `from_rle` symmetric API and the origin-normalization
behavior. `random_soup` exercises `Universe::random` with a fixed seed and
doubles as a smoke test of the reproducibility contract. `cycle_detection`
runs `step_until_cycle` on six patterns (block, blinker, toad, pulsar, glider,
acorn) and prints the detected cycle generation, bounding box, and density.

## License

MIT
