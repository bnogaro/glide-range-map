//! Chart sheets that the software knows how to place on the map.

use std::path::Path;

use jiff::civil::Date;
use sha2::{Digest, Sha256};

use crate::geo::Projection;
use crate::messages::Error;
use crate::sites::file_name;

pub const METRES_PER_POINT: f64 = 0.0254 / 72.0;

/// A chart page and its position in a map projection, to exact scale.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartSheet {
    pub title: String,
    /// None for a chart that the user placed: only its title is known.
    pub valid_from: Option<Date>,
    pub credit: String,
    /// Page of the PDF, counted from 0, and its size in points.
    pub page: usize,
    pub width_pt: f64,
    pub height_pt: f64,
    pub scale: f64,
    pub projection: Projection,
    /// Projected coordinates of the top left corner of the page, in metres.
    pub east: f64,
    pub north: f64,
    /// Counterclockwise angle of the page, in radians. The charts we measured have north up.
    pub turn: f64,
}

impl ChartSheet {
    /// In projected metres, which web maps stretch.
    pub fn metres_per_point(&self) -> f64 {
        self.scale * METRES_PER_POINT
    }

    /// Projected position of a point of the page, given from its top left corner with y downwards.
    pub fn to_projected(&self, x: f64, y: f64) -> (f64, f64) {
        let (sin, cos) = self.turn.sin_cos();
        let zoom = self.metres_per_point();
        (self.east + zoom * (x * cos + y * sin), self.north + zoom * (x * sin - y * cos))
    }

    pub fn to_page(&self, east: f64, north: f64) -> (f64, f64) {
        let (sin, cos) = self.turn.sin_cos();
        let zoom = self.metres_per_point();
        let (right, up) = ((east - self.east) / zoom, (north - self.north) / zoom);
        (right * cos + up * sin, right * sin - up * cos)
    }

    pub fn holds(&self, east: f64, north: f64) -> bool {
        let (x, y) = self.to_page(east, north);
        (0.0..=self.width_pt).contains(&x) && (0.0..=self.height_pt).contains(&y)
    }

    /// The size on the chart, in its own directions, of a frame that has north up.
    fn turned(&self, (width, height): (f64, f64)) -> (f64, f64) {
        let (sin, cos) = (self.turn.sin().abs(), self.turn.cos().abs());
        (width * cos + height * sin, width * sin + height * cos)
    }

    /// The centre nearest to this one that keeps a frame on the chart, given half the size of the frame.
    pub fn nearest_centre(&self, (east, north): (f64, f64), half: (f64, f64)) -> (f64, f64) {
        let zoom = self.metres_per_point();
        let half = self.turned(half);
        let (x, y) = self.to_page(east, north);
        // In the middle when the frame takes all of the chart, or a hair more because of rounding.
        let keep = |at: f64, half: f64, length: f64| at.min(length - half).max(half.min(length / 2.0));
        self.to_projected(keep(x, half.0 / zoom, self.width_pt), keep(y, half.1 / zoom, self.height_pt))
    }

    /// The largest frame with north up that fits on the chart, and is not larger than this one.
    pub fn largest_frame(&self, (width, height): (f64, f64), projected_per_point: f64) -> (f64, f64) {
        let zoom = self.metres_per_point() / projected_per_point;
        let (across, down) = (self.width_pt * zoom, self.height_pt * zoom);
        let (needed_across, needed_down) = self.turned((width, height));
        let share = (across / needed_across).min(down / needed_down).min(1.0);
        // One side may still have room to grow.
        let (sin, cos) = (self.turn.sin().abs(), self.turn.cos().abs());
        let room = |left: f64, part: f64| if part > 1e-9 { left / part } else { f64::INFINITY };
        let other = height * share;
        let width = width.min(room(across - other * sin, cos)).min(room(down - other * cos, sin));
        let height = height.min(room(across - width * cos, sin)).min(room(down - width * sin, cos));
        (width, height)
    }

    pub fn shows(&self, lon: f64, lat: f64) -> bool {
        let (east, north) = self.projection.forward(lon, lat);
        self.holds(east, north)
    }
}

/// The hash of a public file, not a secret.
const TOULOUSE_2026_2: &str = "2f3a95f17c4a8ca51deb49e5c3fb6e1ce61b5f64e14a11e6610d85286efffa3e"; // pragma: allowlist secret

/// A sheet is recognised by the SHA-256 of its file, so a new edition is refused
/// until its position has been measured. Circles on a misplaced chart would look
/// right and be wrong.
///
/// Positions are measured on the printed graticule. Toulouse 2026-2: the 2 sets of
/// lines fit Lambert-93 within 0.02 point (2 m on the ground).
pub(crate) fn known_sheets() -> [(&'static str, ChartSheet); 1] {
    let toulouse = ChartSheet {
        title: "Toulouse Région Occitanie, 2nde édition 2026".to_owned(),
        valid_from: Some(jiff::civil::date(2026, 11, 26)),
        credit: "Service de l'Information Aéronautique (SIA)".to_owned(),
        page: 2,
        width_pt: 2863.0,
        height_pt: 1871.0,
        scale: 250_000.0,
        projection: Projection::lambert_93(),
        east: 452_750.12,
        north: 6_379_263.27,
        turn: 0.0,
    };
    [(TOULOUSE_2026_2, toulouse)]
}

pub fn digest(data: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(data).iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

pub fn file_digest(path: &Path) -> Result<String, Error> {
    Ok(digest(&std::fs::read(path).map_err(Error::on(path))?))
}

/// Find which known sheet a PDF file is, by its digest.
pub fn identify_chart(path: &Path, digest: &str) -> Result<ChartSheet, Error> {
    let mut titles = Vec::new();
    for (known, sheet) in known_sheets() {
        if known == digest {
            return Ok(sheet);
        }
        titles.push(sheet.title);
    }
    Err(Error::UnknownChart(crate::messages::Message::new(
        "{file}: this chart or edition has not been positioned yet (known: {known})",
        vec![("file", file_name(path).into()), ("known", titles.join("; ").into())],
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printed_airfields_are_where_the_chart_shows_them() {
        let (_, sheet) = &known_sheets()[0];
        let printed = [
            (43.40638, 1.98917, 1874.9, 1387.8),
            (44.17472, 0.59055, 619.7, 392.3),
            (44.40750, 2.48333, 2337.2, 130.9),
            (43.76888, -0.03472, 33.3, 883.8),
            (43.09055, 1.69583, 1598.9, 1781.6),
            (43.17500, 2.73278, 2557.3, 1684.7),
            (43.58778, 1.49862, 1428.4, 1152.2),
        ];
        let half_a_millimetre = 0.5 * 72.0 / 25.4;
        for (lat, lon, x, y) in printed {
            let (east, north) = sheet.projection.forward(lon, lat);
            let (page_x, page_y) = sheet.to_page(east, north);
            assert!((page_x - x).abs() < half_a_millimetre && (page_y - y).abs() < half_a_millimetre, "{x} {y}");
        }
    }

    #[test]
    fn a_turned_page_goes_both_ways() {
        let sheet = ChartSheet { turn: 0.3, ..known_sheets()[0].1.clone() };
        let (east, north) = sheet.to_projected(120.0, 340.0);
        let (x, y) = sheet.to_page(east, north);
        assert!((x - 120.0).abs() < 1e-6 && (y - 340.0).abs() < 1e-6);
        // Turned counterclockwise, the right side of the page goes up.
        assert!(sheet.to_projected(100.0, 0.0).1 > sheet.north);
    }

    #[test]
    fn a_known_chart_is_found_by_its_content_whatever_its_name() {
        let (hash, sheet) = &known_sheets()[0];
        assert_eq!(identify_chart("renamed.pdf".as_ref(), hash).unwrap().title, sheet.title);
    }

    #[test]
    fn an_unknown_file_is_refused() {
        let error = identify_chart("other.pdf".as_ref(), &digest(b"other")).unwrap_err();
        assert!(matches!(error, Error::UnknownChart(_)));
        assert!(error.to_string().starts_with("other.pdf: this chart or edition has not been positioned yet"));
    }
}
