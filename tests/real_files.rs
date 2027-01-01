//! Checks on published files, pinned to fixed versions where the publisher keeps them.
//!
//! The files are downloaded, not stored here, because they carry no licence. Run with `make test-network`.

use std::path::PathBuf;
use std::process::Command;

use glide_range_map::airspace::read_airspace;
use glide_range_map::basulm::Cards;
use glide_range_map::internet::{Progress, Web};
use glide_range_map::library::Library;
use glide_range_map::sites::{SiteFile, find_duplicates, read_sites};
use glide_range_map::terrain::{Area, read_terrain};
use glide_range_map::vac::{Atlas, Cycle};
use glide_range_map::window::downloads::{fetch, read_areas};
use glide_range_map::window::files::{Role, add};
use glide_range_map::window::sources::source;

const ALPS: &str = "https://raw.githubusercontent.com/planeur-net/outlanding/bd3864fcf6120c7cd0cf708f2a348189d29b3601";
const FRANCE: &str = "https://raw.githubusercontent.com/XCSoar/xcsoar-data-content/\
                      16b6d536cf55204725884f678e4e45c13c61ab7d/data/content/waypoint/country";
const AIRSPACE: &str =
    "https://raw.githubusercontent.com/planeur-net/airspace/4d4ab576364ca8f2b886efbb2fa2bc7ef669d96a";
/// Published again each day.
const OPENAIP: &str = "https://storage.openaip.net/openaip-system-exports";
/// `XCSoar` publishes only the current version.
const TERRAIN: &str = "https://download.xcsoar.org/source/map/region";

/// With curl, which Linux, macOS and Windows all have: the program itself never downloads anything.
fn download(folder: &str, name: &str) -> (tempfile::TempDir, PathBuf) {
    let to = tempfile::tempdir().unwrap();
    let path = to.path().join(name);
    let options = ["--fail", "--silent", "--show-error", "--location", "--retry", "3", "--output"];
    let done = Command::new("curl").args(options).arg(&path).arg(format!("{folder}/{name}")).status().unwrap();
    assert!(done.success(), "{name}");
    (to, path)
}

fn sites(folder: &str, name: &str) -> SiteFile {
    let (_folder, path) = download(folder, name);
    read_sites(&path).unwrap()
}

#[test]
#[ignore = "downloads"]
fn the_alps_guide_and_the_france_file_describe_the_same_fields() {
    let guide = sites(ALPS, "guide_aires_securite.cup");
    for loaded in [&guide, &sites(ALPS, "guide_aires_securite.cupx")] {
        assert_eq!((loaded.sites.len(), loaded.skipped.len()), (135, 1));
    }
    let france = sites(FRANCE, "FR-WPT-National-XCSoar.cup");
    assert_eq!((france.sites.len(), france.not_landable, france.skipped.len()), (1482, 4806 - 1482, 0));

    let pairs = find_duplicates(&guide.sites, &france.sites);
    assert_eq!(pairs.len(), 131);
    let differs = |first: usize, second: usize| {
        let (one, other) = (guide.sites[first].elevation_m, france.sites[second].elevation_m);
        one.zip(other).is_some_and(|(one, other)| (one - other).abs() >= 20.0)
    };
    assert!(
        pairs.iter().any(|pair| guide.sites[pair.first].name.contains("Nossage") && differs(pair.first, pair.second))
    );
}

#[test]
#[ignore = "downloads"]
fn the_terrain_of_xcsoar_has_the_known_heights() {
    let (_folder, path) = download(TERRAIN, "FRA_SW_HighRes.xcm");
    let terrain = read_terrain(&path, Some(Area { west: 1.3, south: 43.0, east: 2.6, north: 43.8 })).unwrap();
    let grid = &terrain.grid;
    let highest = |lon: f64, lat: f64| {
        let row = ((grid.north - lat) / grid.step_lat) as usize;
        let column = ((lon - grid.west) / grid.step_lon) as usize;
        let around = (row - 1..=row + 1).flat_map(|row| (column - 1..=column + 1).map(move |column| (row, column)));
        around.map(|(row, column)| terrain.heights_m[row * grid.columns + column]).max().unwrap()
    };
    // Pic de Nore, 1211 m, and Montagne Noire airfield, 447 m.
    assert!((1190..=1215).contains(&highest(2.4636, 43.4236)), "{}", highest(2.4636, 43.4236));
    assert!((435..=470).contains(&highest(1.98917, 43.40638)), "{}", highest(1.98917, 43.40638));
}

#[test]
#[ignore = "downloads"]
fn the_french_airspace_is_read_whole() {
    let (_folder, path) = download(AIRSPACE, "france.txt");
    let zones = read_airspace(&path).unwrap();
    assert_eq!(zones.len(), 1593);
    // Glider sectors, which the file gives the class G or E.
    assert_eq!(zones.iter().filter(|zone| zone.group == "GSEC").count(), 162);
    let restricted = zones.iter().find(|zone| zone.name.starts_with("LF-R3103A")).unwrap();
    assert!(["R", "GSEC"].contains(&restricted.group));
}

#[test]
#[ignore = "downloads"]
fn the_pages_of_the_tips_are_there_and_name_the_files() {
    for role in [Role::Chart, Role::Sites, Role::Terrain, Role::Airspace] {
        let source = source(role).unwrap();
        let pages: String = source.pages.iter().map(|(_, address)| page(address)).collect();
        // openAIP lists its files over many pages. Another test reads two of them.
        let files = source.tip.split([' ', ',']).map(|word| word.trim_end_matches('.'));
        for file in files
            .filter(|word| !word.starts_with("de_") && [".cup", ".xcm", ".txt"].iter().any(|kind| word.ends_with(kind)))
        {
            assert!(pages.contains(file), "{file}");
        }
    }
}

#[test]
#[ignore = "downloads"]
fn the_files_of_openaip_are_read_whole() {
    let germany = sites(OPENAIP, "de_apt.cup");
    assert!(germany.sites.len() > 700 && germany.skipped.is_empty(), "{}", germany.sites.len());

    let (_folder, path) = download(OPENAIP, "de_asp_v2.txt");
    let zones = read_airspace(&path).unwrap();
    assert!(zones.len() > 600, "{}", zones.len());
    // The whole north of the country, for information only.
    assert_eq!(zones.iter().find(|zone| zone.name == "EDWW").unwrap().group, "G");

    let (_folder, path) = download(OPENAIP, "de_asp_v1.txt");
    assert!(read_airspace(&path).is_err());
}

fn page(address: &str) -> String {
    // GitHub shows this file as the page, and refuses some networks the page itself.
    let address = address
        .strip_prefix("https://github.com/")
        .map_or(address.to_owned(), |name| format!("https://raw.githubusercontent.com/{name}/main/README.md"));
    let done = Command::new("curl").args(["--fail", "--silent", "--show-error", "--location", &address]).output();
    let done = done.unwrap();
    assert!(done.status.success(), "{address}: {}", String::from_utf8_lossy(&done.stderr));
    String::from_utf8_lossy(&done.stdout).into_owned()
}

#[test]
#[ignore = "downloads"]
fn the_files_of_corsica_are_downloaded() {
    let areas = read_areas(&Web).unwrap();
    assert!(areas.len() > 60, "{}", areas.len());
    let corsica = areas.iter().find(|area| area.name == "Corsica, France").unwrap();
    let folder = tempfile::tempdir().unwrap();
    let library = Library::new(folder.path().join("library"));
    let files = fetch(corsica, &Web, folder.path(), &Progress::default()).unwrap();
    assert_eq!(files.iter().map(|(role, _)| *role).collect::<Vec<_>>(), [Role::Airspace, Role::Sites, Role::Terrain]);
    for (role, path) in &files {
        assert!(add(*role, path, &library).is_ok(), "{}", path.display());
    }
    // Of Italy too.
    assert!(read_airspace(&files[0].1).unwrap().len() > 2500);
}

#[test]
#[ignore = "downloads"]
fn the_landing_chart_is_found_in_the_files_of_the_sia() {
    let cycle = Cycle::on(jiff::ZonedDateTime::now().date());
    let atlas = Atlas { internet: &Web, kept: None, cycle };
    let codes = atlas.read_codes().unwrap();
    assert!(codes.len() > 350, "{}", codes.len());
    // Carcassonne has an approach chart before it.
    for (code, landing) in [("LFMG", 0), ("LFMK", 1)] {
        assert!(codes.iter().any(|known| known == code));
        assert_eq!(atlas.read_chart(code).unwrap().landing, Some(landing), "{code}");
    }
}

#[test]
#[ignore = "downloads"]
fn the_cards_of_basulm_are_folded_in_two() {
    let cards = Cards { internet: &Web, kept: None, day: jiff::ZonedDateTime::now().date() };
    // Saint Félix Lauragais: A4, higher than wide once folded.
    let card = cards.read_card("LF3135").unwrap().unwrap();
    assert!(card.sizes.len() == 1 && card.sizes[0].0 > card.sizes[0].1, "{:?}", card.sizes);
    assert!(cards.read_card("LF9999").unwrap().is_none());
}
