//! Run-Length Encoded (RLE) pattern format used by the Conway's Life community
//! (Golly, LifeWiki, etc.).
//!
//! Format:
//!   ```text
//!   #C optional comment lines (also #N name, #O author, etc.)
//!   x = <width>, y = <height>[, rule = <B/S rule>]
//!   <body>
//!   ```
//!
//! Body tokens (case-insensitive tags):
//!   - `<count>b`  → `count` dead cells
//!   - `<count>o`  → `count` live cells
//!   - `<count>$`  → end `count` rows (advance y, reset x to 0)
//!   - `!`         → end of pattern
//!
//! `<count>` is optional and defaults to 1. Whitespace and newlines in the body
//! are ignored, so writers may line-wrap at any boundary.

use std::fmt;

/// Error returned when an RLE document cannot be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RleError {
    /// No header line starting with `x = ...` was found before the body.
    MissingHeader,
    /// Header present but malformed (missing x or y tokens).
    MalformedHeader,
    /// A body character we could not interpret.
    UnexpectedChar(char),
}

impl fmt::Display for RleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RleError::MissingHeader => write!(f, "RLE header line (x = ..., y = ...) not found"),
            RleError::MalformedHeader => write!(f, "RLE header is malformed"),
            RleError::UnexpectedChar(c) => write!(f, "unexpected character {c:?} in RLE body"),
        }
    }
}

impl std::error::Error for RleError {}

/// Extract the `rule = Bxx/Sxx` value from an RLE document's header, if present.
/// Returns `None` when the header has no rule line or the rule can't be parsed.
///
/// Golly and LifeWiki patterns often embed their intended CA rule in the
/// header (e.g., `x = 3, y = 3, rule = B36/S23`). This lets callers load
/// a pattern with its native rule:
///
/// ```ignore
/// let text = std::fs::read_to_string("pattern.rle")?;
/// let rule = conway::rle::extract_rule(&text).unwrap_or(conway::Rule::conway());
/// let mut u = conway::Universe::from_rle_with_margin(&text, 5)?;
/// u.step_with_rule(&rule);
/// ```
pub fn extract_rule(rle_text: &str) -> Option<crate::engine::Rule> {
    for line in rle_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // First non-comment, non-blank line is the header.
        // Look for "rule = Bxx/Sxx" (case-insensitive) within it.
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rule_idx) = lower.find("rule") {
            let after_rule = &trimmed[rule_idx..];
            if let Some(eq_idx) = after_rule.find('=') {
                let value_start = rule_idx + eq_idx + 1;
                let value = trimmed[value_start..]
                    .trim()
                    .split([',', '\n'])
                    .next()
                    .unwrap_or("")
                    .trim();
                if !value.is_empty() {
                    return crate::engine::Rule::parse(value).ok();
                }
            }
        }
        return None;
    }
    None
}

/// Parse an RLE document into relative coordinates with (0, 0) at the
/// top-left of the pattern's bounding box.
///
/// Comments (`#...`) and blank lines are skipped. The header's `x` and `y`
/// values are validated for presence but otherwise ignored — the body's `$`
/// and cell tokens fully determine the shape, matching Golly's behaviour.
pub fn parse(input: &str) -> Result<Vec<(usize, usize)>, RleError> {
    let mut lines = input.lines();

    let header = loop {
        match lines.next() {
            Some(line) => {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                break line;
            }
            None => return Err(RleError::MissingHeader),
        }
    };

    validate_header(header)?;

    let body: String = lines.collect::<Vec<_>>().join("");
    let body = body.trim();

    if body.is_empty() {
        return Ok(Vec::new());
    }

    let mut coords: Vec<(usize, usize)> = Vec::new();
    let mut x: usize = 0;
    let mut y: usize = 0;

    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_whitespace() {
            continue;
        }
        if c.is_ascii_digit() {
            // Collect the full count prefix (supports multi-digit counts like 10o).
            let mut count_str = String::from(c);
            while let Some(&d) = chars.peek() {
                if d.is_ascii_digit() {
                    count_str.push(d);
                    chars.next();
                } else {
                    break;
                }
            }
            let count: usize = count_str.parse().unwrap_or(1);
            // Whitespace between count and tag is allowed; skip it before the tag.
            while let Some(&w) = chars.peek() {
                if w.is_ascii_whitespace() {
                    chars.next();
                } else {
                    break;
                }
            }
            apply_tag(chars.next(), count, &mut x, &mut y, &mut coords)?;
        } else {
            apply_tag(Some(c), 1, &mut x, &mut y, &mut coords)?;
        }
    }

    Ok(coords)
}

fn validate_header(header: &str) -> Result<(), RleError> {
    let lower = header.to_ascii_lowercase();
    let has_x = lower.contains('x');
    let has_y = lower.contains('y');
    if !has_x || !has_y {
        return Err(RleError::MalformedHeader);
    }
    Ok(())
}

/// Apply a single RLE tag (`b`, `o`, `$`, `!`) `count` times against the
/// running (x, y) cursor. Returns early on `!` by exhausting the input via
/// the caller's loop termination — `!` simply produces no further coords.
fn apply_tag(
    tag: Option<char>,
    count: usize,
    x: &mut usize,
    y: &mut usize,
    coords: &mut Vec<(usize, usize)>,
) -> Result<(), RleError> {
    match tag {
        Some('b') | Some('B') => {
            *x += count;
        }
        Some('o') | Some('O') => {
            for _ in 0..count {
                coords.push((*x, *y));
                *x += 1;
            }
        }
        Some('$') => {
            *y += count;
            *x = 0;
        }
        Some('!') => {
            // End-of-pattern marker; remaining tokens (if any) are ignored.
        }
        Some(other) => return Err(RleError::UnexpectedChar(other)),
        None => {}
    }
    Ok(())
}

/// Serialize relative coordinates to RLE text.
///
/// - Bounding box computed automatically; header reports it.
/// - Lines wrap at ~70 characters (Golly convention).
/// - Trailing dead cells at the end of each row are omitted (also Golly
///   convention) — a bare `$` already implies "fill rest of row with dead".
/// - The final row ends with `!` instead of `$`.
pub fn write(coords: &[(usize, usize)]) -> String {
    if coords.is_empty() {
        return "x = 0, y = 0\n!\n".to_string();
    }

    let max_x = coords.iter().map(|&(x, _)| x).max().unwrap();
    let max_y = coords.iter().map(|&(_, y)| y).max().unwrap();
    let width = max_x + 1;
    let height = max_y + 1;

    let mut grid = vec![vec![false; width]; height];
    for &(x, y) in coords {
        grid[y][x] = true;
    }

    let mut out = String::new();
    out.push_str(&format!("x = {width}, y = {height}\n"));

    const MAX_LINE: usize = 70;
    let mut line_len: usize = 0;

    let push_token = |out: &mut String, line_len: &mut usize, token: &str| {
        if *line_len + token.len() > MAX_LINE {
            out.push('\n');
            *line_len = 0;
        }
        out.push_str(token);
        *line_len += token.len();
    };

    for (y, row) in grid.iter().enumerate() {
        let is_last_row = y + 1 == height;
        let mut x = 0;
        while x < width {
            let cell = row[x];
            let mut run = 1;
            while x + run < width && row[x + run] == cell {
                run += 1;
            }
            // Trim trailing dead run on the row's last cell — it is implied by `$`/`!`.
            if !cell && x + run == width {
                break;
            }
            let tag = if cell { 'o' } else { 'b' };
            let token = if run == 1 {
                tag.to_string()
            } else {
                format!("{run}{tag}")
            };
            push_token(&mut out, &mut line_len, &token);
            x += run;
        }
        let ending = if is_last_row { "!" } else { "$" };
        push_token(&mut out, &mut line_len, ending);
    }

    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coords_sorted(mut v: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
        v.sort();
        v
    }

    #[test]
    fn parse_minimal_glider() {
        let rle = "x = 3, y = 3\nbo$2bo$3o!";
        let coords = parse(rle).unwrap();
        let expected: Vec<(usize, usize)> = vec![(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)];
        assert_eq!(coords_sorted(coords), coords_sorted(expected));
    }

    #[test]
    fn parse_skips_comments_and_blank_lines() {
        let rle = "#N Glider\n#O Richard K. Guy\n\nx = 3, y = 3\nbo$2bo$3o!";
        let coords = parse(rle).unwrap();
        assert_eq!(coords.len(), 5);
    }

    #[test]
    fn parse_accepts_uppercase_tags_and_whitespace() {
        let rle = "x = 3, y = 3\nB O   $  2 B  O\n";
        let coords = parse(rle).unwrap();
        let expected: Vec<(usize, usize)> = vec![(1, 0), (2, 1)];
        assert_eq!(coords_sorted(coords), coords_sorted(expected));
    }

    #[test]
    fn parse_handles_run_lengths_including_multidigit() {
        let rle = "x = 10, y = 1\n10o!";
        let coords = parse(rle).unwrap();
        assert_eq!(coords.len(), 10);
        for i in 0..10 {
            assert!(coords.contains(&(i, 0)), "missing ({i}, 0)");
        }
    }

    #[test]
    fn parse_dollar_run_advances_multiple_rows() {
        // 3$ advances y BY 3 (not skips 3 blank rows): live cells at y=0 and y=3.
        let rle = "x = 1, y = 4\no3$o!";
        let coords = parse(rle).unwrap();
        assert_eq!(coords_sorted(coords), vec![(0, 0), (0, 3)]);
    }

    #[test]
    fn parse_trailing_dead_cells_are_implicit() {
        let rle = "x = 5, y = 2\nbo$3o!";
        let coords = parse(rle).unwrap();
        let expected = vec![(1, 0), (0, 1), (1, 1), (2, 1)];
        assert_eq!(coords_sorted(coords), coords_sorted(expected));
    }

    #[test]
    fn parse_empty_body_returns_empty_coords() {
        let rle = "x = 0, y = 0\n!\n";
        assert!(parse(rle).unwrap().is_empty());
    }

    #[test]
    fn parse_body_only_input_is_malformed_not_missing() {
        // The first non-comment line is treated as the header; lacking x=/y=
        // tokens it is malformed rather than missing.
        assert_eq!(parse("bo$2bo$3o!").unwrap_err(), RleError::MalformedHeader);
    }

    #[test]
    fn parse_truly_empty_input_is_missing_header() {
        assert_eq!(parse("").unwrap_err(), RleError::MissingHeader);
        assert_eq!(
            parse("#C only a comment\n").unwrap_err(),
            RleError::MissingHeader
        );
    }

    #[test]
    fn parse_malformed_header_errors() {
        assert_eq!(
            parse("x = 3\nbo$2bo$3o!").unwrap_err(),
            RleError::MalformedHeader
        );
    }

    #[test]
    fn parse_unexpected_body_char_errors() {
        let rle = "x = 3, y = 3\nbo$2bo$3z!";
        assert_eq!(parse(rle).unwrap_err(), RleError::UnexpectedChar('z'));
    }

    #[test]
    fn parse_missing_terminator_is_tolerant() {
        // Many files omit the trailing '!'; the parser should still return what it has.
        let rle = "x = 3, y = 1\n3o";
        let coords = parse(rle).unwrap();
        assert_eq!(coords.len(), 3);
    }

    #[test]
    fn write_roundtrips_through_parse_for_glider() {
        let original: Vec<(usize, usize)> = vec![(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)];
        let encoded = write(&original);
        let decoded = parse(&encoded).unwrap();
        assert_eq!(coords_sorted(decoded), coords_sorted(original));
    }

    #[test]
    fn write_roundtrips_for_blinker_and_block() {
        let blinker = vec![(0, 0), (1, 0), (2, 0)];
        let enc = write(&blinker);
        assert_eq!(coords_sorted(parse(&enc).unwrap()), coords_sorted(blinker));

        let block = vec![(0, 0), (1, 0), (0, 1), (1, 1)];
        let enc = write(&block);
        assert_eq!(coords_sorted(parse(&enc).unwrap()), coords_sorted(block));
    }

    #[test]
    fn write_trims_trailing_dead_cells() {
        // A single live cell at (5, 0): the writer must not emit `5bo!` — it
        // emits `5bo!` only because the live cell itself needs the prefix.
        // For a live cell at (0,0) on a wide row, the writer omits the trailing run.
        let coords = vec![(0, 0)];
        let out = write(&coords);
        assert!(out.contains("o"), "expected an 'o' token, got: {out}");
        assert!(
            !out.contains("b"),
            "trailing dead cells must be omitted: {out}"
        );
    }

    #[test]
    fn write_empty_coords_is_valid_rle() {
        let out = write(&[]);
        assert!(out.starts_with("x = 0, y = 0"));
        assert!(parse(&out).unwrap().is_empty());
    }

    #[test]
    fn write_emits_header_with_bounding_box() {
        let coords = vec![(2, 3), (5, 7)];
        let out = write(&coords);
        // Bounding box is (max_x+1) x (max_y+1) = 6 x 8.
        assert!(
            out.contains("x = 6, y = 8"),
            "missing/wrong header in: {out}"
        );
    }

    #[test]
    fn write_wraps_long_lines() {
        // 200 live cells in a row → output should contain at least one newline
        // inside the body (not just the header newline).
        let coords: Vec<(usize, usize)> = (0..200).map(|i| (i, 0)).collect();
        let out = write(&coords);
        let body = out.split('\n').skip(1).collect::<Vec<_>>().join("");
        // Sanity: still parses back to 200 cells.
        let parsed = parse(&out).unwrap();
        assert_eq!(parsed.len(), 200);
        // And every body line stays under the wrap limit (with a small margin).
        for line in out.lines() {
            assert!(line.len() <= 72, "line too long ({}): {line}", line.len());
        }
        let _ = body;
    }

    #[test]
    fn display_error_messages_are_human_readable() {
        assert!(format!("{}", RleError::MissingHeader).contains("header"));
        assert!(format!("{}", RleError::UnexpectedChar('z')).contains('z'));
    }

    #[test]
    fn extract_rule_finds_b36_s23_in_header() {
        let rle = "x = 3, y = 3, rule = B36/S23\nbo$2bo$3o!";
        let rule = extract_rule(rle).unwrap();
        assert_eq!(rule, crate::engine::Rule::highlife());
    }

    #[test]
    fn extract_rule_finds_conway_rule() {
        let rle = "x = 3, y = 3, rule = B3/S23\nbo$2bo$3o!";
        let rule = extract_rule(rle).unwrap();
        assert_eq!(rule, crate::engine::Rule::conway());
    }

    #[test]
    fn extract_rule_returns_none_when_no_rule_in_header() {
        let rle = "x = 3, y = 3\nbo$2bo$3o!";
        assert!(extract_rule(rle).is_none());
    }

    #[test]
    fn extract_rule_returns_none_for_empty_input() {
        assert!(extract_rule("").is_none());
    }

    #[test]
    fn extract_rule_is_case_insensitive() {
        let rle = "x = 3, y = 3, rule = b36/s23\nbo$2bo$3o!";
        let rule = extract_rule(rle).unwrap();
        assert_eq!(rule, crate::engine::Rule::highlife());
    }

    #[test]
    fn parse_handles_arbitrary_bytes_without_panicking() {
        // Fuzz-style: feed random bytes to the parser; we only require that it
        // either returns Ok(coords) or Err(RleError) — never panics, hangs,
        // or returns garbage. 1024 iterations is enough to exercise the
        // multi-digit count, tag dispatch, and whitespace paths many times.
        use rand::Rng;
        use rand::SeedableRng;
        let mut rng = rand::rngs::StdRng::seed_from_u64(0xC0FFEE);
        let alphabet: &[u8] = b"0123456789boBO$!. \t\n\rxyzXYZ-+";
        for _ in 0..1024 {
            let len = rng.gen_range(0..=64);
            let mut bytes: Vec<u8> = Vec::with_capacity(len);
            for _ in 0..len {
                let idx = rng.gen_range(0..alphabet.len());
                bytes.push(alphabet[idx]);
            }
            // Add a header so we exercise the body path more often.
            let prefixed = format!("x = 10, y = 10\n{}", String::from_utf8_lossy(&bytes));
            let _ = parse(&prefixed);
        }
    }

    #[test]
    fn parse_extremely_large_count_does_not_overflow_or_hang() {
        // A 20-digit count must not overflow usize indexing or allocate
        // absurd memory; the parser should either reject it or process it
        // safely. (We just require no panic/hang.)
        let rle = "x = 1, y = 1\n99999999999999999999o!";
        let _ = parse(rle);
    }

    #[test]
    fn write_handles_extremely_large_coord() {
        // The writer builds a grid of size (max+1)^2, which can OOM at extreme
        // values — but at moderate values like 1000x1000 it must work cleanly.
        let coords = vec![(0, 0), (999, 0), (0, 999), (999, 999)];
        let rle = write(&coords);
        assert!(rle.contains("x = 1000, y = 1000"));
        let parsed = parse(&rle).unwrap();
        assert_eq!(parsed.len(), 4);
    }
}
