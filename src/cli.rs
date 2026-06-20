//! Command-line interface for the `conway` runner. Built with clap derive so
//! the help text is auto-generated and the fields double as configuration.

use clap::Parser;
use crossterm::style::Color;

use conway::pattern::Category;
use conway::Rule;

/// Run Conway's Game of Life in the terminal.
#[derive(Parser, Debug, Clone)]
#[command(name = "conway", version, about)]
pub struct Cli {
    /// Pattern to seed the universe with. One of: block, beehive, blinker,
    /// toad, beacon, glider, lwss, pulsar, gosper-gun, acorn, rpentomino.
    #[arg(short, long, default_value = "glider")]
    pub pattern: String,

    /// Universe width in cells. Should fit your terminal; defaults to a
    /// reasonable value for an 80-column terminal.
    #[arg(short = 'W', long, default_value_t = 60)]
    pub width: usize,

    /// Universe height in cells.
    #[arg(short = 'H', long, default_value_t = 20)]
    pub height: usize,

    /// Milliseconds to sleep between generations. Lower is faster.
    #[arg(short, long, default_value_t = 80)]
    pub speed_ms: u64,

    /// Stop after N generations. 0 means run forever (until Ctrl-C or 'q').
    #[arg(short, long, default_value_t = 0)]
    pub generations: u64,

    /// Character used to render a live cell.
    #[arg(long, default_value = "█")]
    pub alive: char,

    /// Character used to render a dead cell.
    #[arg(long, default_value = " ")]
    pub dead: char,

    /// List available patterns and exit.
    #[arg(long)]
    pub list: bool,

    /// Seed the universe with random noise instead of a named pattern.
    /// Each cell is alive independently with probability `--density`.
    #[arg(long, default_value_t = false)]
    pub random: bool,

    /// Per-cell probability of being alive when `--random` is set.
    /// Ignored otherwise. Must be in [0.0, 1.0].
    #[arg(long, default_value_t = 0.3)]
    pub density: f64,

    /// Load an RLE pattern file at startup and stamp it at the top-left corner
    /// of the universe. Overrides `--pattern`. Cells outside the universe are
    /// clipped. Ignored if `--random` is also set.
    #[arg(long)]
    pub load: Option<String>,

    /// Write the final universe state (live cells) to an RLE file at this path
    /// on exit. Useful for saving interesting discoveries. The bounding box is
    /// cropped to live cells, so absolute position within the universe is lost.
    #[arg(long)]
    pub save: Option<String>,

    /// Rotate the seed pattern by 0/90/180/270 degrees clockwise before
    /// stamping. Applied after --load but before stamping onto the universe.
    /// Ignored when --random is set.
    #[arg(long, default_value_t = 0, value_parser = clap::builder::ValueParser::new(parse_rotate))]
    pub rotate: u32,

    /// Flip the seed pattern: "h" mirrors horizontally, "v" vertically, "hv"
    /// does both. Default is no flip. Applied after --rotate.
    /// Ignored when --random is set.
    #[arg(long, default_value = "", value_parser = clap::builder::ValueParser::new(parse_flip))]
    pub flip: String,

    /// Numeric seed for the random soup. Only meaningful with --random. When
    /// omitted, the soup is seeded from system entropy (different every run).
    /// When set, the same seed + --density + --width + --height always
    /// produce the same starting universe, which is useful for benchmarks,
    /// screenshots, and reproducing interesting discoveries.
    #[arg(long)]
    pub seed: Option<u64>,

    /// Foreground color for live cells, e.g. "green", "bright-cyan", "red".
    /// When omitted, cells render with the terminal's default foreground.
    /// Spaces (dead cells) always show the terminal background.
    #[arg(long, value_parser = clap::builder::ValueParser::new(parse_color))]
    pub color_alive: Option<Color>,

    /// Validate an RLE pattern file and exit. Prints the parsed population
    /// and bounding box on success, or an error message on failure. Useful
    /// for sanity-checking patterns downloaded from Golly/LifeWiki.
    #[arg(long)]
    pub validate: Option<String>,

    /// When combined with `--list`, restrict output to a single category.
    /// Accepted values: still-life, oscillator, spaceship, gun, methuselah,
    /// predecessor. Ignored without `--list`.
    #[arg(long, value_parser = clap::builder::ValueParser::new(parse_category))]
    pub category: Option<Category>,

    /// Cellular automaton rule in Bxx/Sxx notation (e.g. "B3/S23" for
    /// standard Life, "B36/S23" for HighLife). Case-insensitive, B/S order
    /// tolerant. Default: B3/S23 (Conway Life).
    #[arg(long, value_parser = clap::builder::ValueParser::new(Rule::parse))]
    pub rule: Option<Rule>,
}

fn parse_rotate(s: &str) -> Result<u32, String> {
    match s {
        "0" | "" => Ok(0),
        "90" => Ok(90),
        "180" => Ok(180),
        "270" => Ok(270),
        _ => Err(format!("--rotate must be 0, 90, 180, or 270; got {s:?}")),
    }
}

fn parse_flip(s: &str) -> Result<String, String> {
    match s {
        "" | "h" | "v" | "hv" | "vh" => Ok(s.to_string()),
        _ => Err(format!("--flip must be '', 'h', 'v', or 'hv'; got {s:?}")),
    }
}

fn parse_category(s: &str) -> Result<Category, String> {
    Category::from_name(s).ok_or_else(|| {
        let valid: Vec<&str> = [
            Category::StillLife,
            Category::Oscillator,
            Category::Spaceship,
            Category::Gun,
            Category::Methuselah,
            Category::Predecessor,
        ]
        .iter()
        .map(|c| c.as_str())
        .collect();
        format!("--category must be one of: {}; got {s:?}", valid.join(", "))
    })
}

fn parse_color(s: &str) -> Result<Color, String> {
    match s.to_ascii_lowercase().as_str() {
        "black" => Ok(Color::Black),
        "red" | "light-red" | "bright-red" => Ok(Color::Red),
        "dark-red" => Ok(Color::DarkRed),
        "green" | "light-green" | "bright-green" => Ok(Color::Green),
        "dark-green" => Ok(Color::DarkGreen),
        "yellow" | "light-yellow" | "bright-yellow" => Ok(Color::Yellow),
        "dark-yellow" => Ok(Color::DarkYellow),
        "blue" | "light-blue" | "bright-blue" => Ok(Color::Blue),
        "dark-blue" => Ok(Color::DarkBlue),
        "magenta" | "light-magenta" | "bright-magenta" => Ok(Color::Magenta),
        "dark-magenta" => Ok(Color::DarkMagenta),
        "cyan" | "light-cyan" | "bright-cyan" => Ok(Color::Cyan),
        "dark-cyan" => Ok(Color::DarkCyan),
        "gray" | "grey" | "light-gray" | "light-grey" | "bright-gray" | "bright-grey" => {
            Ok(Color::Grey)
        }
        "dark-gray" | "dark-grey" => Ok(Color::DarkGrey),
        "white" => Ok(Color::White),
        _ => Err(format!(
            "--color-alive must be one of: black, red (or light-/bright-), dark-red, green, dark-green, yellow, dark-yellow, blue, dark-blue, magenta, dark-magenta, cyan, dark-cyan, gray/grey, dark-gray, white; got {s:?}"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rotate_accepts_canonical_values() {
        assert_eq!(parse_rotate("0").unwrap(), 0);
        assert_eq!(parse_rotate("90").unwrap(), 90);
        assert_eq!(parse_rotate("180").unwrap(), 180);
        assert_eq!(parse_rotate("270").unwrap(), 270);
        assert_eq!(parse_rotate("").unwrap(), 0);
    }

    #[test]
    fn parse_rotate_rejects_other_values() {
        assert!(parse_rotate("45").is_err());
        assert!(parse_rotate("360").is_err());
        assert!(parse_rotate("-90").is_err());
        assert!(parse_rotate("ninety").is_err());
    }

    #[test]
    fn parse_flip_accepts_canonical_values() {
        assert_eq!(parse_flip("").unwrap(), "");
        assert_eq!(parse_flip("h").unwrap(), "h");
        assert_eq!(parse_flip("v").unwrap(), "v");
        assert_eq!(parse_flip("hv").unwrap(), "hv");
        assert_eq!(parse_flip("vh").unwrap(), "vh");
    }

    #[test]
    fn parse_flip_rejects_other_values() {
        assert!(parse_flip("diagonal").is_err());
        assert!(parse_flip("x").is_err());
        assert!(
            parse_flip("H").is_err(),
            "flip is case-sensitive (lowercase only)"
        );
    }

    #[test]
    fn parse_color_accepts_canonical_names() {
        assert_eq!(parse_color("red").unwrap(), Color::Red);
        assert_eq!(parse_color("green").unwrap(), Color::Green);
        assert_eq!(parse_color("light-cyan").unwrap(), Color::Cyan);
        assert_eq!(parse_color("bright-cyan").unwrap(), Color::Cyan);
        assert_eq!(parse_color("dark-cyan").unwrap(), Color::DarkCyan);
    }

    #[test]
    fn parse_color_dark_variants_are_distinct_from_light() {
        assert_ne!(
            parse_color("dark-red").unwrap(),
            parse_color("red").unwrap()
        );
        assert_ne!(
            parse_color("dark-cyan").unwrap(),
            parse_color("cyan").unwrap()
        );
        assert_ne!(
            parse_color("dark-gray").unwrap(),
            parse_color("gray").unwrap()
        );
    }

    #[test]
    fn parse_category_accepts_each_documented_name() {
        // Each name must round-trip to the matching variant. Locks the
        // public list against silent rename.
        assert_eq!(parse_category("still-life").unwrap(), Category::StillLife);
        assert_eq!(parse_category("oscillator").unwrap(), Category::Oscillator);
        assert_eq!(parse_category("spaceship").unwrap(), Category::Spaceship);
        assert_eq!(parse_category("gun").unwrap(), Category::Gun);
        assert_eq!(parse_category("methuselah").unwrap(), Category::Methuselah);
        assert_eq!(
            parse_category("predecessor").unwrap(),
            Category::Predecessor
        );
    }

    #[test]
    fn parse_category_rejects_close_but_wrong_names() {
        // Common misspellings / case variants must error — the parser is
        // deliberately case-sensitive to keep the accepted set explicit.
        for bad in [
            "StillLife",
            "Still-life",
            "STILL-LIFE",
            "still_life",
            "oscillators",
            "spaceship ",
            "guns",
            "",
        ] {
            assert!(
                parse_category(bad).is_err(),
                "category {bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn parse_category_error_message_lists_every_valid_name() {
        let err = parse_category("nope").unwrap_err();
        for name in [
            "still-life",
            "oscillator",
            "spaceship",
            "gun",
            "methuselah",
            "predecessor",
        ] {
            assert!(
                err.contains(name),
                "error message should mention {name:?}: {err}"
            );
        }
    }

    #[test]
    fn parse_color_accepts_gray_and_grey_aliases() {
        assert_eq!(parse_color("gray").unwrap(), Color::Grey);
        assert_eq!(parse_color("grey").unwrap(), Color::Grey);
        assert_eq!(parse_color("dark-gray").unwrap(), Color::DarkGrey);
        assert_eq!(parse_color("dark-grey").unwrap(), Color::DarkGrey);
    }

    #[test]
    fn parse_color_rejects_unknown_names() {
        assert!(parse_color("purple").is_err());
        assert!(parse_color("orange").is_err());
        assert!(
            parse_color("#ff0000").is_err(),
            "hex codes not supported yet"
        );
        assert!(parse_color("").is_err());
    }

    #[test]
    fn parse_color_every_documented_name_resolves() {
        // Locks in the public list of accepted names so the --help text and
        // the parser stay in sync.
        for name in [
            "black",
            "red",
            "dark-red",
            "green",
            "dark-green",
            "yellow",
            "dark-yellow",
            "blue",
            "dark-blue",
            "magenta",
            "dark-magenta",
            "cyan",
            "dark-cyan",
            "gray",
            "grey",
            "dark-gray",
            "dark-grey",
            "white",
        ] {
            assert!(
                parse_color(name).is_ok(),
                "documented color {name:?} should parse"
            );
        }
    }

    #[test]
    fn parse_color_aliases_all_map_to_canonical_variants() {
        // bright-* and light-* aliases must resolve to the same variant as
        // the canonical name (crossterm uses un-prefixed names for lights).
        assert_eq!(
            parse_color("bright-red").unwrap(),
            parse_color("red").unwrap()
        );
        assert_eq!(
            parse_color("light-green").unwrap(),
            parse_color("green").unwrap()
        );
        assert_eq!(
            parse_color("bright-cyan").unwrap(),
            parse_color("cyan").unwrap()
        );
    }
}
