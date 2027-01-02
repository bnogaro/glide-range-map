use jiff::civil::Date;

use super::labels::{Lettering, MARK_RADIUS};
use crate::airspace::Airspace;
use crate::canvas::MM;
use crate::charts::{ChartSheet, METRES_PER_POINT};
use crate::geo::Projection;
use crate::messages::Error;
use crate::sites::LandingSite;
use crate::terrain::Ground;
use crate::texts::Language;

const PAGE_MARGIN: f64 = 8.0 * MM;
/// Of A6 pages, which have no room to lose. Most printers can do it.
const SMALL_MARGIN: f64 = 5.0 * MM;
/// Between two facing pages, on each side of the fold. Most printers leave more than 4 mm of the paper white, and what
/// is lost there would be missing from the map.
pub const INNER_MARGIN: f64 = 5.0 * MM;

/// What a print shop cuts off on each side of a page. The chart goes on there, because no cut is exact.
pub const CUT: f64 = 5.0 * MM;
/// From the cut to anything that must be read. Print shops ask for it, and more beside the binding.
pub const SAFE: f64 = 5.0 * MM;
pub const BINDING: f64 = 10.0 * MM;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    /// Two A5 pages side by side, each with its own margin on the inside. Only for a booklet, which is turned to read
    /// a map that is not landscape.
    FacingA5,
    /// The same with A6 pages.
    FacingA6,
    /// Only for a booklet.
    A6,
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
            Self::FacingA5 => "facing-a5",
            Self::FacingA6 => "facing-a6",
            Self::A6 => "a6",
            Self::A5 => "a5",
            Self::A4 => "a4",
            Self::A3 => "a3",
        }
    }

    /// Whether the explanations go on the back, because under the map they would take too much of its place.
    pub fn explains_on_back(self) -> bool {
        !matches!(self, Self::A4 | Self::A3)
    }

    /// Whether it goes over two facing pages of a booklet.
    pub fn is_facing(self) -> bool {
        self != self.one_page()
    }

    /// One of its two pages, or itself.
    #[must_use]
    pub fn one_page(self) -> Self {
        match self {
            Self::FacingA5 => Self::A5,
            Self::FacingA6 => Self::A6,
            other => other,
        }
    }

    /// Two facing pages like this one.
    #[must_use]
    pub fn facing(self) -> Self {
        match self {
            Self::A5 => Self::FacingA5,
            Self::A6 => Self::FacingA6,
            other => other,
        }
    }

    /// White around a map, in points.
    pub fn margin(self) -> f64 {
        if self.one_page() == Self::A6 { SMALL_MARGIN } else { PAGE_MARGIN }
    }

    /// The short side and the long one, in points. Two facing pages lack the white between them.
    pub fn sides(self) -> (f64, f64) {
        self.sides_with(INNER_MARGIN)
    }

    /// With this white on each side of the fold.
    fn sides_with(self, white: f64) -> (f64, f64) {
        match self {
            Self::FacingA5 | Self::FacingA6 => {
                let (width, height) = self.one_page().sides();
                (height, 2.0 * (width - white))
            }
            Self::A6 => (105.0 * MM, 148.0 * MM),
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
#[expect(clippy::struct_excessive_bools, reason = "each of these is an option of the map")]
pub struct PageSettings {
    /// The point that the map is about. It is in the middle of the map, unless the map is moved.
    pub centre: Centre,
    /// How far the middle of the map is to the east and to the north of that point, in kilometres.
    pub moved_km: (f64, f64),
    pub created: Date,
    pub paper: Paper,
    pub landscape: bool,
    /// Whether the pages are for a print shop: the chart goes over their edges and over the fold, without a frame.
    pub to_the_edge: bool,
    pub scale: f64,
    pub language: Language,
    /// Whether every site keeps its full circles, or only the ground where it needs the least altitude.
    pub overlap: bool,
    /// Without overlap, whether to write beside each name the altitude good for all of that site's ground.
    pub whole_area: bool,
    /// Without overlap, whether to draw the lines where the circles of two sites stop.
    pub middle_lines: bool,
    /// Whether sites outside the map have the part of their circles that is on it.
    pub off_map: bool,
    pub lettering: Lettering,
    /// Cuts the circles where the terrain blocks the glide.
    pub ground: Option<Ground>,
}

impl PageSettings {
    pub fn check(&self) -> Result<(), Error> {
        if !(self.scale > 0.0 && self.scale.is_finite()) {
            return Err(Error::plain("the scale must be above zero"));
        }
        if !(self.moved_km.0.is_finite() && self.moved_km.1.is_finite()) {
            return Err(Error::plain("the map must move by a number of kilometres"));
        }
        self.lettering.check()
    }

    /// In points.
    pub fn page_size(&self) -> (f64, f64) {
        let (short, long) = self.paper.sides_with(self.white_at_fold());
        if self.landscape { (long, short) } else { (short, long) }
    }

    /// Of the page with the explanations.
    pub fn back_size(&self) -> (f64, f64) {
        if self.paper.is_facing() { self.paper.one_page().sides() } else { self.page_size() }
    }

    /// On each of two facing pages. A print shop has no trouble there.
    fn white_at_fold(&self) -> f64 {
        if self.to_the_edge { 0.0 } else { INNER_MARGIN }
    }

    /// From the edge of the page to the map, or for a print shop to what must be read on it.
    fn margin(&self) -> f64 {
        if self.to_the_edge { SAFE } else { self.paper.margin() }
    }

    /// Around the explanations. Which side has the binding depends on the page.
    pub fn text_margin(&self) -> f64 {
        if self.to_the_edge { BINDING } else { self.paper.margin() }
    }

    /// The map can be narrower than the page, and the legend is not.
    pub fn legend_width(&self) -> f64 {
        self.page_size().0 - 2.0 * self.paper.margin()
    }

    pub fn airspace(&self) -> Option<&Airspace> {
        self.ground.as_ref()?.airspace.as_ref()
    }

    /// Whether glides go around obstacles, so that the circles become lines of any shape.
    pub fn has_detours(&self) -> bool {
        self.ground.as_ref().is_some_and(|ground| ground.detours)
    }

    pub fn draws_lines(&self) -> bool {
        self.middle_lines && !self.overlap
    }

    pub fn writes_whole_area(&self) -> bool {
        // One altitude for a whole area could be inside blocked airspace in a part of it.
        self.whole_area && self.airspace().is_none()
    }
}

/// The middle of the map that a page asks for, in projected metres.
fn wanted(page: &PageSettings, projection: &Projection) -> (f64, f64) {
    let about = projection.forward(page.centre.lon, page.centre.lat);
    let kilometre = 1000.0 * projection.stretch(page.centre.lat);
    (about.0 + page.moved_km.0 * kilometre, about.1 + page.moved_km.1 * kilometre)
}

/// The side of a chart that suits all the maps of a file best. They share it.
pub fn side_for<'a, 'p>(sheet: &'a ChartSheet, pages: impl Iterator<Item = &'p PageSettings>) -> &'a ChartSheet {
    let places: Vec<_> = pages.map(|page| wanted(page, &sheet.projection)).collect();
    sheet.side_for(&places)
}

/// An error when a map is not around its centre: it would show another place than the one in its title.
///
/// The chart comes with the side that is used.
pub fn check_place(sheet: &ChartSheet, side: &ChartSheet, page: &PageSettings) -> Result<(), Error> {
    let Centre { lon, lat, name } = &page.centre;
    let site = || vec![("site", name.as_str().into())];
    if !sheet.shows(*lon, *lat) {
        return Err(if name.is_empty() {
            Error::plain("the centre is not on the chart: choose another one")
        } else {
            Error::new("{site} is not on the chart: choose another centre", site())
        });
    }
    let (east, north) = wanted(page, &sheet.projection);
    if sheet.has(east, north) && !side.holds(east, north) {
        return Err(Error::new(
            "{site} is on the other side of the chart: all the maps of a booklet must be on the same one",
            site(),
        ));
    }
    Ok(())
}

/// Where things go on the page. All page positions are in points from the bottom left.
#[derive(Clone, Debug)]
pub struct Layout {
    pub page_size: (f64, f64),
    /// How far the chart and the lines go on around the map: no label or site is there. It is over the edge of the
    /// page, for a print shop to cut.
    pub around: f64,
    /// White on each side of the fold.
    pub white_at_fold: f64,
    pub left: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
    pub metres_per_point: f64,
    /// In projected metres.
    pub projected_per_point: f64,
    projection: Projection,
    centre: (f64, f64),
    /// What the key covers. No part of the map counts as shown there.
    pub key: Option<Area>,
    /// What the chart has printed over its map, in projected metres: west, south, east and north. It counts as the key.
    panels: Vec<[f64; 4]>,
    /// Where two facing pages meet. No label crosses it: half of an altitude would be read as another one.
    fold: Option<Fold>,
}

#[derive(Clone, Copy, Debug)]
enum Fold {
    /// From the left of the page.
    Upright(f64),
    /// From its bottom.
    Level(f64),
}

impl Fold {
    /// How far a point is from the fold, negative on the left or under it.
    fn to(self, (x, y): (f64, f64)) -> f64 {
        match self {
            Self::Upright(fold) => x - fold,
            Self::Level(fold) => y - fold,
        }
    }

    fn cuts(self, area: Area) -> bool {
        let ends = (area.left, area.bottom);
        self.to(ends) < 0.0 && self.to((ends.0 + area.width, ends.1 + area.height)) > 0.0
    }
}

/// A rectangle of the page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    pub fn holds(&self, point: (f64, f64)) -> bool {
        self.touches_disc(point, 0.0)
    }

    pub fn corners(&self) -> [(f64, f64); 4] {
        let (right, top) = (self.left + self.width, self.bottom + self.height);
        [(self.left, self.bottom), (right, self.bottom), (right, top), (self.left, top)]
    }

    fn touches_disc(&self, (x, y): (f64, f64), radius: f64) -> bool {
        let nearest = (x.clamp(self.left, self.left + self.width), y.clamp(self.bottom, self.bottom + self.height));
        (nearest.0 - x).hypot(nearest.1 - y) <= radius
    }
}

impl Layout {
    /// Under the map stays room for a legend of this height.
    pub fn new(page: &PageSettings, sheet: &ChartSheet, legend_height: f64) -> Self {
        let page_size = page.page_size();
        let margin = page.margin();
        let around = if page.to_the_edge { SAFE + CUT } else { 0.0 };
        let frame = (page_size.0 - 2.0 * margin, page_size.1 - legend_height - 2.0 * margin);
        let metres_per_point = page.scale * METRES_PER_POINT;
        let projection = sheet.projection.clone();
        let wanted = wanted(page, &projection);
        let (east, north) = sheet.nearest_centre(wanted, (0.0, 0.0));
        // A projection stretches distances, web maps by 1.4 in France: without this, the scale would be wrong.
        let projected_per_point = metres_per_point * projection.stretch(projection.inverse(east, north).1);
        // Nothing is drawn beside the chart: the map moves to stay on it, and is smaller when the chart is.
        let drawn = (frame.0 + 2.0 * around, frame.1 + 2.0 * around);
        let drawn = sheet.largest_frame(drawn, projected_per_point);
        let (width, height) = (drawn.0 - 2.0 * around, drawn.1 - 2.0 * around);
        let half = (drawn.0 / 2.0 * projected_per_point, drawn.1 / 2.0 * projected_per_point);
        Self {
            page_size,
            around,
            white_at_fold: page.white_at_fold(),
            left: margin,
            // The legend stays right under the map.
            bottom: page_size.1 - margin - height,
            width,
            height,
            metres_per_point,
            projected_per_point,
            centre: sheet.nearest_centre(wanted, half),
            projection,
            key: None,
            panels: sheet.projected_panels(),
            fold: page.paper.is_facing().then_some(if page.landscape {
                Fold::Upright(page_size.0 / 2.0)
            } else {
                Fold::Level(page_size.1 / 2.0)
            }),
        }
    }

    /// Whether it goes over two facing pages.
    pub fn is_facing(&self) -> bool {
        self.fold.is_some()
    }

    /// The size of its page, or of each of the two.
    pub fn one_page(&self) -> (f64, f64) {
        let (width, height) = self.page_size;
        if self.is_facing() {
            (width.max(height) / 2.0 + self.white_at_fold, width.min(height))
        } else {
            (width, height)
        }
    }

    /// Whether the booklet is turned to read it.
    pub fn is_turned(&self) -> bool {
        matches!(self.fold, Some(Fold::Level(_)))
    }

    /// Move the map aside, as little as it takes, so that its centre is not in the fold and that the fold cuts the
    /// fewest of these sites. Without a fold, nothing changes.
    #[must_use]
    pub fn clear_of_fold(self, sheet: &ChartSheet, centre: &Centre, sites: &[LandingSite]) -> Self {
        const STEP: f64 = 2.0 * MM;
        const STEPS: i32 = 20;
        /// From the centre to the fold.
        const ROOM: f64 = 15.0 * MM;
        let Some(fold) = self.fold else { return self };
        let half = [self.width, self.height].map(|side| (side / 2.0 + self.around) * self.projected_per_point);
        let half = (half[0], half[1]);
        let moved = |step: i32| {
            let aside = f64::from(step) * STEP * self.projected_per_point;
            let centre = match fold {
                Fold::Upright(_) => (self.centre.0 + aside, self.centre.1),
                Fold::Level(_) => (self.centre.0, self.centre.1 + aside),
            };
            Self { centre: sheet.nearest_centre(centre, half), ..self.clone() }
        };
        let cuts = |layout: &Self| {
            let from_fold = |lon, lat| fold.to(layout.from_geographic(lon, lat)).abs();
            // The edge of the paper is not exact either.
            let cut = sites.iter().filter(|site| {
                let place = layout.from_geographic(site.lon, site.lat);
                let is_beside = match fold {
                    Fold::Upright(_) => layout.contains((layout.left, place.1)),
                    Fold::Level(_) => layout.contains((place.0, layout.bottom)),
                };
                is_beside && from_fold(site.lon, site.lat) < 2.0 * MARK_RADIUS
            });
            (from_fold(centre.lon, centre.lat) < ROOM, cut.count())
        };
        // The first of those that cut the same, so the least moved.
        let steps = (0..=STEPS).flat_map(|step| [step, -step]);
        steps.map(moved).min_by_key(cuts).unwrap_or(self)
    }

    /// Make room for a key of this size: beside a map smaller than the page, or in the corner that hides the fewest of
    /// these sites, and never the centre.
    #[must_use]
    pub fn with_key(self, (width, height): (f64, f64), centre: &Centre, sites: &[LandingSite]) -> Self {
        // The same on every side.
        let margin = self.left;
        let (right, top) = (self.left + self.width, self.bottom + self.height);
        let area = |left, bottom| Area { left, bottom, width, height };
        let is_whole = |area: Area| !self.fold.is_some_and(|fold| fold.cuts(area));
        let (under, beside) = (area(self.left, self.bottom - height), area(right, top - height));
        let key = if under.bottom >= margin && is_whole(under) {
            under
        } else if right + width <= self.page_size.0 - margin && is_whole(beside) {
            beside
        } else {
            let places: Vec<(f64, f64)> = sites.iter().map(|site| self.from_geographic(site.lon, site.lat)).collect();
            let centre = self.from_geographic(centre.lon, centre.lat);
            let hidden = |area: &Area| {
                let sites = places.iter().filter(|&&place| area.touches_disc(place, MARK_RADIUS)).count();
                (area.touches_disc(centre, MARK_RADIUS), sites)
            };
            // One of the sides of a single page is at the binding.
            let aside = if self.around > 0.0 && !self.is_facing() { BINDING - SAFE } else { 0.0 };
            let (left, right) = (self.left + aside, right - aside);
            let first = area(left, self.bottom);
            let others = [(right - width, self.bottom), (left, top - height), (right - width, top - height)];
            // The first of those that hide the same.
            others
                .into_iter()
                .map(|(left, bottom)| area(left, bottom))
                .fold(first, |best, other| if hidden(&other) < hidden(&best) { other } else { best })
        };
        Self { key: Some(key), ..self }
    }

    /// The panels of the chart, where they are on the page.
    pub fn panels(&self) -> impl Iterator<Item = Area> + '_ {
        self.panels.iter().map(|&[west, south, east, north]| {
            let ((left, bottom), (right, top)) = (self.from_projected(west, south), self.from_projected(east, north));
            Area { left, bottom, width: right - left, height: top - bottom }
        })
    }

    /// What hides a part of the map.
    fn covers(&self) -> impl Iterator<Item = Area> + '_ {
        self.key.into_iter().chain(self.panels())
    }

    /// Whether a point would be on the map without the key.
    pub fn hides(&self, point: (f64, f64)) -> bool {
        self.key.is_some() && !self.contains(point) && Self { key: None, ..self.clone() }.contains(point)
    }

    /// Everything that is drawn, also what is cut off.
    pub fn drawn(&self) -> Area {
        let around = self.around;
        Area {
            left: self.left - around,
            bottom: self.bottom - around,
            width: self.width + 2.0 * around,
            height: self.height + 2.0 * around,
        }
    }

    /// Whether the ground at a point can be seen, or only the key hides it.
    pub fn draws(&self, point: (f64, f64)) -> bool {
        self.drawn().touches_disc(point, 0.0)
    }

    /// Whether anything drawn at a point can be seen.
    pub fn sees(&self, point: (f64, f64)) -> bool {
        self.draws(point) && !self.covers().any(|cover| cover.touches_disc(point, 0.0))
    }

    /// Whether a site is on the map, or is so close to it that a circle of this radius could reach it.
    pub fn is_in_reach(&self, site: &LandingSite, off_map_km: Option<f64>) -> bool {
        /// The plane is not exactly as long as the ground.
        const ROOM: f64 = 1.01;
        let place = self.from_geographic(site.lon, site.lat);
        self.contains(place)
            || off_map_km.is_some_and(|km| self.drawn().touches_disc(place, ROOM * km * 1000.0 / self.metres_per_point))
    }

    /// Places along the edges of what can be seen, for a mark of this radius. The nearest to a point come first.
    pub fn edge_places(&self, (x, y): (f64, f64), radius: f64) -> Vec<(f64, f64)> {
        const STEP: f64 = 2.0 * MM;
        let along = |left: f64, bottom: f64, width: f64, height: f64| {
            let steps = |length: f64| (length / STEP).ceil().max(1.0) as usize;
            let (across, up) = (steps(width), steps(height));
            let level = (0..=across).flat_map(move |n| {
                let x = left + width * n as f64 / across as f64;
                [(x, bottom), (x, bottom + height)]
            });
            let upright = (1..up).flat_map(move |n| {
                let y = bottom + height * n as f64 / up as f64;
                [(left, y), (left + width, y)]
            });
            level.chain(upright)
        };
        // Rounding must not put them outside.
        let inside = radius + 1e-6;
        let frame =
            along(self.left + inside, self.bottom + inside, self.width - 2.0 * inside, self.height - 2.0 * inside);
        let around_covers = self.covers().flat_map(|cover| {
            along(cover.left - inside, cover.bottom - inside, cover.width + 2.0 * inside, cover.height + 2.0 * inside)
        });
        let mut places: Vec<_> =
            frame.chain(around_covers).filter(|&place| self.contains_disc(place, radius)).collect();
        let distance = |place: &(f64, f64)| (place.0 - x).hypot(place.1 - y);
        places.sort_by(|one, other| distance(one).total_cmp(&distance(other)));
        places
    }

    pub fn scale(&self) -> f64 {
        self.metres_per_point / METRES_PER_POINT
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
            && !self.covers().any(|cover| cover.touches_disc((x, y), radius))
            && !self.fold.is_some_and(|fold| fold.to((x, y)).abs() < radius)
    }

    /// Whether some of these points are on one page, and some on the other.
    pub fn splits(&self, points: &[(f64, f64)]) -> bool {
        let on_first = |fold: Fold| points.iter().filter(|&&point| fold.to(point) < 0.0).count();
        self.fold.is_some_and(|fold| (1..points.len()).contains(&on_first(fold)))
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
    use crate::sites::SiteKind;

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
            moved_km: (0.0, 0.0),
            created: "2026-12-29".parse().unwrap(),
            paper: Paper::A3,
            landscape: true,
            to_the_edge: false,
            scale: 250_000.0,
            language: Language::English,
            overlap: false,
            whole_area: false,
            middle_lines: true,
            off_map: false,
            lettering: Lettering::default(),
            ground: None,
        }
    }

    #[test]
    fn nothing_is_drawn_under_the_legend_of_the_chart() {
        let plain = layout(&page(), &sheet());
        let middle = (plain.left + plain.width / 2.0, plain.bottom + plain.height / 2.0);
        let (east, north) = plain.to_projected(middle.0, middle.1);
        let (x, y) = sheet().to_page(east, north);
        let covered = ChartSheet { panels: vec![[x - 50.0, y - 20.0, x + 50.0, y + 20.0]], ..sheet() };
        let layout = layout(&page(), &covered);
        assert!(plain.contains(middle) && plain.sees(middle));
        assert!(!layout.contains(middle) && !layout.sees(middle) && layout.draws(middle));
        assert!(!layout.contains_disc((middle.0 + 55.0, middle.1), 10.0));
        assert!(layout.contains_disc((middle.0 + 65.0, middle.1), 10.0));
        let panel = layout.panels().next().unwrap();
        assert!((panel.width - 100.0).abs() < 0.1 && (panel.height - 40.0).abs() < 0.1, "{panel:?}");
    }

    #[test]
    fn a_map_is_around_a_centre_that_its_side_of_the_chart_shows() {
        let south = ChartSheet { north: sheet().north - 150_000.0, ..sheet() };
        let both = ChartSheet { back: Some(std::sync::Arc::new(south)), ..sheet() };
        let at = |name: &str, lat: f64| PageSettings {
            centre: Centre { name: name.to_owned(), lat, lon: 1.98917 },
            ..page()
        };
        let (here, there) = (at("Here", 44.0), at("There", 41.8));
        for pages in [vec![&here], vec![&there]] {
            let side = side_for(&both, pages.iter().copied());
            assert!(check_place(&both, side, pages[0]).is_ok());
        }
        let said = |error: Result<(), Error>| error.unwrap_err().to_string();
        assert!(said(check_place(&both, &both, &there)).starts_with("There is on the other side of the chart"));
        assert_eq!(said(check_place(&both, &both, &at("Far", 49.8))), "Far is not on the chart: choose another centre");
        assert!(said(check_place(&both, &both, &at("", 49.8))).starts_with("the centre is not on the chart"));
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
    fn a_moved_map_shows_its_centre_on_the_other_side() {
        let page = PageSettings { moved_km: (-3.0, 10.0), ..page() };
        let layout = layout(&page, &sheet());
        let (x, y) = layout.from_geographic(page.centre.lon, page.centre.lat);
        let kilometres =
            layout.to_plane((x - layout.left - layout.width / 2.0, y - layout.bottom - layout.height / 2.0));
        assert!((kilometres.0 - 3.0).abs() < 0.02 && (kilometres.1 + 10.0).abs() < 0.02, "{kilometres:?}");
        assert!(PageSettings { moved_km: (0.0, f64::NAN), ..page }.check().is_err());
    }

    #[test]
    fn the_key_covers_no_site_when_a_corner_is_free() {
        let page = PageSettings { paper: Paper::A5, ..page() };
        let plain = Layout::new(&page, &sheet(), 0.0);
        let (size, (right, top)) = ((180.0, 100.0), (plain.left + plain.width, plain.bottom + plain.height));
        let site_at = |x: f64, y: f64| {
            let (lon, lat) = plain.to_geographic(x, y);
            LandingSite {
                name: "Nord".to_owned(),
                code: String::new(),
                lat,
                lon,
                elevation_m: None,
                kind: SiteKind::Outlanding,
                description: String::new(),
                source: String::new(),
            }
        };
        let corners = [
            (plain.left + 50.0, plain.bottom + 50.0),
            (right - 50.0, plain.bottom + 50.0),
            (plain.left + 50.0, top - 50.0),
            (right - 50.0, top - 50.0),
        ];
        for free in 0..4 {
            let sites: Vec<LandingSite> = (0..4)
                .filter(|corner| *corner != free)
                .map(|corner| site_at(corners[corner].0, corners[corner].1))
                .collect();
            let layout = plain.clone().with_key(size, &page.centre, &sites);
            for (corner, &place) in corners.iter().enumerate() {
                assert_eq!((layout.contains(place), layout.hides(place)), (corner != free, corner == free));
            }
        }
        // The centre is worth more than any number of sites.
        let near_corner = Centre::from(&site_at(corners[0].0, corners[0].1));
        let sites: Vec<LandingSite> = (1..4).map(|corner| site_at(corners[corner].0, corners[corner].1)).collect();
        assert!(plain.clone().with_key(size, &near_corner, &sites).contains(corners[0]));
    }

    #[test]
    fn the_fold_is_not_at_the_centre_and_cuts_no_site() {
        for landscape in [true, false] {
            let page = PageSettings { paper: Paper::FacingA5, landscape, ..page() };
            let plain = Layout::new(&page, &sheet(), 0.0);
            // A point of the map so many points on the right of the middle of the fold, or above it.
            let beside = |distance: f64| {
                let (x, y) = (plain.page_size.0 / 2.0, plain.page_size.1 / 2.0);
                if landscape { (x + distance, y) } else { (x, y + distance) }
            };
            assert!(!plain.contains_disc(beside(3.0), 4.0) && plain.contains_disc(beside(5.0), 4.0));
            // Where the fold would be after the shortest move to each side.
            let site = |millimetres: f64| {
                let (x, y) = beside(millimetres * MM);
                let (lon, lat) = plain.to_geographic(x, y);
                LandingSite {
                    name: "Nord".to_owned(),
                    code: String::new(),
                    lat,
                    lon,
                    elevation_m: None,
                    kind: SiteKind::Outlanding,
                    description: String::new(),
                    source: String::new(),
                }
            };
            let sites = [site(16.0), site(-16.0)];
            let layout = plain.clone().clear_of_fold(&sheet(), &page.centre, &sites);
            let from_fold = |lon, lat| {
                let (place, fold) = (layout.from_geographic(lon, lat), beside(0.0));
                (if landscape { place.0 - fold.0 } else { place.1 - fold.1 }).abs() / MM
            };
            assert!((15.0..20.0).contains(&from_fold(page.centre.lon, page.centre.lat)));
            assert!(sites.iter().all(|site| from_fold(site.lon, site.lat) > 1.9));
            assert_eq!(layout.page_size, plain.page_size);
        }
    }

    #[test]
    fn places_at_the_edge_can_all_be_seen_and_the_nearest_come_first() {
        for paper in [Paper::A5, Paper::FacingA5] {
            let page = PageSettings { paper, ..page() };
            let layout = Layout::new(&page, &sheet(), 0.0).with_key((180.0, 100.0), &page.centre, &[]);
            let key = layout.key.unwrap();
            let (right, top) = (layout.left + layout.width, layout.bottom + layout.height);
            let under_key = (key.left + 5.0, key.bottom + key.height - 5.0);
            for site in [(right + 300.0, top - 120.0), (right + 50.0, top + 50.0), (layout.left - 9.0, 0.0), under_key]
            {
                let places = layout.edge_places(site, 5.0);
                assert!(places.iter().all(|&place| layout.contains_disc(place, 5.0)));
                let distances: Vec<f64> = places.iter().map(|at| (at.0 - site.0).hypot(at.1 - site.1)).collect();
                assert!(distances.is_sorted());
                // No place of the map is much closer.
                let inside = |n: usize| (layout.left + (n % 99) as f64 * 6.0, layout.bottom + (n / 99) as f64 * 6.0);
                let seen = (0..99 * 99).map(inside).filter(|&at| layout.contains_disc(at, 5.0));
                let closest = seen.map(|at| (at.0 - site.0).hypot(at.1 - site.1)).fold(f64::INFINITY, f64::min);
                assert!(distances[0] <= closest + 2.0 * MM, "{site:?}: {} {closest}", distances[0]);
            }
        }
    }

    #[test]
    fn the_key_goes_beside_a_map_smaller_than_the_page() {
        let page = PageSettings { paper: Paper::A5, ..page() };
        for (width_pt, height_pt) in [(900.0, 200.0), (200.0, 900.0)] {
            let layout = Layout::new(&page, &ChartSheet { width_pt, height_pt, ..sheet() }, 0.0);
            let layout = layout.with_key((180.0, 100.0), &page.centre, &[]);
            let key = layout.key.unwrap();
            assert!(key.left >= layout.left + layout.width || key.bottom + key.height <= layout.bottom);
            assert!(key.bottom >= PAGE_MARGIN && key.left + key.width <= layout.page_size.0 - PAGE_MARGIN);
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
