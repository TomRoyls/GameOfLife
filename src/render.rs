//! Terminal rendering for `Universe`, split into a pure formatter and a thin
//! crossterm-backed writer. The pure half is unit-tested; the writer half is
//! intentionally minimal so the only side effects are cursor moves and writes.

use std::io::Write;

use crossterm::{
    cursor,
    style::{Color, Print, ResetColor, SetForegroundColor},
    terminal::{self, ClearType},
    QueueableCommand,
};

use crate::engine::Universe;

/// Render a universe to a string with the given glyphs and a trailing newline
/// per row. Pure and deterministic; the renderer module's tests exercise this.
pub fn render_to_string(universe: &Universe, alive: char, dead: char) -> String {
    let w = universe.width();
    let h = universe.height();
    let cap = (w + 1) * h;
    let mut out = String::with_capacity(cap);
    let cells = universe.cells();
    for y in 0..h {
        let row = &cells[y * w..(y + 1) * w];
        for &cell in row {
            out.push(if cell { alive } else { dead });
        }
        out.push('\n');
    }
    out
}

/// Stateful terminal writer that knows how to redraw a universe in place by
/// moving the cursor rather than scrolling. Owns the output writer so it can
/// flush at frame boundaries.
pub struct TerminalRenderer<W: Write> {
    out: W,
    alive: char,
    dead: char,
    /// When set, emitted before each frame and reset after. Spaces (dead
    /// cells) show the terminal background regardless of this color.
    color: Option<Color>,
}

impl<W: Write> TerminalRenderer<W> {
    pub fn new(out: W, alive: char, dead: char) -> Self {
        Self {
            out,
            alive,
            dead,
            color: None,
        }
    }

    /// Builder-style setter for the live-cell foreground color. The renderer
    /// wraps every full-frame write in `SetForegroundColor` / `ResetColor`,
    /// so callers don't need to manage color state themselves.
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Borrow the underlying writer. Useful for the runner to print status
    /// lines below the live grid without taking ownership of the renderer.
    pub fn writer_mut(&mut self) -> &mut W {
        &mut self.out
    }

    /// Move cursor to top-left and redraw the full frame.
    pub fn draw_full(&mut self, universe: &Universe) -> std::io::Result<()> {
        let frame = render_to_string(universe, self.alive, self.dead);
        self.out.queue(cursor::MoveTo(0, 0))?;
        if let Some(color) = self.color {
            self.out.queue(SetForegroundColor(color))?;
        }
        self.out.queue(Print(frame))?;
        if self.color.is_some() {
            self.out.queue(ResetColor)?;
        }
        self.out.flush()
    }

    /// Clear screen and reset cursor. Used at startup before the first frame.
    pub fn clear(&mut self) -> std::io::Result<()> {
        self.out.queue(terminal::Clear(ClearType::All))?;
        self.out.queue(cursor::MoveTo(0, 0))?;
        self.out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn universe_from_art(art: &str, width: usize, height: usize) -> Universe {
        let mut u = Universe::new(width, height);
        for (y, line) in art.lines().enumerate() {
            for (x, ch) in line.chars().enumerate() {
                if x < width && y < height && (ch == 'O' || ch == '#') {
                    u.set(x, y, true);
                }
            }
        }
        u
    }

    #[test]
    fn render_to_string_uses_alive_and_dead_glyphs() {
        // 3x2 universe, blinker on top row.
        // ###
        // ...
        let u = universe_from_art("###\n...", 3, 2);
        let rendered = render_to_string(&u, '#', '.');
        assert_eq!(rendered, "###\n...\n");
    }

    #[test]
    fn render_to_string_accepts_custom_glyphs() {
        let u = universe_from_art("O.O\n...", 3, 2);
        let rendered = render_to_string(&u, 'X', ' ');
        assert_eq!(rendered, "X X\n   \n");
    }

    #[test]
    fn render_to_string_empty_universe_is_all_dead() {
        let u = Universe::new(4, 3);
        let rendered = render_to_string(&u, '#', '.');
        assert_eq!(rendered, "....\n....\n....\n");
    }

    #[test]
    fn render_to_string_trailing_newline_per_row() {
        let u = Universe::new(2, 2);
        let rendered = render_to_string(&u, '#', '.');
        assert_eq!(rendered.matches('\n').count(), 2);
    }

    #[test]
    fn renderer_writes_draw_full_to_writer() {
        let u = universe_from_art("O.\n.O", 2, 2);
        let mut buf: Vec<u8> = Vec::new();
        {
            let mut r = TerminalRenderer::new(&mut buf, '#', '.');
            r.draw_full(&u).unwrap();
        }
        // The buffer should contain the frame text somewhere; crossterm escape
        // sequences precede it. We just check the tail end matches the frame.
        let s = String::from_utf8(buf).unwrap();
        assert!(s.ends_with("#.\n.#\n"), "got: {s:?}");
    }

    #[test]
    fn draw_full_omits_color_codes_when_color_is_none() {
        let u = universe_from_art("O.", 2, 1);
        let mut buf: Vec<u8> = Vec::new();
        {
            let mut r = TerminalRenderer::new(&mut buf, '#', '.');
            r.draw_full(&u).unwrap();
        }
        let s = String::from_utf8(buf).unwrap();
        // Crossterm still emits cursor-move CSIs (e.g. "\x1b[1;1H"); we only
        // care that no SGR color codes are emitted. Foreground 256-color is
        // "\x1b[38;5;Nm" and reset is "\x1b[0m"; both must be absent.
        assert!(
            !s.contains("38;5;"),
            "no foreground color code should be emitted when color is None: {s:?}"
        );
        assert!(
            !s.contains("\x1b[0m"),
            "no ResetColor should be emitted when color is None: {s:?}"
        );
    }

    #[test]
    fn draw_full_emits_set_foreground_and_reset_when_color_is_some() {
        let u = universe_from_art("O.", 2, 1);
        let mut buf: Vec<u8> = Vec::new();
        {
            let mut r = TerminalRenderer::new(&mut buf, '#', '.').with_color(Color::Green);
            r.draw_full(&u).unwrap();
        }
        let s = String::from_utf8(buf).unwrap();
        // crossterm emits Green as the 256-color code "\x1b[38;5;10m".
        // ResetColor emits "\x1b[0m". Both must appear, in that order.
        let green = "\x1b[38;5;10m";
        let reset = "\x1b[0m";
        let set_idx = s
            .find(green)
            .unwrap_or_else(|| panic!("missing SetForegroundColor(Green)={green:?}: {s:?}"));
        let reset_idx = s
            .find(reset)
            .unwrap_or_else(|| panic!("missing ResetColor={reset:?}: {s:?}"));
        assert!(
            set_idx < reset_idx,
            "SetForegroundColor must precede ResetColor: {s:?}"
        );
    }

    #[test]
    fn with_color_builder_returns_modified_renderer() {
        let mut buf: Vec<u8> = Vec::new();
        // The color field is private; we verify via the observable effect by
        // drawing and inspecting the escape sequence. CSI 38;5;9 m = Red.
        let u = Universe::new(1, 1);
        {
            let mut r = TerminalRenderer::new(&mut buf, '#', '.').with_color(Color::Red);
            let _ = r.draw_full(&u);
        }
        let s = String::from_utf8(buf).unwrap();
        assert!(
            s.contains("\x1b[38;5;9m"),
            "with_color(Red) should emit CSI 38;5;9 m: {s:?}"
        );
    }
}
