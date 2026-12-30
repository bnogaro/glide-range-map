mod common;

use common::{site, usual};
use glide_range_map::geo;
use glide_range_map::glide::{GlideSettings, Unit, circles_for, printed_altitude, spaced_radii};

#[test]
fn sisteron_table_of_the_specification() {
    let circles = circles_for(&site("Sisteron", 44.2875, 5.9297, Some(540.0)), &usual());
    let found: Vec<(f64, i64, i64)> =
        circles.iter().map(|circle| (circle.radius_km, circle.altitudes[0].1, circle.altitudes[1].1)).collect();
    assert_eq!(found, [(5.0, 1340, 1090), (10.0, 1840, 1340), (15.0, 2340, 1590), (20.0, 2840, 1840)]);
}

#[test]
fn altitudes_round_up() {
    for (altitude_m, unit, printed) in [
        (1340.0, Unit::Metres, 1340),
        (1340.01, Unit::Metres, 1350),
        (1_340.000_000_000_1, Unit::Metres, 1340),
        (304.8, Unit::Feet, 1000),
        (304.9, Unit::Feet, 1100),
        (-5.0, Unit::Metres, 0),
    ] {
        assert_eq!(printed_altitude(altitude_m, unit), printed);
    }
}

#[test]
fn the_lines_are_for_one_of_the_glide_ratios() {
    let settings = GlideSettings::new(&[5.0], &[30.0, 20.0, 10.0], 300.0, Unit::Metres).unwrap();
    assert_eq!((settings.line_ratio(), settings.sharing_ratios()), (30.0, vec![30.0, 10.0, 20.0]));
    let settings = settings.with_line_ratio(20.0).unwrap();
    assert_eq!((settings.line_ratio(), settings.sharing_ratios()), (20.0, vec![20.0, 10.0, 30.0]));
    // Their order still decides the colours.
    assert_eq!(settings.glide_ratios(), [30.0, 20.0, 10.0]);
    let refused = settings.with_line_ratio(15.0).unwrap_err().to_string();
    assert_eq!(refused, "the lines cannot be for glide ratio 15: the circles do not have it");
}

#[test]
fn an_unknown_elevation_gives_no_circles() {
    assert_eq!(circles_for(&site("A", 44.0, 6.0, None), &usual()).len(), 0);
}

#[test]
fn a_bearing_goes_to_a_true_distance_on_the_ground() {
    for bearing in [0.0, 77.0, 180.0, 301.5] {
        let place = geo::Ray::new(6.0, 44.0, bearing).at(20_000.0);
        assert!((geo::between((6.0, 44.0), place).1 - 20_000.0).abs() < 0.001);
    }
}

#[test]
fn radii_go_up_to_the_largest_circle() {
    assert_eq!(spaced_radii(5.0, 20.0).unwrap(), [5.0, 10.0, 15.0, 20.0]);
    assert_eq!(spaced_radii(5.0, 19.0).unwrap(), [5.0, 10.0, 15.0]);
    assert_eq!(spaced_radii(0.1, 0.3).unwrap().len(), 3);
    for (spacing, largest) in [(0.0, 20.0), (-1.0, 20.0), (25.0, 20.0), (5.0, f64::INFINITY), (f64::NAN, 20.0)] {
        assert!(spaced_radii(spacing, largest).is_err());
    }
}

#[test]
fn impossible_settings_are_refused() {
    for (radii, ratios, margin, reason) in [
        (&[][..], &[10.0][..], 300.0, "at least one circle radius is needed"),
        (&[-5.0], &[10.0], 300.0, "every circle radius must be above zero"),
        (&[5.0], &[f64::NAN], 300.0, "every glide ratio must be above zero"),
        (&[5.0], &[10.0], f64::NAN, "the margin cannot be negative"),
    ] {
        assert_eq!(GlideSettings::new(radii, ratios, margin, Unit::Metres).unwrap_err().to_string(), reason);
    }
}
