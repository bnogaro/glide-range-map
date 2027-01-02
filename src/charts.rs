//! Chart sheets that the software knows how to place on the map.

use std::path::Path;
use std::sync::Arc;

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
    /// Page of the PDF, counted from 0.
    pub page: usize,
    /// Size in points of the part of the page that is a map: all of it, unless a legend stands beside.
    pub width_pt: f64,
    pub height_pt: f64,
    /// What the page has on the left of that part and under it, in points.
    pub beside: (f64, f64),
    /// What is printed over the map, such as its legend: left, top, right and bottom, in points from the top left
    /// corner of the map. Only for a page that is not turned.
    pub panels: Vec<[f64; 4]>,
    pub scale: f64,
    pub projection: Projection,
    /// Projected coordinates of the top left corner of the map, in metres.
    pub east: f64,
    pub north: f64,
    /// Counterclockwise angle of the page, in radians. The charts we measured have north up.
    pub turn: f64,
    /// The map on the back, which goes on from this one. In the same projection.
    pub back: Option<Arc<ChartSheet>>,
}

impl ChartSheet {
    /// The side on which these projected places are the farthest from the edges.
    pub fn side_for(&self, places: &[(f64, f64)]) -> &Self {
        let Some(back) = self.back.as_deref() else { return self };
        let room = |side: &Self| {
            places
                .iter()
                .map(|&(east, north)| {
                    let (x, y) = side.to_page(east, north);
                    x.min(y).min(side.width_pt - x).min(side.height_pt - y)
                })
                .fold(f64::INFINITY, f64::min)
        };
        if room(back) > room(self) { back } else { self }
    }

    /// The panels in projected metres: west, south, east and north.
    pub fn projected_panels(&self) -> Vec<[f64; 4]> {
        let corners = |&[left, top, right, bottom]: &[f64; 4]| {
            let ((west, north), (east, south)) = (self.to_projected(left, top), self.to_projected(right, bottom));
            [west, south, east, north]
        };
        self.panels.iter().map(corners).collect()
    }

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

    /// Whether this side shows a place.
    pub fn holds(&self, east: f64, north: f64) -> bool {
        let (x, y) = self.to_page(east, north);
        let is_under =
            |&[left, top, right, bottom]: &[f64; 4]| (left..=right).contains(&x) && (top..=bottom).contains(&y);
        (0.0..=self.width_pt).contains(&x) && (0.0..=self.height_pt).contains(&y) && !self.panels.iter().any(is_under)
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

    /// Whether the chart shows a place, on either side.
    pub fn shows(&self, lon: f64, lat: f64) -> bool {
        let (east, north) = self.projection.forward(lon, lat);
        self.has(east, north)
    }

    /// The same, in projected metres.
    pub fn has(&self, east: f64, north: f64) -> bool {
        self.holds(east, north) || self.back.as_ref().is_some_and(|back| back.holds(east, north))
    }
}

/// The second editions of 2026, by the SHA-256 of their files. Hashes of public files, not secrets.
const TOULOUSE: &str = "2f3a95f17c4a8ca51deb49e5c3fb6e1ce61b5f64e14a11e6610d85286efffa3e"; // pragma: allowlist secret
const LYON: &str = "3c9907dedeb9dd39ea1bf903c7b980b938be2325411d3f6ef46676442ddb3302"; // pragma: allowlist secret
const MARSEILLE: &str = "414072d9f5900ac1a83b270bd76f6f404020ccb6adddd4f206524c43fff7947f"; // pragma: allowlist secret
const NICE: &str = "7469e25e14818e332467f0e13c848048ed78af673a6edafcece6ccd723a528b8"; // pragma: allowlist secret
const PARIS: &str = "7e959624c978cc8e3cc113362895b7b903f604f32157d4690824e149cd7654da"; // pragma: allowlist secret
const STRASBOURG: &str = "9d64498cc19801248df89ac96d73c5229ef7bc1364ee2bed3a54761fc75cf93b"; // pragma: allowlist secret
const NORTH: &str = "dce3a4be7b0a8f3d0a4573505eec1defe007fb73415e1bace8a45a3a8db8677b"; // pragma: allowlist secret
const SOUTH: &str = "6500a4b6e2065fbc2bb5f5184e52a7769db126037ab0d2cc8e7c5ecc562722a3"; // pragma: allowlist secret

/// A sheet is recognised by the SHA-256 of its file, so a new edition is refused
/// until its position has been measured. Circles on a misplaced chart would look
/// right and be wrong.
///
/// Positions are measured on the printed graticule, whose lines every half degree all
/// fit Lambert-93 within 0.1 point: 9 m on the ground at 1:250 000, 35 m at 1:1 000 000.
/// The airfield symbols were then found within 0.5 point of their coordinates.
pub(crate) fn known_sheets() -> Vec<(&'static str, ChartSheet)> {
    let sheet = |name: &str, (width_pt, height_pt): (f64, f64), (east, north): (f64, f64)| ChartSheet {
        title: format!("{name}, 2nde édition 2026"),
        valid_from: Some(jiff::civil::date(2026, 11, 26)),
        credit: "Service de l'Information Aéronautique (SIA)".to_owned(),
        page: 2,
        width_pt,
        height_pt,
        beside: (0.0, 0.0),
        panels: Vec::new(),
        scale: 250_000.0,
        projection: Projection::lambert_93(),
        east,
        north,
        turn: 0.0,
        back: None,
    };
    let (wide, high) = ((2863.0, 1871.0), (1871.0, 2863.0));
    // Each side has a legend or the cover beside its map. The back shows the south.
    let paris = "Paris Région Parisienne";
    let south_of_paris = sheet(paris, (2440.0, 1644.09), (531_677.91, 6_909_354.59));
    let north_of_paris = ChartSheet {
        page: 1,
        beside: (430.0, 0.0),
        back: Some(Arc::new(south_of_paris)),
        // 430 points from the left of the page, which is at 531 007.41.
        ..sheet(paris, (2432.99, 1644.09), (568_930.74, 6_965_919.78))
    };
    let of_france = |name, size, corner, panels| ChartSheet { scale: 1_000_000.0, panels, ..sheet(name, size, corner) };
    vec![
        (TOULOUSE, sheet("Toulouse Région Occitanie", wide, (452_750.12, 6_379_263.27))),
        (LYON, sheet("Lyon Vallée du Rhône", high, (783_745.92, 6_625_251.56))),
        (MARSEILLE, sheet("Marseille Delta du Rhône", wide, (681_748.50, 6_379_271.47))),
        (NICE, sheet("Nice Côte d'Azur", wide, (827_748.44, 6_379_271.23))),
        (STRASBOURG, sheet("Strasbourg Alsace Lorraine", high, (920_603.82, 6_921_886.02))),
        (PARIS, north_of_paris),
        (
            NORTH,
            of_france(
                "France Nord",
                (2862.99, 1644.09),
                (90_060.11, 7_132_999.64),
                vec![[0.0, 0.0, 422.0, 668.0], [2105.0, 0.0, 2447.0, 217.0], [2447.0, 0.0, 2863.0, 469.0]],
            ),
        ),
        (
            SOUTH,
            // The legend and the inset of Corsica are on the right.
            of_france(
                "France Sud",
                (2447.0, 1644.09),
                (258_000.07, 6_688_998.90),
                vec![[2104.0, 0.0, 2447.0, 273.0], [2150.0, 273.0, 2447.0, 494.0], [2393.0, 1197.0, 2447.0, 1242.0]],
            ),
        ),
    ]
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

    /// Latitude, longitude, and the middle of the symbol in points from the top left corner of the map.
    type Symbol = (f64, f64, f64, f64);

    #[test]
    fn printed_airfields_are_where_the_chart_shows_them() {
        let printed: [(&str, &[Symbol]); 9] = [
            (
                TOULOUSE,
                &[
                    (43.40638, 1.98917, 1874.9, 1387.8),
                    (44.17472, 0.59055, 619.7, 392.3),
                    (44.40750, 2.48333, 2337.2, 130.9),
                    (43.76888, -0.03472, 33.3, 883.8),
                    (43.09055, 1.69583, 1598.9, 1781.6),
                    (43.17500, 2.73278, 2557.3, 1684.7),
                    (43.58778, 1.49862, 1428.4, 1152.2),
                ],
            ),
            (
                LYON,
                &[
                    (46.60333, 4.33278, 207.3, 146.3),
                    (44.45388, 6.03667, 1789.5, 2809.9),
                    (45.93083, 6.10638, 1779.2, 949.1),
                    (44.53945, 4.37167, 286.0, 2744.1),
                ],
            ),
            (
                MARSEILLE,
                &[
                    (44.28555, 3.46555, 628.2, 284.7),
                    (43.25222, 5.78612, 2773.8, 1542.9),
                    (44.45722, 5.72722, 2666.8, 27.2),
                    (43.19417, 3.05167, 254.6, 1661.1),
                ],
            ),
            (
                NICE,
                &[
                    (44.39778, 4.71695, 101.9, 127.7),
                    (43.54638, 6.95417, 2174.7, 1126.9),
                    (43.45, 5.21667, 586.4, 1310.2),
                    (44.45388, 6.03667, 1290.6, 20.8),
                ],
            ),
            (
                STRASBOURG,
                &[
                    (48.72362, 6.20638, 172.3, 794.2),
                    (47.20528, 6.08055, 142.3, 2709.7),
                    (48.79695, 7.81917, 1510.2, 633.3),
                    (47.73722, 7.42972, 1261.2, 1985.6),
                ],
            ),
            (
                PARIS,
                &[
                    (48.89750, 1.25083, 32.0, 1112.5),
                    (49.43362, 2.80472, 1325.3, 452.3),
                    (49.06667, 3.35555, 1780.7, 914.8),
                    (48.51472, 1.63862, 346.4, 1601.3),
                ],
            ),
            (
                "back",
                &[
                    (48.89750, 1.25083, 454.4, 471.1),
                    (48.15638, 2.19112, 1226.2, 1417.7),
                    (48.28945, 3.24888, 2117.8, 1253.1),
                    (48.75750, 3.27888, 2140.9, 663.4),
                ],
            ),
            (
                NORTH,
                &[
                    (48.46333, -5.06362, 41.9, 806.3),
                    (48.79695, 7.81917, 2731.6, 756.8),
                    (46.17555, 1.95305, 1499.8, 1611.4),
                    (50.8825, 1.73612, 1476.1, 127.3),
                ],
            ),
            (
                SOUTH,
                &[
                    (46.7175, -2.3925, 86.3, 143.8),
                    (46.675, 5.46917, 1788.3, 188.6),
                    (42.44722, 2.01083, 1021.9, 1527.3),
                ],
            ),
        ];
        let half_a_millimetre = 0.5 * 72.0 / 25.4;
        for (hash, symbols) in printed {
            let sheet = if hash == "back" { sheet_of(PARIS).back.as_deref().unwrap().clone() } else { sheet_of(hash) };
            for &(lat, lon, x, y) in symbols {
                let (east, north) = sheet.projection.forward(lon, lat);
                let (page_x, page_y) = sheet.to_page(east, north);
                assert!(
                    (page_x - x).abs() < half_a_millimetre && (page_y - y).abs() < half_a_millimetre,
                    "{} {lat} {lon}: {page_x} {page_y}",
                    sheet.title,
                );
                assert!(sheet.holds(east, north), "{} {lat} {lon}", sheet.title);
            }
        }
    }

    fn sheet_of(hash: &str) -> ChartSheet {
        known_sheets().into_iter().find(|(known, _)| *known == hash).unwrap().1
    }

    #[test]
    fn a_place_under_a_legend_is_not_on_the_chart() {
        // Brest is on the sheet of the north, its legend lies over the sea at the left.
        let north = sheet_of(NORTH);
        assert!(north.shows(-4.42, 48.45));
        assert!(!north.shows(-5.0, 50.5));
        // Corsica is only in an inset of the sheet of the south, which has a position of its own.
        let south = sheet_of(SOUTH);
        assert!(south.shows(7.2, 43.66));
        assert!(!south.shows(8.8, 41.92));
        // The frame of a panel in metres is the one in points.
        let (west, north) = south.to_projected(2104.0, 0.0);
        assert!((south.projected_panels()[0][0] - west).abs() < 1e-6);
        assert!((south.projected_panels()[0][3] - north).abs() < 1e-6);
    }

    #[test]
    fn the_side_with_the_most_room_around_the_maps_is_used() {
        let paris = sheet_of(PARIS);
        let page_of = |places: &[(f64, f64)]| {
            let places: Vec<_> = places.iter().map(|&(lon, lat)| paris.projection.forward(lon, lat)).collect();
            paris.side_for(&places).page
        };
        let (beauvais, fontainebleau, chartres) = ((2.11, 49.45), (2.70, 48.40), (1.52, 48.46));
        assert_eq!(page_of(&[beauvais]), 1);
        assert_eq!(page_of(&[fontainebleau]), 2);
        // All the maps of a file are of one side.
        assert_eq!(page_of(&[chartres, fontainebleau]), 2);
        for (lon, lat) in [beauvais, fontainebleau, chartres] {
            assert!(paris.shows(lon, lat));
        }
        // A chart with one side has no choice.
        assert_eq!(sheet_of(LYON).side_for(&[(0.0, 0.0)]).page, 2);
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
