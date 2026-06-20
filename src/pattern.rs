//! Built-in Conway patterns defined as ASCII art and parsed at startup.
//!
//! Each pattern is defined in its canonical orientation. Live cells are `O`
//! or `#`; any other character (typically `.`) is dead. This lets the art
//! stay readable while still being machine-parseable.

use crate::engine::Universe;

/// Coarse classification of a pattern's long-run behaviour. Used by `--list`
/// grouping and by callers that want to filter the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    /// Static shape that never changes after a step (block, beehive, loaf, …).
    StillLife,
    /// Returns to its initial shape after a fixed period > 1 (blinker, toad, …).
    Oscillator,
    /// Translates across the grid forever (glider, lwss, …).
    Spaceship,
    /// Periodically emits spaceships (gosper-gun, …).
    Gun,
    /// Small seed that takes many generations to stabilize (acorn, rpentomino, …).
    Methuselah,
    /// One-step predecessor of a well-known pattern (pre-pulsar).
    Predecessor,
}

impl Category {
    /// Lowercase hyphenated label suitable for display and `--list` output.
    pub fn as_str(self) -> &'static str {
        match self {
            Category::StillLife => "still-life",
            Category::Oscillator => "oscillator",
            Category::Spaceship => "spaceship",
            Category::Gun => "gun",
            Category::Methuselah => "methuselah",
            Category::Predecessor => "predecessor",
        }
    }

    /// Parse a category name back into the enum. Inverse of `as_str`.
    /// Returns `None` for unrecognized strings.
    pub fn from_name(s: &str) -> Option<Self> {
        match s {
            "still-life" => Some(Category::StillLife),
            "oscillator" => Some(Category::Oscillator),
            "spaceship" => Some(Category::Spaceship),
            "gun" => Some(Category::Gun),
            "methuselah" => Some(Category::Methuselah),
            "predecessor" => Some(Category::Predecessor),
            _ => None,
        }
    }
}

impl std::fmt::Display for Category {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A named pattern and its ASCII representation.
#[derive(Clone, Copy)]
pub struct Pattern {
    pub name: &'static str,
    pub description: &'static str,
    pub category: Category,
    pub art: &'static str,
}

pub const PATTERNS: &[Pattern] = &[
    Pattern {
        name: "block",
        description: "2x2 still life; never changes.",
        category: Category::StillLife,
        art: "OO\nOO",
    },
    Pattern {
        name: "beehive",
        description: "6-cell still life.",
        category: Category::StillLife,
        art: ".OO\nO..O\n.OO",
    },
    Pattern {
        name: "loaf",
        description: "7-cell still life; the smallest asymmetric still life.",
        category: Category::StillLife,
        art: ".OO.\nO..O\n.O.O\n..O.",
    },
    Pattern {
        name: "boat",
        description: "5-cell still life; smallest asymmetric still life.",
        category: Category::StillLife,
        art: "OO.\nO.O\n.O.",
    },
    Pattern {
        name: "ship",
        description: "6-cell still life; two blocks offset by one cell.",
        category: Category::StillLife,
        art: "OO.\nO.O\n.OO",
    },
    Pattern {
        name: "tub",
        description: "4-cell still life; symmetric diamond of four cells.",
        category: Category::StillLife,
        art: ".O.\nO.O\n.O.",
    },
    Pattern {
        name: "pond",
        description: "8-cell still life; symmetric ring of four pairs.",
        category: Category::StillLife,
        art: ".OO.\nO..O\nO..O\n.OO.",
    },
    Pattern {
        name: "blinker",
        description: "Period-2 oscillator; simplest there is.",
        category: Category::Oscillator,
        art: "OOO",
    },
    Pattern {
        name: "toad",
        description: "Period-2 oscillator on 6 cells.",
        category: Category::Oscillator,
        art: ".OOO\nOOO.",
    },
    Pattern {
        name: "beacon",
        description: "Period-2 oscillator formed by two blocks.",
        category: Category::Oscillator,
        art: "OO..\nOO..\n..OO\n..OO",
    },
    Pattern {
        name: "glider",
        description: "Smallest spaceship; moves diagonally at c/4.",
        category: Category::Spaceship,
        art: ".O.\n..O\nOOO",
    },
    Pattern {
        name: "lwss",
        description: "Lightweight spaceship; moves horizontally at c/2.",
        category: Category::Spaceship,
        art: ".O..O\nO....\nO...O\nOOOO.",
    },
    Pattern {
        name: "pulsar",
        description: "Period-3 oscillator on 48 cells.",
        category: Category::Oscillator,
        art: "..OOO...OOO..\n.............\nO....O.O....O\nO....O.O....O\nO....O.O....O\n..OOO...OOO..\n.............\n..OOO...OOO..\nO....O.O....O\nO....O.O....O\nO....O.O....O\n.............\n..OOO...OOO..",
    },
    Pattern {
        name: "gosper-gun",
        description: "Gosper glider gun; emits a glider every 30 generations.",
        category: Category::Gun,
        art: "........................O...........\n......................O.O...........\n............OO......OO............OO\n...........O...O....OO............OO\nOO........O.....O...OO..............\nOO........O...O.OO....O.O...........\n..........O.....O.......O...........\n...........O...O....................\n............OO......................",
    },
    Pattern {
        name: "acorn",
        description: "Methuselah; takes 5206 generations to stabilize.",
        category: Category::Methuselah,
        art: ".O.....\n...O...\nOO..OOO",
    },
    Pattern {
        name: "rpentomino",
        description: "Methuselah on 5 cells; stabilizes after 1103 generations.",
        category: Category::Methuselah,
        art: ".OO\nOO.\n.O.",
    },
    Pattern {
        name: "diehard",
        description: "7-cell methuselah that vanishes after 130 generations.",
        category: Category::Methuselah,
        art: "......O\nOO\n.O...OOO",
    },
    Pattern {
        name: "herschel",
        description: "7-cell methuselah; fundamental signal object in Life circuitry.",
        category: Category::Methuselah,
        art: ".O\n..O\nOOO\nOO",
    },
    Pattern {
        name: "pre-pulsar",
        description: "Pulsar predecessor; evolves to pulsar in one generation.",
        category: Category::Predecessor,
        art: "OOO\nO.O\nOOO\n\n\nOOO\nO.O\nOOO",
    },
];

impl Pattern {
    /// All patterns, in source order.
    pub fn all() -> &'static [Pattern] {
        PATTERNS
    }

    /// Look up by case-insensitive name. Hyphens and underscores are interchangeable.
    pub fn find(name: &str) -> Option<&'static Pattern> {
        let key = name.to_ascii_lowercase().replace('_', "-");
        PATTERNS.iter().find(|p| p.name == key)
    }

    /// Parse art into relative coordinates (top-left origin).
    pub fn coords(&self) -> Vec<(usize, usize)> {
        parse_art(self.art)
    }

    /// Width of the pattern's bounding box.
    pub fn width(&self) -> usize {
        self.art.lines().map(str::len).max().unwrap_or(0)
    }

    /// Height of the pattern's bounding box.
    pub fn height(&self) -> usize {
        self.art.lines().count()
    }

    /// Stamp the pattern into `universe` centered at its middle.
    pub fn stamp_centered(&self, universe: &mut Universe) {
        let coords = self.coords();
        let anchor_x = universe.width().saturating_sub(self.width()) / 2;
        let anchor_y = universe.height().saturating_sub(self.height()) / 2;
        universe.stamp(&coords, anchor_x, anchor_y);
    }
}

/// Parse ASCII art into relative coordinates.
///
/// `O` and `#` are live cells; any other character is dead. Newlines delimit
/// rows. Lines of unequal length are tolerated (trailing cells are dead).
pub fn parse_art(art: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (y, line) in art.lines().enumerate() {
        for (x, ch) in line.chars().enumerate() {
            if ch == 'O' || ch == '#' {
                out.push((x, y));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_art_handles_both_live_glyphs() {
        let coords = parse_art("O.#\n.#O");
        assert_eq!(coords, vec![(0, 0), (2, 0), (1, 1), (2, 1)]);
    }

    #[test]
    fn parse_art_ignores_other_chars() {
        let coords = parse_art("O X O\n- O -");
        assert_eq!(coords, vec![(0, 0), (4, 0), (2, 1)]);
    }

    #[test]
    fn parse_art_handles_ragged_lines() {
        let coords = parse_art("OOO\nO");
        assert_eq!(coords, vec![(0, 0), (1, 0), (2, 0), (0, 1)]);
    }

    #[test]
    fn pattern_find_is_case_insensitive_and_normalizes_separators() {
        assert!(Pattern::find("Glider").is_some());
        assert!(Pattern::find("GOSPER_GUN").is_some());
        assert!(Pattern::find("gosper-gun").is_some());
        assert!(Pattern::find("nope").is_none());
    }

    #[test]
    fn glider_pattern_parses_to_five_cells() {
        let p = Pattern::find("glider").unwrap();
        assert_eq!(p.coords().len(), 5);
        assert_eq!(p.width(), 3);
        assert_eq!(p.height(), 3);
    }

    #[test]
    fn gosper_gun_has_expected_dimensions() {
        let p = Pattern::find("gosper-gun").unwrap();
        assert_eq!(p.width(), 36);
        assert_eq!(p.height(), 9);
    }

    #[test]
    fn stamp_centered_puts_pattern_near_middle() {
        let p = Pattern::find("blinker").unwrap();
        let mut u = Universe::new(10, 10);
        p.stamp_centered(&mut u);
        let alive: Vec<(usize, usize)> = (0..u.height())
            .flat_map(|y| (0..u.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| u.get(x, y))
            .collect();
        // blinker is 3 wide x 1 tall; centered in 10x10: anchor at (3, 4) → (3,4),(4,4),(5,4).
        assert_eq!(alive, vec![(3, 4), (4, 4), (5, 4)]);
    }

    #[test]
    fn all_patterns_are_nonempty_and_parse_clean() {
        for p in PATTERNS {
            assert!(!p.art.is_empty(), "pattern {} has empty art", p.name);
            let coords = p.coords();
            assert!(
                !coords.is_empty(),
                "pattern {} parsed to zero live cells",
                p.name
            );
        }
    }

    #[test]
    fn all_pattern_names_are_unique() {
        let mut names: Vec<_> = PATTERNS.iter().map(|p| p.name).collect();
        names.sort();
        let before = names.len();
        names.dedup();
        assert_eq!(names.len(), before, "duplicate pattern names detected");
    }

    #[test]
    fn all_patterns_have_a_category() {
        // Every entry must opt into one of the named categories; we can't
        // compare against a default since Category has no Default impl.
        let known: std::collections::HashSet<Category> = [
            Category::StillLife,
            Category::Oscillator,
            Category::Spaceship,
            Category::Gun,
            Category::Methuselah,
            Category::Predecessor,
        ]
        .into_iter()
        .collect();
        for p in PATTERNS {
            assert!(
                known.contains(&p.category),
                "pattern {} has unknown category {:?}",
                p.name,
                p.category
            );
        }
    }

    #[test]
    fn every_category_has_at_least_one_pattern() {
        let cats_in_catalog: std::collections::HashSet<Category> =
            PATTERNS.iter().map(|p| p.category).collect();
        for cat in [
            Category::StillLife,
            Category::Oscillator,
            Category::Spaceship,
            Category::Gun,
            Category::Methuselah,
            Category::Predecessor,
        ] {
            assert!(
                cats_in_catalog.contains(&cat),
                "category {:?} has no patterns in catalog",
                cat
            );
        }
    }

    #[test]
    fn category_for_canonical_patterns_matches_expected() {
        let cases = [
            ("block", Category::StillLife),
            ("blinker", Category::Oscillator),
            ("glider", Category::Spaceship),
            ("gosper-gun", Category::Gun),
            ("acorn", Category::Methuselah),
            ("pre-pulsar", Category::Predecessor),
        ];
        for (name, expected_cat) in cases {
            let p = Pattern::find(name).unwrap_or_else(|| panic!("missing {name}"));
            assert_eq!(p.category, expected_cat, "wrong category for {name}");
        }
    }

    #[test]
    fn category_from_name_roundtrips_through_as_str() {
        for cat in [
            Category::StillLife,
            Category::Oscillator,
            Category::Spaceship,
            Category::Gun,
            Category::Methuselah,
            Category::Predecessor,
        ] {
            let s = cat.as_str();
            let restored =
                Category::from_name(s).unwrap_or_else(|| panic!("roundtrip failed for {s}"));
            assert_eq!(cat, restored);
        }
    }

    #[test]
    fn category_from_name_returns_none_for_unknown() {
        assert!(Category::from_name("unknown").is_none());
        assert!(Category::from_name("").is_none());
        assert!(
            Category::from_name("StillLife").is_none(),
            "must be case-sensitive"
        );
    }
}
