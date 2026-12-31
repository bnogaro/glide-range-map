//! Made-up places for the tests.
#![allow(dead_code, reason = "each test file is its own program, and uses only a part of this")]

use glide_range_map::airspace::Grid;
use glide_range_map::glide::{GlideSettings, Unit};
use glide_range_map::sites::{LandingSite, SiteKind};
use glide_range_map::terrain::Terrain;
use lopdf::{Dictionary, Document, Object, Stream, dictionary};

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

/// A file with these texts, one on each page, in the corner of a page of this size.
pub fn pdf(size: (i64, i64), texts: &[&str]) -> Vec<u8> {
    let mut document = Document::with_version("1.4");
    let pages = document.new_object_id();
    let font = dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"};
    let kids: Vec<Object> = texts
        .iter()
        .map(|text| {
            let content = format!("BT /F 9 Tf 40 50 Td ({text}) Tj ET");
            let content = document.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
            document.add_object(dictionary! {"Type" => "Page", "Parent" => pages, "Contents" => content}).into()
        })
        .collect();
    document.set_object(
        pages,
        dictionary! {
            "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids,
            "Resources" => dictionary! {"Font" => dictionary! {"F" => font}},
            "MediaBox" => vec![0.into(), 0.into(), size.0.into(), size.1.into()],
        },
    );
    let catalogue = document.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    document.trailer.set("Root", catalogue);
    let mut file = Vec::new();
    document.save_to(&mut file).unwrap();
    file
}
