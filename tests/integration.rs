//! Integration tests that exercise the public `conway` API from outside the
//! crate. These guard against accidental breakage of re-exported symbols,
//! cross-module flows (e.g. pattern → engine → render), and documented
//! user-visible contracts that unit tests inside individual modules can't
//! catch on their own.

use conway::pattern::Category;
use conway::transform::{flip_h, rotate_180, rotate_cw};
use conway::{
    parse_rle, render_to_string, write_rle, Pattern, RleError, Rule, TerminalRenderer, Universe,
};
use rand::rngs::StdRng;
use rand::SeedableRng;
use std::collections::HashSet;

fn live_set(u: &Universe) -> HashSet<(usize, usize)> {
    let mut s = HashSet::new();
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
fn public_reexports_compile_and_work() {
    let mut u = Universe::new(10, 10);
    let p = Pattern::find("glider").expect("glider must be in catalog");
    p.stamp_centered(&mut u);
    let s = render_to_string(&u, '#', '.');
    assert!(s.contains('#'));
    assert!(s.contains('\n'));

    let rle = write_rle(&[(0, 0), (1, 0)]);
    assert!(rle.starts_with("x = "));
    let coords = parse_rle(&rle).expect("roundtrip parse");
    assert_eq!(coords.len(), 2);

    let _: &RleError = &RleError::MissingHeader;

    let mut buf: Vec<u8> = Vec::new();
    let _renderer = TerminalRenderer::new(&mut buf, '#', '.');
}

#[test]
fn pattern_catalog_contains_expected_names_and_categories() {
    let names: HashSet<&str> = Pattern::all().iter().map(|p| p.name).collect();
    for required in [
        "block",
        "blinker",
        "glider",
        "pulsar",
        "gosper-gun",
        "acorn",
        "diehard",
    ] {
        assert!(names.contains(required), "catalog missing {required}");
    }
    let cats: HashSet<Category> = Pattern::all().iter().map(|p| p.category).collect();
    assert!(cats.contains(&Category::StillLife));
    assert!(cats.contains(&Category::Oscillator));
    assert!(cats.contains(&Category::Spaceship));
    assert!(cats.contains(&Category::Gun));
    assert!(cats.contains(&Category::Methuselah));
}

#[test]
fn end_to_end_pattern_engine_render_flow() {
    let mut u = Universe::new(20, 20);
    let p = Pattern::find("blinker").unwrap();
    p.stamp_centered(&mut u);
    let initial = live_set(&u);

    u.step();
    let after_one = live_set(&u);
    assert_ne!(after_one, initial, "blinker must change after one step");

    u.step();
    let after_two = live_set(&u);
    assert_eq!(
        after_two, initial,
        "blinker must return to its initial state after two steps"
    );
}

#[test]
fn rle_roundtrip_through_public_api_preserves_shape() {
    let mut u = Universe::new(20, 20);
    Pattern::find("glider").unwrap().stamp_centered(&mut u);
    let original_pop = u.population();

    let rle = u.to_rle();
    let restored = Universe::from_rle(20, 20, &rle).expect("round-trip parse");
    assert_eq!(restored.population(), original_pop);
    assert_eq!(restored.height(), 20);
    assert_eq!(restored.width(), 20);
}

#[test]
fn transforms_compose_through_public_api() {
    let p = Pattern::find("glider").unwrap();
    let coords = p.coords();

    let composed = flip_h(&rotate_180(&rotate_cw(&coords)));
    let quad = rotate_cw(&rotate_cw(&rotate_cw(&rotate_cw(&coords))));
    let composed_set: HashSet<(usize, usize)> = composed.into_iter().collect();
    let quad_set: HashSet<(usize, usize)> = quad.into_iter().collect();
    assert_eq!(
        composed_set.len(),
        coords.len(),
        "transforms must preserve population"
    );
    assert_eq!(
        quad_set,
        coords.iter().copied().collect::<HashSet<_>>(),
        "4× rotate_cw must be identity"
    );
}

#[test]
fn random_universe_with_fixed_seed_is_reproducible_through_public_api() {
    let mk = || {
        let mut rng = StdRng::seed_from_u64(123);
        Universe::random(15, 15, 0.4, &mut rng)
    };
    let a = mk();
    let b = mk();
    assert_eq!(a, b, "same seed must produce identical universes");
    assert_eq!(a.population(), b.population());
    assert!(
        a.population() > 0,
        "density 0.4 on 225 cells should yield >0"
    );
}

#[test]
fn empty_universe_is_empty_through_every_public_accessor() {
    let u = Universe::new(5, 5);
    assert!(u.is_empty());
    assert_eq!(u.population(), 0);
    assert!(live_set(&u).is_empty());
    assert!(render_to_string(&u, '#', '.')
        .chars()
        .all(|c| c == '.' || c == '\n'));
}

#[test]
fn rule_public_api_works_from_external_crate() {
    let conway = Rule::conway();
    assert_eq!(conway.to_string(), "B3/S23");

    let highlife = Rule::parse("B36/S23").expect("valid rule");
    assert_ne!(conway, highlife);

    let parsed_back = Rule::parse(&highlife.to_string()).unwrap();
    assert_eq!(highlife, parsed_back);

    assert_eq!(Rule::default(), conway);
}

#[test]
fn step_with_rule_produces_different_results_for_different_rules() {
    let mk = || {
        let mut u = Universe::new(10, 10);
        u.stamp(&[(3, 3), (4, 3), (5, 3)], 1, 1);
        u
    };

    let mut a = mk();
    a.step();

    let mut b = mk();
    b.step_with_rule(&Rule::seeds());

    assert_ne!(
        a.population(),
        b.population(),
        "Seeds vs Conway must produce different populations"
    );
    assert!(
        b.population() > 0,
        "Seeds B2/S births new cells from dead cells with 2 neighbors"
    );
}

#[test]
fn named_rule_constructors_are_accessible_from_external_crate() {
    let rules = [
        Rule::conway(),
        Rule::highlife(),
        Rule::seeds(),
        Rule::day_and_night(),
        Rule::maze(),
        Rule::replicator(),
    ];
    let strings: Vec<String> = rules.iter().map(|r| r.to_string()).collect();
    assert_eq!(strings[0], "B3/S23");
    assert_eq!(strings[1], "B36/S23");
    assert_eq!(strings[2], "B2/S");
}

#[test]
fn rle_rule_extraction_works_from_external_crate() {
    let rle_with_rule = "x = 3, y = 3, rule = B36/S23\nbo$2bo$3o!";
    let rule = conway::rle::extract_rule(rle_with_rule).unwrap();
    assert_eq!(rule, Rule::highlife());

    let rle_without_rule = "x = 3, y = 3\nbo$2bo$3o!";
    assert!(conway::rle::extract_rule(rle_without_rule).is_none());
}

#[test]
fn universe_from_rle_with_margin_works_from_external_crate() {
    let rle = "x = 3, y = 3\nbo$2bo$3o!";
    let u = Universe::from_rle_with_margin(rle, 5).unwrap();
    assert_eq!(u.width(), 13); // 3 + 2*5
    assert_eq!(u.height(), 13);
    assert_eq!(u.population(), 5);
}
