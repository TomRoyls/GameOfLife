use std::io::{self, Write};
use std::time::Duration;

use clap::Parser;
use crossterm::cursor;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use crossterm::style::Print;
use crossterm::terminal::{self as term};
use crossterm::QueueableCommand;
use rand::rngs::StdRng;
use rand::SeedableRng;

use conway::pattern::Category;
use conway::rle::parse as parse_rle;
use conway::transform::{flip_h, flip_v, rotate_180, rotate_ccw, rotate_cw};
use conway::{Pattern, TerminalRenderer, Universe};

mod cli;

fn main() {
    let args = cli::Cli::parse();

    if args.list {
        print!("{}", format_pattern_list_filtered(args.category.as_ref()));
        return;
    }

    if let Some(path) = &args.validate {
        std::process::exit(run_validate(path));
    }

    if args.density < 0.0 || args.density > 1.0 {
        eprintln!(
            "error: --density must be in [0.0, 1.0], got {}",
            args.density
        );
        std::process::exit(2);
    }

    if let Ok((cols, rows)) = term::size() {
        if !dimensions_fit_universe(cols, rows, args.width, args.height) {
            eprintln!(
                "warning: universe ({}x{}) may not fit in terminal ({}x{});",
                args.width, args.height, cols, rows
            );
            eprintln!(
                "         need {} cols + {} rows (grid + status + help + margin).",
                args.width,
                args.height + 3
            );
        }
    }

    let mut args = args;

    // Seed precedence: --random > --load > --pattern. Resolve the higher-priority
    // source and skip resolution of lower ones so unknown patterns don't error
    // when the user explicitly asked for something else.
    let loaded_coords: Option<Vec<(usize, usize)>> = if args.random {
        None
    } else if let Some(path) = &args.load {
        match read_rle_file(path) {
            Ok(coords) => {
                // Auto-detect the CA rule from the RLE header when --rule
                // is not explicitly set.
                if args.rule.is_none() {
                    if let Ok(text) = std::fs::read_to_string(path) {
                        if let Some(rle_rule) = conway::rle::extract_rule(&text) {
                            eprintln!("note: using rule {rle_rule} from {path}");
                            args.rule = Some(rle_rule);
                        }
                    }
                }
                Some(coords)
            }
            Err(e) => {
                eprintln!("error: could not load RLE from {path}: {e}");
                std::process::exit(2);
            }
        }
    } else {
        None
    };

    let pattern: Option<&'static Pattern> = if args.random || loaded_coords.is_some() {
        None
    } else {
        match Pattern::find(&args.pattern) {
            Some(p) => Some(p),
            None => {
                eprintln!("error: unknown pattern '{}'", args.pattern);
                let names: Vec<&str> = Pattern::all().iter().map(|p| p.name).collect();
                let suggestions = suggest_similar(&args.pattern, &names);
                if !suggestions.is_empty() {
                    eprintln!(
                        "did you mean: {}?",
                        suggestions
                            .iter()
                            .map(|s| format!("'{s}'"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
                eprintln!();
                eprintln!("Available patterns (use --list for details):");
                for p in Pattern::all() {
                    eprintln!("  {}", p.name);
                }
                std::process::exit(2);
            }
        }
    };

    if let Err(e) = run(pattern, loaded_coords, &args) {
        let _ = io::stdout().queue(cursor::Show);
        let _ = io::stdout().flush();
        let _ = term::disable_raw_mode();
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

/// Pure check: does the terminal (cols x rows) have room for the universe
/// (width x height) plus the status line, optional help overlay, and a
/// one-row margin? Returns false when the display will be corrupted.
fn dimensions_fit_universe(cols: u16, rows: u16, width: usize, height: usize) -> bool {
    // u32 comparison avoids u16 overflow when width/height are near usize::MAX
    // on 16-bit targets and is a no-op on wider ones.
    let cols_ok = (width as u32) <= cols as u32;
    let rows_needed = (height as u32).saturating_add(3);
    let rows_ok = rows_needed <= rows as u32;
    cols_ok && rows_ok
}

/// What the main loop should do after consuming a key event.
#[derive(Debug, PartialEq, Eq)]
enum Action {
    /// Tear down and exit cleanly.
    Quit,
    /// Keep running; `UiState` has already been mutated to reflect the request.
    Continue,
}

/// Mutable runtime state for the animation loop, kept separate from the
/// `Universe` so that `handle_key` stays pure and unit-testable.
#[derive(Debug, Clone, PartialEq, Eq)]
struct UiState {
    paused: bool,
    sleep_ms: u64,
    show_help: bool,
    /// Set by `n`/Right; the loop consumes this to step exactly once even while paused.
    step_request: bool,
    /// Set by `r`; the loop rebuilds the universe from the seed pattern.
    reset_request: bool,
    /// Set by `c`; the loop wipes all cells without reseeding.
    clear_request: bool,
    /// Set by Tab/BackTab; +1 = next pattern, -1 = previous, 0 = no cycle.
    /// Consumed by the loop after draining events.
    cycle_pattern: i32,
}

impl UiState {
    fn from_args(args: &cli::Cli) -> Self {
        Self {
            paused: false,
            sleep_ms: args.speed_ms,
            show_help: false,
            step_request: false,
            reset_request: false,
            clear_request: false,
            cycle_pattern: 0,
        }
    }
}

/// Toggle the cell at the mouse click position. Left-click toggles;
/// other buttons and movement events are ignored. Clicks outside the
/// universe bounds (e.g. on the status line) are silently dropped.
fn handle_mouse(mouse: &MouseEvent, universe: &mut Universe) {
    if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
        let x = mouse.column as usize;
        let y = mouse.row as usize;
        if x < universe.width() && y < universe.height() {
            universe.toggle(x, y);
        }
    }
}

/// Map one key event to an `Action` and apply side effects to `state`.
///
/// Pure with respect to the outside world: the only mutation is to `state`.
/// The main loop interprets the request flags after draining all events for
/// the current tick.
fn handle_key(key: &KeyEvent, state: &mut UiState) -> Action {
    // Ignore release/repeat events so a held key fires exactly once per press.
    if key.kind != KeyEventKind::Press {
        return Action::Continue;
    }
    // Ctrl-C quits even though plain 'c' clears; the modifier distinguishes them.
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return Action::Quit;
    }
    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => Action::Quit,
        KeyCode::Char(' ') => {
            state.paused = !state.paused;
            Action::Continue
        }
        KeyCode::Char('n') | KeyCode::Right => {
            // Stepping only fires when paused. When running, the tick timer
            // already advances the simulation and a manual step would skip a beat.
            if state.paused {
                state.step_request = true;
            }
            Action::Continue
        }
        // Both '+' and '=' (the unshifted plus on US layouts) speed up.
        KeyCode::Char('+') | KeyCode::Char('=') => {
            state.sleep_ms = state.sleep_ms.saturating_sub(10).max(10);
            Action::Continue
        }
        // Both '-' and '_' (the shifted minus) slow down.
        KeyCode::Char('-') | KeyCode::Char('_') => {
            state.sleep_ms = state.sleep_ms.saturating_add(10).min(1000);
            Action::Continue
        }
        KeyCode::Char('r') => {
            state.reset_request = true;
            Action::Continue
        }
        KeyCode::Char('c') => {
            state.clear_request = true;
            Action::Continue
        }
        KeyCode::Char('?') | KeyCode::Char('h') => {
            state.show_help = !state.show_help;
            Action::Continue
        }
        // Tab cycles to the next built-in pattern; BackTab (Shift+Tab) to the
        // previous. The loop resolves the index and reseeds. No-op in
        // --random or --load mode (pattern is None there).
        KeyCode::Tab => {
            state.cycle_pattern = state.cycle_pattern.saturating_add(1);
            Action::Continue
        }
        KeyCode::BackTab => {
            state.cycle_pattern = state.cycle_pattern.saturating_sub(1);
            Action::Continue
        }
        _ => Action::Continue,
    }
}

fn run(
    mut pattern: Option<&'static Pattern>,
    loaded_coords: Option<Vec<(usize, usize)>>,
    args: &cli::Cli,
) -> io::Result<()> {
    let mut stdout = io::stdout();

    // Raw mode + alt screen + hidden cursor. The guard restores everything on
    // drop, including panic paths, so the user is never left in a broken term.
    term::enable_raw_mode()?;
    stdout.queue(term::EnterAlternateScreen)?;
    stdout.queue(EnableMouseCapture)?;
    stdout.queue(cursor::Hide)?;
    stdout.flush()?;

    struct TerminalGuard;
    impl Drop for TerminalGuard {
        fn drop(&mut self) {
            let mut out = io::stdout();
            let _ = out.queue(DisableMouseCapture);
            let _ = out.queue(term::LeaveAlternateScreen);
            let _ = out.queue(cursor::Show);
            let _ = out.flush();
            let _ = term::disable_raw_mode();
        }
    }
    let _guard = TerminalGuard;

    let mut universe = seed_universe(pattern, loaded_coords.as_deref(), args);

    let mut renderer = TerminalRenderer::new(&mut stdout, args.alive, args.dead);
    if let Some(color) = args.color_alive {
        renderer = renderer.with_color(color);
    }
    renderer.clear()?;

    let mut ui = UiState::from_args(args);
    let max_gen = args.generations;
    let rule = args.rule;

    draw_frame_and_status(
        &mut renderer,
        pattern,
        &universe,
        universe.generation(),
        &ui,
        args,
    )?;

    loop {
        // event::poll blocks for up to `sleep_ms`, doubling as the tick timer
        // and the input drain. When a key arrives we drain ALL pending events
        // so a burst (e.g. a held key) is collapsed into a single tick instead
        // of queueing up across frames.
        if event::poll(Duration::from_millis(ui.sleep_ms))? {
            while event::poll(Duration::from_secs(0))? {
                match event::read()? {
                    Event::Key(key) => {
                        if handle_key(&key, &mut ui) == Action::Quit {
                            save_if_requested(args, &universe)?;
                            return finish(renderer, args);
                        }
                    }
                    Event::Mouse(mouse) => {
                        handle_mouse(&mouse, &mut universe);
                    }
                    // On resize, clear so old artifacts don't bleed into the
                    // next frame; the regular redraw at the top of the loop
                    // re-anchors the cursor at (0, 0) automatically.
                    Event::Resize(_, _) => {
                        renderer.clear()?;
                    }
                    _ => {}
                }
            }
        }

        // Resolve pattern cycle requests (Tab / BackTab). Only active for
        // built-in patterns; --random and --load seeds have no cycle target.
        if ui.cycle_pattern != 0 {
            if let Some(p) = pattern {
                let all = Pattern::all();
                if let Some(idx) = all.iter().position(|&q| q.name == p.name) {
                    let len = all.len();
                    let new_idx = if ui.cycle_pattern > 0 {
                        (idx + 1) % len
                    } else {
                        (idx + len - 1) % len
                    };
                    pattern = Some(&all[new_idx]);
                    universe = seed_universe(pattern, None, args);
                    ui.paused = false;
                }
            }
            ui.cycle_pattern = 0;
        }

        // Consume request flags before stepping so the next frame reflects them.
        // Reset wins over clear: if the user mashed both, we reseed from scratch.
        if ui.reset_request {
            universe = seed_universe(pattern, loaded_coords.as_deref(), args);
            ui.paused = false;
            ui.reset_request = false;
            ui.clear_request = false;
            ui.step_request = false;
        } else if ui.clear_request {
            universe.clear();
            ui.clear_request = false;
            ui.step_request = false;
        }

        // Step either because we're running, or because the user asked for one
        // tick while paused. step_request is always consumed.
        let should_step = !ui.paused || ui.step_request;
        if should_step {
            match &rule {
                Some(r) => universe.step_with_rule(r),
                None => universe.step(),
            }
            ui.step_request = false;
        }

        draw_frame_and_status(
            &mut renderer,
            pattern,
            &universe,
            universe.generation(),
            &ui,
            args,
        )?;

        if max_gen > 0 && universe.generation() >= max_gen {
            break;
        }
        if universe.is_empty() {
            break;
        }
    }

    save_if_requested(args, &universe)?;
    finish(renderer, args)
}

/// Produce the initial universe for the chosen seed mode.
///
/// Precedence matches `main`: `--random` first, then loaded coords, then the
/// named pattern. For non-random seeds, `--rotate` and `--flip` are applied
/// to the resulting coordinates before stamping onto the universe.
fn seed_universe(
    pattern: Option<&'static Pattern>,
    loaded_coords: Option<&[(usize, usize)]>,
    args: &cli::Cli,
) -> Universe {
    if args.random {
        // --seed makes the soup reproducible; without it we use system entropy
        // so each run (and each 'r' reset) re-rolls.
        let mut rng = match args.seed {
            Some(n) => StdRng::seed_from_u64(n),
            None => StdRng::from_entropy(),
        };
        Universe::random(args.width, args.height, args.density, &mut rng)
    } else {
        let base: Vec<(usize, usize)> = if let Some(coords) = loaded_coords {
            coords.to_vec()
        } else {
            let p = pattern.expect("non-random mode requires a resolved pattern");
            p.coords()
        };
        let transformed = apply_transforms(&base, args);
        let mut u = Universe::new(args.width, args.height);
        u.stamp(&transformed, 0, 0);
        u
    }
}

/// Apply the user-requested rotation then flip to a coordinate vector.
/// Order matters: rotate first, then flip, so `--rotate 90 --flip h` is
/// `flip_h(rotate_cw(p))`.
fn apply_transforms(coords: &[(usize, usize)], args: &cli::Cli) -> Vec<(usize, usize)> {
    let mut out = coords.to_vec();
    match args.rotate {
        0 => {}
        90 => out = rotate_cw(&out),
        180 => out = rotate_180(&out),
        270 => out = rotate_ccw(&out),
        // clap's value_parser guards this; the unreachable is honest.
        _ => unreachable!("clap rejects --rotate values outside {{0,90,180,270}}"),
    }
    match args.flip.as_str() {
        "" => {}
        "h" => out = flip_h(&out),
        "v" => out = flip_v(&out),
        "hv" | "vh" => out = flip_v(&flip_h(&out)),
        _ => unreachable!("clap rejects --flip values outside {{\"\", \"h\", \"v\", \"hv\"}}"),
    }
    out
}

/// If `--save <path>` was passed, serialize the live cells to RLE and write
/// them to disk. Cells are translated to the origin first so the file
/// describes the pattern compactly (a glider at (5, 5) is saved as a 3x3
/// grid, not an 8x8 grid with leading emptiness). Absolute position within
/// the universe is therefore NOT preserved — only the pattern shape is.
fn save_if_requested(args: &cli::Cli, universe: &Universe) -> io::Result<()> {
    let Some(path) = &args.save else {
        return Ok(());
    };
    let rle = universe.to_rle();
    // Inject the active rule into the RLE header when it's non-default,
    // so the round-trip --load → --save preserves the rule.
    let rle = match &args.rule {
        Some(rule) if *rule != conway::Rule::conway() => {
            let mut lines = rle.split_inclusive('\n');
            match lines.next() {
                Some(first_line) => {
                    let trimmed = first_line.trim_end();
                    let rest: String = lines.collect();
                    format!("{trimmed}, rule = {rule}\n{rest}")
                }
                None => rle,
            }
        }
        _ => rle,
    };
    std::fs::write(path, rle)
}

/// Read an RLE file and parse it into relative coordinates.
fn read_rle_file(path: &str) -> Result<Vec<(usize, usize)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse_rle(&text).map_err(|e| e.to_string())
}

/// Suggest pattern names that are likely typo targets for `target`.
///
/// Uses prefix/contains matching rather than full Levenshtein to keep the
/// heuristic transparent and dependency-free: a user typing "gli" gets
/// "glider" (prefix), typing "ship" gets "lwss"-adjacent hints via the
/// shared substring. Returns matches in source order (no ranking).
fn suggest_similar<'a>(target: &str, candidates: &[&'a str]) -> Vec<&'a str> {
    let target_lower = target.to_ascii_lowercase();
    candidates
        .iter()
        .filter(|c| {
            let c_lower = c.to_ascii_lowercase();
            c_lower.starts_with(&target_lower)
                || target_lower.starts_with(&c_lower)
                || (target_lower.len() >= 3 && c_lower.contains(&target_lower))
                || (c_lower.len() >= 3 && target_lower.contains(&c_lower))
        })
        .copied()
        .collect()
}

/// Entry point for `--validate <PATH>`: parse the file, print a one-line
/// summary (population + bounding box) on success or an error on failure.
/// Returns the process exit code (0 = ok, 2 = parse/IO error).
fn run_validate(path: &str) -> i32 {
    match read_rle_file(path) {
        Ok(coords) => {
            if coords.is_empty() {
                println!("{path}: empty pattern (0 live cells)");
            } else {
                let max_x = coords.iter().map(|&(x, _)| x).max().unwrap();
                let max_y = coords.iter().map(|&(_, y)| y).max().unwrap();
                println!(
                    "{path}: OK — {} live cells, bounding box {}x{}",
                    coords.len(),
                    max_x + 1,
                    max_y + 1
                );
            }
            0
        }
        Err(e) => {
            eprintln!("{path}: invalid — {e}");
            2
        }
    }
}

/// Move the cursor just below the grid so the shell prompt doesn't overwrite
/// the last frame on exit. Shared between the quit path and natural exit.
fn finish<W: Write>(mut renderer: TerminalRenderer<W>, args: &cli::Cli) -> io::Result<()> {
    let out = renderer.writer_mut();
    out.queue(cursor::MoveTo(0, args.height as u16 + 2))?;
    out.flush()
}

fn draw_frame_and_status<W: Write>(
    renderer: &mut TerminalRenderer<W>,
    pattern: Option<&Pattern>,
    universe: &Universe,
    generation: u64,
    ui: &UiState,
    args: &cli::Cli,
) -> io::Result<()> {
    renderer.draw_full(universe)?;

    let label = match pattern {
        Some(p) => p.name,
        None => "<random>",
    };
    let rule_tag = match &args.rule {
        Some(r) if *r != conway::Rule::conway() => format!(" [{}]", r),
        _ => String::new(),
    };
    let status_y = args.height as u16 + 1;
    let status = if ui.paused {
        format!(
            "[PAUSED] pattern={:<10} gen={:<6} pop={:<5}{} speed={}ms  \
             [Space resume | n step | r reset | c clear | ? help]",
            label,
            generation,
            universe.population(),
            rule_tag,
            ui.sleep_ms,
        )
    } else {
        format!(
            "pattern={:<10} gen={:<6} pop={:<5}{}  \
             [Space pause | +/- speed | r reset | c clear | ? help | q quit]",
            label,
            generation,
            universe.population(),
            rule_tag,
        )
    };
    let out = renderer.writer_mut();
    out.queue(cursor::MoveTo(0, status_y))?;
    out.queue(term::Clear(term::ClearType::CurrentLine))?;
    out.queue(Print(status))?;

    let help_y = status_y + 1;
    out.queue(cursor::MoveTo(0, help_y))?;
    out.queue(term::Clear(term::ClearType::CurrentLine))?;
    if ui.show_help {
        let help = "Controls: Space pause/resume | n/Right step | +/- speed | \
                    r reset | c clear | ?/h help | q/Esc/Ctrl-C quit";
        out.queue(Print(help))?;
    }
    out.flush()
}

/// Pure formatter for the `--list` output. Extracted from `print_pattern_list`
/// so tests can verify the layout without capturing stdout. When `filter` is
/// `Some(cat)`, only that category is emitted (single-section, no header
/// banner); when `None`, every category is shown with its own banner.
/// Within each section, source order is preserved. Each pattern shows its
/// name, description, and an indented ASCII-art preview with live cells
/// rendered as the simulation's default `█` glyph.
fn format_pattern_list_filtered(filter: Option<&Category>) -> String {
    let categories = [
        Category::StillLife,
        Category::Oscillator,
        Category::Spaceship,
        Category::Gun,
        Category::Methuselah,
        Category::Predecessor,
    ];
    let mut out = String::new();
    out.push_str("Available Conway patterns:\n\n");
    for cat in categories {
        if let Some(wanted) = filter {
            if cat != *wanted {
                continue;
            }
        }
        let in_cat: Vec<&Pattern> = Pattern::all()
            .iter()
            .filter(|p| p.category == cat)
            .collect();
        if in_cat.is_empty() {
            continue;
        }
        out.push_str(&format!("{}\n", cat.as_str()));
        for p in in_cat {
            out.push_str(&format!("  {:<14} {}\n", p.name, p.description));
            for line in p.art.lines() {
                let rendered: String = line
                    .chars()
                    .map(|c| if c == 'O' || c == '#' { '█' } else { c })
                    .collect();
                out.push_str(&format!("      {}\n", rendered));
            }
            out.push('\n');
        }
    }
    out.push_str("Pass --pattern <name> to use one. Default is 'glider'.\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new_with_kind(code, modifiers, KeyEventKind::Press)
    }

    fn plain(code: KeyCode) -> KeyEvent {
        key(code, KeyModifiers::NONE)
    }

    fn fresh_state() -> UiState {
        UiState {
            paused: false,
            sleep_ms: 80,
            show_help: false,
            step_request: false,
            reset_request: false,
            clear_request: false,
            cycle_pattern: 0,
        }
    }

    #[test]
    fn quit_keys_trigger_quit_action() {
        for k in [plain(KeyCode::Char('q')), plain(KeyCode::Esc)] {
            let mut s = fresh_state();
            assert!(
                handle_key(&k, &mut s) == Action::Quit,
                "{k:?} should produce Action::Quit"
            );
        }
    }

    #[test]
    fn ctrl_c_quits_but_plain_c_clears() {
        // Ctrl-C must quit and must NOT set the clear flag.
        let mut s = fresh_state();
        assert_eq!(
            handle_key(&key(KeyCode::Char('c'), KeyModifiers::CONTROL), &mut s),
            Action::Quit
        );
        assert!(!s.clear_request, "Ctrl-C must not set clear_request");

        // Plain 'c' must continue and set the clear flag.
        let mut s = fresh_state();
        assert_eq!(
            handle_key(&plain(KeyCode::Char('c')), &mut s),
            Action::Continue
        );
        assert!(s.clear_request, "plain 'c' must set clear_request");
    }

    #[test]
    fn non_press_events_are_ignored() {
        // A 'q' on Release must not quit; only Press counts.
        let release = KeyEvent::new_with_kind(
            KeyCode::Char('q'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        );
        let mut s = fresh_state();
        assert_eq!(handle_key(&release, &mut s), Action::Continue);

        // Repeat (key held) is also ignored so the user gets one action per physical press.
        let repeat =
            KeyEvent::new_with_kind(KeyCode::Char('q'), KeyModifiers::NONE, KeyEventKind::Repeat);
        let mut s = fresh_state();
        assert_eq!(handle_key(&repeat, &mut s), Action::Continue);
    }

    #[test]
    fn space_toggles_paused_state() {
        let mut s = fresh_state();
        assert!(!s.paused);
        handle_key(&plain(KeyCode::Char(' ')), &mut s);
        assert!(s.paused, "first Space should pause");
        handle_key(&plain(KeyCode::Char(' ')), &mut s);
        assert!(!s.paused, "second Space should resume");
    }

    #[test]
    fn step_only_requests_when_paused() {
        // When running, n/Right are ignored: the tick timer drives stepping.
        let mut s = fresh_state();
        handle_key(&plain(KeyCode::Char('n')), &mut s);
        assert!(!s.step_request, "step_request must not fire when running");

        // When paused, both 'n' and Right set the request.
        let mut s = fresh_state();
        s.paused = true;
        handle_key(&plain(KeyCode::Char('n')), &mut s);
        assert!(s.step_request, "step_request must fire on paused+n");

        let mut s = fresh_state();
        s.paused = true;
        handle_key(&plain(KeyCode::Right), &mut s);
        assert!(s.step_request, "step_request must fire on paused+Right");
    }

    #[test]
    fn plus_and_equal_speed_up_with_floor_at_10ms() {
        let mut s = fresh_state();
        s.sleep_ms = 100;
        handle_key(&plain(KeyCode::Char('+')), &mut s);
        assert_eq!(s.sleep_ms, 90);

        // '=' is the unshifted '+' on US layouts; treat it the same.
        let mut s = fresh_state();
        s.sleep_ms = 100;
        handle_key(&plain(KeyCode::Char('=')), &mut s);
        assert_eq!(s.sleep_ms, 90);

        // Floor at 10ms; saturating_sub must not underflow.
        let mut s = fresh_state();
        s.sleep_ms = 15;
        handle_key(&plain(KeyCode::Char('+')), &mut s);
        assert_eq!(s.sleep_ms, 10);
        handle_key(&plain(KeyCode::Char('+')), &mut s);
        assert_eq!(s.sleep_ms, 10, "speed must floor at 10ms");
    }

    #[test]
    fn minus_and_underscore_slow_down_with_ceiling_at_1000ms() {
        let mut s = fresh_state();
        s.sleep_ms = 100;
        handle_key(&plain(KeyCode::Char('-')), &mut s);
        assert_eq!(s.sleep_ms, 110);

        let mut s = fresh_state();
        s.sleep_ms = 100;
        handle_key(&plain(KeyCode::Char('_')), &mut s);
        assert_eq!(s.sleep_ms, 110);

        let mut s = fresh_state();
        s.sleep_ms = 995;
        handle_key(&plain(KeyCode::Char('-')), &mut s);
        assert_eq!(s.sleep_ms, 1000);
        handle_key(&plain(KeyCode::Char('-')), &mut s);
        assert_eq!(s.sleep_ms, 1000, "speed must ceiling at 1000ms");
    }

    #[test]
    fn reset_sets_request_and_does_not_also_clear() {
        let mut s = fresh_state();
        handle_key(&plain(KeyCode::Char('r')), &mut s);
        assert!(s.reset_request, "reset_request must fire on 'r'");
        // Reset and clear are mutually exclusive in the loop; reset wins.
        assert!(!s.clear_request, "reset must not also set clear_request");
    }

    #[test]
    fn help_toggles_on_question_or_h() {
        let mut s = fresh_state();
        assert!(!s.show_help);
        handle_key(&plain(KeyCode::Char('?')), &mut s);
        assert!(s.show_help, "? should toggle help on");
        handle_key(&plain(KeyCode::Char('h')), &mut s);
        assert!(!s.show_help, "h should toggle help back off");
    }

    #[test]
    fn tab_sets_positive_cycle_pattern() {
        let mut s = fresh_state();
        assert_eq!(s.cycle_pattern, 0);
        handle_key(&plain(KeyCode::Tab), &mut s);
        assert_eq!(s.cycle_pattern, 1, "Tab should set cycle_pattern to +1");
    }

    #[test]
    fn backtab_sets_negative_cycle_pattern() {
        let mut s = fresh_state();
        handle_key(&plain(KeyCode::BackTab), &mut s);
        assert_eq!(
            s.cycle_pattern, -1,
            "BackTab should set cycle_pattern to -1"
        );
    }

    #[test]
    fn repeated_tab_increments_cycle_pattern() {
        let mut s = fresh_state();
        handle_key(&plain(KeyCode::Tab), &mut s);
        handle_key(&plain(KeyCode::Tab), &mut s);
        handle_key(&plain(KeyCode::Tab), &mut s);
        assert_eq!(s.cycle_pattern, 3, "three Tabs should accumulate to +3");
    }

    #[test]
    fn mouse_left_click_toggles_cell_in_bounds() {
        let mut u = Universe::new(10, 10);
        assert!(!u.get(3, 4));
        let mouse = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 3,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mouse, &mut u);
        assert!(u.get(3, 4), "left-click should toggle the cell to alive");
        handle_mouse(&mouse, &mut u);
        assert!(!u.get(3, 4), "second left-click should toggle back to dead");
    }

    #[test]
    fn mouse_click_out_of_bounds_is_ignored() {
        let mut u = Universe::new(5, 5);
        let before = u.population();
        let mouse = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 100,
            row: 100,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mouse, &mut u);
        assert_eq!(
            u.population(),
            before,
            "out-of-bounds click must not mutate"
        );
    }

    #[test]
    fn mouse_right_click_is_ignored() {
        let mut u = Universe::new(10, 10);
        let before = u.population();
        let mouse = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Right),
            column: 3,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mouse, &mut u);
        assert_eq!(u.population(), before, "right-click must not toggle");
    }

    #[test]
    fn mouse_drag_is_ignored() {
        let mut u = Universe::new(10, 10);
        let before = u.population();
        let mouse = MouseEvent {
            kind: MouseEventKind::Drag(MouseButton::Left),
            column: 3,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        handle_mouse(&mouse, &mut u);
        assert_eq!(u.population(), before, "drag must not toggle");
    }

    #[test]
    fn unknown_keys_are_noops_preserving_state() {
        let mut s = fresh_state();
        let before = s.clone();
        let act = handle_key(&plain(KeyCode::Char('z')), &mut s);
        assert_eq!(act, Action::Continue);
        assert_eq!(s, before, "unknown key must leave state untouched");
    }

    #[test]
    fn from_args_copies_speed_and_defaults_to_running() {
        let args = cli_for_test();
        let s = UiState::from_args(&args);
        assert_eq!(s.sleep_ms, 80);
        assert!(!s.paused);
        assert!(!s.show_help);
        assert!(!s.step_request);
        assert!(!s.reset_request);
        assert!(!s.clear_request);
        assert_eq!(s.cycle_pattern, 0);
    }

    fn cli_for_test() -> cli::Cli {
        cli::Cli {
            pattern: "glider".to_string(),
            width: 20,
            height: 20,
            speed_ms: 80,
            generations: 0,
            alive: '#',
            dead: '.',
            list: false,
            random: false,
            density: 0.3,
            load: None,
            save: None,
            rotate: 0,
            flip: String::new(),
            seed: None,
            color_alive: None,
            validate: None,
            category: None,
            rule: None,
        }
    }

    fn cli_with_transforms(rotate: u32, flip: &str) -> cli::Cli {
        let mut c = cli_for_test();
        c.rotate = rotate;
        c.flip = flip.to_string();
        c
    }

    fn cli_with_seed(seed: Option<u64>) -> cli::Cli {
        let mut c = cli_for_test();
        c.random = true;
        c.density = 0.5;
        c.width = 30;
        c.height = 20;
        c.seed = seed;
        c
    }

    fn coords_to_set(v: &[(usize, usize)]) -> std::collections::HashSet<(usize, usize)> {
        v.iter().copied().collect()
    }

    #[test]
    fn apply_transforms_with_defaults_is_identity() {
        let glider = vec![(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)];
        let args = cli_with_transforms(0, "");
        assert_eq!(
            coords_to_set(&apply_transforms(&glider, &args)),
            coords_to_set(&glider),
            "no transforms requested ⇒ coords unchanged"
        );
    }

    #[test]
    fn apply_transforms_rotate_360_returns_to_original() {
        let glider = vec![(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)];
        let mut current = glider.clone();
        for _ in 0..4 {
            current = apply_transforms(&current, &cli_with_transforms(90, ""));
        }
        assert_eq!(coords_to_set(&current), coords_to_set(&glider));
    }

    #[test]
    fn apply_transforms_rotate_180_then_flip_h_chains_correctly() {
        let glider = vec![(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)];
        let args = cli_with_transforms(180, "h");

        let manually = flip_h(&rotate_180(&glider));
        let via_apply = apply_transforms(&glider, &args);
        assert_eq!(
            coords_to_set(&via_apply),
            coords_to_set(&manually),
            "apply_transforms must rotate-then-flip in that order"
        );
    }

    #[test]
    fn seed_universe_with_seed_is_reproducible_across_calls() {
        // Two calls with the same seed + params must yield identical universes;
        // this is the contract --seed advertises to users.
        let args = cli_with_seed(Some(42));
        let a = seed_universe(None, None, &args);
        let b = seed_universe(None, None, &args);
        assert_eq!(a, b, "same seed must yield identical universes");
    }

    #[test]
    fn seed_universe_with_different_seeds_yields_different_universes() {
        // Statistical: a 30x20 soup at density 0.5 has 2^600 possible states;
        // two distinct seeds colliding is astronomically unlikely.
        let a = seed_universe(None, None, &cli_with_seed(Some(1)));
        let b = seed_universe(None, None, &cli_with_seed(Some(2)));
        assert_ne!(a, b, "different seeds should yield different universes");
    }

    #[test]
    fn rle_save_load_roundtrip_preserves_pattern_shape() {
        // Save normalizes live cells to the origin; load stamps back at (0, 0).
        // A glider seeded at (5, 5) must come back as the same glider at (0, 0).
        let mut original = Universe::new(20, 20);
        original.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 5, 5);

        let rle = original.to_rle();
        let restored = Universe::from_rle(20, 20, &rle).expect("roundtrip parse");

        let mut expected = Universe::new(20, 20);
        expected.stamp(&[(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)], 0, 0);
        assert_eq!(
            live_cell_set(&restored),
            live_cell_set(&expected),
            "round-trip should preserve pattern shape at the origin"
        );
    }

    #[test]
    fn save_of_empty_universe_yields_empty_rle() {
        let u = Universe::new(10, 10);
        let rle = u.to_rle();
        let parsed = parse_rle(&rle).expect("empty RLE parses");
        assert!(
            parsed.is_empty(),
            "empty universe should produce empty RLE body"
        );
    }

    #[test]
    fn save_includes_non_default_rule_in_rle_header() {
        use conway::Rule;
        let dir = temp_dir();
        let path = format!("{dir}/with_rule.rle");

        let mut u = Universe::new(10, 10);
        u.stamp(&[(0, 0), (1, 0), (2, 0)], 3, 4);

        let mut args = cli_for_test();
        args.save = Some(path.clone());
        args.rule = Some(Rule::highlife());

        save_if_requested(&args, &u).unwrap();

        let content = std::fs::read_to_string(&path).unwrap();
        assert!(
            content.contains("rule = B36/S23"),
            "saved RLE must contain the HighLife rule: {content}"
        );
    }

    #[test]
    fn save_omits_rule_for_default_conway() {
        let dir = temp_dir();
        let path = format!("{dir}/no_rule.rle");

        let mut u = Universe::new(10, 10);
        u.set(5, 5, true);

        let mut args = cli_for_test();
        args.save = Some(path.clone());

        save_if_requested(&args, &u).unwrap();

        let content = std::fs::read_to_string(&path).unwrap();
        assert!(
            !content.contains("rule ="),
            "default Conway must NOT inject rule header: {content}"
        );
    }

    fn live_cell_set(u: &Universe) -> std::collections::HashSet<(usize, usize)> {
        let mut s = std::collections::HashSet::new();
        for y in 0..u.height() {
            for x in 0..u.width() {
                if u.get(x, y) {
                    s.insert((x, y));
                }
            }
        }
        s
    }

    #[test]
    fn dimensions_fit_when_terminal_is_roomy() {
        assert!(dimensions_fit_universe(120, 40, 60, 20));
        assert!(dimensions_fit_universe(80, 24, 60, 20));
    }

    #[test]
    fn dimensions_do_not_fit_when_terminal_too_small() {
        assert!(!dimensions_fit_universe(50, 40, 60, 20));
        // Need grid + 3 rows for status/help/margin.
        assert!(!dimensions_fit_universe(120, 22, 60, 20));
        assert!(!dimensions_fit_universe(10, 10, 60, 20));
    }

    #[test]
    fn dimensions_fit_at_exact_boundary() {
        // height + 3 must FIT in rows: 20 + 3 = 23 rows exactly fits in 23.
        assert!(dimensions_fit_universe(60, 23, 60, 20));
        assert!(!dimensions_fit_universe(60, 22, 60, 20));
    }

    #[test]
    fn dimensions_fit_handles_large_universe_sizes_without_overflow() {
        // u32 widening prevents u16 overflow on huge inputs; verify no panic/wrap.
        let _ = dimensions_fit_universe(u16::MAX, u16::MAX, 10_000, 10_000);
        let _ = dimensions_fit_universe(80, 24, usize::MAX, usize::MAX);
    }

    #[test]
    fn suggest_similar_finds_prefix_matches() {
        let candidates = ["glider", "lwss", "gosper-gun", "block"];
        let suggestions = suggest_similar("gli", &candidates);
        assert_eq!(suggestions, vec!["glider"]);
    }

    #[test]
    fn suggest_similar_finds_substring_matches() {
        let candidates = ["glider", "lwss", "gosper-gun", "block"];
        let suggestions = suggest_similar("gun", &candidates);
        assert_eq!(suggestions, vec!["gosper-gun"]);
    }

    #[test]
    fn suggest_similar_handles_case_insensitively() {
        let candidates = ["glider", "Block"];
        let suggestions = suggest_similar("GLI", &candidates);
        assert_eq!(suggestions, vec!["glider"]);
    }

    #[test]
    fn suggest_similar_returns_empty_when_nothing_matches() {
        let candidates = ["glider", "block"];
        let suggestions = suggest_similar("zzzzz", &candidates);
        assert!(suggestions.is_empty());
    }

    #[test]
    fn suggest_similar_skips_substring_match_for_short_targets() {
        // 1-2 char targets only match via prefix, not substring, to avoid
        // noise (e.g. "g" shouldn't match every pattern containing 'g').
        let candidates = ["glider", "gosper-gun", "block"];
        let suggestions = suggest_similar("g", &candidates);
        assert_eq!(suggestions, vec!["glider", "gosper-gun"]);
    }

    #[test]
    fn suggest_similar_returns_matches_in_source_order() {
        let candidates = ["block", "beehive", "blinker", "boat"];
        let suggestions = suggest_similar("b", &candidates);
        assert_eq!(suggestions, vec!["block", "beehive", "blinker", "boat"]);
    }

    #[test]
    fn format_pattern_list_includes_every_pattern_name() {
        let text = format_pattern_list_filtered(None);
        for p in Pattern::all() {
            assert!(
                text.contains(p.name),
                "pattern list missing name {:?}: {}",
                p.name,
                text
            );
        }
    }

    #[test]
    fn format_pattern_list_includes_default_hint() {
        let text = format_pattern_list_filtered(None);
        assert!(
            text.contains("Default is 'glider'"),
            "missing default hint: {text}"
        );
    }

    #[test]
    fn format_pattern_list_renders_live_cells_as_block_glyph() {
        // The preview maps the parser's O/# glyphs to the simulation's default
        // █ glyph so the list visually matches what users will see when running.
        let text = format_pattern_list_filtered(None);
        assert!(
            text.contains('█'),
            "preview should contain █ glyphs for live cells: {text}"
        );
        assert!(
            !text.contains("    O\n"),
            "preview should not contain raw O glyphs (should be translated to █)"
        );
    }

    #[test]
    fn format_pattern_list_indents_previews_consistently() {
        let text = format_pattern_list_filtered(None);
        for line in text.lines() {
            if line.contains('█') {
                assert!(
                    line.starts_with("      "),
                    "preview line should be indented 6 spaces: {line:?}"
                );
            }
        }
    }

    #[test]
    fn filtered_list_with_oscillator_shows_only_oscillators() {
        let text = format_pattern_list_filtered(Some(&Category::Oscillator));
        assert!(text.contains("blinker"));
        assert!(text.contains("pulsar"));
        // Still-life, spaceship, gun, methuselah, predecessor must be absent.
        assert!(!text.contains("block\n"));
        assert!(!text.contains("glider\n"));
        assert!(!text.contains("gosper-gun"));
        assert!(!text.contains("acorn"));
        assert!(!text.contains("pre-pulsar"));
    }

    #[test]
    fn filtered_list_with_still_life_includes_all_still_lifes() {
        let text = format_pattern_list_filtered(Some(&Category::StillLife));
        for name in ["block", "beehive", "loaf", "boat", "ship", "tub", "pond"] {
            assert!(
                text.contains(name),
                "still-life filter should include {name}: {text}"
            );
        }
    }

    #[test]
    fn filtered_list_with_gun_shows_only_gosper_gun() {
        let text = format_pattern_list_filtered(Some(&Category::Gun));
        assert!(text.contains("gosper-gun"));
        assert!(!text.contains("glider\n"));
        assert!(!text.contains("blinker"));
    }

    #[test]
    fn run_validate_accepts_a_valid_rle_file() {
        let dir = temp_dir();
        let path = format!("{dir}/valid.rle");
        std::fs::write(&path, "x = 3, y = 3\nbo$2bo$3o!\n").unwrap();
        let code = run_validate(&path);
        assert_eq!(code, 0, "valid RLE should exit 0");
    }

    #[test]
    fn run_validate_rejects_a_malformed_rle_file() {
        let dir = temp_dir();
        let path = format!("{dir}/malformed.rle");
        std::fs::write(&path, "this is not RLE\n").unwrap();
        let code = run_validate(&path);
        assert_eq!(code, 2, "malformed RLE should exit 2");
    }

    #[test]
    fn run_validate_reports_missing_file_as_error() {
        let dir = temp_dir();
        let path = format!("{dir}/definitely_missing_{}.rle", std::process::id());
        let code = run_validate(&path);
        assert_eq!(code, 2, "missing file should exit 2");
    }

    fn temp_dir() -> String {
        // Use the Cargo target dir's sibling temp area so tests don't
        // pollute the repo; fall back to /tmp if OUT_DIR isn't set.
        let base = std::env::var("OUT_DIR").unwrap_or_else(|_| "/tmp".to_string());
        let dir = format!("{}/conway-validate-test-{}", base, std::process::id());
        let _ = std::fs::create_dir_all(&dir);
        dir
    }
}
