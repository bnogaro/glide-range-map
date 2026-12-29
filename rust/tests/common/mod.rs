//! Made-up places for the tests.
#![allow(dead_code, reason = "each test file is its own program, and uses only a part of this")]

use glide_range_map::airspace::Grid;
use glide_range_map::glide::{GlideSettings, Unit};
use glide_range_map::sites::{LandingSite, SiteKind};
use glide_range_map::terrain::Terrain;

/// Size of the cells of a made-up terrain, in degrees.
pub const STEP: f64 = 0.0025;
pub const WEST: f64 = 1.6;
pub const NORTH: f64 = 43.7;
pub const COLUMNS: usize = 320;
pub const ROWS: usize = 240;

pub fn site(name: &str, lat: f64, lon: f64, elevation_m: Option<f64>) -> LandingSite {
    LandingSite {
        name: name.to_owned(),
        code: String::new(),
        lat,
        lon,
        elevation_m,
        kind: SiteKind::Outlanding,
        description: String::new(),
        source: String::new(),
    }
}

pub fn montagne_noire() -> LandingSite {
    LandingSite {
        code: "LFMG".to_owned(),
        kind: SiteKind::GlidingAirfield,
        ..site("Montagne Noire", 43.40638, 1.98917, Some(447.0))
    }
}

/// Glide ratio 10 arrives 747 m high and gains 100 m each kilometre, glide ratio 20 only 50 m.
pub fn usual() -> GlideSettings {
    GlideSettings::new(&[5.0, 10.0, 15.0, 20.0], &[10.0, 20.0], 300.0, Unit::Metres).unwrap()
}

/// Ground whose height depends on its column.
pub fn terrain(columns: usize, height: impl Fn(usize) -> i16) -> Terrain {
    let heights_m = (0..ROWS).flat_map(|_| (0..columns).map(&height)).collect();
    Terrain { heights_m, grid: Grid { west: WEST, north: NORTH, step_lon: STEP, step_lat: STEP, rows: ROWS, columns } }
}
