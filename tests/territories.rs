use glide_range_map::terrain::Reach;
use glide_range_map::territories::{Contender, Point, Territories, apart, runs};

fn contender(x: f64, y: f64, elevation_m: f64) -> Contender {
    Contender { place: (x, y), elevation_m, ground: None, north: 90.0 }
}

/// Sisteron and Nossage, the example of the specification.
fn example() -> Vec<Contender> {
    vec![contender(0.0, 0.0, 540.0), contender(15.1, 0.0, 670.0)]
}

fn with_ground(site: &Contender, limits_km: Vec<(f64, Vec<f64>)>) -> Contender {
    Contender { ground: Some(Reach { limits_km, known: true, zones: Vec::new(), detours: Vec::new() }), ..site.clone() }
}

/// Free to 20 km everywhere, but not towards the east.
fn east_blocked(site: &Contender, from_km: f64) -> Contender {
    let limits = (0..360).map(|bearing: i32| if (bearing - 90).abs() > 45 { 20.0 } else { from_km }).collect();
    with_ground(site, vec![(10.0, limits)])
}

#[test]
fn line_between_sisteron_and_nossage() {
    for (glide_ratio, from_sisteron, printed) in [(10.0, 8.2, 1660), (20.0, 8.85, 1290)] {
        let ground = Territories::new(example(), &[glide_ratio], 20.0);
        let lines = ground.lines();
        assert_eq!(lines.len(), 1);
        let point = lines[0].points.iter().copied().min_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap();
        assert!((point.0 - from_sisteron).abs() < 0.01 && point.1.abs() < 0.01);
        let needed = ground.contender(0).needed_m(point, glide_ratio) + 300.0;
        assert_eq!((needed / 10.0).ceil() as i64 * 10, printed);
    }
}

#[test]
fn both_sites_need_the_same_altitude_along_the_line() {
    let swapped = example().into_iter().rev().collect();
    for sites in [example(), swapped, vec![contender(0.0, 0.0, 540.0), contender(15.1, 0.0, 540.0)]] {
        let ground = Territories::new(sites, &[10.0], 20.0);
        for &point in &ground.lines()[0].points {
            let (one, other) = (ground.contender(0), ground.contender(1));
            assert!((one.needed_m(point, 10.0) - other.needed_m(point, 10.0)).abs() < 1e-6);
            assert!(one.distance(point).max(other.distance(point)) <= 20.0 + 1e-6);
        }
    }
}

#[test]
fn a_line_stops_where_a_third_site_needs_less() {
    let mut sites = example();
    sites.push(contender(8.0, 6.0, 500.0));
    let ground = Territories::new(sites, &[10.0], 20.0);
    assert!(!ground.lines().is_empty());
    for point in ground.lines().iter().flat_map(|line| &line.points) {
        let mut needed = [0, 1, 2].map(|site| ground.contender(site).needed_m(*point, 10.0));
        needed.sort_by(f64::total_cmp);
        assert!((needed[0] - needed[1]).abs() < 1e-6);
    }
}

#[test]
fn a_third_site_can_split_a_line_in_two() {
    let sites = vec![contender(-8.0, 0.0, 500.0), contender(8.0, 0.0, 500.0), contender(0.0, 0.0, 900.0)];
    let lines = Territories::new(sites, &[10.0], 20.0).lines();
    assert_eq!(lines.iter().filter(|line| line.points.iter().all(|point| point.0.abs() < 1e-6)).count(), 2);
}

#[test]
fn lines_that_meet_end_at_the_same_place() {
    let sites = vec![contender(0.0, 0.0, 200.0), contender(12.0, 0.0, 400.0), contender(6.0, 10.0, 300.0)];
    let lines = Territories::new(sites, &[10.0], 20.0).lines();
    assert_eq!(lines.len(), 3);
    let ends: Vec<Point> = lines.iter().flat_map(|line| [line.points[0], line.points[line.points.len() - 1]]).collect();
    assert!(ends.iter().any(|one| ends.iter().filter(|other| apart(*one, **other) < 0.01).count() == 3));
}

#[test]
fn each_point_goes_to_the_site_that_needs_less() {
    let ground = Territories::new(example(), &[10.0], 20.0);
    assert!(ground.owns(0, (8.1, 0.0)) && !ground.owns(1, (8.1, 0.0)));
    assert!(ground.owns(1, (8.3, 0.0)) && !ground.owns(0, (8.3, 0.0)));
    // No ground is lost beyond the reach of the other site.
    assert!(ground.owns(1, (34.0, 0.0)) && ground.owns(0, (-19.0, 0.0)));
}

#[test]
fn a_site_listed_twice_keeps_its_ground() {
    let twice = vec![contender(0.0, 0.0, 540.0), contender(0.0, 0.0, 540.0)];
    assert!(Territories::new(twice, &[10.0], 20.0).owns(0, (5.0, 0.0)));
}

#[test]
fn sites_far_apart_share_no_line() {
    let sites = vec![contender(0.0, 0.0, 540.0), contender(41.0, 0.0, 540.0)];
    assert!(Territories::new(sites, &[10.0], 20.0).lines().is_empty());
}

#[test]
fn a_line_at_another_glide_ratio_takes_the_higher_need() {
    let ground = Territories::new(example(), &[10.0], 20.0);
    let line = &ground.lines()[0];
    assert!((ground.line_needed_m(line, (8.2, 0.0), 20.0) - 1015.0).abs() < 1e-9);
    assert!((ground.line_needed_m(line, (8.2, 0.0), 10.0) - 1360.0).abs() < 1e-9);
}

#[test]
fn a_site_high_above_its_neighbour_has_ground_only_behind_it() {
    let ground = Territories::new(vec![contender(0.0, 0.0, 100.0), contender(3.0, 0.0, 600.0)], &[10.0], 20.0);
    assert!(ground.lines().is_empty());
    assert!(!ground.owns(1, (3.0, 0.0)));
    assert_eq!(ground.extent_km(1, |_| true), Some(20.0));
    assert_eq!(ground.extent_km(1, |point| apart(point, (0.0, 0.0)) <= 20.0), None);
}

#[test]
fn extent_covers_all_the_ground() {
    let ground = Territories::new(example(), &[10.0], 20.0);
    let extent = ground.extent_km(1, |point| point.1.abs() < 1.0 && point.0 < 15.1).unwrap();
    assert!((6.9..=7.5).contains(&extent));
}

#[test]
fn runs_go_around_the_ring() {
    assert_eq!(runs(&[true, true, true]), [[0, 1, 2]]);
    assert_eq!(runs(&[false, false]), Vec::<Vec<usize>>::new());
    assert_eq!(runs(&[true, false, true, true]), [[2, 3, 0]]);
    assert_eq!(runs(&[true, false, true, false]), [[2], [0]]);
}

#[test]
fn ground_goes_to_the_site_that_terrain_does_not_block() {
    let mut sites = example();
    sites[0] = east_blocked(&sites[0], 4.0);
    let ground = Territories::new(sites, &[10.0], 20.0);
    assert!(ground.owns(0, (3.9, 0.0)) && !ground.owns(1, (3.9, 0.0)));
    // Behind the ridge, only the other site is left, though it needs more altitude.
    assert!(!ground.owns(0, (4.1, 0.0)) && ground.owns(1, (4.1, 0.0)));
    assert!(!ground.lines().iter().flat_map(|line| &line.points).any(|point| point.1.abs() < 1.0));
}

#[test]
fn bearings_follow_true_north() {
    // With north to the left of the plane, east is up.
    let turned = Contender { north: 180.0, ..east_blocked(&contender(0.0, 0.0, 540.0), 4.0) };
    assert!(turned.is_clear((10.0, 0.0), 10.0) && !turned.is_clear((0.0, 10.0), 10.0));
}

#[test]
fn a_line_can_be_blocked_at_one_glide_ratio() {
    let mut sites = example();
    sites[0] = with_ground(&sites[0], vec![(10.0, vec![20.0; 4]), (20.0, vec![5.0; 4])]);
    let ground = Territories::new(sites, &[10.0], 20.0);
    let line = &ground.lines()[0];
    assert!(ground.line_is_clear(line, (8.2, 0.0), 10.0));
    assert!(!ground.line_is_clear(line, (8.2, 0.0), 20.0));
    // Nothing is known at a glide ratio that was not looked at.
    assert!(!ground.line_is_clear(line, (8.2, 0.0), 30.0));
}

/// The lines can be for a glide ratio that a ridge blocks, while a lower one passes above it.
#[test]
fn ground_behind_a_ridge_goes_to_the_site_that_a_lower_glide_ratio_reaches() {
    let (free, ridge) = (vec![20.0; 360], vec![4.0; 360]);
    let near = with_ground(&contender(0.0, 0.0, 540.0), vec![(20.0, ridge.clone()), (10.0, free.clone())]);
    let far = with_ground(&contender(15.1, 0.0, 670.0), vec![(20.0, ridge), (10.0, free)]);
    let ground = Territories::new(vec![near, far], &[20.0, 10.0], 20.0);
    assert!(ground.owns(0, (6.0, 0.0)) && !ground.owns(1, (6.0, 0.0)));
    assert!(ground.owns(1, (9.0, 0.0)) && !ground.owns(0, (9.0, 0.0)));
    // Nobody can count on the altitudes of a line there.
    assert!(ground.lines().is_empty());
}

/// Airspace can block the lowest glide ratio, which starts higher, and leave the others.
#[test]
fn ground_goes_to_a_site_that_only_a_higher_glide_ratio_reaches() {
    let (free, blocked) = (vec![20.0; 360], vec![-1.0; 360]);
    let low_only = with_ground(&contender(0.0, 0.0, 540.0), vec![(10.0, blocked.clone()), (20.0, free)]);
    let never = with_ground(&contender(15.1, 0.0, 670.0), vec![(10.0, blocked.clone()), (20.0, blocked)]);
    let owns = |other: Contender, ratios: &[f64]| {
        Territories::new(vec![low_only.clone(), other], ratios, 20.0).owns(0, (1.0, 0.0))
    };
    assert!(!owns(never.clone(), &[10.0]));
    assert!(owns(never, &[10.0, 20.0]));
    // A site that the first glide ratio reaches comes first.
    assert!(!owns(contender(15.1, 0.0, 670.0), &[10.0, 20.0]));
}
