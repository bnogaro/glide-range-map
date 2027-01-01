//! Reads airspace in the `OpenAir` format, and finds where a glide enters a part of it that is not allowed.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use rayon::prelude::*;
use regex::Regex;

use crate::geo;
use crate::messages::Error;
use crate::sites::{METRES_PER_FOOT, decode, file_name, lines};

const METRES_PER_NAUTICAL_MILE: f64 = 1852.0;
const ARC_STEP_DEGREES: f64 = 2.0;
/// An outline is at least a triangle.
const FEWEST_POINTS: usize = 3;

const CONTROLLED: [&str; 4] = ["A", "B", "C", "D"];
pub const CLASSES: [&str; 7] = ["A", "B", "C", "D", "E", "F", "G"];
/// What decides for these is their type: a restricted area stays one, whatever class it is given.
const TYPES: [&str; 7] = ["RMZ", "TMZ", "ASRA", "GSEC", "Q", "R", "P"];
pub const GLIDER_SECTOR: &str = "GSEC";
const OTHER: &str = "OTHER";
pub const GROUPS: [&str; 15] =
    ["A", "B", "C", "D", "E", "F", "G", "RMZ", "TMZ", "ASRA", "GSEC", "Q", "R", "P", "OTHER"];
/// Types that say nothing more than their class.
const PLAIN_TYPES: [&str; 6] = ["", "NONE", "CTR", "TMA", "CTA", "AWY"];
/// Only who gives information there, often over a whole country: whatever is closed inside has its own zone.
const INFORMATION: [&str; 3] = ["FIR", "UIR", "FIS"];
/// No clearance and no transponder needed.
pub const ALLOWED: [&str; 3] = ["E", "G", "RMZ"];

const STANDARD_QNH: f64 = 1013.25;
const LOWEST_QNH: f64 = 940.0;
const HIGHEST_QNH: f64 = 1060.0;

static COORDINATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)([0-9]+(?:[:.][0-9]+)*)\s*([NS])[\s,]*([0-9]+(?:[:.][0-9]+)*)\s*([EW])").unwrap()
});
static HEIGHT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^([0-9]+(?:\.[0-9]+)?)\s*(FT|M|F)?\s*(AMSL|MSL|AGL|ASFC|SFC|GND)?$").unwrap());
/// `openAIP` has no types in its files of version 1, where a danger area or a traffic zone is only "class G".
static FIRST_OPENAIP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:\*.*\s+)*\*\s*VERSION:\s*1\..*\s+\*\s*WRITTEN_BY:\s*OpenAIP").unwrap());
static LEVEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^FL\s*([0-9]+)$").unwrap());

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Base {
    Sea,
    Ground,
    Pressure,
}

/// The bottom or top of a zone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub metres: f64,
    pub base: Base,
}

impl Limit {
    /// The ground itself, wherever it is.
    pub const GROUND: Self = Self { metres: f64::NEG_INFINITY, base: Base::Sea };
    pub const UNLIMITED: Self = Self { metres: f64::INFINITY, base: Base::Sea };

    /// Metres above the sea, or above the ground, on an altimeter set to the QNH.
    fn at_pressure(self, qnh_hpa: f64) -> Height {
        match self.base {
            Base::Sea => Height { metres: self.metres, above_ground: false },
            Base::Ground => Height { metres: self.metres, above_ground: true },
            // Standard atmosphere: flight levels come down when the pressure is low.
            Base::Pressure => Height {
                metres: self.metres + 44_330.8 * ((qnh_hpa / STANDARD_QNH).powf(0.190_263) - 1.0),
                above_ground: false,
            },
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let upper = text.to_uppercase();
        if matches!(upper.as_str(), "GND" | "SFC" | "0") {
            return Some(Self::GROUND);
        }
        if upper.starts_with("UNL") {
            return Some(Self::UNLIMITED);
        }
        if let Some(level) = LEVEL.captures(text) {
            let hundreds: f64 = level[1].parse().ok()?;
            return Some(Self { metres: hundreds * 100.0 * METRES_PER_FOOT, base: Base::Pressure });
        }
        let height = HEIGHT.captures(text)?;
        let part = |n| height.get(n).map_or(String::new(), |found| found.as_str().to_uppercase());
        let value: f64 = height[1].parse().ok()?;
        let above_ground = matches!(part(3).as_str(), "AGL" | "ASFC" | "SFC" | "GND");
        Some(Self {
            metres: if part(2) == "M" { value } else { value * METRES_PER_FOOT },
            base: if above_ground { Base::Ground } else { Base::Sea },
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct Height {
    metres: f64,
    above_ground: bool,
}

impl Height {
    fn altitude_m(self, ground_m: f64) -> f64 {
        if self.above_ground { ground_m + self.metres } else { self.metres }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    pub name: String,
    pub group: &'static str,
    pub floor: Limit,
    pub ceiling: Limit,
    /// Longitudes and latitudes.
    pub outline: Vec<(f64, f64)>,
}

/// A zone while its lines are read.
#[derive(Default)]
struct Draft {
    kind: String,
    kind_type: String,
    name: String,
    floor: Option<Limit>,
    ceiling: Option<Limit>,
    centre: Option<(f64, f64)>,
    counterclockwise: bool,
    outline: Vec<(f64, f64)>,
}

impl Draft {
    /// None when the line cannot be read.
    fn read(&mut self, command: &str, value: &str) -> Option<()> {
        match command {
            "AY" => self.kind_type = value.to_uppercase(),
            "AN" => value.clone_into(&mut self.name),
            "AL" => self.floor = Some(Limit::parse(value)?),
            "AH" => self.ceiling = Some(Limit::parse(value)?),
            "V" => self.set_variable(value)?,
            "DP" => self.outline.extend(coordinates(value, 1)?),
            "DC" | "DA" | "DB" => self.add_arc(command, value)?,
            // Anything else is a frequency, a colour or the like.
            _ => {}
        }
        Some(())
    }

    fn set_variable(&mut self, value: &str) -> Option<()> {
        let (name, setting) = value.split_once('=').unwrap_or((value, ""));
        match name.trim().to_uppercase().as_str() {
            "X" => self.centre = Some(coordinates(setting, 1)?[0]),
            "D" => self.counterclockwise = setting.trim() == "-",
            _ => {}
        }
        Some(())
    }

    fn add_arc(&mut self, command: &str, value: &str) -> Option<()> {
        let centre = self.centre?;
        let ((first, near), (last, far)) = if command == "DB" {
            let ends = coordinates(value, 2)?;
            (geo::between(centre, ends[0]), geo::between(centre, ends[1]))
        } else {
            let numbers: Vec<f64> = value.split(',').map(|number| number.trim().parse().ok()).collect::<Option<_>>()?;
            let radius = numbers[0] * METRES_PER_NAUTICAL_MILE;
            let (first, last) = match (command, &numbers[1..]) {
                ("DA", [first, last]) => (*first, *last),
                ("DC", _) => (0.0, 360.0),
                _ => return None,
            };
            ((first, radius), (last, radius))
        };
        let turn = match (command, self.counterclockwise) {
            ("DC", _) => 360.0,
            (_, false) => (last - first).rem_euclid(360.0),
            (_, true) => -(first - last).rem_euclid(360.0),
        };
        if ![first, near, turn, far].iter().all(|number| number.is_finite()) {
            return None;
        }
        let count = ((turn.abs() / ARC_STEP_DEGREES).ceil() as usize).max(1);
        for step in 0..=count {
            let share = step as f64 / count as f64;
            self.outline.push(geo::towards(centre.0, centre.1, first + turn * share, near + (far - near) * share));
        }
        Some(())
    }

    fn finish(self) -> Option<Zone> {
        if self.outline.len() < FEWEST_POINTS {
            return None;
        }
        Some(Zone {
            group: group(&self.kind, &self.kind_type),
            name: if self.name.is_empty() { "?".to_owned() } else { self.name },
            floor: self.floor?,
            ceiling: self.ceiling?,
            outline: self.outline,
        })
    }
}

fn group(kind: &str, kind_type: &str) -> &'static str {
    let named = |names: &[&'static str], text: &str| names.iter().copied().find(|name| *name == text);
    // A clearance is needed there, whatever the type adds to it.
    if let (Some(class), "RMZ" | "TMZ") = (named(&CONTROLLED, kind), kind_type) {
        return class;
    }
    if let Some(found) = named(&TYPES, kind_type) {
        return found;
    }
    if INFORMATION.contains(&kind_type) {
        return if kind == "UNC" { "G" } else { named(&CLASSES, kind).unwrap_or(OTHER) };
    }
    // Older files have no type, and write it in place of the class.
    match kind {
        "CTR" => return "D",
        "W" => return GLIDER_SECTOR,
        _ => {}
    }
    if let Some(found) = named(&TYPES, kind) {
        return found;
    }
    // An unknown type may forbid what its class allows.
    named(&CLASSES, kind).filter(|_| PLAIN_TYPES.contains(&kind_type)).unwrap_or(OTHER)
}

fn coordinates(text: &str, count: usize) -> Option<Vec<(f64, f64)>> {
    // A number left over is a part of a position that was not understood, such as the 48 of "48 30 N 002 00 E".
    if COORDINATE.replace_all(text, "").contains(|letter: char| letter.is_ascii_digit()) {
        return None;
    }
    let found: Vec<(f64, f64)> = COORDINATE
        .captures_iter(text)
        .map(|parts| {
            let signed = |text: &str, side: &str, negative: &str| {
                degrees(text).map(|value| if side.eq_ignore_ascii_case(negative) { -value } else { value })
            };
            Some((signed(&parts[3], &parts[4], "W")?, signed(&parts[1], &parts[2], "S")?))
        })
        .map(|point| point.filter(|(lon, lat)| lon.abs() <= 180.0 && lat.abs() <= 90.0))
        .collect::<Option<_>>()?;
    (found.len() == count).then_some(found)
}

fn degrees(text: &str) -> Option<f64> {
    let mut divider = 1.0;
    let mut sum = 0.0;
    for (place, part) in text.split(':').enumerate() {
        let value: f64 = part.parse().ok()?;
        // 60 is how some files round 59.99.
        if place > 0 && value > 60.0 {
            return None;
        }
        sum += value / divider;
        divider *= 60.0;
    }
    Some(sum)
}

/// Read every zone. One that cannot be read is an error: a map without it would look just as right.
pub fn read_airspace(path: &Path) -> Result<Vec<Zone>, Error> {
    let name = file_name(path);
    let text = decode(&std::fs::read(path).map_err(Error::on(path))?);
    let unreadable = |number: usize| {
        let values = vec![("file", name.as_str().into()), ("number", number.into())];
        Error::new("{file}: the zone before line {number} cannot be read", values)
    };
    if FIRST_OPENAIP.is_match(&text) {
        let values = vec![("file", name.as_str().into())];
        let reason = "{file}: this version of openAIP's file hides what some zones are, take the one in _asp_v2.txt";
        return Err(Error::new(reason, values));
    }
    let mut zones = Vec::new();
    let mut draft: Option<Draft> = None;
    let mut number = 0;
    for line in lines(&text) {
        number += 1;
        let line = line.trim().replace('\t', " ");
        let (command, value) = line.split_once(' ').unwrap_or((&line, ""));
        let command = command.to_uppercase();
        if command == "AC" {
            if let Some(draft) = draft {
                zones.push(draft.finish().ok_or_else(|| unreadable(number))?);
            }
            draft = Some(Draft { kind: value.trim().to_uppercase(), ..Draft::default() });
        } else if let Some(draft) = &mut draft
            && !command.is_empty()
            && !command.starts_with('*')
        {
            // A name may hold a star. Anywhere else, it starts a comment.
            let value = if command == "AN" { value } else { value.split('*').next().unwrap_or("") };
            draft.read(&command, value.trim()).ok_or_else(|| unreadable(number))?;
        }
    }
    if let Some(draft) = draft {
        zones.push(draft.finish().ok_or_else(|| unreadable(number))?);
    }
    if zones.is_empty() {
        let values = vec![("file", name.as_str().into())];
        return Err(Error::new("{file}: no airspace found, choose a file in the OpenAir format", values));
    }
    Ok(zones)
}

/// Cells of a terrain file, which zones are drawn on too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// Centre of the north-west cell, and size of the cells, in degrees.
    pub west: f64,
    pub north: f64,
    pub step_lon: f64,
    pub step_lat: f64,
    pub rows: usize,
    pub columns: usize,
}

impl Grid {
    /// The number of the cell at a point. Outside, the nearest one: no terrain is known there anyway.
    fn cell(&self, lon: f64, lat: f64) -> usize {
        let last = |count: usize| count as f64 - 1.0;
        let column = ((lon - self.west) / self.step_lon).round_ties_even().clamp(0.0, last(self.columns));
        let row = ((self.north - lat) / self.step_lat).round_ties_even().clamp(0.0, last(self.rows));
        row as usize * self.columns + column as usize
    }

    fn points(&self, outline: &[(f64, f64)]) -> Vec<(f64, f64)> {
        outline
            .iter()
            .map(|(lon, lat)| ((lon - self.west) / self.step_lon, (self.north - lat) / self.step_lat))
            .collect()
    }

    fn is_near(&self, outline: &[(f64, f64)]) -> bool {
        let points = self.points(outline);
        points.iter().any(|(x, _)| *x >= -1.0)
            && points.iter().any(|(_, y)| *y >= -1.0)
            && points.iter().any(|(x, _)| *x <= self.columns as f64)
            && points.iter().any(|(_, y)| *y <= self.rows as f64)
    }

    /// The cells inside an outline, widened by about one cell or not.
    fn draw(&self, outline: &[(f64, f64)], widened: bool) -> Cells {
        let points: Vec<Corner> =
            self.points(outline).into_iter().map(|(x, y)| (x.trunc() as i64, y.trunc() as i64)).collect();
        let mut cells = Cells::around(self, &points);
        cells.fill(&points);
        if widened {
            for (n, start) in points.iter().enumerate() {
                cells.wide_line(*start, points[(n + 1) % points.len()]);
            }
        }
        cells
    }

    /// A cell and its eight neighbours.
    fn around(&self, cell: usize) -> impl Iterator<Item = usize> {
        let (columns, last) = (self.columns as i64, (self.rows * self.columns) as i64 - 1);
        (-1..=1).flat_map(move |down| {
            (-1..=1).map(move |right| (cell as i64 + down * columns + right).clamp(0, last) as usize)
        })
    }
}

type Corner = (i64, i64);

/// The cells of a zone, kept only for the part of the grid around it.
#[derive(Clone, Debug)]
struct Cells {
    grid_rows: i64,
    grid_columns: i64,
    left: i64,
    top: i64,
    width: i64,
    height: i64,
    inside: Vec<bool>,
}

/// A side of a polygon, in whole cells.
struct Edge {
    x_min: i64,
    x_max: i64,
    y_min: i64,
    y_max: i64,
    x0: f32,
    y0: i64,
    slope: f32,
}

impl Edge {
    fn new((x0, y0): Corner, (x1, y1): Corner) -> Self {
        let slope = if y0 == y1 { 0.0 } else { (x1 - x0) as f32 / (y1 - y0) as f32 };
        let (x_min, x_max, y_min, y_max) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
        Self { x_min, x_max, y_min, y_max, x0: x0 as f32, y0, slope }
    }

    fn x_at(&self, y: i64) -> f32 {
        (y - self.y0) as f32 * self.slope + self.x0
    }

    fn spans(&self, y: i64) -> bool {
        (self.y_min..=self.y_max).contains(&y)
    }

    fn ends_at(&self, y: i64) -> bool {
        (y == self.y_min || y == self.y_max) && self.slope != 0.0
    }
}

// Halves go outwards at the start of a row and inwards at its end, in the precision that Pillow uses.
fn crossing_start(x: f32) -> i64 {
    (if x >= 0.0 { f64::from(x + 0.5).floor() } else { -(f64::from(x.abs()) + 0.5).floor() }) as i64
}

fn crossing_end(x: f32) -> i64 {
    (if x >= 0.0 { f64::from(x - 0.5).ceil() } else { -(f64::from(x.abs()) - 0.5).ceil() }) as i64
}

fn round_half_down(value: f64) -> i64 {
    (if value >= 0.0 { (value - 0.5).ceil() } else { -(value.abs() - 0.5).ceil() }) as i64
}

/// Drawn by the rules of Pillow's `ImageDraw`, so that both versions of this program cut a circle at the same place.
impl Cells {
    /// Empty, with room for a line of three cells around these corners.
    fn around(grid: &Grid, corners: &[Corner]) -> Self {
        const ROOM: i64 = 3;
        let (rows, columns) = (grid.rows as i64, grid.columns as i64);
        let bounds = |values: &mut dyn Iterator<Item = i64>, count: i64| {
            let (low, high) = values.fold((i64::MAX, i64::MIN), |(low, high), v| (low.min(v), high.max(v)));
            let start = low.saturating_sub(ROOM).clamp(0, count);
            (start, high.saturating_add(ROOM + 1).clamp(start, count) - start)
        };
        let (left, width) = bounds(&mut corners.iter().map(|corner| corner.0), columns);
        let (top, height) = bounds(&mut corners.iter().map(|corner| corner.1), rows);
        let inside = vec![false; (width * height) as usize];
        Self { grid_rows: rows, grid_columns: columns, left, top, width, height, inside }
    }

    fn has(&self, cell: usize) -> bool {
        let cell = cell as i64;
        let (row, column) = (cell / self.grid_columns - self.top, cell % self.grid_columns - self.left);
        (0..self.height).contains(&row)
            && (0..self.width).contains(&column)
            && self.inside[(row * self.width + column) as usize]
    }

    /// Do something with each cell, by its number in the grid.
    fn each(&self, mut with: impl FnMut(usize)) {
        for (row, inside) in self.inside.chunks_exact((self.width as usize).max(1)).enumerate() {
            let start = ((self.top + row as i64) * self.grid_columns + self.left) as usize;
            inside.iter().enumerate().filter(|(_, inside)| **inside).for_each(|(column, _)| with(start + column));
        }
    }

    fn fill_row(&mut self, y: i64, from: i64, to: i64) {
        let row = y - self.top;
        let (from, to) = ((from - self.left).max(0), (to - self.left).min(self.width - 1));
        if (0..self.height).contains(&row) && from <= to {
            let start = row * self.width;
            self.inside[(start + from) as usize..=(start + to) as usize].fill(true);
        }
    }

    fn fill(&mut self, corners: &[Corner]) {
        let mut edges: Vec<Edge> = Vec::with_capacity(corners.len());
        for (n, pair) in corners.windows(2).enumerate() {
            let (start, end) = (pair[0], pair[1]);
            // A flat side right after another one that goes on in the same direction makes it longer.
            if start.1 == end.1 && n > 0 && start.1 == corners[n - 1].1 {
                let before = corners[n - 1].0;
                if let Some(last) = edges.last_mut() {
                    if end.0 > start.0 && start.0 > before {
                        last.x_max = end.0;
                        continue;
                    } else if end.0 < start.0 && start.0 < before {
                        last.x_min = end.0;
                        continue;
                    }
                }
            }
            edges.push(Edge::new(start, end));
        }
        if let (Some(last), Some(first)) = (corners.last(), corners.first())
            && last != first
        {
            edges.push(Edge::new(*last, *first));
        }
        self.fill_between(&edges);
    }

    /// A line three cells wide.
    fn wide_line(&mut self, (x0, y0): Corner, (x1, y1): Corner) {
        let (dx, dy) = ((x1 - x0) as f64, (y1 - y0) as f64);
        if dx == 0.0 && dy == 0.0 {
            self.fill_row(y0, x0, x0);
            return;
        }
        let ratio = 1.0 / dx.hypot(dy);
        let (aside, along) = (round_half_down(ratio * dy), round_half_down(ratio * dx));
        let corners =
            [(x0 - aside, y0 + along), (x1 - aside, y1 + along), (x1 + aside, y1 - along), (x0 + aside, y0 - along)];
        let edges: Vec<Edge> = (0..4).map(|n| Edge::new(corners[n], corners[(n + 1) % 4])).collect();
        self.fill_between(&edges);
    }

    fn fill_between(&mut self, edges: &[Edge]) {
        let first = edges.iter().map(|edge| edge.y_min).min().unwrap_or(0).min(self.grid_rows - 1).max(0);
        let last = edges.iter().map(|edge| edge.y_max).max().unwrap_or(0).max(0).min(self.grid_rows);
        let mut slanted: Vec<&Edge> = Vec::with_capacity(edges.len());
        for edge in edges {
            if edge.y_min == edge.y_max {
                self.fill_row(edge.y_min, edge.x_min, edge.x_max);
            } else {
                slanted.push(edge);
            }
        }
        let mut crossings: Vec<f32> = Vec::new();
        for y in first..=last {
            crossings.clear();
            for (n, edge) in slanted.iter().enumerate() {
                if !edge.spans(y) {
                    continue;
                }
                let x = edge.x_at(y);
                if y == edge.y_max && y < last {
                    crossings.extend([x, x]);
                } else if edge.ends_at(y) {
                    crossings.push(joined(x, y, edge, &slanted[..n]));
                } else {
                    crossings.push(x);
                }
            }
            crossings.sort_by(f32::total_cmp);
            for &[start, end] in crossings.as_chunks().0 {
                self.fill_row(y, crossing_start(start), crossing_end(end));
            }
        }
    }
}

/// Where a side crosses the row of its end, moved so that a sharp corner stays joined to the next row.
fn joined(x: f32, y: i64, edge: &Edge, before: &[&Edge]) -> f32 {
    let next = if y == edge.y_max { y - 1 } else { y + 1 };
    for other in before {
        if !other.ends_at(y) || (x.round() - other.x_at(y).round()).abs() > 0.5 || !other.spans(next) {
            continue;
        }
        let (one, two) = (edge.x_at(next), other.x_at(next));
        if x > one + 1.0 && x > two + 1.0 {
            return one.max(two).round() + 1.0;
        } else if x < one - 1.0 && x < two - 1.0 {
            return one.min(two).round() - 1.0;
        }
        break;
    }
    x
}

/// The lowest and highest altitude of a glider at one distance from its site, on its way there.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    pub low_m: f64,
    pub high_m: f64,
}

/// Lowest and highest ground around a point.
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub low_m: f64,
    pub high_m: f64,
}

struct Blocking {
    zone: Zone,
    floor: Height,
    ceiling: Height,
    /// Widened, to be on the safe side.
    cells: Cells,
    /// Not widened, for controlled airspace when a glider sector may replace a part of it.
    drawn: Option<Cells>,
}

struct Sector {
    floor: Height,
    ceiling: Height,
    cells: Cells,
}

/// What can block a glide in the part of the world that a grid covers.
pub struct Barrier {
    grid: Grid,
    blocking: Vec<Blocking>,
    /// The numbers of the blocking zones in each square of `SQUARE` cells, in their order. A file for a country has
    /// hundreds of zones, and a place is in a few of them.
    squares: Vec<Vec<usize>>,
    /// Glider sectors that the pilot may use: they replace the controlled airspace around them. Not widened.
    opening: Vec<Sector>,
}

/// Side of a square, in cells.
const SQUARE: usize = 8;

impl Barrier {
    fn new(grid: Grid, blocking: Vec<Blocking>, opening: Vec<Sector>) -> Self {
        let mut barrier = Self { grid, blocking, squares: Vec::new(), opening };
        let mut squares = vec![Vec::new(); grid.rows.div_ceil(SQUARE) * grid.columns.div_ceil(SQUARE)];
        for (zone, Blocking { cells, .. }) in barrier.blocking.iter().enumerate() {
            cells.each(|cell| {
                let found: &mut Vec<usize> = &mut squares[barrier.square(cell)];
                if found.last() != Some(&zone) {
                    found.push(zone);
                }
            });
        }
        barrier.squares = squares;
        barrier
    }

    /// The number of the square that a cell is in.
    fn square(&self, cell: usize) -> usize {
        let (row, column) = (cell / self.grid.columns, cell % self.grid.columns);
        row / SQUARE * self.grid.columns.div_ceil(SQUARE) + column / SQUARE
    }

    pub fn cell(&self, lon: f64, lat: f64) -> usize {
        self.grid.cell(lon, lat)
    }

    /// The cell nearest to a column and row with decimals.
    pub fn cell_at(&self, (column, row): (f64, f64)) -> usize {
        let last = |count: usize| count as f64 - 1.0;
        let (column, row) =
            (column.round().clamp(0.0, last(self.grid.columns)), row.round().clamp(0.0, last(self.grid.rows)));
        row as usize * self.grid.columns + column as usize
    }

    /// For each cell, an altitude under which no zone is met there, given the heights of the ground.
    pub fn lowest_floors(&self, heights_m: &[i16]) -> Vec<i16> {
        let mut floors = vec![i16::MAX; heights_m.len()];
        for Blocking { floor, cells, .. } in &self.blocking {
            cells.each(|cell| {
                let ground = if floor.above_ground {
                    self.grid.around(cell).map(|near| heights_m[near]).min().unwrap_or(0)
                } else {
                    0
                };
                floors[cell] = floors[cell].min(floor.altitude_m(ground.into()).floor() as i16);
            });
        }
        floors
    }

    /// The top of the highest zone that a glide over a cell is inside of. None when it is in none.
    pub fn top_met(&self, cell: usize, glide: Glide, ground: Surface) -> Option<f64> {
        self.squares[self.square(cell)]
            .iter()
            .filter(|&&zone| self.is_over(zone, cell) && self.blocks(zone, cell, glide, ground))
            .map(|&zone| self.blocking[zone].ceiling.altitude_m(ground.high_m))
            .max_by(f64::total_cmp)
    }

    /// The zones over any of these cells, by number, in the order of the file.
    pub fn zones_over(&self, cells: &[usize]) -> Vec<usize> {
        let columns = self.grid.columns;
        let bounds = |of: &dyn Fn(usize) -> usize| {
            cells.iter().fold((usize::MAX, 0), |(low, high), &cell| (low.min(of(cell)), high.max(of(cell))))
        };
        let ((top, bottom), (left, right)) = (bounds(&|cell| cell / columns), bounds(&|cell| cell % columns));
        let meets = |start: i64, size: i64, low: usize, high: usize| start <= high as i64 && start + size > low as i64;
        (0..self.blocking.len())
            .filter(|&n| {
                let zone = &self.blocking[n].cells;
                meets(zone.left, zone.width, left, right) && meets(zone.top, zone.height, top, bottom)
            })
            .collect()
    }

    pub fn is_over(&self, zone: usize, cell: usize) -> bool {
        self.blocking[zone].cells.has(cell)
    }

    pub fn name(&self, zone: usize) -> &str {
        &self.blocking[zone].zone.name
    }

    /// Whether a glide over a cell of a zone is inside that zone.
    pub fn blocks(&self, zone: usize, cell: usize, glide: Glide, ground: Surface) -> bool {
        let blocking = &self.blocking[zone];
        // Unsure of the ground between cells, so take whichever makes the zone larger.
        glide.high_m >= blocking.floor.altitude_m(ground.low_m)
            && glide.low_m <= blocking.ceiling.altitude_m(ground.high_m)
            && blocking.drawn.as_ref().is_none_or(|drawn| self.is_closed(drawn, cell, glide, ground))
    }

    /// Whether the zone goes on outside the sectors that are open at the altitude of the glide, here or right beside.
    ///
    /// Widening the zone first and then taking the sectors out would close a sector that reaches its edge.
    fn is_closed(&self, drawn: &Cells, cell: usize, glide: Glide, ground: Surface) -> bool {
        let fits = |sector: &&Sector| {
            glide.low_m >= sector.floor.altitude_m(ground.high_m)
                && glide.high_m <= sector.ceiling.altitude_m(ground.low_m)
        };
        let open: Vec<&Sector> = self.opening.iter().filter(fits).collect();
        self.grid.around(cell).any(|beside| drawn.has(beside) && !open.iter().any(|sector| sector.cells.has(beside)))
    }
}

/// The airspace file to take into account, and what is allowed in it.
#[derive(Clone, Debug)]
pub struct Airspace {
    pub path: PathBuf,
    pub allowed: Vec<String>,
    /// Names of zones allowed one by one.
    pub allowed_zones: Vec<String>,
    pub qnh_hpa: f64,
}

impl Airspace {
    pub fn name(&self) -> String {
        file_name(&self.path)
    }

    pub fn on(&self, grid: Grid) -> Result<Barrier, Error> {
        if !(LOWEST_QNH..=HIGHEST_QNH).contains(&self.qnh_hpa) {
            return Err(Error::new(
                "the pressure must be between {lowest} and {highest} hPa",
                vec![("lowest", LOWEST_QNH.into()), ("highest", HIGHEST_QNH.into())],
            ));
        }
        let is_allowed = |zone: &Zone| {
            self.allowed.iter().any(|group| group == zone.group) || self.allowed_zones.contains(&zone.name)
        };
        let near: Vec<Zone> =
            read_airspace(&self.path)?.into_iter().filter(|zone| grid.is_near(&zone.outline)).collect();
        let (allowed, blocked): (Vec<Zone>, Vec<Zone>) = near.into_iter().partition(is_allowed);
        let opening: Vec<Sector> = allowed
            .into_par_iter()
            .filter(|zone| zone.group == GLIDER_SECTOR)
            .map(|zone| Sector {
                floor: zone.floor.at_pressure(self.qnh_hpa),
                ceiling: zone.ceiling.at_pressure(self.qnh_hpa),
                cells: grid.draw(&zone.outline, false),
            })
            .collect();
        let has_sectors = !opening.is_empty();
        let blocking = blocked
            .into_par_iter()
            .map(|zone| Blocking {
                floor: zone.floor.at_pressure(self.qnh_hpa),
                ceiling: zone.ceiling.at_pressure(self.qnh_hpa),
                cells: grid.draw(&zone.outline, true),
                drawn: (has_sectors && CONTROLLED.contains(&zone.group)).then(|| grid.draw(&zone.outline, false)),
                zone,
            })
            .collect();
        Ok(Barrier::new(grid, blocking, opening))
    }
}
