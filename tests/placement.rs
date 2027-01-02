use glide_range_map::charts::ChartSheet;
use glide_range_map::geo::{LAMBERT_93, Projection, WEB_MERCATOR};
use glide_range_map::pdf::Pages;
use glide_range_map::placement::{ControlPoint, parse_degrees, place};
use glide_range_map::preview::Paper;
use lopdf::{Dictionary, Document, Object, Stream, dictionary};

/// The Toulouse chart, and symbols of airfields measured on it.
const SIZE: (f64, f64) = (2863.0, 1871.0);
const LFBA: [f64; 4] = [0.59055, 44.17472, 619.7, 392.3];
const LFCR: [f64; 4] = [2.48333, 44.40750, 2337.2, 130.9];
const LFDJ: [f64; 4] = [1.69583, 43.09055, 1598.9, 1781.6];
const LFMZ: [f64; 4] = [2.73278, 43.17500, 2557.3, 1684.7];
const LFMG: [f64; 4] = [1.98917, 43.40638, 1874.9, 1387.8];
const LFCN: [f64; 4] = [-0.03472, 43.76888, 33.3, 883.8];
const AROUND: [[f64; 4]; 4] = [LFBA, LFCR, LFDJ, LFMZ];

fn points(places: &[[f64; 4]]) -> Vec<ControlPoint> {
    places.iter().map(|&[lon, lat, x, y]| ControlPoint { name: String::new(), lon, lat, x, y }).collect()
}

fn toulouse() -> ChartSheet {
    ChartSheet {
        title: String::new(),
        valid_from: None,
        credit: String::new(),
        page: 0,
        width_pt: SIZE.0,
        height_pt: SIZE.1,
        beside: (0.0, 0.0),
        panels: Vec::new(),
        scale: 250_000.0,
        projection: Projection::lambert_93(),
        east: 452_750.12,
        north: 6_379_263.27,
        turn: 0.0,
        back: None,
    }
}

/// The same places as on a chart drawn in another projection.
fn printed(crs: &str, turn: f64) -> Vec<ControlPoint> {
    let projection = Projection::parse(crs).unwrap();
    let (east, north) = projection.forward(-0.1, 44.6);
    let sheet = ChartSheet { projection, east, north, turn, ..toulouse() };
    let mut points = points(&[LFBA, LFCR, LFDJ, LFMZ, LFMG, LFCN]);
    for point in &mut points {
        let (east, north) = sheet.projection.forward(point.lon, point.lat);
        (point.x, point.y) = sheet.to_page(east, north);
    }
    points
}

fn problem(places: &[ControlPoint]) -> String {
    place(places, SIZE).unwrap().problem().map_or(String::new(), |problem| problem.to_string())
}

#[test]
fn four_symbols_place_the_toulouse_chart_as_measured() {
    let points = points(&AROUND);
    let placement = place(&points, SIZE).unwrap();
    assert_eq!((placement.problem(), placement.crs.as_str()), (None, LAMBERT_93));
    assert!((placement.printed_scale(&points) / 250_000.0 - 1.0).abs() < 0.001);
    let (sheet, measured) = (placement.sheet("Mine", SIZE), toulouse());
    assert_eq!((sheet.title.as_str(), sheet.valid_from), ("Mine", None));
    for (x, y) in [(0.0, 0.0), (SIZE.0, 0.0), (0.0, SIZE.1), SIZE] {
        let (found, expected) = (sheet.to_projected(x, y), measured.to_projected(x, y));
        // 0.5 mm on paper is 125 m on the ground.
        assert!((found.0 - expected.0).hypot(found.1 - expected.1) < 125.0);
    }
}

#[test]
fn other_projections_and_tilted_pages_fit_too() {
    let local = Projection::local_name(2.0, 43.5);
    for (crs, turn) in [(WEB_MERCATOR, 0.0), (WEB_MERCATOR, 0.3), (LAMBERT_93, 0.3), (&local, -0.1)] {
        let points = printed(crs, turn);
        let placement = place(&points, SIZE).unwrap();
        assert_eq!(placement.problem(), None);
        let sheet = placement.sheet("", SIZE);
        for point in points {
            let (east, north) = sheet.projection.forward(point.lon, point.lat);
            let (x, y) = sheet.to_page(east, north);
            // 3 points are 1 mm on paper.
            assert!((x - point.x).hypot(y - point.y) < 3.0);
        }
    }
}

#[test]
fn a_wrong_point_is_refused_and_named() {
    let mut points = points(&[LFBA, LFCR, LFDJ, LFMZ, LFMG, LFCN]);
    // 3 mm on paper, 700 m on the ground.
    points[5].y += 8.0;
    assert!(problem(&points).contains("from where the others put it"));
    let errors: Vec<f64> = place(&points, SIZE).unwrap().errors_mm.into_iter().flatten().collect();
    assert!(errors.iter().all(|error| *error <= errors[5]));
}

#[test]
fn two_sites_swapped_are_refused() {
    let swapped = [[LFBA[0], LFBA[1], LFCR[2], LFCR[3]], [LFCR[0], LFCR[1], LFBA[2], LFBA[3]], LFDJ, LFMZ, LFMG];
    assert_ne!(problem(&points(&swapped)), "");
}

#[test]
fn points_close_together_are_refused() {
    let sheet = toulouse();
    let close = [(1800.0, 1300.0), (1900.0, 1300.0), (1800.0, 1400.0), (1900.0, 1400.0)].map(|(x, y)| {
        let (east, north) = sheet.to_projected(x, y);
        let (lon, lat) = sheet.projection.inverse(east, north);
        [lon, lat, x, y]
    });
    assert!(problem(&points(&close)).contains("too close together"));
}

#[test]
fn too_few_points_tell_nothing() {
    for places in [&[][..], &[LFMG], &[LFMG, LFMG]] {
        assert_eq!(place(&points(places), SIZE), None);
    }
    assert_eq!(place(&points(&AROUND[..2]), SIZE).unwrap().errors_mm, [None, None]);
    assert_eq!(problem(&points(&AROUND[..2])), "points still needed: 2");
    assert_eq!(problem(&points(&AROUND[..3])), "points still needed: 1");
}

#[test]
fn positions_as_people_write_them() {
    for (text, degrees) in [
        ("43.5", 43.5),
        ("43,5", 43.5),
        ("43°30'", 43.5),
        ("43 30 36 N", 43.51),
        ("N43°30.6'", 43.51),
        ("2°15'O", -2.25),
        ("W 2 15", -2.25),
        ("-1.25", -1.25),
        ("0°30′00″E", 0.5),
    ] {
        assert!((parse_degrees(text, 90.0).unwrap() - degrees).abs() < 1e-9, "{text}");
    }
    for text in ["", "north", "43°75'", "95", "43 30 30 30", "1.2.3"] {
        assert!(parse_degrees(text, 90.0).unwrap_err().to_string().contains("not a position"), "{text}");
    }
}

/// A page of 300 by 200 points, turned, with a black square in the top left corner that a reader sees.
fn turned_chart(turn: i64) -> Document {
    let mut document = Document::with_version("1.7");
    let pages = document.new_object_id();
    // Where the square is on the page before it is turned: its box starts at 10, 20.
    let (x, y) = match turn {
        90 => (10, 20),
        180 => (280, 20),
        270 => (280, 190),
        _ => (10, 190),
    };
    let square = document.add_object(Stream::new(Dictionary::new(), format!("{x} {y} 30 30 re f").into_bytes()));
    let page = dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => square, "Resources" => Dictionary::new(), "Rotate" => turn,
        "UserUnit" => 2, "CropBox" => vec![0.into(), 0.into(), 400.into(), 400.into()],
        "MediaBox" => vec![0.into(), 0.into(), 400.into(), 400.into()],
        "TrimBox" => vec![10.into(), 20.into(), 310.into(), 220.into()],
    };
    let cover = dictionary! {
        "Type" => "Page", "Parent" => pages, "Resources" => Dictionary::new(),
        "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
    };
    let kids: Vec<Object> = [cover, page].map(|page| document.add_object(page).into()).to_vec();
    document.set_object(pages, dictionary! {"Type" => "Pages", "Kids" => kids, "Count" => 2});
    let catalogue = document.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    document.trailer.set("Root", catalogue);
    document
}

#[test]
fn the_chosen_page_is_kept_upright_and_cut_to_its_box() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("chart.pdf");
    for (turn, size) in [(0, (600.0, 400.0)), (90, (400.0, 600.0)), (180, (600.0, 400.0)), (270, (400.0, 600.0))] {
        turned_chart(turn).save(&path).unwrap();
        let mut pages = Pages::open(&path).unwrap();
        assert_eq!(pages.sizes, [(100.0, 100.0), size]);
        let page = pages.extract(1, "A chart").unwrap();
        std::fs::write(&path, &page).unwrap();
        assert_eq!(Pages::open(&path).unwrap().sizes, [size]);
        // One pixel for ten points: the square covers 4 or 6 pixels each way.
        let picture = Paper::open(page.into()).unwrap().overview(60.0).unwrap();
        let is_black = |x: usize, y: usize| picture.rgba[(y * picture.width + x) * 4] < 50;
        let black: Vec<bool> = [(1, 1), (0, 1), (1, 0)].map(|(x, y)| is_black(x, y)).to_vec();
        assert_eq!(black, [true; 3], "turned by {turn}");
        assert!(!is_black(picture.width - 2, 1) && !is_black(1, picture.height - 2));
        assert!(!is_black(picture.width - 2, picture.height - 2));
    }
    assert!(Pages::open(&path).unwrap().extract(5, "").is_none());
}
