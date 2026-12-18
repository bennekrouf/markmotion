//! The reference logos: api0 (the logo the method was built on) and three made-up ones that
//! each break one of its assumptions. Every variant must compute, and the dot must never
//! overlap the ring as drawn.
#![allow(clippy::unwrap_used)]

use markmotion_core::{analyze, parse_svg, ColorMode, Logo, Params, Plan, Variant};

fn logo(name: &str, slit: Option<f64>) -> Logo {
    let path = format!("{}/../../tests/logos/{name}.svg", env!("CARGO_MANIFEST_DIR"));
    analyze(parse_svg(&std::fs::read_to_string(path).unwrap()).unwrap(), slit).unwrap()
}

fn check(l: &Logo, variant: Variant) -> Plan {
    let p = Params { variant, color: ColorMode::Fill, ..Params::default() };
    let plan = Plan::new(l, &p).unwrap();
    let rate = 240.0;
    let s = plan.samples(rate);
    assert_eq!(plan.collisions(l, &s, rate), 0, "{variant:?} overlaps the ring");
    assert!((3.0..12.0).contains(&plan.total), "{variant:?} loop of {:.2} s", plan.total);
    plan
}

#[test]
fn api0_measures_as_drawn() {
    let l = logo("api0", None);
    assert!((l.dot_r - 168.6).abs() < 0.5, "dot radius {}", l.dot_r);
    assert!((l.slope().to_degrees() - 33.0).abs() < 0.5, "slit at {}", l.slope().to_degrees());
    assert!((l.dot_c.x - 2607.0).abs() < 1.0 && (l.dot_c.y + 1345.6).abs() < 1.0);
    check(&l, Variant::Roll);
    check(&l, Variant::Spin);
}

#[test]
fn dot_above_the_slit_hops_onto_it() {
    let l = logo("liO", Some(25.0));
    for v in [Variant::Roll, Variant::Spin] {
        assert!(check(&l, v).notes.iter().any(|n| n.contains("hops")));
    }
}

#[test]
fn ring_left_of_the_dot_mirrors_everything() {
    let l = logo("oil", None);
    assert!(l.dir.x < 0.0, "the dot should travel left");
    check(&l, Variant::Roll);
    check(&l, Variant::Spin);
}

#[test]
fn small_logo_square_dot_moves_at_the_same_pace() {
    let small = logo("tio", Some(40.0));
    assert!(small.dot_round < 0.9 || small.warnings.iter().any(|w| w.contains("small")));
    let roll = check(&small, Variant::Roll);
    check(&small, Variant::Spin);
    // Gravity scales with the logo: the drop back onto the i takes as long as on api0.
    let big = check(&logo("api0", None), Variant::Roll);
    let drop = |p: &Plan| p.marks[p.marks.len() - 3] - p.marks[p.marks.len() - 4];
    assert!((drop(&roll) - drop(&big)).abs() < 0.15, "{} vs {}", drop(&roll), drop(&big));
}
