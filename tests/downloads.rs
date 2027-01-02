//! Which files an area needs, and what stops a download.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::Mutex;

use glide_range_map::internet::{Failure, Internet, Progress};
use glide_range_map::window::downloads::{Area, fetch, read_areas};
use glide_range_map::window::files::Role;

/// Sites that hold these texts, and the addresses that were read.
#[derive(Default)]
struct Sites {
    texts: HashMap<String, String>,
    /// Bytes promised above those there are.
    missing: u64,
    read: Mutex<Vec<String>>,
}

impl Internet for Sites {
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), Failure> {
        self.read.lock().unwrap().push(address.to_owned());
        let text = self.texts.get(address).ok_or(Failure::NotFound)?.clone();
        let length = text.len() as u64 + self.missing;
        Ok((Box::new(Cursor::new(text.into_bytes())), Some(length)))
    }
}

const OPENAIP: &str = "https://storage.openaip.net";

fn index() -> String {
    let map = |code: &str, country: &str, name: &str, bounds: &str| {
        format!(
            "name={code}_HighRes.xcm\nuri=http://download.xcsoar.org/{code}.xcm\narea={country}\n\
             description=Map of {name}\nbbox={bounds}\n\n"
        )
    };
    let zone = |country: &str, bounds: &str| {
        format!("name={country}-ASP-National-OpenAIP.txt\nuri={OPENAIP}/{country}.txt\nbbox={bounds}\n\n")
    };
    let other = |name: &str| format!("name={name}\nuri=https://planeur-net.github.io/{name}\n\n");
    let mut index = [
        map("FRA_ALPS", "fr", "the French Alps", "3.5,43.5,9,47.5"),
        map("FRA_SW", "fr", "south-west France", "-2.5,42,4,47"),
        map("CAN", "ca", "Quebec, Canada", "-74,44.7,-70.2,47.2"),
        map("UA", "ua", "Ukraine", "21.9,44,40.4,52.4"),
    ]
    .concat();
    for (country, bounds) in [
        ("FR", "-8,39,10.7,51.2"),
        ("ES", "-19,27,5,44"),
        ("CH", "5.9,45.8,10.5,47.9"),
        ("CA", "-141,41,-30,90"),
        ("US", "-180,-15,180,90"),
        ("PL", "13,48,25,56"),
    ] {
        index.push_str(&zone(country, bounds));
    }
    for name in [
        "FR-ASP-National-PlaneurNet.txt",
        "FR-WPT-National-XCSoar.cup",
        "FR-WPT-guide-des-aires-de-securite-Alps.cup",
        "CA-WPT-National-OpenAIP.cup",
        "UA-WPT-National-OpenAIP.cup",
    ] {
        index.push_str(&other(name));
    }
    index
}

fn sites(index: String) -> Sites {
    let zone = "AC D\nAN CTR\nAL GND\nAH 1000ft AMSL\nDP 43:00:00 N 002:00:00 E\nDP 44:00:00 N 002:00:00 E\n\
                DP 44:00:00 N 003:00:00 E";
    let mut texts: HashMap<String, String> =
        ["FR", "ES", "CH", "CA", "US"].iter().map(|name| (format!("{OPENAIP}/{name}.txt"), zone.to_owned())).collect();
    texts.insert("https://planeur-net.github.io/FR-ASP-National-PlaneurNet.txt".to_owned(), zone.to_owned());
    for address in [
        "https://planeur-net.github.io/FR-WPT-National-XCSoar.cup",
        "https://planeur-net.github.io/FR-WPT-guide-des-aires-de-securite-Alps.cup",
        "https://planeur-net.github.io/CA-WPT-National-OpenAIP.cup",
        "https://planeur-net.github.io/UA-WPT-National-OpenAIP.cup",
        "https://download.xcsoar.org/FRA_ALPS.xcm",
        "https://download.xcsoar.org/FRA_SW.xcm",
        "https://download.xcsoar.org/CAN.xcm",
        "https://download.xcsoar.org/UA.xcm",
    ] {
        texts.insert(address.to_owned(), String::new());
    }
    texts.insert("https://download.xcsoar.org/repository".to_owned(), index);
    Sites { texts, ..Sites::default() }
}

fn area(internet: &Sites, name: &str) -> Area {
    read_areas(internet).unwrap().into_iter().find(|area| area.name == name).unwrap()
}

/// The last part of each address that is read for an area.
fn read_for(name: &str) -> Vec<String> {
    let internet = sites(index());
    let area = area(&internet, name);
    let folder = tempfile::tempdir().unwrap();
    fetch(&area, &internet, folder.path(), &Progress::default()).unwrap();
    let read = internet.read.lock().unwrap();
    read[1..].iter().map(|address| address.rsplit('/').next().unwrap().to_owned()).collect()
}

#[test]
fn an_area_has_the_airspace_of_the_countries_around() {
    let gliders = "FR-ASP-National-PlaneurNet.txt";
    let (sites, guide) = ("FR-WPT-National-XCSoar.cup", "FR-WPT-guide-des-aires-de-securite-Alps.cup");
    assert_eq!(read_for("South-west France"), [gliders, "ES.txt", sites, "FRA_SW.xcm"]);
    assert_eq!(read_for("French Alps"), [gliders, "CH.txt", "ES.txt", sites, guide, "FRA_ALPS.xcm"]);
    // The box of the United States goes around the world.
    assert_eq!(read_for("Quebec, Canada"), ["CA.txt", "US.txt", "CA-WPT-National-OpenAIP.cup", "CAN.xcm"]);
    // With that of Poland only, it would look as if nothing was closed in Ukraine.
    assert_eq!(read_for("Ukraine"), ["UA-WPT-National-OpenAIP.cup", "UA.xcm"]);
}

#[test]
fn all_the_airspace_is_in_one_file() {
    let internet = sites(index());
    let folder = tempfile::tempdir().unwrap();
    let files = fetch(&area(&internet, "South-west France"), &internet, folder.path(), &Progress::default()).unwrap();
    let (role, path) = &files[0];
    assert_eq!(*role, Role::Airspace);
    assert!(path.ends_with("airspace-FRA_SW-planeur.net-openAIP.txt"), "{}", path.display());
    assert_eq!(glide_range_map::airspace::read_airspace(path).unwrap().len(), 2);
}

#[test]
fn a_file_that_is_missing_or_cut_short_stops_everything() {
    let folder = tempfile::tempdir().unwrap();
    let mut internet = sites(index());
    let area = area(&internet, "South-west France");
    let error = |internet: &Sites, progress: &Progress| {
        fetch(&area, internet, folder.path(), progress).unwrap_err().to_string()
    };

    internet.missing = 1;
    assert!(error(&internet, &Progress::default()).ends_with("incomplete)"));
    internet.missing = 0;
    internet.texts.remove(&format!("{OPENAIP}/ES.txt"));
    let missing = error(&internet, &Progress::default());
    assert_eq!(missing, format!("storage.openaip.net does not have the file ES.txt ({OPENAIP}/ES.txt: not found)"));
    let progress = Progress::default();
    progress.is_cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(error(&internet, &progress).ends_with("cancelled)"));
}

#[test]
fn addresses_elsewhere_are_not_followed() {
    for address in ["https://example.com/FRA_SW.xcm", "file:///FRA_SW.xcm", "https://download.xcsoar.org/a/..", "x"] {
        let internet = sites(index().replace("http://download.xcsoar.org/FRA_SW.xcm", address));
        let areas = read_areas(&internet).unwrap();
        assert!(!areas.iter().any(|area| area.name == "South-west France"), "{address}");
    }
    assert!(read_areas(&sites("<html>".to_owned())).is_err());
}
