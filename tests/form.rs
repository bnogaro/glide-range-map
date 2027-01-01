use std::path::Path;

use glide_range_map::fonts::Font;
use glide_range_map::form::Form;
use glide_range_map::library::{Library, read_placed};
use glide_range_map::pdf::ChartForm;
use glide_range_map::render::Sheet;
use glide_range_map::texts::Language;
use lopdf::{Document, Object, Stream, dictionary};
use serde_json::{Value, json};

#[test]
fn saved_settings_come_back_the_same() {
    let plan: Value = serde_json::from_str(include_str!("expected/scenarios.json")).unwrap();
    let mut fields = plan["base"].as_object().unwrap().clone();
    fields.extend(plan["scenarios"]["english-feet-three-ratios"].as_object().unwrap().clone());
    fields.insert("elevations_m".into(), json!({"A": 210, "B": 12.5}));
    fields.insert("largest_km".into(), Value::Null);
    fields.insert("line_ratio_number".into(), json!(3));
    fields.insert("middle_lines".into(), json!(false));
    fields.insert("off_map".into(), json!(true));
    fields.insert("paper".into(), json!("a4"));
    let map = json!({
        "facing": true, "north_km": 15, "east_km": null, "landscape": false, "scale": 500_000, "margin_m": 400,
        "all_sites": false, "shown": ["A"]
    });
    let booklet = json!({
        "is_on": true, "page": "a6", "to_the_edge": true, "vac": "all", "microlight_cards": "both",
        "checklists": ["CRIS.pdf", {"file": "TVBCR.pdf", "name": "Before landing"}],
        "maps": [{}, map, {}]
    });
    fields.insert("booklet".into(), booklet);
    let ruler =
        json!({"is_on": false, "sheet": "paper", "scales": [125_000, 500_000], "glide_ratios": [12.5, null, 30]});
    fields.insert("ruler".into(), ruler);
    let form = Form::load(&Value::Object(fields)).unwrap();
    assert_eq!((&form.ruler.scales[..], form.ruler.sheet), (&[125_000.0, 500_000.0][..], Sheet::Paper));
    let of = &form.booklet.maps[1];
    assert_eq!((form.booklet.maps.len(), form.booklet.checklists.len()), (3, 2));
    let names: Vec<&str> = form.booklet.checklists.iter().map(|list| list.name.as_str()).collect();
    assert_eq!(names, ["", "Before landing"]);
    assert_eq!((of.north_km, of.east_km, of.map.margin_m), (Some(15.0), None, Some(400.0)));
    assert_eq!(form.language, Language::English);
    assert_eq!(Form::load(&form.save()).unwrap(), form);
    assert_eq!(Form::load(&Form::default().save()).unwrap(), Form::default());
    assert_eq!(Form::load(&json!({})).unwrap(), Form::default());
}

#[test]
fn a_booklet_saved_before_it_could_have_many_maps_is_still_read() {
    let second = json!({
        "is_there": true, "pages": {"facing": true, "landscape": false}, "scale": 250_000, "spacing_km": 10,
        "largest_km": 40, "north_km": 15, "east_km": -2.5
    });
    let booklet = json!({"is_on": true, "pages": {"facing": false, "landscape": true}, "second": second});
    let mut data = json!({"scale": 125_000, "margin_m": 350, "booklet": booklet});
    let maps = Form::load(&data).unwrap().booklet.maps;
    let [first, second] = &maps[..] else { panic!("{maps:?}") };
    assert_eq!((first.facing, first.map.scale, first.north_km), (false, 125_000.0, Some(0.0)));
    assert_eq!((second.facing, second.map.landscape, second.map.scale), (true, false, 250_000.0));
    assert_eq!((second.north_km, second.east_km, second.map.margin_m), (Some(15.0), Some(-2.5), Some(350.0)));
    assert_eq!((second.map.spacing_km, second.map.largest_km), (10.0, Some(40.0)));
    data["booklet"]["second"]["is_there"] = json!(false);
    assert_eq!(Form::load(&data).unwrap().booklet.maps.len(), 1);
}

#[test]
fn other_files_are_not_settings() {
    for data in [
        json!([]),
        json!({"unknown": 1}),
        json!({"language": "de"}),
        json!({"paper": "a6"}),
        json!({"scale": 123}),
        json!({"letter_width": "gothic"}),
        json!({"spacing_km": 3}),
        json!({"feet": 1}),
        json!({"middle_lines": 1}),
        json!({"off_map": 1}),
        json!({"detours": "yes"}),
        json!({"kinds": [1]}),
        json!({"allowed": ["H"]}),
        json!({"glide_ratios": [10, 20]}),
        json!({"line_ratio_number": 0}),
        json!({"line_ratio_number": 4}),
        json!({"centre_point": [1]}),
        json!({"margin_m": "300"}),
        json!({"elevations_m": {"A": null}}),
        json!({"ruler": 1}),
        json!({"ruler": {"unknown": 1}}),
        json!({"ruler": {"sheet": "glass"}}),
        json!({"ruler": {"scales": [200_000]}}),
        json!({"ruler": {"glide_ratios": ["10"]}}),
        json!({"booklet": true}),
        json!({"booklet": {"unknown": 1}}),
        json!({"booklet": {"vac": "some"}}),
        json!({"booklet": {"microlight_cards": true}}),
        json!({"booklet": {"page": "a4"}}),
        json!({"booklet": {"to_the_edge": 5}}),
        json!({"booklet": {"checklists": [1]}}),
        json!({"booklet": {"checklists": [{"name": "Before landing"}]}}),
        json!({"booklet": {"maps": {}}}),
        json!({"booklet": {"maps": [{"scale": 123}]}}),
        json!({"booklet": {"maps": [{"north_km": "15"}]}}),
        json!({"booklet": {"maps": [{"chart": "a.pdf"}]}}),
        json!({"booklet": {"is_on": true, "pages": {"facing": 1, "landscape": true}}}),
    ] {
        assert_eq!(Form::load(&data).unwrap_err().to_string(), "this is not a settings file", "{data}");
    }
}

#[test]
fn kept_files_never_leave_their_folder() {
    let library = Library::new("kept".into());
    for (name, file) in [
        ("a.cup", "a.cup"),
        ("../../a.cup", "a.cup"),
        ("..\\a.cup", "a.cup"),
        ("/etc/passwd", "passwd"),
        ("..", "unnamed"),
        ("", "unnamed"),
    ] {
        assert_eq!(library.file_path(name), Path::new("kept/files").join(file));
    }
}

#[test]
fn a_position_counts_for_its_own_chart_only() {
    let folder = tempfile::tempdir().unwrap();
    let chart = folder.path().join("a.pdf");
    let kept = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/library/files/blank.pdf.position.json");
    let mut data: Value = serde_json::from_slice(&std::fs::read(kept).unwrap()).unwrap();
    let digest = data["digest"].as_str().unwrap().to_owned();
    let mut read = |change: &dyn Fn(&mut Value), digest: &str| {
        let whole = data.clone();
        change(&mut data);
        std::fs::write(folder.path().join("a.pdf.position.json"), data.to_string()).unwrap();
        data = whole;
        read_placed(&chart, digest)
    };
    assert_eq!(read(&|_| {}, &digest).unwrap().valid_from, None);
    assert!(read(&|data| data["sheet"]["valid_from"] = json!("2026-03-19"), &digest).unwrap().valid_from.is_some());
    assert_eq!(read(&|_| {}, "another"), None);
    for (key, value) in [("scale", json!(0)), ("east", json!("1")), ("crs", json!("+proj=moon")), ("page", json!(-1))] {
        assert_eq!(read(&|data| data["sheet"][key] = value.clone(), &digest), None, "{key}");
    }
    assert_eq!(read_placed(&folder.path().join("other.pdf"), &digest), None);
}

/// A chart whose page takes its size and fonts from the node above it, with its instructions in two parts.
fn unusual_chart() -> Document {
    let mut document = Document::with_version("1.5");
    let parts: Vec<Object> = [&b"0 0 10 10 re"[..], b"f"]
        .iter()
        .map(|part| document.add_object(Stream::new(dictionary! {}, part.to_vec())).into())
        .collect();
    let pages = document.new_object_id();
    let page = document.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Contents" => parts, "Group" => dictionary! {"S" => "Transparency"},
    });
    let names = dictionary! {
        "Odd name#1" => Object::string_literal("(x)"), "Yes" => true, "No" => Object::Null, "Half" => 0.5,
    };
    document.set_object(
        pages,
        dictionary! {
            "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1, "Resources" => names,
            "MediaBox" => vec![110.into(), 20.into(), 10.into(), 220.5.into()],
        },
    );
    let catalogue = document.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages});
    document.trailer.set("Root", catalogue);
    document
}

#[test]
fn an_unusual_chart_is_copied_whole() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("chart.pdf");
    unusual_chart().save(&path).unwrap();
    let chart = ChartForm::read(&path, 0).unwrap();
    let sheet = glide_range_map::pdf::Sheet {
        title: "A map",
        size: (100.0, 200.0),
        under: "/Chart Do",
        drawing: b"",
        font: Font::Bold,
        back: None,
    };
    let copy = Document::load_mem(&glide_range_map::pdf::write_page(&chart, &sheet)).unwrap();
    let forms: Vec<&Stream> = copy.objects.values().filter_map(|object| object.as_stream().ok()).collect();
    let form = forms.into_iter().find(|stream| stream.dict.has(b"BBox")).unwrap();
    assert_eq!(form.get_plain_content().unwrap(), b"0 0 10 10 re\nf\n");
    let sides: Vec<f64> = form
        .dict
        .get(b"BBox")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|side| side.as_float().unwrap().into())
        .collect();
    assert_eq!(sides, [10.0, 20.0, 110.0, 220.5]);
    let names = form.dict.get(b"Resources").unwrap().as_dict().unwrap();
    assert_eq!(names.get(b"Odd name#1").unwrap().as_str().unwrap(), b"(x)");
    assert!(names.get(b"Yes").unwrap().as_bool().unwrap() && form.dict.has(b"Group"));
}

#[test]
fn a_chart_that_cannot_be_read_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("chart.pdf");
    let refused = |page: usize| ChartForm::read(&path, page).err().unwrap().to_string();
    assert!(refused(0).contains("chart.pdf: "));
    std::fs::write(&path, "hello").unwrap();
    assert_eq!(refused(0), "chart.pdf: not a PDF file");
    let mut document = unusual_chart();
    document.save(&path).unwrap();
    assert_eq!(refused(1), "chart.pdf: not a PDF file");
    let lock = document.add_object(dictionary! {"Filter" => "Standard", "V" => 1});
    document.trailer.set("Encrypt", lock);
    document.save(&path).unwrap();
    assert!(refused(0).starts_with("chart.pdf: "));
}
