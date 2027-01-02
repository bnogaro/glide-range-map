//! What is in a booklet, and what stops it.

mod common;

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use common::pdf;
use glide_range_map::cli::{Said, run};
use glide_range_map::internet::{Failure, Internet};
use glide_range_map::library::read_placed;
use lopdf::{Document, Object};

/// What the SIA and BASULM have, by the end of the address.
struct Sia(HashMap<&'static str, Vec<u8>>);

impl Internet for Sia {
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), Failure> {
        let sites = ["https://www.sia.aviation-civile.gouv.fr/media/dvd/eAIP_", "https://basulm.ffplum.fr/PDF/LF"];
        assert!(sites.iter().any(|site| address.starts_with(site)), "{address}");
        let file = self.0.get(address.rsplit('/').next().unwrap()).ok_or(Failure::NotFound)?.clone();
        Ok((Box::new(Cursor::new(file)), None))
    }
}

fn sia(files: &[(&'static str, Vec<u8>)]) -> Sia {
    Sia(files.iter().cloned().collect())
}

const LIST: (&str, &[u8]) = ("AeroArraysVac.js", br#"var vaerosoussection =new Array("LFMG","LFMK");"#);

fn kept(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/library/files").join(name).display().to_string()
}

/// Make a booklet of the made-up places. What the command says, and the text of each page of the booklet.
fn booklet(options: &[&str], internet: &dyn Internet) -> (Said, u8, Option<Document>) {
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("booklet.pdf");
    let (sites, chart) = (kept("made-up.cup"), kept("blank.pdf"));
    let always = ["glide-range-map", &sites, "--chart", &chart, "--output", output.to_str().unwrap()];
    let all = always.iter().chain(options).map(Into::into);
    let (said, code) = run(all, |chart, digest| Ok(read_placed(chart, digest).unwrap()), internet);
    let document = std::fs::read(output).ok().map(|data| Document::load_mem(&data).unwrap());
    (said, code, document)
}

fn written(folder: &Path, name: &str, data: &[u8]) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, data).unwrap();
    path
}

fn content(document: &Document, page: usize) -> String {
    let id = document.get_pages()[&(page as u32)];
    String::from_utf8_lossy(&document.get_page_content(id)).into_owned()
}

/// The texts of the forms that a page of the booklet draws.
fn added_text(document: &Document, page: usize) -> String {
    let content = content(document, page);
    let name = content.split("/Page").nth(1).unwrap().split(' ').next().unwrap().to_owned();
    let id = document.get_pages()[&(page as u32)];
    let page = document.get_dictionary(id).unwrap();
    let resources = page.get(b"Resources").unwrap().as_reference().unwrap();
    let forms = document.get_dictionary(resources).unwrap().get(b"XObject").unwrap().as_dict().unwrap();
    // The page of the file, and the page that it was in.
    let mut form = document.get_object(forms.get(format!("Page{name}").as_bytes()).unwrap().as_reference().unwrap());
    loop {
        let stream = form.unwrap().as_stream().unwrap();
        let resources = stream.dict.get(b"Resources").unwrap();
        let resources = document.dereference(resources).unwrap().1.as_dict().unwrap();
        let inner = resources.get(b"XObject").and_then(Object::as_dict).and_then(|forms| forms.get(b"Chart"));
        match inner {
            Ok(inner) => form = document.get_object(inner.as_reference().unwrap()),
            Err(_) => return String::from_utf8(stream.get_plain_content().unwrap()).unwrap(),
        }
    }
}

const VAC: [&str; 3] = ["APPROCHE A VUE", "ATTERRISSAGE A VUE", "Consignes, atterrissage"];

#[test]
fn a_booklet_has_the_map_then_the_landing_chart_then_the_checklists() {
    let folder = tempfile::tempdir().unwrap();
    let list = written(folder.path(), "Before_take off.pdf", &pdf((595, 842), &["one", "two"]));
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    for (map_pages, first) in [("1", 3), ("2", 4)] {
        let options = ["--centre", "lfmg", "--booklet", map_pages, "--checklist", list.to_str().unwrap()];
        let (said, code, document) = booklet(&options, &sia);
        assert_eq!(code, 0, "{}", said.notes);
        let document = document.unwrap();
        assert!(said.results.contains(&format!("written, with {} pages of A5\n", first + 2)), "{}", said.results);
        assert_eq!(document.get_pages().len(), first + 2);
        let texts: Vec<String> = (first..first + 3).map(|page| added_text(&document, page)).collect();
        for (text, wanted) in texts.iter().zip(["(ATTERRISSAGE A VUE)", "(one)", "(two)"]) {
            assert!(text.contains(wanted), "{text}");
        }

        let maps = if first == 4 { vec![2, 3] } else { vec![1] };
        assert!(maps.iter().all(|&page| content(&document, page).contains("/Chart Do")));
        // Only the airfield with a chart has a number, and both pages of the checklist have its letter.
        assert_eq!(content(&document, maps[0]).matches("(1) Tj").count(), 1);
        for (page, mark) in [(first, "(1) Tj"), (first + 1, "(A) Tj"), (first + 2, "(A) Tj")] {
            assert!(content(&document, page).contains(mark));
        }
        let explained = content(&document, if first == 4 { 1 } else { 2 });
        let link = "(github.com/bnogaro/glide-range-map/releases/latest) Tj";
        let linked = (1..=first + 2).filter(|&page| content(&document, page).contains(link)).collect::<Vec<_>>();
        assert_eq!(linked, [if first == 4 { 1 } else { 2 }]);
        for text in ["(LFMG Montagne Noire) Tj", "(Before take off) Tj", "(1) Tj", "(A) Tj", "Cartes VAC"] {
            assert!(explained.contains(text), "{text} is not in {explained}");
        }
    }
}

#[test]
fn a_booklet_can_have_two_maps() {
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    // The pages of each map, the page with the explanations, and the circles of each map.
    for (booklet_pages, maps, explained) in
        [("1,1", [vec![1], vec![2]], 3), ("1,2", [vec![1], vec![2, 3]], 4), ("2,1", [vec![2, 3], vec![4]], 1)]
    {
        let options = ["--centre", "lfmg", "--booklet", booklet_pages, "--scale", "125000,250000", "--largest", "5,10"];
        let (said, code, document) = booklet(&options, &sia);
        assert_eq!(code, 0, "{}", said.notes);
        let document = document.unwrap();
        let first = maps.iter().flatten().count() + 2;
        assert_eq!(document.get_pages().len(), first);
        for (pages, scale) in maps.iter().zip(["1:125 000", "1:250 000"]) {
            let texts: Vec<String> = pages.iter().map(|&page| content(&document, page)).collect();
            // The same number on both maps, for the only chart.
            assert!(texts.iter().all(|text| text.contains("/Chart Do") && text.contains("(1) Tj")), "{booklet_pages}");
            assert!(texts.iter().all(|text| text.contains(scale)));
            assert!(texts.iter().all(|text| text.contains(&format!("Explications en page {explained} "))));
        }
        let explanations = content(&document, explained).replace(") Tj", "");
        assert!(explanations.contains("5 km (1:125 000") || explanations.contains("5 km \\(1:125 000"));
        assert!(content(&document, first).contains("(1) Tj"));
    }
}

#[test]
fn each_map_of_a_booklet_can_move() {
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    let maps = |moves: &[&str]| {
        let options = [&["--centre", "lfmg", "--booklet", "1,1", "--scale", "125000,250000"], moves].concat();
        let (said, code, document) = booklet(&options, &sia);
        assert_eq!(code, 0, "{}", said.notes);
        [1, 2].map(|page| content(document.as_ref().unwrap(), page))
    };
    let [local, large] = maps(&[]);
    let [same, moved] = maps(&["--north", "0,2", "--east", "-0,-1"]);
    assert!(local == same && large != moved);
}

#[test]
fn a_map_over_two_pages_can_be_turned() {
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    let (said, code, document) = booklet(&["--booklet", "1,2", "--scale", "125000,250000", "--portrait"], &sia);
    assert_eq!(code, 0, "{}", said.notes);
    let document = document.unwrap();
    // The small map stays upright. The large one has its top on the left, and its two halves meet at the white inside.
    assert!(!content(&document, 1).contains("0 1 -1 0 "));
    let millimetres = |text: &str| text.parse::<f64>().unwrap() / 72.0 * 25.4;
    for (page, top, bottom) in [(2, 286.0, 143.0), (3, 148.0, 0.0)] {
        let content = content(&document, page);
        let moved: Vec<&str> = content.split("0 1 -1 0 ").nth(1).unwrap().split_whitespace().collect();
        let [across, _, "cm", _, from, wide, high, "re", ..] = moved[..] else { panic!("{moved:?}") };
        for (found, wanted) in [(across, top), (from, bottom), (wide, 210.0), (high, 143.0)] {
            assert!((millimetres(found) - wanted).abs() < 0.01, "{found} is not {wanted} mm");
        }
    }
}

#[test]
fn a_booklet_can_have_a6_pages() {
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    let options = ["--booklet", "1,2", "--scale", "125000,250000", "--booklet-page", "a6"];
    let (said, code, document) = booklet(&options, &sia);
    assert_eq!(code, 0, "{}", said.notes);
    assert!(said.results.contains("with 5 pages of A6") && said.results.contains("booklet on A5 paper"));
    let document = document.unwrap();
    let millimetres = |number: f64| number / 72.0 * 25.4;
    for id in document.get_pages().values() {
        let page = document.get_dictionary(*id).unwrap();
        let sizes = page.get(b"MediaBox").unwrap().as_array().unwrap();
        for (size, wanted) in sizes[2..].iter().zip([105.0, 148.0]) {
            assert!((millimetres(f64::from(size.as_float().unwrap())) - wanted).abs() < 0.01, "{size:?}");
        }
    }
    // The right page has the second half of the map, after its 5 mm of white.
    let right = content(&document, 3);
    let clip: Vec<f64> = right
        .split(" re W n")
        .next()
        .unwrap()
        .split_whitespace()
        .rev()
        .take(4)
        .map(|number| millimetres(number.parse().unwrap()))
        .collect();
    assert!((clip[1] - 100.0).abs() < 0.01 && (clip[0] - 148.0).abs() < 0.01, "{clip:?}");
    // The chart is made for A5: it is smaller, whole.
    let zoom: f64 = content(&document, 5).trim_start_matches("q ").split(' ').next().unwrap().parse().unwrap();
    assert!((zoom - 105.0 / 148.0).abs() < 0.005, "{zoom}");
}

#[test]
fn the_box_on_the_map_leaves_the_reading_to_the_explanations() {
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    // The maps, the page that explains them, and what it says of each kind of line between sites.
    for (options, maps, explained, scales) in [
        (&["--booklet", "1"][..], vec![1], 2, vec![]),
        (&["--booklet", "2"], vec![2, 3], 1, vec![]),
        (&["--booklet", "1,1", "--scale", "125000,500000"], vec![1, 2], 3, vec!["\\(1:125 000\\)", "\\(1:500 000\\)"]),
    ] {
        let (said, code, document) = booklet(&[options, &["--no-overlap"]].concat(), &sia);
        assert_eq!(code, 0, "{}", said.notes);
        let document = document.unwrap();
        let explanations = content(&document, explained);
        assert_eq!(explanations.matches("(Pour changer de terrain").count(), scales.len().max(1), "{explanations}");
        assert!(scales.iter().all(|scale| explanations.contains(scale)), "{explanations}");
        assert!(explanations.contains("Ne remplace") || explanations.contains("remplace pas"));
        for map in maps {
            let text = content(&document, map);
            assert!(!text.contains("Pour changer") && !text.contains("ignorent"), "{options:?}");
        }
    }
    // On a single sheet, they are on the back.
    let (_, _, document) = booklet(&["--paper", "a5", "--no-overlap"], &sia);
    let [front, back] = [1, 2].map(|page| content(document.as_ref().unwrap(), page));
    for words in ["Pour changer", "ignorent"] {
        assert!(!front.contains(words) && back.contains(words), "{words}");
    }
}

/// Of a box of a page, in millimetres.
fn sides(document: &Document, page: usize, name: &[u8]) -> Vec<f64> {
    let page = document.get_dictionary(document.get_pages()[&(page as u32)]).unwrap();
    let sides = page.get(name).unwrap().as_array().unwrap();
    sides.iter().map(|side| f64::from(side.as_float().unwrap()) / 72.0 * 25.4).collect()
}

#[test]
fn a_booklet_for_a_print_shop_follows_its_template() {
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    let is_near =
        |found: &[f64], wanted: &[f64]| found.iter().zip(wanted).all(|(one, other)| (one - other).abs() < 0.02);
    for (name, wide, high) in [("a6", 105.0, 148.0), ("a5", 148.0, 210.0)] {
        let options = ["--booklet", "1,2", "--scale", "125000,250000", "--booklet-page", name, "--print-shop"];
        let (said, code, document) = booklet(&options, &sia);
        assert_eq!(code, 0, "{}", said.notes);
        let document = document.unwrap();
        // Two maps, the explanations and a chart, then what is missing to fold sheets of four pages.
        assert_eq!(document.get_pages().len(), 8);
        for page in 1..=8 {
            assert!(is_near(&sides(&document, page, b"MediaBox"), &[0.0, 0.0, wide + 10.0, high + 10.0]));
            assert!(is_near(&sides(&document, page, b"TrimBox"), &[5.0, 5.0, wide + 5.0, high + 5.0]));
        }
        assert!(!content(&document, 6).contains("Do"));
        // The chart covers all of the paper, also what is cut off, from 5 mm beside the page.
        let of_first = content(&document, 1);
        let covered: Vec<f64> = of_first
            .split("q ")
            .nth(1)
            .unwrap()
            .split_whitespace()
            .take(4)
            .map(|number| number.parse::<f64>().unwrap() / 72.0 * 25.4)
            .collect();
        assert!(is_near(&covered, &[-5.0, -5.0, wide + 10.0, high + 10.0]), "{covered:?}");
    }
}

#[test]
fn every_font_is_in_the_file() {
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    let (_, _, document) = booklet(&["--booklet", "1"], &sia);
    let document = document.unwrap();
    let names: Vec<String> = document
        .objects
        .values()
        .filter_map(|object| object.as_dict().ok())
        .filter(|font| font.has(b"FontFile2"))
        .map(|font| String::from_utf8(font.get(b"FontName").unwrap().as_name().unwrap().to_vec()).unwrap())
        .collect();
    for name in ["LiberationSans", "LiberationSans-Bold", "BarlowCondensed-SemiBold"] {
        assert!(names.iter().any(|known| known == name), "{names:?}");
    }
}

#[test]
fn a_booklet_can_have_every_page_of_the_charts() {
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    let (said, code, document) = booklet(&["--booklet", "1", "--all-vac-pages"], &sia);
    assert_eq!(code, 0, "{}", said.notes);
    let document = document.unwrap();
    for (page, text) in (3..).zip(VAC) {
        assert!(added_text(&document, page).contains(text));
    }
}

#[test]
fn a_missing_chart_is_told() {
    let other = (LIST.0, br#"("LFMK")"#.to_vec());
    let (said, code, document) = booklet(&["--booklet", "1"], &sia(&[other]));
    assert_eq!((code, document.unwrap().get_pages().len()), (0, 2));
    assert!(said.notes.contains("Montagne Noire: the SIA has no VAC chart of it"), "{}", said.notes);

    let list = (LIST.0, LIST.1.to_vec());
    let unnamed = sia(&[list.clone(), ("AD-2.LFMG.pdf", pdf((842, 1190), &["AMERRISSAGE"]))]);
    let (said, code, document) = booklet(&["--booklet", "1"], &unnamed);
    assert_eq!((code, document.unwrap().get_pages().len()), (0, 3));
    assert!(said.notes.contains("Montagne Noire: no page says that it is a landing chart"), "{}", said.notes);

    for (files, reason) in [
        (vec![], "AeroArraysVac.js could not be downloaded: not found"),
        (vec![(LIST.0, b"var nothing;".to_vec())], "the SIA's list of VAC charts cannot be read"),
        (vec![list.clone()], "AD-2.LFMG.pdf could not be downloaded: not found"),
        (vec![list, ("AD-2.LFMG.pdf", b"<html>".to_vec())], "AD-2.LFMG.pdf: not a PDF file"),
    ] {
        let (said, code, document) = booklet(&["--booklet", "2"], &sia(&files));
        assert!(code == 1 && document.is_none());
        assert!(said.notes.contains(reason), "{}", said.notes);
    }
}

/// Sites of a microlight base beside the made-up ones. One of them has a card, folded in two, with a side on each half.
fn with_microlights(options: &[&str], files: &[(&'static str, Vec<u8>)]) -> (Said, u8, Option<Document>) {
    let folder = tempfile::tempdir().unwrap();
    let fields = "name,code,country,lat,lon,elev,style\n\
        \"Bessou\",LF1199,FR,4326.000N,00202.000E,300m,2\n\
        \"#14 Cereste LF1198\",#14,FR,4322.000N,00157.000E,300m,2\n";
    let fields = written(folder.path(), "fields.cup", fields.as_bytes());
    let all = [&[fields.to_str().unwrap(), "--booklet", "1", "--centre", "lfmg"], options].concat();
    booklet(&all, &sia(files))
}

/// What is drawn of the page of a file (left, bottom, width and height), and the zoom.
fn shown(document: &Document, page: usize) -> [f64; 5] {
    let content = content(document, page);
    let words: Vec<&str> = content.split_whitespace().collect();
    let number = |n: usize| words[n].parse::<f64>().unwrap();
    [number(8), number(9), number(10), number(11), number(1)]
}

#[test]
fn a_booklet_can_have_the_cards_of_microlight_fields() {
    let vac = [(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))];
    let card = |front: &str, back: &str| {
        let sides = format!("{front}) Tj ET BT /F 9 Tf 500 300 Td ({back}");
        pdf((842, 595), &[sides.as_str()])
    };
    let files =
        [vac.to_vec(), vec![("LF1199.pdf", card("front", "back")), ("LF1198.pdf", card("other front", "other back"))]]
            .concat();
    // Without the option, nobody asks for them.
    let (said, code, document) = with_microlights(&[], &vac);
    assert_eq!((code, document.unwrap().get_pages().len()), (0, 3), "{}", said.notes);

    for (sides, pages) in [("front", 5), ("both", 7)] {
        let (said, code, document) = with_microlights(&["--microlight-cards", sides], &files);
        assert_eq!(code, 0, "{}", said.notes);
        let document = document.unwrap();
        assert_eq!(document.get_pages().len(), pages);
        // After the VAC chart, in the order of their codes, also of the one that only has it in its name.
        let each = (pages - 3) / 2;
        for (page, (text, mark)) in [(4, ("(other front)", "(2) Tj")), (4 + each, ("(front)", "(3) Tj"))] {
            assert!(added_text(&document, page).contains(text));
            assert!(content(&document, page).contains(mark) && content(&document, 1).contains(mark));
            let [left, _, width, _, _] = shown(&document, page);
            assert!(left > 30.0 && left + width < 421.0, "{left} {width}");
        }
        if each == 2 {
            let [left, bottom, width, height, zoom] = shown(&document, 5);
            assert!(content(&document, 5).contains("(2) Tj"));
            assert!(left > 490.0 && left + width < 600.0 && bottom > 290.0 && height < 20.0, "{left} {bottom}");
            assert!(zoom > 1.0);
        }
        let explained = content(&document, 2);
        for text in ["(LF1199 Bessou) Tj", "(#14 Cereste LF1198) Tj", "BASULM"] {
            assert!(explained.contains(text), "{text} is not in {explained}");
        }
        assert_eq!(explained.contains("verso"), sides == "front");
    }
}

#[test]
fn a_missing_card_is_told_and_any_other_problem_stops_the_booklet() {
    let vac = [(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))];
    let options = ["--microlight-cards", "front"];
    // The site answers with its map of all fields, or with nothing.
    let map = ("LF1199.pdf", b"<html><a href=\"/carte-des-terrains.html\">".to_vec());
    let (said, code, document) = with_microlights(&options, &[vac.to_vec(), vec![map]].concat());
    assert_eq!((code, document.unwrap().get_pages().len()), (0, 3), "{}", said.notes);
    for name in ["Bessou", "#14 Cereste LF1198"] {
        assert!(said.notes.contains(&format!("{name}: BASULM has no card of it")), "{}", said.notes);
    }

    let works = ("LF1199.pdf", b"<html>Site en maintenance".to_vec());
    let (said, code, document) = with_microlights(&options, &[vac.to_vec(), vec![works]].concat());
    assert!(code == 1 && document.is_none() && said.notes.contains("LF1199.pdf: not a PDF file"), "{}", said.notes);
}

#[test]
fn an_airfield_outside_the_map_has_its_chart_when_its_circles_are_there() {
    let sia = sia(&[(LIST.0, LIST.1.to_vec()), ("AD-2.LFMG.pdf", pdf((420, 595), &VAC))]);
    // LFMG is about 20 km from this centre, outside a map that is 13 km wide.
    let always = ["--centre", "Plateau", "--booklet", "1", "--scale", "100000"];
    for (more, pages) in [(vec![], 2), (vec!["--off-map", "--largest", "5"], 2), (vec!["--off-map"], 3)] {
        let options: Vec<&str> = always.iter().chain(&more).copied().collect();
        let (said, code, document) = booklet(&options, &sia);
        assert_eq!(code, 0, "{}", said.notes);
        let document = document.unwrap();
        assert_eq!(document.get_pages().len(), pages, "{more:?}");
        // The number is before its name at the edge.
        assert_eq!(content(&document, 1).matches("(1) Tj").count(), pages - 2);
    }
}

#[test]
fn options_of_a_booklet_need_one() {
    for options in [
        &["--booklet", "3"][..],
        &["--booklet", "1", "--paper", "a4"],
        &["--booklet", "1", "--portrait"],
        &["--checklist", "list.pdf"],
        &["--all-vac-pages"],
        &["--microlight-cards", "front"],
        &["--booklet", "1", "--microlight-cards", "back"],
        &["--booklet", "1,2"],
        &["--booklet", "1,1,1"],
        &["--booklet", "1", "--scale", "125000,250000"],
        &["--spacing", "5,10"],
        &["--booklet", "1", "--north", "0,15"],
        &["--booklet", "1", "--booklet-page", "a4"],
        &["--booklet-page", "a6"],
        &["--print-shop"],
    ] {
        assert_eq!(booklet(options, &sia(&[])).1, 2, "{options:?}");
    }
    let (said, code) =
        run(["glide-range-map", "sites.cup", "--booklet", "1"].map(Into::into), |_, _| panic!(), &sia(&[]));
    assert_eq!(code, 2);
    assert!(said.notes.contains("--booklet only works with --chart"));
}

#[test]
fn a_checklist_that_cannot_be_read_stops_the_booklet() {
    let (said, code, document) = booklet(&["--booklet", "1", "--checklist", "gone.pdf"], &sia(&[]));
    assert!(code == 1 && document.is_none() && said.notes.contains("gone.pdf"), "{}", said.notes);
}
