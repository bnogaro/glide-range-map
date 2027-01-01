mod common;

use std::path::PathBuf;

use common::{COLUMNS, montagne_noire, terrain, usual};
use glide_range_map::airspace::{ALLOWED, Airspace, Base, Limit, Zone, read_airspace};
use glide_range_map::geo;
use glide_range_map::terrain::{Reach, find_reach};

/// 9.8 km east of Montagne Noire airfield, from north to south.
const EAST: &str =
    "DP 43:42:00 N 002:06:36 E\nDP 43:42:00 N 002:18:00 E\nDP 43:06:00 N 002:18:00 E\nDP 43:06:00 N 002:06:36 E\n";
/// All around the airfield.
const AROUND: &str = "V X=43:24:23 N 001:59:21 E\nDC 1\n";
const FREE: [f64; 2] = [20.0, 20.0];

#[derive(Clone, Copy)]
struct Made<'a> {
    name: &'a str,
    kind: &'a str,
    floor: &'a str,
    ceiling: &'a str,
    outline: &'a str,
    more: &'a str,
}

const WALL: Made<'_> = Made { name: "WALL", kind: "D", floor: "SFC", ceiling: "FL 195", outline: EAST, more: "" };

impl Made<'_> {
    fn text(self) -> String {
        let Self { name, kind, floor, ceiling, outline, more } = self;
        format!("AC {kind}\n{more}AN {name}\nAL {floor}\nAH {ceiling}\n{outline}\n")
    }
}

fn written(data: &[u8]) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("airspace.txt");
    std::fs::write(&path, data).unwrap();
    (folder, path)
}

fn read(text: &str) -> Result<Vec<Zone>, String> {
    let (_folder, path) = written(text.as_bytes());
    read_airspace(&path).map_err(|error| error.to_string())
}

struct Setting<'a> {
    allowed: &'a [&'a str],
    zones: &'a [&'a str],
    qnh_hpa: f64,
    ground_m: i16,
}

const USUAL: Setting<'_> = Setting { allowed: &ALLOWED, zones: &[], qnh_hpa: 1013.0, ground_m: 200 };

fn reach(zones: &[Made<'_>], setting: &Setting<'_>) -> Reach {
    let text: String = zones.iter().map(|zone| zone.text()).collect();
    let (_folder, path) = written(format!("* Made up\n{text}").as_bytes());
    let owned = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let airspace = Airspace {
        path,
        allowed: owned(setting.allowed),
        allowed_zones: owned(setting.zones),
        qnh_hpa: setting.qnh_hpa,
    };
    let ground = terrain(COLUMNS, |_| setting.ground_m);
    let barrier = airspace.on(ground.grid).unwrap();
    find_reach(&montagne_noire(), &ground, &usual(), 50.0, 360, Some(&barrier)).unwrap()
}

/// Towards the east, for glide ratios 10 and 20.
fn limits(zones: &[Made<'_>], setting: &Setting<'_>) -> [f64; 2] {
    let found = reach(zones, setting);
    [10.0, 20.0].map(|ratio| found.limits_at(ratio)[90])
}

fn is_blocked(limits: [f64; 2]) -> bool {
    limits.iter().all(|limit| 9.0 < *limit && *limit < 9.8)
}

#[test]
fn reads_a_zone() {
    let made =
        Made { name: "TMA * 1", floor: "2500FT AMSL", ceiling: "FL 65 * top", more: "AY TMA\nAF 121.250\n", ..WALL };
    let zone = &read(&made.text()).unwrap()[0];
    assert_eq!((zone.name.as_str(), zone.group), ("TMA * 1", "D"));
    assert_eq!((zone.floor.base, zone.ceiling.base), (Base::Sea, Base::Pressure));
    assert!((zone.floor.metres - 762.0).abs() < 1e-9 && (zone.ceiling.metres - 1981.2).abs() < 1e-9);
    assert!((zone.outline[0].0 - 2.11).abs() < 1e-9 && (zone.outline[0].1 - 43.7).abs() < 1e-9);
}

#[test]
fn the_type_counts_before_the_class() {
    for (kind, kind_type, group) in [
        ("E", "", "E"),
        ("G", "TMA", "G"),
        ("D", "CTR", "D"),
        ("G", "R", "R"),
        ("G", "GSEC", "GSEC"),
        ("E", "RMZ", "RMZ"),
        ("CTR", "", "D"),
        ("W", "", "GSEC"),
        ("P", "", "P"),
        ("UNC", "", "OTHER"),
        ("G", "SOMETHING", "OTHER"),
        ("E", "NONE", "E"),
        ("D", "NONE", "D"),
        // Traffic zones and warning areas are not open just because their class is.
        ("G", "ATZ", "OTHER"),
        ("UNC", "WARNING", "OTHER"),
        ("UNC", "NONE", "OTHER"),
        // A whole country may be in one of these.
        ("UNC", "FIR", "G"),
        ("G", "FIR", "G"),
        ("UNC", "FIS", "G"),
        ("C", "FIS", "C"),
        // Its class needs a clearance, and not only a radio or a transponder.
        ("C", "RMZ", "C"),
        ("D", "TMZ", "D"),
        ("E", "TMZ", "TMZ"),
    ] {
        let more = if kind_type.is_empty() { String::new() } else { format!("AY {kind_type}\n") };
        assert_eq!(read(&Made { kind, more: &more, ..WALL }.text()).unwrap()[0].group, group);
    }
}

#[test]
fn the_openaip_file_without_types_is_refused() {
    let written = |version: &str, by: &str| {
        let zone = Made { kind: "G", ..WALL }.text();
        read(&format!("*\n* This file follows a format.\n*\n* VERSION:{version}\n* WRITTEN_BY:{by}\n*\n\n{zone}"))
    };
    let error = written("1.0", "OpenAIP").unwrap_err();
    assert!(error.contains("_asp_v2.txt"), "{error}");
    assert_eq!(written("2.0", "OpenAIP").unwrap()[0].group, "G");
    assert_eq!(written("1.0", "SeeYou").unwrap()[0].group, "G");
}

#[test]
fn limits_have_many_forms() {
    let (sea, ground, pressure) = (Base::Sea, Base::Ground, Base::Pressure);
    for (text, metres, base) in [
        ("1000ft", 304.8, sea),
        ("1000", 304.8, sea),
        ("300M AMSL", 300.0, sea),
        ("500FT AGL", 152.4, ground),
        ("500 ASFC", 152.4, ground),
        ("FL115", 3505.2, pressure),
    ] {
        let floor = read(&Made { floor: text, ..WALL }.text()).unwrap()[0].floor;
        assert!((floor.metres - metres).abs() < 1e-9 && floor.base == base, "{text}: {floor:?}");
    }
    for (text, limit) in
        [("GND", Limit::GROUND), ("SFC", Limit::GROUND), ("0", Limit::GROUND), ("UNLIM", Limit::UNLIMITED)]
    {
        assert_eq!(read(&Made { floor: text, ..WALL }.text()).unwrap()[0].floor, limit);
    }
}

#[test]
fn arcs_turn_the_right_way() {
    for (turn, arc, count, middle) in [
        ("", "DA 5,350,10", 11, 0.0),
        ("V D=-\n", "DA 5,10,350", 11, 0.0),
        ("V D=-\n", "DA 5,350,10", 171, 180.0),
        ("V D=+\n", "DB 43:05:00 N 002:00:00 E, 43:00:00 N 002:06:50 E", 46, 45.0),
        ("", "DC 5", 181, 180.0),
    ] {
        let outline = format!("V X=43:00:00 N 002:00:00 E\n{turn}{arc}\n");
        let points = read(&Made { outline: &outline, ..WALL }.text()).unwrap()[0].outline.clone();
        assert_eq!(points.len(), count);
        let (bearing, metres) = geo::between((2.0, 43.0), points[points.len() / 2]);
        assert!(((bearing - middle + 180.0).rem_euclid(360.0) - 180.0).abs() < 1.5);
        assert!((metres / 9260.0 - 1.0).abs() < 0.01);
    }
}

#[test]
fn the_same_zone_can_be_written_in_other_ways() {
    let expected = read(&WALL.text()).unwrap();
    let other = WALL.text().replacen(' ', "\t", 1).to_lowercase().replace("wall", "WALL");
    assert_eq!(read(&other).unwrap(), expected);
    // Decimal minutes, west and south.
    let outline = "DP 10:30.000 S 002:30.000 W\nDP 11:00.0S 003:00.0W\nDP 12:00:00S 002:00:00W ; note\n";
    let point = read(&Made { outline, ..WALL }.text()).unwrap()[0].outline[0];
    assert!((point.0 + 2.5).abs() < 1e-9 && (point.1 + 10.5).abs() < 1e-9);
    // A tab does not hide the next zone.
    let two = format!("{}{}", WALL.text(), Made { name: "", ..WALL }.text().replace("AC ", "AC\t"));
    let names: Vec<String> = read(&two).unwrap().into_iter().map(|zone| zone.name).collect();
    assert_eq!(names, ["WALL", "?"]);
}

#[test]
fn an_unreadable_zone_is_never_left_out() {
    let no_floor = WALL.text().replace("AL SFC\n", "");
    let broken = [
        Made { floor: "ask the tower", ..WALL }.text(),
        Made { outline: "DP 43:42:00 N\n", ..WALL }.text(),
        // Each would be read as another place.
        WALL.text().replacen("43:42:00 N", "43 42 N", 1),
        WALL.text().replacen("002:06:36 E", "2 06:36 E", 1),
        WALL.text().replacen("43:42:00 N", "43:72:00 N", 1),
        WALL.text().replacen("43:42:00 N", "93:42:00 N", 1),
        Made { outline: "DC 5\n", ..WALL }.text(),
        Made { outline: "DP 43:42:00 N 002:06:36 E\n", ..WALL }.text(),
        Made { outline: "V X=43:00:00 N 002:00:00 E\nDA 5,10\n", ..WALL }.text(),
        Made { outline: "V X=43:00:00 N 002:00:00 E\nDA inf,10,20\n", ..WALL }.text(),
        no_floor,
    ];
    for zone in broken {
        let good = WALL.text();
        assert!(read(&format!("{good}{zone}{good}")).unwrap_err().contains("cannot be read"));
        assert!(read(&format!("{good}{zone}")).unwrap_err().contains("cannot be read"));
    }
    assert!(read("hello\n").unwrap_err().contains("no airspace found"));
}

#[test]
fn a_blocked_zone_stops_the_glide() {
    assert!(is_blocked(limits(&[WALL], &USUAL)));
    assert_eq!(reach(&[WALL], &USUAL).limits_at(10.0)[270], 20.0);
}

#[test]
fn each_of_many_zones_stops_the_glide() {
    // Strips from north to south, 2 to 18 km east of the airfield: the nearest one that is blocked counts, wherever it
    // is in the file.
    let strip = |number: u32| {
        let (west, east) = (2.0 + 0.02 * f64::from(number), 2.01 + 0.02 * f64::from(number));
        let lon = |degrees: f64| format!("{:03}:{:06.3} E", degrees.trunc(), degrees.fract() * 60.0);
        format!("DP 43:42:00 N {0}\nDP 43:42:00 N {1}\nDP 43:06:00 N {1}\nDP 43:06:00 N {0}\n", lon(west), lon(east))
    };
    let outlines: Vec<String> = (1..=10).map(strip).collect();
    let nearest = |blocked: &dyn Fn(usize) -> bool| {
        let made =
            |number: usize| Made { kind: if blocked(number) { "D" } else { "E" }, outline: &outlines[number], ..WALL };
        limits(&(0..10).rev().map(made).collect::<Vec<_>>(), &USUAL)[0]
    };
    let mut last = 0.0;
    for first in 0..10 {
        let limit = nearest(&|number| number >= first);
        assert!(limit > last + 1.0, "{first}: {limit} after {last}");
        assert!((nearest(&|number| number == first) - limit).abs() < 1e-9);
        last = limit;
    }
}

#[test]
fn only_what_needs_no_clearance_is_free() {
    for kind in ALLOWED {
        assert_eq!(limits(&[Made { kind, ..WALL }], &USUAL), FREE);
    }
    for kind in ["A", "B", "C", "D", "F", "R", "P", "Q", "GSEC", "TMZ", "UNKNOWN"] {
        assert!(is_blocked(limits(&[Made { kind, ..WALL }], &USUAL)), "{kind}");
    }
}

#[test]
fn a_class_or_a_single_zone_can_be_allowed() {
    assert_eq!(limits(&[WALL], &Setting { allowed: &["D"], ..USUAL }), FREE);
    let one = Setting { zones: &["WALL"], ..USUAL };
    assert_eq!(limits(&[WALL], &one), FREE);
    assert!(is_blocked(limits(&[WALL, Made { name: "OTHER", ..WALL }], &one)));
}

#[test]
fn the_altitude_of_the_glide_decides() {
    // Above glide ratio 20, which climbs into it further out, and across glide ratio 10.
    let [steep, flat] = limits(&[Made { floor: "1500M AMSL", ..WALL }], &USUAL);
    assert!(steep < 9.8 && 14.5 < flat && flat < 15.1);
    // Below glide ratio 10.
    let [steep, flat] = limits(&[Made { ceiling: "1500M AMSL", ..WALL }], &USUAL);
    assert!(steep == 20.0 && flat < 9.8);
}

/// At 20 km, glide ratio 20 needs 1747 m, printed as 1750 m.
#[test]
fn a_printed_altitude_is_rounded_up_into_the_zone() {
    assert!(limits(&[Made { floor: "1749M AMSL", ..WALL }], &USUAL)[1] < 20.0);
    assert_eq!(limits(&[Made { floor: "1760M AMSL", ..WALL }], &USUAL)[1], 20.0);
}

#[test]
fn heights_above_the_ground_follow_it() {
    let zone = |floor| [Made { floor, ..WALL }];
    let over = |ground_m| Setting { ground_m, ..USUAL };
    let low = limits(&zone("1300M AGL"), &over(0))[1];
    assert!(low > 9.9);
    assert!(low > limits(&zone("1100M AGL"), &over(0))[1]);
    assert!(low < limits(&zone("1300M AGL"), &over(200))[1]);
}

#[test]
fn low_pressure_brings_flight_levels_down() {
    let level = [Made { floor: "FL 55", ..WALL }];
    assert!(limits(&level, &Setting { qnh_hpa: 980.0, ..USUAL })[1] < limits(&level, &USUAL)[1]);
}

#[test]
fn an_impossible_pressure_is_refused() {
    let (_folder, path) = written(WALL.text().as_bytes());
    for qnh_hpa in [939.0, 1061.0, f64::NAN] {
        let airspace = Airspace { path: path.clone(), allowed: Vec::new(), allowed_zones: Vec::new(), qnh_hpa };
        let refused = airspace.on(terrain(COLUMNS, |_| 0).grid).err().unwrap();
        assert!(refused.to_string().contains("pressure must be between"));
    }
}

#[test]
fn an_allowed_glider_sector_opens_the_controlled_airspace_around_it() {
    let sector = Made { name: "SECTOR", kind: "G", more: "AY GSEC\n", ..WALL };
    let open = Setting { zones: &["SECTOR"], ..USUAL };
    assert!(is_blocked(limits(&[WALL, sector], &USUAL)));
    assert_eq!(limits(&[WALL, sector], &open), FREE);
    // But not a restricted area.
    assert!(is_blocked(limits(&[Made { kind: "R", ..WALL }, sector], &open)));
    // Two sectors side by side leave no gap.
    let half = |from: &str, to: &str| {
        format!("DP 43:42:00 N {from} E\nDP 43:42:00 N {to} E\nDP 43:06:00 N {to} E\nDP 43:06:00 N {from} E\n")
    };
    let (west, east) = (half("002:06:36", "002:09:00"), half("002:09:00", "002:18:00"));
    let west = Made { name: "WEST", kind: "GSEC", outline: &west, ..WALL };
    let east = Made { name: "EAST", kind: "GSEC", outline: &east, ..WALL };
    assert_eq!(limits(&[WALL, west, east], &Setting { zones: &["WEST", "EAST"], ..USUAL }), FREE);
    // The zone goes on where the sector ends.
    let found = limits(&[WALL, west], &Setting { zones: &["WEST"], ..USUAL });
    assert!(found.iter().all(|limit| 12.0 < *limit && *limit < 13.1));
    // Nor above its own top.
    let [steep, flat] = limits(&[WALL, Made { ceiling: "1500M AMSL", ..sector }], &open);
    assert!(steep < 9.8 && flat > 10.0);
}

#[test]
fn a_site_under_a_blocked_zone_has_no_reach_and_says_why() {
    let found = reach(&[Made { name: "CTR", outline: AROUND, ..WALL }, WALL], &USUAL);
    assert_eq!(found.zones, ["CTR"]);
    assert!(found.limits_km.iter().all(|(_, limits)| limits.iter().all(|limit| *limit == -1.0)));
    // The last part of the flight goes down to the field, through a zone lower than the pattern.
    let low = Made { name: "LOW", outline: AROUND, ceiling: "500M AMSL", ..WALL };
    assert_eq!(reach(&[low, low], &USUAL).zones, ["LOW"]);
}

#[test]
fn no_glide_enters_a_blocked_zone() {
    let corner = "DP 43:30:00 N 002:03:00 E\nDP 43:33:00 N 002:12:00 E\nDP 43:27:00 N 002:08:00 E\n";
    let zone = Made { outline: corner, ..WALL };
    let (found, outline) = (reach(&[zone], &USUAL), read(&zone.text()).unwrap()[0].outline.clone());
    let holds = |lon: f64, lat: f64| {
        let side = |n: usize| {
            let ((ax, ay), (bx, by)) = (outline[n], outline[(n + 1) % 3]);
            (bx - ax) * (lat - ay) - (by - ay) * (lon - ax)
        };
        (0..3).all(|n| side(n) > 0.0) || (0..3).all(|n| side(n) < 0.0)
    };
    let mut inside = 0;
    for bearing in 0..360 {
        let ray = geo::Ray::new(1.98917, 43.40638, f64::from(bearing));
        for step in 0..200 {
            let km = f64::from(step) * 0.1;
            let (lon, lat) = ray.at(km * 1000.0);
            if holds(lon, lat) {
                inside += 1;
                assert!(km > found.limit_km(10.0, f64::from(bearing)));
            }
        }
    }
    assert!(inside > 100);
}
