//! Draws the reference scenarios, and compares each text and line with the expected maps.
//!
//! The first ones were drawn by the Python version, which this program replaced. After a deliberate change of what is
//! drawn, `make expected` writes the new ones: read what changed before committing them.

mod common;

use std::path::{Path, PathBuf};

use glide_range_map::form::Form;
use glide_range_map::library::Library;
use glide_range_map::preview::{Outcome, Paper, draw};
use lopdf::content::Content;
use lopdf::{Document, Object};
use serde_json::{Map, Value, json};

/// In points: 0.02 mm on paper. The last decimal differs, and nothing that a pilot could see.
const NEAR: f64 = 0.06;
const LONG_LINE: usize = 6;

fn folder(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(name)
}

fn json_file(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(folder("expected").join(name)).unwrap()).unwrap()
}

/// The settings of a scenario, with some of them changed.
fn form(scenario: &str, changes: &Value) -> Form {
    let plan = json_file("scenarios.json");
    let mut fields: Map<String, Value> = plan["base"].as_object().unwrap().clone();
    for more in [&plan["scenarios"][scenario], changes] {
        fields.extend(more.as_object().unwrap().clone());
    }
    Form::load(&Value::Object(fields)).unwrap()
}

fn map(form: &Form) -> Outcome {
    draw(form, &Library::new(folder("library")), "2026-12-29".parse().unwrap()).unwrap()
}

#[derive(Debug)]
struct Drawn {
    texts: Vec<(String, [f64; 3])>,
    lines: Vec<(usize, [f64; 4])>,
}

fn drawn(pdf: &[u8]) -> Drawn {
    let document = Document::load_mem(pdf).unwrap();
    let page = document.get_pages()[&1];
    let content = Content::decode(&document.get_page_content(page)).unwrap();
    let (mut texts, mut lines) = (Vec::new(), Vec::new());
    let (mut stack, mut place) = (Vec::new(), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    let mut is_edge = false;
    let (mut text_at, mut points) = ((0.0, 0.0), Vec::new());
    for operation in content.operations {
        let numbers: Vec<f64> = operation
            .operands
            .iter()
            .filter_map(|operand| match operand {
                Object::Integer(number) => Some(*number as f64),
                Object::Real(number) => Some(*number),
                _ => None,
            })
            .collect();
        let [a, b, c, d, e, f] = place;
        let moved = |x: f64, y: f64| (a * x + c * y + e, b * x + d * y + f);
        match operation.operator.as_str() {
            "q" => stack.push(place),
            "Q" => place = stack.pop().unwrap(),
            "cm" => {
                let (x, y) = moved(numbers[4], numbers[5]);
                let turned = |x: f64, y: f64| (a * x + c * y, b * x + d * y);
                let (right, up) = (turned(numbers[0], numbers[1]), turned(numbers[2], numbers[3]));
                place = [right.0, right.1, up.0, up.1, x, y];
            }
            "Td" => text_at = (numbers[0], numbers[1]),
            "Tr" => is_edge = numbers[0] == 1.0,
            // The white edge of letters is the same text again.
            "Tj" if is_edge => {}
            "Tj" => {
                let text = encoding_rs::WINDOWS_1252.decode(operation.operands[0].as_str().unwrap()).0.into_owned();
                let (x, y) = moved(text_at.0, text_at.1);
                texts.push((text, [x, y, b.atan2(a).to_degrees()]));
            }
            "m" => points = vec![(numbers[0], numbers[1])],
            "l" => points.push((numbers[0], numbers[1])),
            "S" | "s" if points.len() >= LONG_LINE => {
                let (first, last) = (points[0], points[points.len() - 1]);
                lines.push((points.len(), [first.0, first.1, last.0, last.1]));
            }
            _ => {}
        }
    }
    Drawn { texts, lines }
}

/// Remove the first of the given ones that is the same and at the same place.
fn take<T: PartialEq + std::fmt::Debug, const N: usize>(given: &mut Vec<(T, [f64; N])>, what: &T, numbers: &[f64]) {
    let near = |other: &[f64; N]| numbers.iter().zip(other).all(|(one, other)| (one - other).abs() <= NEAR);
    let found = given.iter().position(|(other, at)| other == what && near(at));
    let found = found.unwrap_or_else(|| panic!("{what:?} is not at {numbers:?}, among {given:?}"));
    given.remove(found);
}

fn numbers(values: &[Value]) -> Vec<f64> {
    values.iter().map(|value| value.as_f64().unwrap()).collect()
}

fn check(scenario: &str) {
    let outcome = map(&form(scenario, &json!({})));
    let expected = &json_file("maps.json")[scenario];
    let drawing = outcome.drawing.unwrap();
    assert_eq!(json!(drawing.in_frame.len()), expected["sites_in_frame"]);
    let warnings: Vec<String> = outcome.warnings.iter().map(ToString::to_string).collect();
    assert_eq!(json!(warnings), expected["warnings"]);

    let mut found = drawn(&drawing.pdf);
    for text in expected["texts"].as_array().unwrap() {
        let text = text.as_array().unwrap();
        take(&mut found.texts, &text[0].as_str().unwrap().to_owned(), &numbers(&text[1..]));
    }
    assert!(found.texts.is_empty(), "too many texts: {:?}", found.texts);
    for line in expected["lines"].as_array().unwrap() {
        let line = line.as_array().unwrap();
        take(&mut found.lines, &(line[0].as_u64().unwrap() as usize), &numbers(&line[1..]));
    }
    assert!(found.lines.is_empty(), "too many lines: {:?}", found.lines);
    assert_eq!(drawing.picture.rgba.len(), drawing.picture.width * drawing.picture.height * 4);
    assert!(drawing.picture.rgba.iter().any(|value| *value < 100), "an empty picture");
}

/// A number as it is written in the file.
fn rounded(numbers: &[f64]) -> impl Iterator<Item = Value> {
    // Without the minus of a zero.
    numbers.iter().map(|number| json!((number * 100.0).round() / 100.0 + 0.0))
}

#[test]
#[ignore = "writes the expected maps: make expected"]
fn write_the_expected_maps() {
    let plan = json_file("scenarios.json");
    let written: Vec<String> = plan["scenarios"]
        .as_object()
        .unwrap()
        .keys()
        .map(|name| {
            let outcome = map(&form(name, &json!({})));
            let drawing = outcome.drawing.unwrap();
            let Drawn { texts, lines } = drawn(&drawing.pdf);
            let warnings: Vec<String> = outcome.warnings.iter().map(ToString::to_string).collect();
            let texts = texts.iter().map(|(text, at)| std::iter::once(json!(text)).chain(rounded(at)).collect());
            let lines = lines.iter().map(|(count, at)| std::iter::once(json!(count)).chain(rounded(at)).collect());
            // One on each row, so that a change is easy to read.
            let rows = |values: Vec<Value>| values.iter().map(Value::to_string).collect::<Vec<_>>().join(",\n");
            let (count, warnings) = (drawing.in_frame.len(), json!(warnings));
            let (texts, lines) = (rows(texts.collect()), rows(lines.collect()));
            format!(
                "{}: {{\n\"sites_in_frame\": {count},\n\"warnings\": {warnings},\n\"texts\": [\n{texts}\n],\n\"lines\": [\n{lines}\n]\n}}",
                json!(name)
            )
        })
        .collect();
    std::fs::write(folder("expected").join("maps.json"), format!("{{\n{}\n}}\n", written.join(",\n"))).unwrap();
}

macro_rules! scenarios {
    ($($test:ident: $name:literal,)*) => {
        $(#[test] fn $test() { check($name); })*

        #[test]
        fn every_scenario_is_checked() {
            let plan = json_file("scenarios.json");
            let names: Vec<&String> = plan["scenarios"].as_object().unwrap().keys().collect();
            assert_eq!(names, [$($name),*]);
        }
    };
}

scenarios! {
    one_site: "one-site",
    overlap: "overlap",
    split: "split",
    terrain: "terrain",
    split_terrain: "split-terrain",
    airspace: "airspace",
    split_airspace: "split-airspace",
    split_whole_area: "split-whole-area-a4-portrait",
    split_airspace_a5: "split-airspace-a5-portrait",
    split_terrain_line_ratio: "split-terrain-line-ratio",
    detours: "detours",
    split_detours: "split-detours",
    split_airspace_detours: "split-airspace-detours",
    english_feet_three_ratios: "english-feet-three-ratios",
    off_map: "off-map-a5",
    split_off_map: "split-off-map-detours-a5",
}

#[test]
fn only_a5_has_its_explanations_on_the_back() {
    for (paper, landscape) in [("a5", true), ("a5", false), ("a4", false), ("a3", true)] {
        let changes = json!({"paper": paper, "landscape": landscape});
        let pdf = map(&form("split-airspace", &changes)).drawing.unwrap().pdf;
        let document = Document::load_mem(&pdf).unwrap();
        let pages = document.get_pages();
        let size = |page: u32| document.get_dictionary(pages[&page]).unwrap().get(b"MediaBox").unwrap();
        // How the texts of each page read, whatever the lines they are on.
        let text = |page: u32| document.extract_text(&[page]).unwrap().split_whitespace().collect::<Vec<_>>().join(" ");
        let explanations = ["Entre deux cercles, lire le cercle extérieur.", "Pointillés", "made-up.cup"];
        let (explains, silent) = if paper == "a5" { (2, Some(1)) } else { (1, None) };
        assert_eq!(pages.len(), explains as usize);
        assert_eq!(size(1), size(explains));
        // Each page names what its instructions use.
        let resources = |page: u32| {
            let resources = document.get_dictionary(pages[&page]).unwrap().get(b"Resources").unwrap();
            document.dereference(resources).unwrap().1.as_dict().unwrap()
        };
        assert!(resources(explains).has(b"ExtGState") && resources(explains).has(b"Font"));
        for words in explanations {
            assert!(text(explains).contains(words), "{paper}: {words}");
            assert!(silent.is_none_or(|page| !text(page).contains(words)), "{paper}: {words}");
        }
        assert!(text(explains).contains("Ne remplace pas la carte officielle en vigueur."));
        assert_eq!(text(1).contains("Explications au dos"), paper == "a5");
    }
}

/// Under the map, or on the back of a small one: read from a picture as sharp as a modest printer makes it.
#[test]
fn a_phone_can_read_where_to_download_the_program() {
    const LINK: &str = "github.com/bnogaro/glide-range-map/releases/latest";
    for (paper, landscape, (width, height)) in
        [("a3", true, (1190.0, 841.0)), ("a4", false, (595.0, 841.0)), ("a5", false, (419.0, 595.0))]
    {
        let pdf = map(&form("split-terrain", &json!({"paper": paper, "landscape": landscape}))).drawing.unwrap().pdf;
        let mut document = Document::load_mem(&pdf).unwrap();
        if paper == "a5" {
            assert!(!document.extract_text(&[1]).unwrap().contains(LINK));
            document.delete_pages(&[1]);
        }
        assert!(document.extract_text(&[1]).unwrap().contains(LINK), "{paper}");
        let mut page = Vec::new();
        document.save_to(&mut page).unwrap();
        // Only the foot of the page, where the code is.
        let foot = 110.0;
        let scale = 200.0 / 72.0;
        let picture = Paper::open(page.into()).unwrap();
        let picture = picture.part((0.0, height - foot), (width * scale, foot * scale), scale).unwrap();
        let grey = |x: usize, y: usize| picture.rgba[4 * (y * picture.width + x)];
        let mut image = rqrr::PreparedImage::prepare_from_greyscale(picture.width, picture.height, grey);
        let codes: Vec<String> = image.detect_grids().iter().map(|code| code.decode().unwrap().1).collect();
        assert_eq!(codes, [format!("https://{LINK}")], "{paper}");
    }
}

#[test]
fn the_legend_says_whether_glides_make_detours() {
    for (scenario, detours) in [("split-airspace-detours", true), ("split-airspace-detours", false)] {
        let pdf = map(&form(scenario, &json!({"detours": detours}))).drawing.unwrap().pdf;
        let text = Document::load_mem(&pdf).unwrap().extract_text(&[1]).unwrap();
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(text.contains("Each line counts with detours"), detours, "{text}");
        assert_eq!(text.contains("Between two lines, read the higher one."), detours);
        assert_eq!(text.contains("Between two circles, read the outer one."), !detours);
    }
}

/// The terrain can block the glide ratio of the lines in a part of a site's ground, so its altitude would be too low
/// there. The lowest one is clear in all of it.
#[test]
fn the_altitude_for_the_whole_area_is_that_of_the_lowest_glide_ratio() {
    for number in [1, 2] {
        let changes = json!({"line_ratio_number": number});
        let drawing = map(&form("split-terrain-line-ratio", &changes)).drawing.unwrap();
        let texts: Vec<String> = drawn(&drawing.pdf).texts.into_iter().map(|(text, _)| text).collect();
        let after: Vec<&[String]> =
            texts.windows(3).filter(|texts| texts[0].starts_with("toute la zone")).map(|texts| &texts[1..]).collect();
        assert_ne!(after.len(), 0);
        for texts in after {
            assert!(texts[0].starts_with("10: ") && !texts[1].starts_with("20: "), "{texts:?}");
        }
    }
}

/// The legend says which glide ratio the lines are for.
#[test]
fn the_lines_are_for_the_first_glide_ratio_until_another_is_chosen() {
    for (ratios, number, shown) in [
        (json!([10, 20, null]), 1, "(finesse 10)"),
        (json!([10, 20, null]), 2, "(finesse 20)"),
        (json!([20, 10, null]), 1, "(finesse 20)"),
        // The chosen field is empty.
        (json!([null, 30, 10]), 1, "(finesse 30)"),
    ] {
        let form = form("split", &json!({"glide_ratios": ratios, "line_ratio_number": number}));
        let texts = drawn(&map(&form).drawing.unwrap().pdf).texts;
        assert!(texts.iter().any(|(text, _)| text.contains(shown)), "{shown} {texts:?}");
    }
}

#[test]
fn a_site_under_the_text_box_is_named() {
    // Four sites in the corners of a map around a fifth: one of them must be hidden.
    let folder = tempfile::tempdir().unwrap();
    let files = folder.path().join("files");
    std::fs::create_dir(&files).unwrap();
    for name in ["blank.pdf", "blank.pdf.position.json"] {
        std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/library/files").join(name), files.join(name))
            .unwrap();
    }
    let sites = [
        ("Middle", "4324.383N", "00159.350E"),
        ("North-west", "4330.100N", "00155.500E"),
        ("North-east", "4330.100N", "00203.200E"),
        ("South-west", "4318.600N", "00155.500E"),
        ("South-east", "4318.600N", "00203.200E"),
    ]
    .map(|(name, lat, lon)| format!("\"{name}\",,FR,{lat},{lon},200.0m,2\n"));
    let sites = format!("name,code,country,lat,lon,elev,style\n{}", sites.concat());
    std::fs::write(files.join("corners.cup"), sites).unwrap();
    let changes = json!({"site_files": ["corners.cup"], "paper": "a5", "landscape": false, "scale": 125_000});
    let outcome = draw(&form("overlap", &changes), &Library::new(folder.path().into()), "2026-12-29".parse().unwrap());
    let outcome = outcome.unwrap();
    let hidden: Vec<String> =
        outcome.warnings.iter().map(ToString::to_string).filter(|text| text.contains("text box")).collect();
    assert_eq!(hidden, ["South-west: under the text box, so it is not on the map"]);
    let drawing = outcome.drawing.unwrap();
    assert_eq!(drawing.in_frame.len(), 4);
    assert!(!drawn(&drawing.pdf).texts.iter().any(|(text, _)| text.starts_with("South-west")));

    // With the circles from outside the map, an arrow beside the box names it.
    let mut form = form("overlap", &changes);
    form.map.off_map = true;
    let outcome = draw(&form, &Library::new(folder.path().into()), "2026-12-29".parse().unwrap()).unwrap();
    assert!(!outcome.warnings.iter().any(|warning| warning.to_string().contains("text box")), "{:?}", outcome.warnings);
    let drawing = outcome.drawing.unwrap();
    assert_eq!(drawing.in_frame.len(), 5);
    let texts = drawn(&drawing.pdf).texts;
    let named = texts.iter().position(|(text, _)| text.starts_with("South-west")).unwrap();
    assert!(texts[named + 1].0.starts_with("à ") && texts[named + 1].0.ends_with(" km"), "{:?}", texts[named + 1]);
}

/// The names on a map, with the distance of those outside it.
fn names(changes: &Value) -> Vec<(String, Option<String>)> {
    let texts = drawn(&map(&form("overlap", changes)).drawing.unwrap().pdf).texts;
    let is_name = |text: &str| text.ends_with(" m") && text.contains("  ");
    let after = |n: usize| texts.get(n + 1).map(|(text, _)| text.clone()).filter(|text| text.starts_with("à "));
    (0..texts.len()).filter(|&n| is_name(&texts[n].0)).map(|n| (texts[n].0.clone(), after(n))).collect()
}

#[test]
fn only_sites_whose_circles_reach_the_map_are_added() {
    let page = |largest: f64, off_map: bool| {
        names(&json!({"paper": "a5", "scale": 125_000, "largest_km": largest, "off_map": off_map}))
    };
    let inside = page(20.0, false);
    assert!(inside.iter().all(|(_, away)| away.is_none()));
    let mut before = inside.len();
    for largest in [5.0, 10.0, 20.0] {
        let all = page(largest, true);
        // Those on the map stay, without a distance.
        assert_eq!(all[..inside.len()], inside);
        let outside = &all[inside.len()..];
        assert!(all.len() > before, "{largest}: {all:?}");
        before = all.len();
        for (name, away) in outside {
            let km: f64 = away.as_ref().unwrap()["à ".len()..].trim_end_matches(" km").parse().unwrap();
            // Rounded up, and from the arrow, which can move aside to make room.
            assert!(km >= 1.0 && km <= largest + 3.0, "{name}: {km}");
        }
        assert!(!all.iter().any(|(name, _)| name.starts_with("Loin")));
    }
}

/// A neighbour outside the map can need less altitude than the sites on it.
#[test]
fn separate_circles_are_shared_with_sites_outside_the_map() {
    let lines = |off_map: bool| {
        let changes = json!({"paper": "a5", "scale": 125_000, "off_map": off_map});
        let outcome = map(&form("split", &changes));
        // Nothing is said about those that have no ground on the map.
        assert!(!outcome.warnings.iter().any(|warning| warning.to_string().contains("less altitude everywhere")));
        drawn(&outcome.drawing.unwrap().pdf).lines.len()
    };
    assert!(lines(true) > lines(false));
}

#[test]
fn the_lines_can_be_left_out() {
    let texts = |changes: Value| -> Vec<String> {
        let drawing = map(&form("split", &changes)).drawing.unwrap();
        drawn(&drawing.pdf).texts.into_iter().map(|(text, _)| text).collect()
    };
    let is_about_lines = |text: &String| text.contains("sur la ligne") || text.contains("Sur la ligne");
    let (with, without) = (texts(json!({})), texts(json!({"middle_lines": false})));
    assert_eq!(with.iter().filter(|text| is_about_lines(text)).count(), 2);
    assert_eq!(without.iter().filter(|text| is_about_lines(text)).count(), 0);
    // Only the lines have altitudes without a glide ratio in front.
    assert!(with.contains(&"1500".to_owned()) && !without.contains(&"1500".to_owned()));
    // The circles still stop, and the legend still says what that means.
    assert!(without.iter().any(|text| text.contains("Au-delà du dernier cercle visible, il faut plus haut.")));
}

fn problem(changes: &Value) -> String {
    let created = "2026-12-29".parse().unwrap();
    let library = Library::new(folder("library"));
    let refused = draw(&form("overlap", changes), &library, created);
    refused.err().map_or_else(String::new, |error| error.to_string())
}

#[test]
fn a_map_is_never_drawn_without_what_was_asked() {
    for (changes, reason) in [
        (json!({"terrain": "gone.xcm"}), "gone.xcm: this file is missing, add it again"),
        (json!({"terrain": "made-up.cup"}), "made-up.cup: no terrain found, choose an XCSoar map file (.xcm)"),
        (json!({"airspace": "made-up.txt"}), "the airspace needs the terrain too: add an XCSoar map (XCM)"),
        (
            json!({"terrain": "made-up.xcm", "airspace": "made-up.cup"}),
            "made-up.cup: no airspace found, choose a file in the OpenAir format",
        ),
        (
            json!({"terrain": "made-up.xcm", "airspace": "made-up.txt", "qnh_hpa": 900}),
            "the pressure must be between 940 and 1060 hPa",
        ),
        (json!({"terrain": "made-up.xcm", "airspace": "made-up.txt", "qnh_hpa": null}), "the pressure is missing"),
        (json!({"terrain": "made-up.xcm", "clearance_m": null}), "the clearance above the ground is missing"),
        (
            json!({"terrain": "made-up.xcm", "clearance_m": 301}),
            "the clearance above the ground must be between zero and the margin",
        ),
        (json!({"letter_size": null}), "the size of the letters is missing"),
        (json!({"letter_size": 4}), "the size of the letters must be between 5 and 12 points"),
        (json!({"margin_m": null}), "the margin is missing"),
        (json!({"margin_m": -1}), "the margin cannot be negative"),
        (json!({"largest_km": 201}), "a circle cannot be larger than 200 km"),
        (json!({"largest_km": 2}), "the spacing must be above zero and within the largest circle"),
        (json!({"spacing_km": 0, "radii": ["five"]}), "every radius must be a number"),
        (json!({"spacing_km": 0}), "at least one circle radius is needed"),
        (json!({"glide_ratios": [null, null, null]}), "at least one glide ratio is needed"),
        (json!({"glide_ratios": [0, null, null]}), "every glide ratio must be above zero"),
    ] {
        assert_eq!(problem(&changes), reason);
    }
}

#[test]
fn an_unknown_chart_is_refused() {
    let said = problem(&json!({"chart": "made-up.cup"}));
    assert!(said.starts_with("made-up.cup: this chart or edition has not been positioned yet"));
}

#[test]
fn files_that_are_missing_are_named() {
    for (changes, warning) in [
        (json!({"chart": "gone.pdf"}), "gone.pdf: this file is missing, add it again"),
        (json!({"site_files": ["../gone.cup"]}), "../gone.cup: this file is missing, add it again"),
    ] {
        let outcome = map(&form("overlap", &changes));
        assert!(outcome.drawing.is_none());
        assert_eq!(outcome.warnings[0].to_string(), warning);
    }
}

#[test]
fn a_typed_elevation_gives_circles_to_its_site_only() {
    let changes = json!({"elevations_m": {"Sans altitude (43.3500, 2.0667)": 210, "Nord (43.5200, 2.0350)": 5}});
    let outcome = map(&form("overlap", &changes));
    let elevation = |name: &str| outcome.sites.iter().find(|site| site.name == name).unwrap().elevation_m;
    assert_eq!((elevation("Sans altitude"), elevation("Nord")), (Some(210.0), Some(190.0)));
    assert!(!outcome.warnings.iter().any(|warning| warning.to_string().contains("elevation unknown")));
}

#[test]
fn a_reader_prints_the_map_at_its_size() {
    let pdf = map(&form("one-site", &json!({}))).drawing.unwrap().pdf;
    let document = Document::load_mem(&pdf).unwrap();
    let wishes = document.catalog().unwrap().get(b"ViewerPreferences").unwrap().as_dict().unwrap();
    assert_eq!(wishes.get(b"PrintScaling").unwrap().as_name().unwrap(), b"None");
}

#[test]
fn the_map_can_be_centred_on_a_site() {
    let centre = |site: &str| {
        let changes = json!({"centre_point": [], "centre_site": site});
        map(&form("one-site", &changes)).drawing.unwrap().centre.name
    };
    assert_eq!(centre("Nord (43.5200, 2.0350)"), "Nord");
    // The first site on the chart, when the one chosen is not there.
    assert_eq!(centre("Elsewhere"), "Montagne Noire");
    // A point that was chosen on another chart.
    let outcome = map(&form("one-site", &json!({"centre_point": [1.0, 49.9], "centre_site": ""})));
    assert_eq!(outcome.drawing.unwrap().centre.name, "Montagne Noire");
}

#[test]
fn a_map_centred_near_the_edge_of_the_chart_shows_the_nearest_part_of_it() {
    // On the chart, but too close to its edge for it to be in the middle of the sheet.
    let outcome = map(&form("one-site", &json!({"centre_point": [1.0, 44.4]})));
    let layout = outcome.drawing.unwrap().layout;
    let (_, top) = layout.to_projected(layout.left, layout.bottom + layout.height);
    // The top of the chart.
    assert!((top - 6_379_263.27).abs() < 0.01, "{top}");
}

/// Instructions of the page, as text.
fn instructions(changes: &Value) -> String {
    let drawing = map(&form("one-site", changes)).drawing.unwrap();
    let document = Document::load_mem(&drawing.pdf).unwrap();
    String::from_utf8(document.get_page_content(document.get_pages()[&1])).unwrap()
}

#[test]
fn letters_without_a_background_have_an_edge_and_stop_the_lines() {
    let (without, with) = (instructions(&json!({})), instructions(&json!({"label_background": true})));
    // The lines are drawn around the labels, and each text has its edge under it.
    assert!(without.contains("W* n") && !with.contains("W* n"));
    let name = "(Montagne Noire  447 m) Tj";
    assert_eq!((without.matches(name).count(), with.matches(name).count()), (2, 1));
    assert!(without.find("W* n") < without.find(name));
}

#[test]
fn a_point_of_the_page_and_its_place_agree_both_ways() {
    let layout = map(&form("one-site", &json!({}))).drawing.unwrap().layout;
    let (x, y) = (layout.left + 40.0, layout.bottom + 90.0);
    let (lon, lat) = layout.to_geographic(x, y);
    let (back_x, back_y) = layout.from_geographic(lon, lat);
    assert!((x - back_x).abs() < 1e-6 && (y - back_y).abs() < 1e-6);
}
