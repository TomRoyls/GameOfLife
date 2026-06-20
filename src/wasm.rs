//! WebAssembly bindings for the `conway` engine.
//!
//! Only compiled for `wasm32` targets. Exposes [`WasmUniverse`] via
//! `wasm_bindgen` so the full simulation can be driven from JavaScript
//! in a browser or Node.js.
//!
//! ## Building
//!
//! ```sh
//! rustup target add wasm32-unknown-unknown
//! cargo build --target wasm32-unknown-unknown --release
//! wasm-bindgen target/wasm32-unknown-unknown/release/conway.wasm --out-dir pkg/
//! ```
//!
//! ## JavaScript usage
//!
//! ```js
//! import { WasmUniverse } from './pkg/conway.js';
//! const u = WasmUniverse.new(60, 20);
//! u.stamp_pattern("glider");
//! for (let i = 0; i < 100; i++) u.step();
//! console.log(u.population());
//! const cells = u.cells(); // Uint8Array of 0/1
//! ```

use wasm_bindgen::prelude::*;

use crate::engine::Universe;
use crate::pattern::Pattern;

// --- console bindings for the panic hook ----------------------------------

#[wasm_bindgen]
extern "C" {
    /// `console.error` binding so panics surface in the browser dev-tools.
    #[wasm_bindgen(js_namespace = console)]
    fn error(msg: &str);
}

/// Install a panic hook that forwards panic messages to `console.error`.
///
/// Call once at startup (the `#[wasm_bindgen(start)]` attribute on
/// [`set_panic_hook`] below does this automatically). Without this, a panic
/// in wasm is silent — the module just returns a trap.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        error(&format!("conway panic: {info}"));
    }));
}

/// Entry point invoked by the wasm runtime when the module is instantiated.
/// Installs the panic hook so subsequent panics are visible in the console.
#[wasm_bindgen(start)]
pub fn _start() {
    install_panic_hook();
}

// --- WasmUniverse --------------------------------------------------------

/// A Conway's Game of Life universe accessible from JavaScript.
///
/// Wraps the pure-Rust [`Universe`] engine. All cell state lives in wasm
/// linear memory; methods are the bridge for JS to read/write/step it.
///
/// Cells are addressed `(x, y)` where `x` is the column `[0, width)` and
/// `y` is the row `[0, height)`. The topology is toroidal (edges wrap).
#[wasm_bindgen]
pub struct WasmUniverse {
    inner: Universe,
}

#[wasm_bindgen]
impl WasmUniverse {
    /// Create an all-dead universe of the given dimensions.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            inner: Universe::new(width, height),
        }
    }

    /// Advance the simulation by one generation (Conway B3/S23).
    pub fn step(&mut self) {
        self.inner.step();
    }

    /// Advance the simulation by `n` generations.
    pub fn step_n(&mut self, n: u32) {
        self.inner.step_n(n);
    }

    /// Read a single cell. Returns `false` for out-of-bounds coordinates.
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.inner.get(x, y)
    }

    /// Set a single cell to alive (`true`) or dead (`false`).
    pub fn set(&mut self, x: usize, y: usize, alive: bool) {
        self.inner.set(x, y, alive);
    }

    /// Toggle a single cell and return the new state.
    pub fn toggle(&mut self, x: usize, y: usize) -> bool {
        let was_alive = self.inner.get(x, y);
        self.inner.set(x, y, !was_alive);
        !was_alive
    }

    /// Clear all cells (set every cell to dead).
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    /// Universe width in cells.
    #[must_use]
    pub fn width(&self) -> usize {
        self.inner.width()
    }

    /// Universe height in cells.
    #[must_use]
    pub fn height(&self) -> usize {
        self.inner.height()
    }

    /// Current live-cell count.
    #[must_use]
    pub fn population(&self) -> usize {
        self.inner.population()
    }

    /// Current generation number (starts at 0, increments per `step`).
    #[must_use]
    pub fn generation(&self) -> u64 {
        self.inner.generation()
    }

    /// True when no cells are alive.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Return a flat `Uint8Array` of `width * height` bytes, one per cell.
    ///
    /// Each byte is `1` for alive, `0` for dead. Row-major: index `y * width + x`.
    /// JavaScript receives this as a `Uint8Array` view (zero-copy where possible).
    #[must_use]
    pub fn cells(&self) -> Vec<u8> {
        let w = self.inner.width();
        let h = self.inner.height();
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                out.push(if self.inner.get(x, y) { 1 } else { 0 });
            }
        }
        out
    }

    /// Render the grid as a string using the given alive/dead characters,
    /// one row per line. Useful for debugging or a `<pre>`-based display.
    #[must_use]
    pub fn render(&self, alive_char: char, dead_char: char) -> String {
        let w = self.inner.width();
        let h = self.inner.height();
        let mut out = String::with_capacity((w + 1) * h);
        for y in 0..h {
            for x in 0..w {
                out.push(if self.inner.get(x, y) {
                    alive_char
                } else {
                    dead_char
                });
            }
            out.push('\n');
        }
        out
    }

    /// Stamp a built-in pattern by name at the given offset.
    ///
    /// Returns `true` on success, `false` if the name is unknown.
    /// Names are the same as the CLI `--pattern` flag: "glider", "block",
    /// "blinker", "pulsar", "gosper-gun", "acorn", etc.
    pub fn stamp_pattern(&mut self, name: &str, x: usize, y: usize) -> bool {
        match Pattern::find(name) {
            Some(p) => {
                let coords: Vec<(usize, usize)> = p.coords();
                self.inner.stamp(&coords, x, y);
                true
            }
            None => false,
        }
    }

    /// Convenience: stamp a glider at the top-left corner.
    pub fn stamp_glider(&mut self) {
        self.stamp_pattern("glider", 0, 0);
    }

    /// Return the list of available pattern names (newline-separated).
    #[must_use]
    pub fn pattern_names() -> String {
        Pattern::all()
            .iter()
            .map(|p| p.name)
            .collect::<Vec<_>>()
            .join("\n")
    }
}
