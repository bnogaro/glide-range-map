//! Works out where a chart lies from points whose coordinates are known, such as its airfields.

use std::sync::LazyLock;

use regex::Regex;

use crate::charts::{ChartSheet, METRES_PER_POINT};
use crate::geo::{LAMBERT_93, Projection, WEB_MERCATOR};
use crate::messages::{Error, Message};

const MM_PER_POINT: f64 = 25.4 / 72.0;
/// With fewer points, one wrong click could not be told from the others.
pub const MIN_POINTS: usize = 4;
pub const TOLERANCE_MM: f64 = 1.0;
/// How precisely a printed symbol can be clicked, at best.
const CLICK_MM: f64 = 0.2;
/// Lambert-93 fits French aeronautical charts within 10 m, so another projection must be clearly better.
const CLEARLY_BETTER: f64 = 2.0;

/// A place with known coordinates, and where it was found on the page: points from the top left corner.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlPoint {
    pub name: String,
    pub lon: f64,
    pub lat: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    /// Name of the projection, as the position file has it.
    pub crs: String,
    projection: Projection,
    /// Turns and stretches the page into projected metres.
    stretch: Complex,
    /// Projected position of the top left corner of the page.
    corner: Complex,
    /// How far each point is from where the others put it. None when there are too few others to tell.
    pub errors_mm: Vec<Option<f64>>,
    /// Largest error to expect at a corner of the page.
    corner_error_mm: f64,
}

impl Placement {
    pub fn scale(&self) -> f64 {
        self.stretch.size() / METRES_PER_POINT
    }

    /// The scale as printed on the chart, without the stretch of the projection.
    pub fn printed_scale(&self, points: &[ControlPoint]) -> f64 {
        self.scale() / self.projection.stretch(middle(points).1)
    }

    pub fn sheet(&self, title: &str, (width_pt, height_pt): (f64, f64)) -> ChartSheet {
        ChartSheet {
            title: title.to_owned(),
            valid_from: None,
            credit: String::new(),
            page: 0,
            width_pt,
            height_pt,
            beside: (0.0, 0.0),
            panels: Vec::new(),
            scale: self.scale(),
            projection: self.projection.clone(),
            east: self.corner.0,
            north: self.corner.1,
            turn: self.stretch.1.atan2(self.stretch.0),
            back: None,
        }
    }

    /// Why this placement cannot be trusted yet, or None when it can.
    pub fn problem(&self) -> Option<Message> {
        if self.errors_mm.len() < MIN_POINTS {
            return Some(points_needed(self.errors_mm.len()));
        }
        if !self.errors_mm.iter().all(|error| error.is_some_and(|error| error <= TOLERANCE_MM)) {
            return Some(Message::new(
                "a point is more than {limit} mm from where the others put it: check them, or add more",
                vec![("limit", TOLERANCE_MM.into())],
            ));
        }
        (self.corner_error_mm > TOLERANCE_MM)
            .then(|| Message::plain("the points are too close together: add one near another corner of the chart"))
    }

    fn misfit(&self) -> f64 {
        self.errors_mm.iter().flatten().map(|error| error * error).sum::<f64>().sqrt()
    }
}

pub fn points_needed(known: usize) -> Message {
    Message::new("points still needed: {count}", vec![("count", MIN_POINTS.saturating_sub(known).into())])
}

/// The placement that fits the points best, or None when they are too few to tell anything.
pub fn place(points: &[ControlPoint], size: (f64, f64)) -> Option<Placement> {
    let differ = |of: fn(&ControlPoint) -> (f64, f64)| points.iter().any(|point| of(point) != of(&points[0]));
    if !differ(|point| (point.x, point.y)) || !differ(|point| (point.lon, point.lat)) {
        return None;
    }
    let (lon, lat) = middle(points);
    let usual = fit(points, LAMBERT_93, size)?;
    // Made for these points: it fits any chart that covers a small area, in France or elsewhere.
    let local = Projection::local_name(lon, lat);
    let others = [local.as_str(), WEB_MERCATOR].into_iter().filter_map(|crs| fit(points, crs, size));
    let best = others.min_by(|one, other| one.misfit().total_cmp(&other.misfit()));
    match best {
        Some(best) if points.len() >= MIN_POINTS && best.misfit() * CLEARLY_BETTER < usual.misfit() => Some(best),
        _ => Some(usual),
    }
}

/// Longitude and latitude in the middle of the points.
fn middle(points: &[ControlPoint]) -> (f64, f64) {
    let count = points.len() as f64;
    let mean = |of: fn(&ControlPoint) -> f64| points.iter().map(of).sum::<f64>() / count;
    (mean(|point| point.lon), mean(|point| point.lat))
}

/// Least squares. Charts keep angles, so the page can only be moved, turned and stretched evenly.
fn fit(points: &[ControlPoint], crs: &str, (width, height): (f64, f64)) -> Option<Placement> {
    let projection = Projection::parse(crs).ok()?;
    let on_page: Vec<Complex> = points.iter().map(|point| Complex(point.x, -point.y)).collect();
    let on_ground: Vec<Complex> = points
        .iter()
        .map(|point| {
            let (east, north) = projection.forward(point.lon, point.lat);
            Complex(east, north)
        })
        .collect();
    let count = points.len() as f64;
    let mean = |values: &[Complex]| {
        let sum = values.iter().fold(Complex(0.0, 0.0), |sum, value| sum.plus(*value));
        Complex(sum.0 / count, sum.1 / count)
    };
    let (page_middle, ground_middle) = (mean(&on_page), mean(&on_ground));
    let from_middle = |z: Complex| z.minus(page_middle).size().powi(2);
    let spread: f64 = on_page.iter().map(|z| from_middle(*z)).sum();
    let products = on_page.iter().zip(&on_ground).fold(Complex(0.0, 0.0), |sum, (z, w)| {
        let Complex(right, up) = z.minus(page_middle);
        sum.plus(Complex(right, -up).times(w.minus(ground_middle)))
    });
    let stretch = Complex(products.0 / spread, products.1 / spread);
    let corner = ground_middle.minus(stretch.times(page_middle));
    if !(stretch.size() > 0.0 && stretch.size().is_finite() && corner.size().is_finite()) {
        return None;
    }

    // Share of a point's own error that the fit hides: large for a point far from the others.
    let pull = |z: Complex| 1.0 / count + from_middle(z) / spread;
    let misses: Vec<f64> = on_page
        .iter()
        .zip(&on_ground)
        .map(|(z, w)| corner.plus(stretch.times(*z)).minus(*w).size() / stretch.size())
        .collect();
    // Two points always fit.
    let tells = points.len() > 2;
    let errors_mm = misses
        .iter()
        .zip(&on_page)
        .map(|(miss, z)| (tells && pull(*z) < 1.0 - 1e-9).then(|| miss * MM_PER_POINT / (1.0 - pull(*z))))
        .collect();
    let typical = if tells {
        (misses.iter().map(|miss| miss * miss).sum::<f64>() / (count - 2.0)).sqrt() * MM_PER_POINT
    } else {
        0.0
    };
    let page_corners = [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)];
    let reach = page_corners.map(|(x, y)| pull(Complex(x, -y))).into_iter().fold(0.0, f64::max).sqrt();
    let corner_error_mm = typical.max(CLICK_MM) * reach;
    Some(Placement { crs: crs.to_owned(), projection, stretch, corner, errors_mm, corner_error_mm })
}

/// A point of a plane, which can also turn and stretch another one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Complex(f64, f64);

impl Complex {
    fn plus(self, other: Self) -> Self {
        Self(self.0 + other.0, self.1 + other.1)
    }

    fn minus(self, other: Self) -> Self {
        Self(self.0 - other.0, self.1 - other.1)
    }

    fn times(self, other: Self) -> Self {
        Self(self.0 * other.0 - self.1 * other.1, self.0 * other.1 + self.1 * other.0)
    }

    fn size(self) -> f64 {
        self.0.hypot(self.1)
    }
}

static DEGREES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?xi)^\s*(?P<sign>[-+NSEWO])?\s*(?P<degrees>[0-9]+(?:[.,][0-9]+)?)
        (?:\s*[°\s]\s*(?P<minutes>[0-9]+(?:[.,][0-9]+)?)\s*['′’]?)?
        (?:\s*(?P<seconds>[0-9]+(?:[.,][0-9]+)?)\s*(?:"|″|'')?)?\s*°?\s*(?P<side>[NSEWO])?\s*$"#,
    )
    .unwrap()
});

/// Read 43.5, 43°30', 43 30 15 N or 2°15'O. West and south are negative, and O is the French west.
pub fn parse_degrees(text: &str, limit: f64) -> Result<f64, Error> {
    let read =
        || {
            let found = DEGREES.captures(text)?;
            let part =
                |name| found.name(name).map_or(Some(0.0), |part| part.as_str().replace(',', ".").parse::<f64>().ok());
            let (degrees, minutes, seconds) = (part("degrees")?, part("minutes")?, part("seconds")?);
            let value = degrees + minutes / 60.0 + seconds / 3600.0;
            let side =
                found.name("side").or(found.name("sign")).map_or(String::new(), |side| side.as_str().to_uppercase());
            // Minutes and seconds go up to 60, as on a clock.
            (minutes.max(seconds) < 60.0 && value <= limit)
                .then_some(if matches!(side.as_str(), "-" | "S" | "W" | "O") { -value } else { value })
        };
    read().ok_or_else(|| {
        Error::new("{text}: not a position, write for example 43°30' or 43.5", vec![("text", text.into())])
    })
}
