mod common;

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use common::{COLUMNS, NORTH, STEP, WEST, montagne_noire, site, terrain, usual};
use glide_range_map::geo;
use glide_range_map::terrain::{Area, Ground, Reach, TOO_HIGH, Terrain, check_terrain, find_reach, read_terrain};

/// Clear up to the last circle.
const FREE: f64 = 20.0;

/// A ridge from north to south, two cells wide, 9.8 km east of the site.
fn wall(height_m: i16) -> Terrain {
    let column = ((2.11 - WEST) / STEP).round() as usize;
    terrain(COLUMNS, |c| if c == column || c == column + 1 { height_m } else { 200 })
}

fn reach(ground: &Terrain, clearance_m: f64) -> Reach {
    find_reach(&montagne_noire(), ground, &usual(), clearance_m, 360, None).unwrap()
}

fn made_up() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/library/files/made-up.xcm")
}

#[test]
fn low_ground_blocks_nothing() {
    let found = reach(&terrain(COLUMNS, |_| 200), 100.0);
    assert!(found.known);
    assert_eq!(found.limits_km, [(10.0, vec![FREE; 360]), (20.0, vec![FREE; 360])]);
}

#[test]
fn a_ridge_blocks_everything_behind_it() {
    let found = reach(&wall(3000), 100.0);
    for ratio in [10.0, 20.0] {
        let east = found.limits_at(ratio)[90];
        assert!(9.0 < east && east < 9.9);
        assert_eq!(found.limits_at(ratio)[270], FREE);
    }
}

#[test]
fn a_lower_glide_ratio_clears_a_ridge_that_another_does_not() {
    // 9.5 km away, glide ratio 10 is at 1700 m and glide ratio 20 at 1220 m.
    let found = reach(&wall(1400), 100.0);
    assert_eq!(found.limits_at(10.0)[90], FREE);
    assert!(found.limits_at(20.0)[90] < 9.9);
}

#[test]
fn the_clearance_counts() {
    assert_eq!(reach(&wall(1450), 100.0).limits_at(10.0)[90], FREE);
    assert!(reach(&wall(1450), 300.0).limits_at(10.0)[90] < 9.9);
}

#[test]
fn ground_too_close_to_the_site_itself_leaves_nothing() {
    let found = reach(&terrain(COLUMNS, |_| 700), 100.0);
    assert_eq!(found.limits_km, [(10.0, vec![-1.0; 360]), (20.0, vec![-1.0; 360])]);
}

#[test]
fn no_elevation_no_reach() {
    let unknown = site("Unknown", 43.4, 2.0, None);
    assert!(find_reach(&unknown, &wall(200), &usual(), 50.0, 360, None).is_none());
}

#[test]
fn ground_that_the_file_leaves_out_is_not_crossed() {
    let found = reach(&terrain(200, |_| 200), 100.0);
    assert!(!found.known);
    assert!(found.limit_km(10.0, 90.0) < 10.0);
    assert_eq!(found.limit_km(10.0, 270.0), FREE);
}

#[test]
fn every_clear_glide_stays_above_the_ground() {
    // Hills without any order that a mistake could hide in.
    let mut state = 1_u32;
    let mut ground = terrain(COLUMNS, |_| 0);
    for (cell, height) in ground.heights_m.iter_mut().enumerate() {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        // Low close to the site, or no glide would even start.
        let near = (cell / COLUMNS).abs_diff(117) < 12 && (cell % COLUMNS).abs_diff(155) < 12;
        *height = if near { 200 } else { 200 + ((state >> 16) % 900) as i16 };
    }
    let found = find_reach(&montagne_noire(), &ground, &usual(), 100.0, 72, None).unwrap();
    let mut checked = 0;
    for (ratio, limits) in &found.limits_km {
        for (number, limit) in limits.iter().enumerate() {
            let ray = geo::Ray::new(1.98917, 43.40638, number as f64 * 5.0);
            for step in 0..(limit.max(0.0) * 20.0) as usize {
                let metres = step as f64 * 50.0;
                let (lon, lat) = ray.at(metres);
                let (row, column) = (((NORTH - lat) / STEP).round(), ((lon - WEST) / STEP).round());
                let nearest = ground.heights_m[row as usize * COLUMNS + column as usize];
                assert!(f64::from(nearest) + 100.0 <= 747.0 + metres / ratio + 1.0);
                checked += 1;
            }
        }
    }
    assert!(checked > 5000);
    // Some glides are stopped, and others are not.
    let limits: Vec<f64> = found.limits_km.iter().flat_map(|(_, limits)| limits.clone()).collect();
    assert!(limits.iter().any(|limit| *limit < 5.0) && limits.contains(&FREE));
}

#[test]
fn limit_between_two_bearings_is_the_shorter() {
    let found = find_reach(&montagne_noire(), &wall(3000), &usual(), 100.0, 4, None).unwrap();
    assert!(found.limit_km(10.0, 90.0) < 10.0);
    assert_eq!(found.limit_km(10.0, 45.0), found.limit_km(10.0, 90.0));
    assert_eq!(found.limit_km(10.0, -90.0), FREE);
}

#[test]
fn reads_a_map_file() {
    // The heights that the made-up file was written with.
    let found = read_terrain(&made_up(), None).unwrap();
    let grid = found.grid;
    assert_eq!((grid.rows, grid.columns, grid.west, grid.north), (384, 512, 1.3, 43.9));
    assert_eq!((grid.step_lon, grid.step_lat), (0.0025, 0.0025));
    assert_eq!(found.heights_m.iter().map(|height| i64::from(*height)).sum::<i64>(), 227_824_982);
    let at = |row: usize, column: usize| found.heights_m[row * 512 + column];
    assert_eq!([at(0, 0), at(100, 200), at(383, 511), at(383, 0), at(0, 511)], [0, 97, TOO_HIGH, 107, 180]);
}

#[test]
fn reads_only_the_tiles_around_an_area() {
    let whole = read_terrain(&made_up(), None).unwrap();
    let area = Area { west: 1.95, south: 43.38, east: 2.0, north: 43.41 };
    let part = read_terrain(&made_up(), Some(area)).unwrap();
    assert_eq!((part.grid.rows, part.grid.columns), (64, 64));
    for (lon, lat) in [(1.951, 43.381), (1.999, 43.409), (1.9712, 43.4013)] {
        assert_eq!(part.around(lon, lat), whole.around(lon, lat));
        assert!(part.around(lon, lat).1 < TOO_HIGH);
    }
    assert_eq!(part.around(1.5, 43.4), (TOO_HIGH, TOO_HIGH));
    check_terrain(&made_up()).unwrap();
}

/// The made-up map file, with one of its parts changed.
fn changed(part: &str, method: zip::CompressionMethod, change: impl Fn(Vec<u8>) -> Vec<u8>) -> Result<Terrain, String> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(made_up()).unwrap()).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("map.xcm");
    let mut output = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    for name in ["terrain.jp2", "terrain.j2w"] {
        let mut data = Vec::new();
        archive.by_name(name).unwrap().read_to_end(&mut data).unwrap();
        output.start_file(name, zip::write::SimpleFileOptions::default().compression_method(method)).unwrap();
        output.write_all(&if name == part { change(data) } else { data }).unwrap();
    }
    output.finish().unwrap();
    read_terrain(&path, None).map_err(|error| error.to_string())
}

#[test]
fn a_compressed_picture_is_read_too() {
    let whole = read_terrain(&made_up(), None).unwrap();
    let found = changed("", zip::CompressionMethod::Deflated, |data| data).unwrap();
    assert_eq!(found.heights_m, whole.heights_m);
}

#[test]
fn a_file_that_cannot_be_used_is_refused() {
    let refused = "map.xcm: no terrain found, choose an XCSoar map file (.xcm)";
    let stored = zip::CompressionMethod::Stored;
    for world in ["1 2 3", "0.1 0.2 0 -0.1 1 43", "0.1 0 0 0.1 1 43", "a b c d e f"] {
        assert_eq!(changed("terrain.j2w", stored, |_| world.into()).unwrap_err(), refused);
    }
    // Cut short, empty, and with heights that are not signed.
    assert_eq!(changed("terrain.jp2", stored, |data| data[..data.len() / 2].to_vec()).unwrap_err(), refused);
    assert_eq!(changed("terrain.jp2", stored, |_| Vec::new()).unwrap_err(), refused);
    let unsigned = |mut data: Vec<u8>| {
        let start = data.windows(4).position(|bytes| bytes == [0xFF, 0x4F, 0xFF, 0x51]).unwrap();
        data[start + 42] = 0x0F;
        data
    };
    assert_eq!(changed("terrain.jp2", stored, unsigned).unwrap_err(), refused);
    let no_archive = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    assert!(check_terrain(&no_archive).unwrap_err().to_string().contains("no terrain found"));
    assert!(check_terrain(Path::new("nowhere.xcm")).unwrap_err().is_missing_file());
}

#[test]
fn enough_ground_is_read_for_all_circles() {
    let ground = Ground { path: made_up(), clearance_m: 50.0, airspace: None, detours: false };
    let (known, unknown) = (montagne_noire(), site("Unknown", 43.4, 2.0, None));
    let found = ground.limits(&[&known, &unknown], &usual(), 360).unwrap();
    let whole = find_reach(&known, &read_terrain(&made_up(), None).unwrap(), &usual(), 50.0, 360, None);
    assert_eq!(found, [whole, None]);
    assert_eq!(ground.limits(&[], &usual(), 360).unwrap().len(), 0);
}
