//! Reads landing sites from `SeeYou` CUP and CUPX files.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::geo;
use crate::messages::{Error, Message};

pub const METRES_PER_FOOT: f64 = 0.3048;
const MINUTES_PER_DEGREE: f64 = 60.0;
/// Two files that differ by this much about the same field deserve a warning.
const ELEVATION_WARNING_M: f64 = 20.0;
const SAME_PLACE_M: f64 = 1000.0;

/// Column order used when a file has no header line.
const COLUMNS_2018: [&str; 11] =
    ["name", "code", "country", "lat", "lon", "elev", "style", "rwdir", "rwlen", "freq", "desc"];
const COLUMNS_2022: [&str; 14] = [
    "name", "code", "country", "lat", "lon", "elev", "style", "rwdir", "rwlen", "rwwidth", "freq", "desc", "userdata",
    "pics",
];
/// In alphabetical order, as they are listed to the user.
const REQUIRED_COLUMNS: [&str; 5] = ["elev", "lat", "lon", "name", "style"];

static ANGLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([0-9]{1,3})([0-9]{2}\.[0-9]+)([NSEW])$").unwrap());
static ELEVATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(-?[0-9]+(?:\.[0-9]+)?)\s*(m|ft)?$").unwrap());

/// Landable CUP waypoint styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteKind {
    GrassAirfield = 2,
    Outlanding = 3,
    GlidingAirfield = 4,
    PavedAirfield = 5,
}

impl SiteKind {
    pub const ALL: [Self; 4] = [Self::GrassAirfield, Self::Outlanding, Self::GlidingAirfield, Self::PavedAirfield];

    pub fn from_style(style: i64) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as i64 == style)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LandingSite {
    pub name: String,
    pub code: String,
    pub lat: f64,
    pub lon: f64,
    /// None means unknown: such a site must not get circles.
    pub elevation_m: Option<f64>,
    pub kind: SiteKind,
    pub description: String,
    pub source: String,
}

/// What makes two lines of site files the same site.
#[derive(PartialEq, Eq, Hash)]
struct Identity<'a> {
    texts: [&'a str; 4],
    numbers: [Option<u64>; 3],
    kind: SiteKind,
}

impl LandingSite {
    fn identity(&self) -> Identity<'_> {
        Identity {
            texts: [&self.name, &self.code, &self.description, &self.source],
            numbers: [Some(self.lat.to_bits()), Some(self.lon.to_bits()), self.elevation_m.map(f64::to_bits)],
            kind: self.kind,
        }
    }
}

/// Leave out the sites that are written twice in the same way.
pub fn without_repeats(sites: &[LandingSite]) -> Vec<&LandingSite> {
    let mut seen = HashSet::new();
    sites.iter().filter(|site| seen.insert(site.identity())).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkippedLine {
    pub line_number: usize,
    pub text: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default)]
pub struct SiteFile {
    pub sites: Vec<LandingSite>,
    pub skipped: Vec<SkippedLine>,
    /// Valid points that are not places to land, such as castles or passes.
    pub not_landable: usize,
}

/// The same place described by two files, by its position in each list.
#[derive(Clone, Debug, PartialEq)]
pub struct Duplicate {
    pub first: usize,
    pub second: usize,
    pub distance_m: f64,
}

/// Read the landing sites of a .cup or .cupx file.
pub fn read_sites(path: &Path) -> Result<SiteFile, Error> {
    let is_cupx = path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("cupx"));
    let data = if is_cupx { points_from_cupx(path)? } else { std::fs::read(path).map_err(Error::on(path))? };
    parse_cup(&decode(&data), &file_name(path))
}

pub fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

pub fn parse_cup(text: &str, source: &str) -> Result<SiteFile, Error> {
    let mut result = SiteFile::default();
    let mut columns: Option<Vec<String>> = None;

    // One record per line, as the format states. Reading line by line keeps a
    // stray quote from silently swallowing the sites that follow it.
    for (number, line) in lines(text).enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if line.trim().to_lowercase().starts_with("-----related tasks") {
            break;
        }
        let row = split_row(line);
        let known = if let Some(known) = &columns {
            known
        } else {
            let header: Vec<String> = row.iter().map(|value| value.to_lowercase()).collect();
            let has = |name: &str| header.iter().any(|column| column == name);
            if has("lat") && has("lon") {
                let missing: Vec<&str> = REQUIRED_COLUMNS.into_iter().filter(|name| !has(name)).collect();
                if !missing.is_empty() {
                    return Err(Error::new(
                        "{file}: missing columns {columns}",
                        vec![("file", source.into()), ("columns", missing.join(", ").into())],
                    ));
                }
                columns = Some(header);
                continue;
            }
            let usual: &[&str] = if row.len() <= COLUMNS_2018.len() { &COLUMNS_2018 } else { &COLUMNS_2022 };
            columns.insert(usual.iter().map(|name| (*name).to_owned()).collect())
        };
        let value = |name: &str| {
            known.iter().zip(&row).rev().find(|(column, _)| *column == name).map_or("", |(_, value)| value.as_str())
        };
        match parse_row(value, source) {
            Ok(Some(site)) => result.sites.push(site),
            Ok(None) => result.not_landable += 1,
            Err(reason) => {
                result.skipped.push(SkippedLine { line_number: number + 1, text: line.to_owned(), reason });
            }
        }
    }
    Ok(result)
}

/// Split at every kind of line end that a text file can have.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let ends = |c: char| {
            matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}'..='\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}')
        };
        let Some((end, found)) = rest.char_indices().find(|(_, c)| ends(*c)) else {
            return Some(std::mem::take(&mut rest));
        };
        let line = &rest[..end];
        let after = &rest[end + found.len_utf8()..];
        rest = if found == '\r' { after.strip_prefix('\n').unwrap_or(after) } else { after };
        Some(line)
    })
}

/// The values of a line, which may be quoted. A quote inside a value that does not start with one is kept.
fn split_row(line: &str) -> Vec<String> {
    let mut row = Vec::new();
    let mut value = String::new();
    let mut quoted = false;
    let mut at_start = true;
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            '"' if quoted && letters.peek() == Some(&'"') => {
                letters.next();
                value.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if at_start => quoted = true,
            ',' if !quoted => {
                row.push(std::mem::take(&mut value).trim().to_owned());
                at_start = true;
                continue;
            }
            _ => value.push(letter),
        }
        at_start = false;
    }
    row.push(value.trim().to_owned());
    row
}

/// The site of a row, or None when it is not a place to land.
fn parse_row<'a>(value: impl Fn(&str) -> &'a str, source: &str) -> Result<Option<LandingSite>, String> {
    let lat = parse_angle(value("lat"), "NS", 90.0).ok_or_else(|| invalid("latitude", value("lat")))?;
    let lon = parse_angle(value("lon"), "EW", 180.0).ok_or_else(|| invalid("longitude", value("lon")))?;
    let Some(kind) = value("style").parse().ok().and_then(SiteKind::from_style) else {
        return Ok(None);
    };
    if value("name").is_empty() {
        return Err("no name".to_owned());
    }
    Ok(Some(LandingSite {
        name: value("name").to_owned(),
        code: value("code").to_owned(),
        lat,
        lon,
        elevation_m: parse_elevation(value("elev")),
        kind,
        description: value("desc").to_owned(),
        source: source.to_owned(),
    }))
}

fn invalid(label: &str, text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    format!("invalid {label} {quote}{text}{quote}")
}

fn parse_angle(text: &str, letters: &str, limit: f64) -> Option<f64> {
    let text = text.to_uppercase();
    let found = ANGLE.captures(&text)?;
    let (degrees, minutes): (f64, f64) = (found[1].parse().ok()?, found[2].parse().ok()?);
    let value = degrees + minutes / MINUTES_PER_DEGREE;
    if !letters.contains(&found[3]) || minutes >= MINUTES_PER_DEGREE || value > limit {
        return None;
    }
    Some(if matches!(&found[3], "S" | "W") { -value } else { value })
}

fn parse_elevation(text: &str) -> Option<f64> {
    let found = ELEVATION.captures(text)?;
    let value: f64 = found[1].parse().ok()?;
    // Files write 0 when the elevation was never filled in, including for
    // fields far inland. Trusting it would print altitudes that are too low.
    if value == 0.0 {
        return None;
    }
    let in_feet = found.get(2).is_some_and(|unit| unit.as_str().eq_ignore_ascii_case("ft"));
    Some(if in_feet { value * METRES_PER_FOOT } else { value })
}

/// Pair each site with its closest match in the other list, at most once. The closest pairs are made first.
pub fn find_duplicates(first: &[LandingSite], second: &[LandingSite]) -> Vec<Duplicate> {
    let mut candidates = Vec::new();
    for (i, a) in first.iter().enumerate() {
        for (j, b) in second.iter().enumerate() {
            // A degree of latitude is over 100 km: skip the slow calculation.
            if (a.lat - b.lat).abs() * 100_000.0 > SAME_PLACE_M {
                continue;
            }
            let (_, distance_m) = geo::between((a.lon, a.lat), (b.lon, b.lat));
            if distance_m <= SAME_PLACE_M {
                candidates.push(Duplicate { first: i, second: j, distance_m });
            }
        }
    }
    // The candidates are already in the order of both lists, and the sort keeps it for equal distances.
    candidates.sort_by(|a, b| a.distance_m.total_cmp(&b.distance_m));
    let (mut used_first, mut used_second) = (HashSet::new(), HashSet::new());
    candidates.retain(|pair| {
        let free = !used_first.contains(&pair.first) && !used_second.contains(&pair.second);
        if free {
            used_first.insert(pair.first);
            used_second.insert(pair.second);
        }
        free
    });
    candidates
}

/// Add the sites of another file, merging those already known. Also returns a warning per differing elevation.
pub fn add_sites(known: &[LandingSite], new: &[LandingSite]) -> (Vec<LandingSite>, Vec<Message>) {
    let duplicates = find_duplicates(known, new);
    let mut warnings = Vec::new();
    let mut higher = HashMap::new();
    let mut already_known = HashSet::new();
    for pair in &duplicates {
        let (first, second) = (&known[pair.first], &new[pair.second]);
        if let (Some(one), Some(other)) = (first.elevation_m, second.elevation_m) {
            let difference = (one - other).abs();
            if difference >= ELEVATION_WARNING_M {
                warnings.push(Message::new(
                    "{site}: elevations differ by {difference:.0f} m, using the higher one",
                    vec![("site", first.name.as_str().into()), ("difference", difference.into())],
                ));
            }
        }
        // The higher elevation is the safer one, and any is better than none.
        let elevation_m = [first.elevation_m, second.elevation_m].into_iter().flatten().reduce(f64::max);
        higher.insert(first.identity(), elevation_m);
        already_known.insert(second.identity());
    }
    let merged = known.iter().map(|site| match higher.get(&site.identity()) {
        Some(elevation_m) => LandingSite { elevation_m: *elevation_m, ..site.clone() },
        None => site.clone(),
    });
    let added = new.iter().filter(|site| !already_known.contains(&site.identity())).cloned();
    (merged.chain(added).collect(), warnings)
}

fn points_from_cupx(path: &Path) -> Result<Vec<u8>, Error> {
    // A CUPX file is two ZIP archives in a row, pictures then points. A ZIP is
    // read from its end, so opening the file gives the points archive.
    let file = std::fs::File::open(path).map_err(Error::on(path))?;
    let broken = || Error::new("{file}: not a valid CUPX file", vec![("file", file_name(path).into())]);
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| broken())?;
    let name = archive
        .file_names()
        .filter_map(Result::ok)
        .find(|name| name.eq_ignore_ascii_case("points.cup"))
        .map(std::borrow::Cow::into_owned);
    let Some(name) = name else {
        return Err(Error::new("{file}: no POINTS.CUP inside", vec![("file", file_name(path).into())]));
    };
    let mut data = Vec::new();
    archive.by_name(&name).map_err(|_| broken())?.read_to_end(&mut data).map_err(|_| broken())?;
    Ok(data)
}

/// UTF-8, or else the Windows encoding of western Europe that older programs write.
pub fn decode(data: &[u8]) -> String {
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    match std::str::from_utf8(data) {
        Ok(text) => text.to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode_without_bom_handling(data).0.into_owned(),
    }
}
