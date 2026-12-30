use jiff::civil::Date;

use super::labels::Lettering;
use crate::airspace::Airspace;
use crate::canvas::MM;
use crate::charts::{ChartSheet, METRES_PER_POINT};
use crate::geo::Projection;
use crate::messages::Error;
use crate::sites::LandingSite;
use crate::terrain::Ground;
use crate::texts::Language;

pub const PAGE_MARGIN: f64 = 8.0 * MM;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    A5,
    A4,
    A3,
}

impl Paper {
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "a5" => Some(Self::A5),
            "a4" => Some(Self::A4),
            "a3" => Some(Self::A3),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::A5 => "a5",
            Self::A4 => "a4",
            Self::A3 => "a3",
        }
    }

    /// Whether the explanations go on the back, because under the map they would take too much of its place.
    pub fn explains_on_back(self) -> bool {
        self == Self::A5
    }

    /// The short side and the long one, in points.
    fn sides(self) -> (f64, f64) {
        match self {
            Self::A5 => (148.0 * MM, 210.0 * MM),
            Self::A4 => (210.0 * MM, 297.0 * MM),
            Self::A3 => (297.0 * MM, 420.0 * MM),
        }
    }
}

/// Any point of the map, with a name only when it is known by one.
#[derive(Clone, Debug, PartialEq)]
pub struct Centre {
    pub lon: f64,
    pub lat: f64,
    pub name: String,
}

impl From<&LandingSite> for Centre {
    fn from(site: &LandingSite) -> Self {
        Self { lon: site.lon, lat: site.lat, name: site.name.clone() }
    }
}

#[derive(Clone, Debug)]
pub struct PageSettings {
    pub centre: Centre,
    pub created: Date,
    pub paper: Paper,
    pub landscape: bool,
    pub scale: f64,
    pub language: Language,
    /// Whether every site keeps its full circles, or only the ground where it needs the least altitude.
    pub overlap: bool,
    /// Without overlap, whether to write beside each name the altitude good for all of that site's ground.
    pub whole_area: bool,
    pub lettering: Lettering,
    /// Cuts the circles where the terrain blocks the glide.
    pub ground: Option<Ground>,
}

impl PageSettings {
    pub fn check(&self) -> Result<(), Error> {
        if self.scale > 0.0 && self.scale.is_finite() {
            return self.lettering.check();
        }
        Err(Error::plain("the scale must be above zero"))
    }

    /// In points.
    pub fn page_size(&self) -> (f64, f64) {
        let (short, long) = self.paper.sides();
        if self.landscape { (long, short) } else { (short, long) }
    }

    /// The map can be narrower than the page, and the legend is not.
    pub fn legend_width(&self) -> f64 {
        self.page_size().0 - 2.0 * PAGE_MARGIN
    }

    pub fn airspace(&self) -> Option<&Airspace> {
        self.ground.as_ref()?.airspace.as_ref()
    }

    pub fn writes_whole_area(&self) -> bool {
        // One altitude for a whole area could be inside blocked airspace in a part of it.
        self.whole_area && self.airspace().is_none()
    }
}

/// Where things go on the page. All page positions are in points from the bottom left.
#[derive(Clone, Debug)]
pub struct Layout {
    pub page_size: (f64, f64),
    pub left: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
    pub metres_per_point: f64,
    /// In projected metres.
    pub projected_per_point: f64,
    projection: Projection,
    centre: (f64, f64),
}

impl Layout {
    pub fn new(page: &PageSettings, sheet: &ChartSheet, legend_height: f64) -> Self {
        let page_size = page.page_size();
        let frame = (page_size.0 - 2.0 * PAGE_MARGIN, page_size.1 - legend_height - 2.0 * PAGE_MARGIN);
        let metres_per_point = page.scale * METRES_PER_POINT;
        let projection = sheet.projection.clone();
        let wanted = projection.forward(page.centre.lon, page.centre.lat);
        let (east, north) = sheet.nearest_centre(wanted, (0.0, 0.0));
        // A projection stretches distances, web maps by 1.4 in France: without this, the scale would be wrong.
        let projected_per_point = metres_per_point * projection.stretch(projection.inverse(east, north).1);
        // Nothing is drawn beside the chart: the map moves to stay on it, and is smaller when the chart is.
        let (width, height) = sheet.largest_frame(frame, projected_per_point);
        let half = (width / 2.0 * projected_per_point, height / 2.0 * projected_per_point);
        Self {
            page_size,
            left: PAGE_MARGIN,
            // The legend stays right under the map.
            bottom: page_size.1 - PAGE_MARGIN - height,
            width,
            height,
            metres_per_point,
            projected_per_point,
            centre: sheet.nearest_centre(wanted, half),
            projection,
        }
    }

    pub fn from_projected(&self, east: f64, north: f64) -> (f64, f64) {
        (
            self.left + self.width / 2.0 + (east - self.centre.0) / self.projected_per_point,
            self.bottom + self.height / 2.0 + (north - self.centre.1) / self.projected_per_point,
        )
    }

    pub fn from_geographic(&self, lon: f64, lat: f64) -> (f64, f64) {
        let (east, north) = self.projection.forward(lon, lat);
        self.from_projected(east, north)
    }

    pub fn to_projected(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.centre.0 + (x - self.left - self.width / 2.0) * self.projected_per_point,
            self.centre.1 + (y - self.bottom - self.height / 2.0) * self.projected_per_point,
        )
    }

    /// Longitude and latitude of a point of the page.
    pub fn to_geographic(&self, x: f64, y: f64) -> (f64, f64) {
        let (east, north) = self.to_projected(x, y);
        self.projection.inverse(east, north)
    }

    pub fn contains(&self, point: (f64, f64)) -> bool {
        self.contains_disc(point, 0.0)
    }

    pub fn contains_disc(&self, (x, y): (f64, f64), radius: f64) -> bool {
        self.left + radius <= x
            && x <= self.left + self.width - radius
            && self.bottom + radius <= y
            && y <= self.bottom + self.height - radius
    }

    /// Page points to kilometres.
    pub fn to_plane(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (x * self.metres_per_point / 1000.0, y * self.metres_per_point / 1000.0)
    }

    pub fn from_plane(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (x * 1000.0 / self.metres_per_point, y * 1000.0 / self.metres_per_point)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::charts::known_sheets;

    pub fn sheet() -> ChartSheet {
        known_sheets()[0].1.clone()
    }

    /// With a legend of a usual height.
    pub fn layout(page: &PageSettings, sheet: &ChartSheet) -> Layout {
        Layout::new(page, sheet, 30.0 * MM)
    }

    /// Around Montagne Noire airfield.
    pub fn page() -> PageSettings {
        PageSettings {
            centre: Centre { name: "Montagne Noire".to_owned(), lat: 43.40638, lon: 1.98917 },
            created: "2026-12-29".parse().unwrap(),
            paper: Paper::A3,
            landscape: true,
            scale: 250_000.0,
            language: Language::English,
            overlap: false,
            whole_area: false,
            lettering: Lettering::default(),
            ground: None,
        }
    }

    #[test]
    fn the_map_never_leaves_the_chart() {
        for turn in [0.0, 0.02, -0.3, 1.5, 3.1] {
            for (width_pt, height_pt) in [(2863.0, 1871.0), (900.0, 2000.0), (300.0, 200.0)] {
                let sheet = ChartSheet { width_pt, height_pt, turn, ..sheet() };
                for (x, y) in [(0.5, 0.5), (0.0, 0.0), (1.0, 0.4), (1.3, -0.2)] {
                    let (east, north) = sheet.to_projected(x * width_pt, y * height_pt);
                    let (lon, lat) = sheet.projection.inverse(east, north);
                    let layout =
                        layout(&PageSettings { centre: Centre { lon, lat, ..page().centre }, ..page() }, &sheet);
                    assert!(layout.width > 100.0 && layout.height > 100.0, "{turn} {width_pt}");
                    for (right, up) in [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (1.0, 1.0)] {
                        let corner = (layout.left + right * layout.width, layout.bottom + up * layout.height);
                        let (east, north) = layout.to_projected(corner.0, corner.1);
                        let (x, y) = sheet.to_page(east, north);
                        let holds = |side: f64, length: f64| (-1e-6..=length + 1e-6).contains(&side);
                        assert!(holds(x, width_pt) && holds(y, height_pt), "{turn} {width_pt}: {x} {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_map_well_inside_the_chart_keeps_its_centre_and_size() {
        let layout = layout(&page(), &sheet());
        assert!((layout.width - (420.0 - 16.0) * MM).abs() < 1e-6);
        let (lon, lat) = layout.to_geographic(layout.left + layout.width / 2.0, layout.bottom + layout.height / 2.0);
        assert!((lon - page().centre.lon).abs() < 1e-9 && (lat - page().centre.lat).abs() < 1e-9);
    }

    #[test]
    fn distances_on_paper_are_to_scale() {
        for (scale, millimetres) in [(125_000.0, 80.0), (250_000.0, 40.0), (500_000.0, 20.0)] {
            let layout = layout(&PageSettings { scale, ..page() }, &sheet());
            let (x, y) = layout.from_geographic(1.98917, 43.40638);
            for bearing in [0.0, 45.0, 90.0, 200.0] {
                let (lon, lat) = crate::geo::Ray::new(1.98917, 43.40638, bearing).at(10_000.0);
                let (to_x, to_y) = layout.from_geographic(lon, lat);
                assert!(((to_x - x).hypot(to_y - y) * 25.4 / 72.0 - millimetres).abs() < 0.1, "{scale} {bearing}");
            }
        }
    }
}
