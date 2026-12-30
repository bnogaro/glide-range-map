//! What is in a booklet, and what stops it.

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use glide_range_map::cli::{Said, run};
use glide_range_map::internet::Internet;
use glide_range_map::library::read_placed;
use lopdf::{Dictionary, Document, Object, Stream, dictionary};

/// A file with these texts, one on each page, in the corner of a page of this size.
fn pdf(size: (i64, i64), texts: &[&str]) -> Vec<u8> {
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

/// What the SIA has, by the end of the address.
struct Sia(HashMap<&'static str, Vec<u8>>);

impl Internet for Sia {
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), String> {
        assert!(address.starts_with("https://www.sia.aviation-civile.gouv.fr/media/dvd/eAIP_"), "{address}");
        let file = self.0.get(address.rsplit('/').next().unwrap()).ok_or("not found")?.clone();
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

#[test]
fn options_of_a_booklet_need_one() {
    for options in [
        &["--booklet", "3"][..],
        &["--booklet", "1", "--paper", "a4"],
        &["--booklet", "1", "--portrait"],
        &["--checklist", "list.pdf"],
        &["--all-vac-pages"],
        &["--booklet", "1,2"],
        &["--booklet", "1,1,1"],
        &["--booklet", "1", "--scale", "125000,250000"],
        &["--spacing", "5,10"],
        &["--booklet", "1", "--north", "0,15"],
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
