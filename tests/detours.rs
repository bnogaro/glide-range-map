//! The lowest altitudes with detours, checked against another way to work them out wherever there is one.

mod common;

use std::sync::Arc;

use common::{COLUMNS, NORTH, ROWS, STEP, WEST, montagne_noire, site, terrain, usual};
use glide_range_map::airspace::{ALLOWED, Airspace};
use glide_range_map::detours::{Field, Obstacles, chains};
use glide_range_map::geo;
use glide_range_map::glide::{GlideSettings, Unit};
use glide_range_map::sites::LandingSite;
use glide_range_map::terrain::{Reach, TOO_HIGH, Terrain};
use glide_range_map::territories::{Contender, Point, Territories, apart};

const HOME: (f64, f64) = (1.98917, 43.40638);
const ARRIVAL_M: f64 = 747.0;
const CLEARANCE_M: f64 = 50.0;

/// Ground whose height depends on its longitude and latitude.
fn ground(height: impl Fn(f64, f64) -> i16) -> Terrain {
    let mut made = terrain(COLUMNS, |_| 0);
    for (cell, height_m) in made.heights_m.iter_mut().enumerate() {
        *height_m = height(WEST + (cell % COLUMNS) as f64 * STEP, NORTH - (cell / COLUMNS) as f64 * STEP);
    }
    made
}

fn obstacles(ground: Terrain, zones: &str) -> Arc<Obstacles> {
    let barrier = (!zones.is_empty()).then(|| {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("airspace.txt");
        std::fs::write(&path, zones).unwrap();
        let allowed = ALLOWED.map(str::to_owned).to_vec();
        Airspace { path, allowed, allowed_zones: Vec::new(), qnh_hpa: 1013.0 }.on(ground.grid).unwrap()
    });
    Arc::new(Obstacles::new(ground, barrier, CLEARANCE_M, &usual()))
}

fn field(site: &LandingSite, obstacles: &Arc<Obstacles>, ratio: f64) -> Field {
    Field::new(site, obstacles, &usual(), ratio).unwrap()
}

fn home(ground: Terrain, zones: &str, ratio: f64) -> Field {
    field(&montagne_noire(), &obstacles(ground, zones), ratio)
}

fn from_home(bearing: f64, km: f64) -> (f64, f64) {
    geo::towards(HOME.0, HOME.1, bearing, km * 1000.0)
}

fn at(field: &Field, (lon, lat): (f64, f64)) -> Option<f64> {
    field.altitude_at(lon, lat)
}

/// A wall 9.8 km to the east, that ends 5 km to the south of the site and goes on to the north.
fn wall(height_m: i16) -> Terrain {
    ground(|lon, lat| if (2.108..2.113).contains(&lon) && lat > 43.36 { height_m } else { 200 })
}

/// Hills without any order that a mistake could hide in, and low ground around the site.
fn hills(most_m: u32) -> Terrain {
    let mut state = 1_u32;
    let mut made = terrain(COLUMNS, |_| 0);
    for (cell, height) in made.heights_m.iter_mut().enumerate() {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let near = (cell / COLUMNS).abs_diff(117) < 12 && (cell % COLUMNS).abs_diff(155) < 12;
        // Few and high, so that there is a way between them.
        let is_hill = (state >> 24).is_multiple_of(40) && !near;
        *height = if is_hill { 600 + ((state >> 8) % most_m) as i16 } else { 200 };
    }
    made
}

#[test]
fn without_obstacles_the_lines_are_circles() {
    for ratio in [10.0, 20.0] {
        let field = home(terrain(COLUMNS, |_| 200), "", ratio);
        for bearing in 0..72 {
            for km in [0.3, 4.0, 11.0, 19.9] {
                let place = from_home(f64::from(bearing) * 5.0, km);
                let expected = ARRIVAL_M + 1000.0 * km / ratio;
                assert!((at(&field, place).unwrap() - expected).abs() < 0.02, "{bearing} {km}");
            }
            assert_eq!(at(&field, from_home(f64::from(bearing) * 5.0, 20.1)), None);
        }
        for km in [5.0, 20.0] {
            let contour = field.contour(ARRIVAL_M + 1000.0 * km / ratio);
            let lines = chains(&contour.links);
            assert!(lines.len() == 1 && lines[0].1, "one closed line");
            for crossing in contour.crossings.values() {
                let (_, metres) = geo::between(HOME, field.place(crossing.spot));
                assert!((metres - 1000.0 * km).abs() < 1.5, "{metres}");
                assert!(crossing.is_open && !crossing.is_ground);
            }
        }
    }
}

#[test]
fn a_glide_goes_around_the_end_of_a_wall() {
    let field = home(wall(3000), "", 20.0);
    // In front of it, nothing changes.
    assert!((at(&field, from_home(90.0, 9.0)).unwrap() - (ARRIVAL_M + 450.0)).abs() < 0.02);
    let behind = from_home(90.0, 11.0);
    let found = at(&field, behind).unwrap();
    // Along both sides of the end of the wall, which is as wide as one cell more.
    let end = (2.1105, 43.36);
    let around_m = geo::between(HOME, end).1 + geo::between(end, behind).1;
    let expected = ARRIVAL_M + around_m / 20.0;
    assert!(expected - 2.0 < found && found < expected + 25.0, "{found} {expected}");
    let way = field.way(behind.0, behind.1).unwrap();
    assert!(way.len() > 2 && way.iter().any(|((_, lat), _)| *lat < 43.3605));
    assert!((way[0].1 - found).abs() < 1e-9 && (way[way.len() - 1].1 - ARRIVAL_M).abs() < 1e-9);
}

#[test]
fn a_glide_passes_over_a_ridge_when_that_is_lower() {
    // 9.6 km away, glide ratio 20 arrives at 1227 m.
    let field = home(ground(|lon, _| if (2.108..2.113).contains(&lon) { 1300 } else { 200 }), "", 20.0);
    let behind = at(&field, from_home(90.0, 12.0)).unwrap();
    // 1350 m over the near side of the ridge, about 9.6 km away.
    assert!((1350.0 + 115.0..1350.0 + 135.0).contains(&behind), "{behind}");
    // Even further behind, the glide from the ridge still decides.
    let further = at(&field, from_home(90.0, 14.0)).unwrap();
    assert!((further - behind - 100.0).abs() < 1.0);
}

#[test]
fn no_altitude_is_lower_than_its_glide_needs() {
    let made = hills(2000);
    let shared = obstacles(made.clone(), "");
    let mut turned = 0;
    for ratio in [10.0, 20.0] {
        let field = field(&montagne_noire(), &shared, ratio);
        for number in 0..400 {
            let place = from_home(f64::from(number) * 137.5, 1.0 + f64::from(number) * 0.045);
            let Some(way) = field.way(place.0, place.1) else { continue };
            assert!(way[0].1 >= ARRIVAL_M + 1000.0 * (1.0 + f64::from(number) * 0.045) / ratio - 0.02);
            turned += usize::from(way.len() > 2);
            for ends in way.windows(2) {
                let ((from, from_m), (to, to_m)) = (ends[0], ends[1]);
                let (bearing, metres) = geo::between(from, to);
                assert!(from_m - metres / ratio >= to_m - 0.05, "the next corner is reached too low");
                let ray = geo::Ray::new(from.0, from.1, bearing);
                for step in 0..=(metres / 50.0) as usize {
                    let flown = step as f64 * 50.0;
                    let (lon, lat) = ray.at(flown);
                    let (row, column) = (((NORTH - lat) / STEP).round(), ((lon - WEST) / STEP).round());
                    let nearest = made.heights_m[row as usize * COLUMNS + column as usize];
                    assert!(f64::from(nearest) + CLEARANCE_M <= from_m - flown / ratio + 0.05);
                }
            }
        }
    }
    assert!(turned > 100, "{turned}");
}

#[test]
fn a_line_is_never_further_than_its_altitude_allows() {
    let field = home(hills(2000), "", 20.0);
    let (mut open, mut ground) = (0, 0);
    for altitude_m in [997.0, 1247.0, 1500.0] {
        for crossing in field.contour(altitude_m).crossings.values() {
            assert!(field.altitude_m(crossing.spot).unwrap() <= altitude_m + 0.01);
            *(if crossing.is_ground { &mut ground } else { &mut open }) += 1;
        }
    }
    assert!(open > 200 && ground > 200);
}

#[test]
fn rounding_does_not_move_a_point_of_a_line_to_the_next_cell() {
    let field = home(hills(2000), &zone("SFC", "FL 195", "43:22:48"), 20.0);
    let mut checked = 0;
    for crossing in field.contour(1500.0).crossings.values() {
        let (lon, lat) = field.place(crossing.spot);
        let expected = field.altitude_m(crossing.spot);
        assert!(expected.is_some());
        for (east, north) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            assert_eq!(field.altitude_at(lon * (1.0 + east * 1e-15), lat * (1.0 + north * 1e-15)), expected);
            checked += 1;
        }
    }
    assert!(checked > 1000);
}

#[test]
fn unknown_ground_is_never_crossed() {
    let made = ground(|lon, _| if lon > 2.11 { TOO_HIGH } else { 200 });
    let field = home(made, "", 10.0);
    assert!(at(&field, from_home(90.0, 9.0)).is_some());
    assert_eq!(at(&field, from_home(90.0, 11.0)), None);
    // Nor what lies beyond the file: it ends 26 km to the west and 32 km to the north.
    let edge = site("Edge", 43.4, 1.62, Some(447.0));
    let field = field_at_edge(&edge);
    assert!(at(&field, (1.61, 43.4)).is_some());
    assert_eq!(at(&field, (1.59, 43.4)), None);
}

fn field_at_edge(edge: &LandingSite) -> Field {
    field(edge, &obstacles(terrain(COLUMNS, |_| 200), ""), 10.0)
}

#[test]
fn a_site_that_nobody_can_arrive_over_has_no_lines() {
    let new =
        |site: &LandingSite, height_m| Field::new(site, &obstacles(terrain(COLUMNS, |_| height_m), ""), &usual(), 10.0);
    assert!(new(&montagne_noire(), 200).is_some());
    assert!(new(&montagne_noire(), 700).is_none());
    assert!(new(&site("Unknown", 43.4, 2.0, None), 200).is_none());
    assert!(new(&site("Outside", 45.0, 2.0, Some(200.0)), 200).is_none());
}

fn zone(floor: &str, ceiling: &str, south: &str) -> String {
    format!(
        "AC D\nAN ZONE\nAL {floor}\nAH {ceiling}\nDP 43:42:00 N 002:06:36 E\nDP 43:42:00 N 002:09:00 E\n\
         DP {south} N 002:09:00 E\nDP {south} N 002:06:36 E\n"
    )
}

#[test]
fn a_glide_goes_around_a_blocked_zone() {
    let flat = || terrain(COLUMNS, |_| 200);
    let field = home(flat(), &zone("SFC", "FL 195", "43:22:48"), 20.0);
    let inside = (2.13, 43.40638);
    assert_eq!(at(&field, inside), None);
    let behind = from_home(90.0, 14.0);
    let found = at(&field, behind).unwrap();
    let straight = ARRIVAL_M + 700.0;
    // Both corners in the south are 3 km from the straight way.
    assert!(straight + 100.0 < found && found < straight + 200.0, "{found}");
    // No line enters it, and those along its side are cut where their altitude is not allowed.
    for crossing in field.contour(ARRIVAL_M + 750.0).crossings.values() {
        let (lon, lat) = field.place(crossing.spot);
        assert!(!((2.11..2.15).contains(&lon) && lat > 43.38));
    }
}

#[test]
fn a_glide_passes_over_a_low_zone_and_under_a_high_one() {
    let flat = || terrain(COLUMNS, |_| 200);
    let behind = from_home(90.0, 14.0);
    let over = at(&home(flat(), &zone("SFC", "1300M AMSL", "43:06:00"), 20.0), behind).unwrap();
    // 1300 m over the near side of the zone, about 9.7 km away.
    assert!((1300.0 + 190.0..1300.0 + 240.0).contains(&over), "{over}");
    let under = at(&home(flat(), &zone("2000M AMSL", "FL 195", "43:06:00"), 20.0), behind).unwrap();
    assert!((under - ARRIVAL_M - 700.0).abs() < 0.02);
    // With a zone over the way out, nobody can come from above the first one.
    let both = format!(
        "{}{}",
        zone("SFC", "1300M AMSL", "43:06:00"),
        zone("1250M AMSL", "FL 195", "43:06:00").replace("002:06:36", "001:50:00").replace("ZONE", "ABOVE")
    );
    assert_eq!(at(&home(flat(), &both, 20.0), behind), None);
}

#[test]
fn a_line_beside_a_zone_is_cut_where_its_altitude_is_not_allowed() {
    let field = home(
        terrain(COLUMNS, |_| 200),
        &zone("1100M AMSL", "FL 195", "43:06:00").replace("002:06:36", "002:02:24"),
        20.0,
    );
    // Under the zone up to 1100 m. The line for 1700 m would be inside of it.
    let contour = field.contour(1700.0);
    let beside: Vec<bool> = contour
        .crossings
        .values()
        .filter(|crossing| (2.03..2.16).contains(&field.place(crossing.spot).0))
        .map(|crossing| crossing.is_open)
        .collect();
    assert!(beside.iter().any(|open| !open), "{beside:?}");
}

/// A plane around the site, in kilometres.
fn locate(point: Point) -> (f64, f64) {
    geo::towards(HOME.0, HOME.1, point.0.atan2(point.1).to_degrees(), point.0.hypot(point.1) * 1000.0)
}

fn territories(made: &Terrain, zones: &str, detours: bool) -> Territories {
    let shared = obstacles(made.clone(), zones);
    let contenders = [((0.0, 0.0), 447.0), ((9.0, 0.0), 500.0), ((2.0, -9.0), 400.0)].map(|(place, elevation_m)| {
        let (lon, lat) = locate(place);
        let one = site("One", lat, lon, Some(elevation_m));
        let detours = [10.0, 20.0].iter().filter_map(|&ratio| Field::new(&one, &shared, &usual(), ratio)).collect();
        let ground = Reach { limits_km: Vec::new(), known: true, zones: Vec::new(), detours };
        Contender { place, elevation_m, ground: Some(ground), north: 90.0 }
    });
    let plain = contenders.iter().map(|one| Contender { ground: None, ..one.clone() }).collect();
    if detours {
        Territories::new(contenders.to_vec(), &[10.0, 20.0], 20.0).with_detours(Box::new(locate), 0.25)
    } else {
        Territories::new(plain, &[10.0, 20.0], 20.0)
    }
}

#[test]
fn without_obstacles_the_ground_is_shared_as_by_circles() {
    let flat = terrain(COLUMNS, |_| 200);
    let (with, without) = (territories(&flat, "", true), territories(&flat, "", false));
    let (mut found, mut expected) = (with.lines(), without.lines());
    found.sort_by_key(|line| line.sites);
    expected.sort_by_key(|line| line.sites);
    assert_eq!(found.iter().map(|line| line.sites).collect::<Vec<_>>(), [[0, 1], [2, 0], [2, 1]]);
    for (line, other) in found.iter().zip(&expected) {
        assert_eq!(line.sites, other.sites);
        for point in &line.points {
            let nearest = other.points.iter().map(|other| apart(*point, *other)).fold(f64::INFINITY, f64::min);
            assert!(nearest < 0.6, "{point:?} {nearest}");
            let needed = with.line_needed_m(line, *point, 10.0);
            assert!((needed - without.line_needed_m(line, *point, 10.0)).abs() < 0.5);
        }
    }
    for number in 0..200 {
        let angle = f64::from(number);
        let point = (0.05 * angle * angle.cos(), 0.05 * angle * angle.sin());
        for one in 0..3 {
            assert_eq!(with.owns(one, point), without.owns(one, point), "{one} {point:?}");
        }
    }
    let extent = |shared: &Territories| shared.extent_km(0, |point| apart(point, (0.0, 0.0)) < 12.0).unwrap();
    assert!((extent(&with) - extent(&without)).abs() < 1.0);
}

#[test]
fn the_ground_behind_a_wall_goes_to_the_site_that_a_detour_reaches_from_lowest() {
    let shared =
        territories(&ground(|lon, lat| if (2.03..2.035).contains(&lon) && lat > 43.3 { 3000 } else { 200 }), "", true);
    // The wall is 3.5 km to the east of the first site, and the line between them would be further east.
    assert!(shared.owns(0, (3.0, 0.0)) && !shared.owns(0, (4.5, 0.0)));
    assert!(shared.owns(1, (4.5, 0.0)));
    for line in shared.lines() {
        for point in &line.points {
            let [one, other] =
                line.sites.map(|number| shared.contender(number).ground.as_ref().unwrap().field(10.0).unwrap());
            let (lon, lat) = locate(*point);
            let above = |field: &Field| field.altitude_at(lon, lat).unwrap();
            assert!((above(one) - above(other)).abs() <= 0.5);
            assert!(
                shared.line_is_clear(&line, *point, 20.0) || shared.line_needed_m(&line, *point, 20.0).is_infinite()
            );
        }
    }
}

/// Over a zone that is left by its near side, high enough for both sites, they need the same everywhere. Further back,
/// ways out by different sides still meet in lines.
/// Rounding must not draw lines there.
#[test]
fn no_line_is_drawn_where_the_same_zone_decides_for_both_sites() {
    let flat = terrain(COLUMNS, |_| 200);
    // 2 to 7 km to the east of the first site and 4 to 9 km to the north, right behind the middle of the first two.
    let square = "AC R\nAN SQUARE\nAL SFC\nAH 1500M AMSL\nDP 43:26:33 N 002:00:50 E\nDP 43:29:15 N 002:00:50 E\n\
                  DP 43:29:15 N 002:04:32 E\nDP 43:26:33 N 002:04:32 E\n";
    let points = |zones: &str| -> Vec<Point> {
        let lines = territories(&flat, zones, true).lines();
        lines.into_iter().filter(|line| line.sites == [0, 1]).flat_map(|line| line.points).collect()
    };
    let count = |points: &[Point], from: f64, to: f64| {
        points.iter().filter(|(x, y)| (0.0..9.0).contains(x) && (from..to).contains(y)).count()
    };
    let (without, with) = (points(""), points(square));
    assert!(count(&without, 4.0, 5.4) > 0);
    assert_eq!(count(&with, 4.0, 5.4), 0);
    // In front of it, the line stays.
    assert!(count(&with, -5.0, 3.0) >= count(&without, -5.0, 3.0));
}

/// Each side of a wall goes to its own site: the wall decides for both, but not the same way.
#[test]
fn a_line_stays_where_two_ways_over_a_ridge_meet() {
    // Two ridges, one before each site, and the ground between them.
    let ridge = |lon: f64| (2.015..2.02).contains(&lon) || (2.075..2.08).contains(&lon);
    let made = ground(|lon, _| if ridge(lon) { 1300 } else { 200 });
    let lines = territories(&made, "", true).lines();
    let between = lines.iter().filter(|line| line.sites == [0, 1]).flat_map(|line| &line.points);
    assert!(between.filter(|(x, y)| (3.0..6.0).contains(x) && y.abs() < 3.0).count() > 10);
}

#[test]
fn the_search_also_works_for_large_circles() {
    let settings = GlideSettings::new(&[60.0], &[40.0], 300.0, Unit::Feet).unwrap();
    let grid = terrain(COLUMNS, |_| 200).grid;
    let grid = glide_range_map::airspace::Grid { west: 0.9, north: 44.2, step_lon: 0.0068, step_lat: 0.0068, ..grid };
    let wide = Terrain { heights_m: vec![200; ROWS * COLUMNS], grid };
    let shared = Arc::new(Obstacles::new(wide, None, CLEARANCE_M, &settings));
    let field = Field::new(&montagne_noire(), &shared, &settings, 40.0).unwrap();
    for bearing in 0..36 {
        let found = at(&field, from_home(f64::from(bearing) * 10.0, 59.0)).unwrap();
        assert!((found - ARRIVAL_M - 1475.0).abs() < 0.1, "{found}");
    }
}

#[test]
fn pieces_join_into_lines() {
    assert_eq!(chains(&[[1, 2], [2, 3], [3, 1]]), [(vec![1, 2, 3], true)]);
    assert_eq!(chains(&[[2, 3], [1, 2], [7, 8]]), [(vec![1, 2, 3], false), (vec![7, 8], false)]);
    assert_eq!(chains::<u8>(&[]), []);
}
