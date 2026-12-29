mod common;

use std::io::Write as _;
use std::path::Path;

use common::site;
use glide_range_map::sites::{SiteKind, add_sites, find_duplicates, parse_cup, read_sites, without_repeats};

const HEADER: &str = "name,code,country,lat,lon,elev,style\n";
const SAMPLE: &str = include_str!("../../tests/data/sample.cup");

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, data) in files {
        archive.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        archive.write_all(data).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

fn read(name: &str, data: &[u8]) -> Result<Vec<String>, String> {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(name);
    std::fs::write(&path, data).unwrap();
    let found = read_sites(&path).map_err(|error| error.to_string())?;
    Ok(found.sites.into_iter().map(|site| site.name).collect())
}

#[test]
fn keeps_only_landable_points_with_their_details() {
    let loaded = parse_cup(SAMPLE, "sample.cup").unwrap();
    let codes: Vec<&str> = loaded.sites.iter().map(|site| site.code.as_str()).collect();
    assert_eq!(codes, ["TST1", "TST2", "TST3", "TST4"]);
    assert_eq!(loaded.not_landable, 1);
    let airfield = &loaded.sites[0];
    assert!((airfield.lat - (44.0 + 17.25 / 60.0)).abs() < 1e-12);
    assert!((airfield.lon - (5.0 + 55.783 / 60.0)).abs() < 1e-12);
    assert_eq!((airfield.elevation_m, airfield.kind), (Some(540.0), SiteKind::PavedAirfield));
    assert_eq!((airfield.description.as_str(), airfield.source.as_str()), ("Hard runway, 170/350", "sample.cup"));
    // In feet, then missing, then zero: a field at sea level is far less likely than a value never filled in.
    assert!((loaded.sites[1].elevation_m.unwrap() - 609.6).abs() < 1e-9);
    assert_eq!((loaded.sites[2].elevation_m, loaded.sites[3].elevation_m), (None, None));
    let skipped: Vec<usize> = loaded.skipped.iter().map(|line| line.line_number).collect();
    assert_eq!(skipped, [2, 8]);
    assert!(loaded.skipped[1].reason.contains("latitude"));
}

#[test]
fn south_and_west_are_negative() {
    let loaded = parse_cup(&format!("{HEADER}A,,AR,3330.000S,07030.000W,500m,3"), "").unwrap();
    assert_eq!((loaded.sites[0].lat, loaded.sites[0].lon), (-33.5, -70.5));
}

#[test]
fn columns_can_have_another_order_or_no_names() {
    let loaded = parse_cup("lat,lon,elev,name,style\n4400.000N,00600.000E,500m,A,3\n", "").unwrap();
    assert_eq!(loaded.sites[0].name, "A");
    let loaded =
        parse_cup("\"A\",\"A1\",FR,4400.000N,00600.000E,500.0m,3,110,300.0m,,\"a \"\"note\"\"\"\n", "").unwrap();
    assert_eq!(loaded.sites[0].description, "a \"note\"");
    let long = "A,A1,FR,4400.000N,00600.000E,500.0m,3,110,300.0m,20m,,note,,\r\n";
    assert_eq!(parse_cup(long, "").unwrap().sites[0].description, "note");
}

#[test]
fn a_bad_line_is_reported_and_hides_no_other() {
    let good = "B,,FR,4400.000N,00600.000E,500m,3";
    for (bad, reason) in [
        ("\"A,,FR,4400.000N,00600.000E,500m,3", "invalid latitude ''"),
        ("A,,FR,4460.000N,00600.000E,500m,3", "invalid latitude '4460.000N'"),
        ("A,,FR,9100.000N,00600.000E,500m,3", "invalid latitude '9100.000N'"),
        ("A,,FR,4400.000N,00600.000N,500m,3", "invalid longitude '00600.000N'"),
        ("A,,FR,4400.000N,it's,500m,3", "invalid longitude \"it's\""),
        (",,FR,4400.000N,00600.000E,500m,3", "no name"),
    ] {
        let loaded = parse_cup(&format!("{HEADER}{bad}\n{good}"), "").unwrap();
        assert_eq!(loaded.sites.len(), 1);
        assert_eq!((loaded.skipped[0].line_number, loaded.skipped[0].reason.as_str()), (2, reason));
    }
}

#[test]
fn a_missing_column_is_an_error() {
    let error = parse_cup("name,lat,lon\nA,4400.000N,00600.000E\n", "a.cup").unwrap_err();
    assert_eq!(error.to_string(), "a.cup: missing columns elev, style");
}

#[test]
fn stops_at_the_task_section() {
    let row = "A,,FR,4400.000N,00600.000E,500m,3\n";
    let loaded = parse_cup(&format!("{HEADER}\n{row}-----Related Tasks-----\n{row}"), "").unwrap();
    assert_eq!((loaded.sites.len(), loaded.skipped.len()), (1, 0));
}

#[test]
fn older_files_are_not_utf_8() {
    let data = [HEADER.as_bytes(), b"C\xE9reste,,FR,4400.000N,00600.000E,500m,3\n"].concat();
    assert_eq!(read("old.cup", &data).unwrap(), ["Céreste"]);
    let data = [b"\xEF\xBB\xBF", HEADER.as_bytes(), "Céreste,,FR,4400.000N,00600.000E,500m,3\n".as_bytes()].concat();
    assert_eq!(read("new.cup", &data).unwrap(), ["Céreste"]);
}

#[test]
fn a_cupx_file_has_its_points_after_its_pictures() {
    let pictures = zip(&[("pics/a.jpg", b"not a real picture")]);
    let points = zip(&[("POINTS.CUP", SAMPLE.as_bytes())]);
    assert_eq!(read("a.CUPX", &[pictures.clone(), points].concat()).unwrap().len(), 4);
    assert_eq!(read("a.cupx", &pictures).unwrap_err(), "a.cupx: no POINTS.CUP inside");
    assert_eq!(read("a.cupx", b"nothing here").unwrap_err(), "a.cupx: not a valid CUPX file");
    assert!(read_sites(Path::new("nowhere.cupx")).unwrap_err().is_missing_file());
}

#[test]
fn duplicates_pair_the_closest_sites_once() {
    let a = [site("A", 44.0, 6.0, None), site("B", 44.001, 6.0, None)];
    let others = [site("near", 44.005, 6.0, None), site("nearer", 44.001, 6.0, None), site("far", 44.1, 6.0, None)];
    let pairs = find_duplicates(&a, &others);
    let numbers: Vec<(usize, usize)> = pairs.iter().map(|pair| (pair.first, pair.second)).collect();
    assert_eq!(numbers, [(1, 1), (0, 0)]);
    assert!((pairs[1].distance_m - 555.5).abs() < 1.0);
}

#[test]
fn merging_keeps_the_higher_elevation() {
    for (first, second, expected, warned) in [
        (Some(670.0), Some(750.0), Some(750.0), true),
        (Some(750.0), Some(670.0), Some(750.0), true),
        (Some(670.0), Some(689.0), Some(689.0), false),
        (None, Some(670.0), Some(670.0), false),
        (None, None, None, false),
    ] {
        let new = [site("B", 44.0, 6.0, second), site("C", 45.0, 6.0, None)];
        let (sites, warnings) = add_sites(&[site("A", 44.0, 6.0, first)], &new);
        assert_eq!(sites, [site("A", 44.0, 6.0, expected), site("C", 45.0, 6.0, None)]);
        let said: Vec<String> = warnings.iter().map(ToString::to_string).collect();
        assert_eq!(said == ["A: elevations differ by 80 m, using the higher one"], warned);
    }
}

#[test]
fn a_site_written_twice_counts_once() {
    let sites = [site("A", 44.0, 6.0, None), site("A", 44.0, 6.0, None), site("A", 44.0, 6.0, Some(1.0))];
    assert_eq!(without_repeats(&sites).len(), 2);
}
