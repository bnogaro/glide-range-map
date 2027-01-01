use std::io::Read;
use std::path::{Path, PathBuf};

use glide_range_map::charts::identify_chart;
use glide_range_map::cli::{Said, run};
use glide_range_map::internet::{Failure, Internet};
use glide_range_map::library::read_placed;

fn kept(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/library/files").join(name).display().to_string()
}

/// The commands that make no booklet read nothing from it.
struct Offline;

impl Internet for Offline {
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), Failure> {
        panic!("{address}")
    }
}

fn command(arguments: &[&str]) -> (Said, u8) {
    run(["glide-range-map"].iter().chain(arguments).map(Into::into), identify_chart, &Offline)
}

/// The same, with a made-up chart as the known sheet.
fn map_command(options: &[&str]) -> (Said, u8, bool) {
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("map.pdf");
    let (sites, chart) = (kept("made-up.cup"), kept("blank.pdf"));
    let always = ["glide-range-map", &sites, "--chart", &chart, "--output", output.to_str().unwrap()];
    let (said, code) = run(
        always.iter().chain(options).map(Into::into),
        |chart, digest| Ok(read_placed(chart, digest).unwrap()),
        &Offline,
    );
    let written = std::fs::read(output).is_ok_and(|pdf| pdf.starts_with(b"%PDF-"));
    (said, code, written)
}

#[test]
fn draws_a_map() {
    let (terrain, airspace) = (kept("made-up.xcm"), kept("made-up.txt"));
    for options in [
        &["--centre", "lfmg"][..],
        &["--no-overlap", "--whole-area", "--portrait", "--paper", "a4", "--language", "en", "--scale", "200000"],
        &["--no-overlap", "--glide", "15", "30", "--line-glide", "30"],
        &["--no-overlap", "--no-lines"],
        &["--terrain", &terrain, "--airspace", &airspace, "--allow", "D"],
        &["--terrain", &terrain, "--straight"],
        &["--letters", "medium", "--letter-size", "6", "--label-background"],
    ] {
        let (said, code, written) = map_command(options);
        assert_eq!((code, written), (0, true), "{}", said.notes);
        assert!(said.results.ends_with("written: print it at 100%, without fitting it to the page\n"));
        assert!(said.notes.contains("Warning: "));
    }
    let (said, code, written) = map_command(&["--paper", "a5"]);
    assert_eq!((code, written), (0, true), "{}", said.notes);
    assert!(said.results.ends_with("Print on both sides: the explanations are on the back, page 2\n"));
}

#[test]
fn a_map_with_a_mistake_is_not_written() {
    let (terrain, airspace) = (kept("made-up.xcm"), kept("made-up.txt"));
    for (options, reason) in [
        (&["--centre", "nowhere"][..], "Error: no site to put at the centre of the map\n"),
        (
            &["--no-overlap", "--line-glide", "15"],
            "Error: the lines cannot be for glide ratio 15: the circles do not have it\n",
        ),
        (&["--terrain", "gone.xcm"], "Error: gone.xcm: "),
        (&["--letter-size", "40"], "Error: the size of the letters must be between 5 and 12 points\n"),
        (&["--terrain", &terrain, "--airspace", &airspace, "--allow-zone", "NONE"], ": no zone named NONE\n"),
    ] {
        let (said, code, written) = map_command(options);
        assert_eq!((code, written), (1, false));
        assert!(said.notes.contains(reason), "{}", said.notes);
    }
}

fn written(name: &str, text: &str) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(name);
    std::fs::write(&path, text).unwrap();
    (folder, path)
}

#[test]
fn prints_altitudes() {
    let (said, code) = command(&[&kept("made-up.cup"), "--site", "lfmg", "sans"]);
    assert_eq!(code, 0);
    assert_eq!(
        said.results,
        "\nMontagne Noire (447 m)\n\
         \x20 5 km   glide 10: 1250 m   glide 20: 1000 m\n\
         \x20 10 km   glide 10: 1750 m   glide 20: 1250 m\n\
         \x20 15 km   glide 10: 2250 m   glide 20: 1500 m\n\
         \x20 20 km   glide 10: 2750 m   glide 20: 1750 m\n\
         \nSans altitude: elevation unknown, no circles\n"
    );
    assert!(said.notes.ends_with("made-up.cup: 13 landing sites, 1 other points, 0 skipped\n"));
}

#[test]
fn prints_feet_for_other_glide_ratios() {
    let (said, _) = command(&[
        &kept("made-up.cup"),
        "--site",
        "LFMG",
        "--feet",
        "--glide",
        "27.5",
        "--margin",
        "0",
        "--spacing",
        "2.5",
        "--largest",
        "2.5",
    ]);
    assert_eq!(said.results, "\nMontagne Noire (447 m)\n  2.5 km   glide 27.5: 1800 ft\n");
}

#[test]
fn the_same_place_in_two_files_is_merged() {
    let (_folder, other) = written(
        "other.cup",
        "name,lat,lon,elev,style\nLa Montagne,4324.383N,00159.350E,520m,4\nBroken,4324N,00159.350E,1m,4\n",
    );
    let (said, code) = command(&[&kept("made-up.cup"), other.to_str().unwrap(), "--site", "montagne"]);
    assert_eq!(code, 0);
    assert!(said.results.starts_with("\nMontagne Noire (520 m)\n"));
    assert!(said.notes.contains("  line 3 skipped: invalid latitude '4324N'\n"));
    assert!(said.notes.contains("  Montagne Noire: elevations differ by 73 m, using the higher one\n"));
}

#[test]
fn files_that_cannot_be_used_are_errors() {
    let (said, code) = command(&["nowhere.cup"]);
    assert_eq!(code, 1);
    assert!(said.notes.starts_with("Error: nowhere.cup: "));
    let (_folder, empty) = written("empty.cup", "name,lat,lon,elev,style\n");
    let (said, code) = command(&[empty.to_str().unwrap()]);
    assert_eq!(code, 1);
    assert!(said.notes.ends_with("empty.cup: no landing site found\n"));
    // Its position is only known in the library: here, a chart must be one of the known sheets.
    let (said, code) = command(&[&kept("made-up.cup"), "--chart", &kept("blank.pdf")]);
    assert_eq!(code, 1);
    assert!(said.notes.contains("this chart or edition has not been positioned yet"));
}

#[test]
fn options_that_do_not_go_together_are_refused() {
    for (options, reason) in [
        (&["--whole-area"][..], "--whole-area only works with --no-overlap"),
        (&["--no-lines"], "--no-lines only works with --no-overlap"),
        (&["--line-glide", "20"], "--line-glide only works with --no-overlap"),
        (&["--chart", "a.pdf", "--straight"], "--straight only works with --terrain"),
        (&["--terrain", "a.xcm"], "--terrain only works with --chart"),
        (&["--chart", "a.pdf", "--airspace", "a.txt"], "--airspace needs --terrain"),
        (&["--paper", "a6"], "invalid value 'a6'"),
        (&["--allow", "H"], "invalid value 'H'"),
    ] {
        let (said, code) = command(&[&["a.cup"], options].concat());
        assert_eq!(code, 2);
        assert!(said.notes.contains(reason), "{}", said.notes);
    }
}

#[test]
fn help_is_an_answer() {
    let (said, code) = command(&["--help"]);
    assert_eq!(code, 0);
    assert!(said.results.contains("--no-overlap") && said.notes.is_empty());
}

#[test]
fn the_commands_start() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_glide-range-map")).arg("--version").output().unwrap();
    assert!(output.status.success() && output.stdout.starts_with(b"glide-range-map "));
}

#[test]
fn a_ruler_needs_no_file() {
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("ruler.pdf");
    let always = ["--output", output.to_str().unwrap(), "--ruler"];
    let mut sheets = Vec::new();
    for options in [
        &["250000,500000"][..],
        &["250000,500000", "--ruler-sheet", "paper"],
        &["125000", "--feet", "--language", "en", "--glide", "10", "35"],
    ] {
        let (said, code) = command(&[&always, options].concat());
        assert_eq!(code, 0, "{}", said.notes);
        assert!(said.results.contains("written: print it on A4 at 100%"));
        let document = lopdf::Document::load(&output).unwrap();
        let id = document.get_pages()[&1];
        let content = String::from_utf8_lossy(&document.get_page_content(id)).into_owned();
        assert_eq!(document.get_pages().len(), 1);
        sheets.push(content);
    }
    // The glide ratios of a ruler are not those of a map.
    assert!(sheets[0].contains("(finesse 15)") && sheets[0].contains("(1:500 000)") && sheets[0] != sheets[1]);
    assert!(sheets[2].contains("(glide ratio 35)") && sheets[2].contains("in ft") && !sheets[2].contains("250 000"));

    for (options, code, reason) in [
        (&["--ruler", "200000"][..], 2, "invalid value '200000'"),
        (&["--ruler-sheet", "paper", "a.cup"], 2, "--ruler-sheet only works with --ruler"),
        (&["a.cup", "--ruler", "250000"], 2, "cannot be used with"),
        (&["--ruler", "250000", "--glide", "3"], 1, "must be between 5 and 100"),
    ] {
        let (said, found) = command(options);
        assert_eq!(found, code, "{}", said.notes);
        assert!(said.notes.contains(reason), "{}", said.notes);
    }
    assert_eq!(command(&[]).1, 2);
}
