use std::path::Path;
use std::sync::Arc;

use rayon::prelude::*;

use super::key::Key;
use super::labels::{Corners, Label, LabelPlacer, MARK_RADIUS, Row};
use super::layout::{Layout, PageSettings};
use super::legend::{Contents, Legend, draw_back, title};
use super::lines::{Stretch, draw_marked_points, marked_points, shared_stretches};
use super::rings::{CIRCLE_POINTS, Ring, Style, altitudes, draw_circle_labels, rings_of};
use super::ruler::Ruler;
use super::{BLACK, CHART_NUMBER, CIRCLE_COLOUR, HALO, RATIO_COLOURS, ratio_colour};
use crate::canvas::{Canvas, Colour, MM, Paint};
use crate::charts::ChartSheet;
use crate::fonts::Font;
use crate::glide::{Circle, GlideSettings, circles_for};
use crate::messages::{Error, Message};
use crate::pdf::{ChartForm, Sheet, write_page};
use crate::sites::{LandingSite, SiteKind, without_repeats};
use crate::terrain::Reach;
use crate::territories::{Contender, Territories};

/// Space between a site and its name.
const NAME_GAP: f64 = 8.0;

/// Of a line that only follows the side of a mountain.
const FAINT_WIDTH: f64 = 0.35;

/// Where to read how to use a map, besides the key on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExplainedOn {
    /// The back of a sheet, which can be out of sight: the key has all that a pilot needs.
    Back,
    /// The back of the only map of a booklet, or this page of it. What is there is not on the map too.
    BackInBooklet,
    Page(usize),
}

/// Everything that decides what a map shows.
#[derive(Clone, Copy, Debug)]
pub struct MapRequest<'a> {
    pub chart: &'a Path,
    pub sheet: &'a ChartSheet,
    pub sites: &'a [LandingSite],
    pub settings: &'a GlideSettings,
    pub page: &'a PageSettings,
    pub explained_on: ExplainedOn,
}

/// What is known about the sites in the frame. Each one goes by its position in the lists.
struct Scene<'a> {
    layout: &'a Layout,
    settings: &'a GlideSettings,
    page: &'a PageSettings,
    sites: Vec<&'a LandingSite>,
    grounds: Vec<Option<Reach>>,
    /// The number of each site among those that share the ground: none without an elevation.
    numbers: Vec<Option<usize>>,
    /// Only when the circles do not overlap.
    territories: Option<Territories>,
    ruler: Ruler,
    /// The code of an airfield, and the number of its chart in a booklet.
    charts: &'a [(String, String)],
}

pub struct Map {
    pub pdf: Vec<u8>,
    pub layout: Layout,
    /// For the user.
    pub warnings: Vec<Message>,
}

/// Where the page says how to read the map.
enum Explained {
    Under(Legend),
    /// In a corner of the map, with the rest on the back.
    Over(Key),
}

/// A map that is not in a file yet.
pub struct Drawn {
    pub chart: Arc<ChartForm>,
    pub title: String,
    /// The instructions of the page.
    pub under: String,
    pub drawing: Vec<u8>,
    pub font: Font,
    pub layout: Layout,
    pub warnings: Vec<Message>,
}

pub fn render_map(request: &MapRequest<'_>) -> Result<Map, Error> {
    let Drawn { chart, title, under, drawing, font, layout, warnings } = draw_map(request, &[])?;
    let back =
        request.page.paper.explains_on_back().then(|| back_of(std::slice::from_ref(request), &Contents::default()));
    let sheet =
        Sheet { title: &title, size: layout.page_size, under: &under, drawing: &drawing, font, back: back.as_deref() };
    let pdf = write_page(&chart, &sheet);
    Ok(Map { pdf, layout, warnings })
}

/// The instructions of the page that explains these maps, which differ only by their scale and their circles.
pub fn back_of(requests: &[MapRequest<'_>], contents: &Contents) -> Vec<u8> {
    let Some(first) = requests.first() else { return Vec::new() };
    let maps: Vec<_> = requests.iter().map(|request| (request.settings, request.page)).collect();
    draw_back(first.sheet, first.sites, (first.settings, first.page), &maps[1..], contents)
}

/// The sites on the map, and those that its key hides.
pub fn sites_in_frame<'a>(request: &MapRequest<'a>) -> Result<Vec<&'a LandingSite>, Error> {
    request.page.check()?;
    let (_, layout) = arrange(request);
    let is_there = |site: &&LandingSite| {
        let place = layout.from_geographic(site.lon, site.lat);
        layout.contains(place) || layout.hides(place)
    };
    Ok(without_repeats(request.sites).into_iter().filter(is_there).collect())
}

fn arrange(request: &MapRequest<'_>) -> (Explained, Layout) {
    let MapRequest { sheet, sites, settings, page, .. } = *request;
    if page.paper.explains_on_back() {
        let key = Key::new(settings, page, Ruler::new(page.scale, settings), request.explained_on);
        let layout = Layout::new(page, sheet, 0.0).clear_of_fold(sheet, &page.centre, sites).with_key(
            key.size,
            &page.centre,
            sites,
        );
        (Explained::Over(key), layout)
    } else {
        let legend = Legend::new(sheet, sites, settings, page);
        let layout = Layout::new(page, sheet, legend.height);
        (Explained::Under(legend), layout)
    }
}

/// A site whose code is among these has the number of its chart before its name.
pub fn draw_map(request: &MapRequest<'_>, charts: &[(String, String)]) -> Result<Drawn, Error> {
    let MapRequest { chart, sheet, sites, settings, page, .. } = *request;
    page.check()?;
    if settings.glide_ratios().len() > RATIO_COLOURS.len() {
        let values = vec![("count", RATIO_COLOURS.len().into())];
        return Err(Error::new("a map shows at most {count} glide ratios", values));
    }
    let ruler = Ruler::new(page.scale, settings);
    let (legend, layout) = arrange(request);
    let mut warnings = Vec::new();
    if !sheet.shows(page.centre.lon, page.centre.lat) {
        warnings.push(Message::plain("the centre is outside the chart: the map shows the part nearest to it"));
    }
    let scene = Scene::new(&layout, sites, settings, page, charts)?;
    let about = |template, site: &LandingSite| Message::new(template, vec![("site", site.name.as_str().into())]);
    let is_hidden = |site: &&LandingSite| layout.hides(layout.from_geographic(site.lon, site.lat));
    for site in without_repeats(sites).into_iter().filter(is_hidden) {
        warnings.push(about("{site}: under the text box, so it is not on the map", site));
    }
    for site in scene.sites.iter().filter(|site| site.elevation_m.is_none()) {
        warnings.push(about("{site}: elevation unknown, no circles", site));
    }
    for (site, _) in
        scene.sites.iter().zip(&scene.grounds).filter(|(_, ground)| ground.as_ref().is_some_and(|g| !g.known))
    {
        warnings.push(about("{site}: the terrain file does not cover all of its circles, so they are cut there", site));
    }

    let lines_of = scene.territories.as_ref().filter(|_| page.draws_lines());
    let stretches = lines_of.map_or(Vec::new(), |shared| shared_stretches(&layout, shared, settings));
    let mut canvas = Canvas::default();
    warnings.extend(scene.draw(&mut canvas, &stretches));
    match &legend {
        Explained::Under(legend) => legend.draw(&mut canvas, &layout, settings, page, ruler),
        Explained::Over(key) => {
            if let Some(area) = layout.key {
                key.draw(&mut canvas, area, page, ruler);
            }
        }
    }

    Ok(Drawn {
        chart: ChartForm::read(chart, sheet.page)?,
        title: title(page),
        under: place_chart(sheet, &layout),
        drawing: canvas.into_content(),
        font: page.lettering.font(),
        layout,
        warnings,
    })
}

/// Instructions that draw the chart where the map needs it.
fn place_chart(sheet: &ChartSheet, layout: &Layout) -> String {
    let (sin, cos) = sheet.turn.sin_cos();
    let zoom = sheet.metres_per_point() / layout.projected_per_point;
    let (east, north) = sheet.to_projected(0.0, sheet.height_pt);
    let (x, y) = layout.from_projected(east, north);
    let drawn = layout.drawn();
    format!(
        "q {:.4} {:.4} {:.4} {:.4} re W n {:.8} {:.8} {:.8} {:.8} {x:.4} {y:.4} cm /Chart Do Q\n",
        drawn.left,
        drawn.bottom,
        drawn.width,
        drawn.height,
        zoom * cos,
        zoom * sin,
        -zoom * sin,
        zoom * cos,
    )
}

impl<'a> Scene<'a> {
    fn new(
        layout: &'a Layout,
        sites: &'a [LandingSite],
        settings: &'a GlideSettings,
        page: &'a PageSettings,
        charts: &'a [(String, String)],
    ) -> Result<Self, Error> {
        let in_frame = |site: &&LandingSite| layout.contains(layout.from_geographic(site.lon, site.lat));
        let sites: Vec<&LandingSite> = without_repeats(sites).into_iter().filter(in_frame).collect();
        let mut grounds = match &page.ground {
            Some(ground) => ground.limits(&sites, settings, CIRCLE_POINTS)?,
            None => vec![None; sites.len()],
        };
        let mut numbers = vec![None; sites.len()];
        let mut territories = None;
        if !page.overlap {
            let mut contenders = Vec::new();
            for (n, site) in sites.iter().enumerate() {
                if let Some(elevation_m) = site.elevation_m {
                    numbers[n] = Some(contenders.len());
                    contenders.push(contender(layout, site, elevation_m, grounds[n].take()));
                }
            }
            let mut shared = Territories::new(contenders, &settings.sharing_ratios(), settings.largest_km());
            if page.has_detours() {
                let places = layout.clone();
                let locate = move |point| {
                    let (x, y) = places.from_plane(point);
                    places.to_geographic(x, y)
                };
                let millimetre_km = MM * layout.metres_per_point / 1000.0;
                shared = shared.with_detours(Box::new(locate), millimetre_km);
            }
            // Back to one list: the ground is large, so it is kept once.
            for (ground, number) in grounds.iter_mut().zip(&numbers) {
                *ground = number.and_then(|number| shared.contender(number).ground.clone());
            }
            territories = Some(shared);
        }
        let ruler = Ruler::new(page.scale, settings);
        Ok(Self { layout, settings, page, sites, grounds, numbers, territories, ruler, charts })
    }

    fn rings(&self) -> Vec<Ring> {
        (0..self.sites.len())
            .into_par_iter()
            .flat_map_iter(|n| {
                let owns = |point| match (&self.territories, self.numbers[n]) {
                    (Some(territories), Some(number)) => territories.owns(number, self.layout.to_plane(point)),
                    _ => true,
                };
                rings_of(self.layout, n, self.sites[n], self.settings, self.grounds[n].as_ref(), owns)
            })
            .collect()
    }

    fn draw(&self, canvas: &mut Canvas, stretches: &[Stretch]) -> Vec<Message> {
        let layout = self.layout;
        let rings = self.rings();
        let (labels, places, warnings) = self.labels(&rings, stretches);
        let drawn = layout.drawn();
        let frame = (drawn.left, drawn.bottom, drawn.width, drawn.height);
        canvas.save();
        canvas.clip(frame.0, frame.1, frame.2, frame.3);
        canvas.save();
        if !self.page.lettering.background {
            // A line through an altitude could make it look like another one.
            canvas.clip_around(frame, &places);
        }
        for (colour, width) in [(HALO, 3.2), (CIRCLE_COLOUR, 1.3)] {
            for ring in &rings {
                // Where the lines are not circles, colours tell the glide ratios apart.
                canvas.dashes(if ring.partial && ring.is_round { &[1.5, 2.5] } else { &[] });
                // Each glide ratio has its own lines there, which can cross.
                canvas.line_colour(match &ring.circle.altitudes[..] {
                    [(ratio, _)] if colour == CIRCLE_COLOUR && ring.partial && !ring.is_round => {
                        ratio_colour(self.settings, *ratio)
                    }
                    _ => colour,
                });
                for (arc, Style { closed, faint }) in ring.lines() {
                    if faint && colour == HALO {
                        continue;
                    }
                    canvas.line_width(if faint { FAINT_WIDTH } else { width });
                    let points: Vec<(f64, f64)> = arc.iter().map(|&index| ring.points[index]).collect();
                    canvas.line(&points, closed);
                }
            }
        }
        canvas.dashes(&[]);
        self.ruler.draw(canvas, layout, stretches);
        canvas.restore();
        canvas.append(&labels);
        canvas.restore();
        // A cut a little aside would show beside a frame.
        if layout.around == 0.0 {
            canvas.line_colour(BLACK);
            canvas.line_width(0.8);
            canvas.rectangle(layout.left, layout.bottom, layout.width, layout.height, Paint::Stroke);
        }
        warnings
    }

    /// Marks, names and altitudes, with the corners of each label.
    fn labels(&self, rings: &[Ring], stretches: &[Stretch]) -> (Canvas, Vec<Corners>, Vec<Message>) {
        let layout = self.layout;
        let mut canvas = Canvas::default();
        let mut placer = LabelPlacer::new(layout, self.page.lettering);
        let mut warnings = self.draw_marks_and_names(&mut canvas, &mut placer, rings);
        let marked = self
            .territories
            .as_ref()
            .map_or(Vec::new(), |territories| marked_points(layout, territories, stretches, self.settings, self.ruler));
        // A circle has many places for its label, and these points only one.
        for point in &marked {
            placer.take_mark(point.place);
        }
        // Small circles have the fewest places for a label, so they choose first.
        let mut smallest_first: Vec<&Ring> = rings.iter().collect();
        smallest_first.sort_by(|a, b| a.circle.radius_km.total_cmp(&b.circle.radius_km));
        for ring in smallest_first {
            if !draw_circle_labels(&mut canvas, &mut placer, ring, self.settings) {
                warnings.push(Message::new(
                    "{site}: no room for the altitudes on the {radius:g} km circle",
                    vec![
                        ("site", self.sites[ring.site].name.as_str().into()),
                        ("radius", ring.circle.radius_km.into()),
                    ],
                ));
            }
        }
        // Last, because the circles are needed on every map.
        let written = draw_marked_points(&mut canvas, &mut placer, &marked, stretches, self.settings);
        let without = self.ruler.label_the_others(&mut canvas, &mut placer, stretches, &written, self.settings);
        self.ruler.number_long_bars(&mut canvas, &mut placer, stretches, self.settings);
        warnings.extend(without.into_iter().map(|number| self.no_altitude(&stretches[number])));
        (canvas, placer.labels, warnings)
    }

    fn no_altitude(&self, stretch: &Stretch) -> Message {
        let [site, other] = stretch.line.sites.map(|wanted| {
            let n = self.numbers.iter().position(|number| *number == Some(wanted));
            n.map_or("", |n| self.sites[n].name.as_str())
        });
        let values = vec![("site", site.into()), ("other", other.into())];
        Message::new("{site} and {other}: no room for an altitude on the line between them", values)
    }

    fn draw_marks_and_names(&self, canvas: &mut Canvas, placer: &mut LabelPlacer<'_>, rings: &[Ring]) -> Vec<Message> {
        let layout = self.layout;
        let places: Vec<(f64, f64)> =
            self.sites.iter().map(|site| layout.from_geographic(site.lon, site.lat)).collect();
        for (site, &place) in self.sites.iter().zip(&places) {
            draw_site_mark(canvas, site.kind, place);
            placer.take_mark(place);
        }
        // Nobody needs the extent of a site without circles: the search for it is the longest.
        let extents: Vec<Option<f64>> = (0..self.sites.len())
            .into_par_iter()
            .map(|n| {
                let on_map = |point| {
                    let point = layout.from_plane(point);
                    layout.contains(point) || layout.around > 0.0 && layout.draws(point)
                };
                self.territories.as_ref().zip(self.numbers[n])?.0.extent_km(self.numbers[n]?, on_map)
            })
            .collect();
        let mut warnings = Vec::new();
        for (n, site) in self.sites.iter().enumerate() {
            let mut rows = vec![name_row(site, self.settings)];
            let chart = self.charts.iter().find(|(code, _)| *code == site.code).map(|(_, number)| number.as_str());
            let own: Vec<&Ring> = rings.iter().filter(|ring| ring.site == n).collect();
            let about = |template| Message::new(template, vec![("site", site.name.as_str().into())]);
            if let Some(ground) = self.grounds[n].as_ref().filter(|_| own.is_empty()) {
                warnings.push(no_circles(site, ground));
            } else if self.territories.is_some() && self.numbers[n].is_some() {
                match extents[n] {
                    None => {
                        warnings.push(about("{site}: no circles, because sites nearby need less altitude everywhere"));
                    }
                    Some(extent) => rows.extend(self.whole_area(site, extent, &own, self.grounds[n].is_some())),
                }
            }
            if !draw_site_name(canvas, placer, places[n], &rows, chart) {
                warnings.push(about("{site}: no room for its name, which may cover another label"));
            }
        }
        warnings
    }

    /// Row of altitudes good for all of a site's ground, when the circle around that ground is not on the map.
    ///
    /// Without them, the last circle drawn would be read for the ground outside it, which is too low.
    /// Terrain can block a glide ratio in some of the ground, also that of the lines. The lowest one is clear in all
    /// of it, because its path is the highest.
    fn whole_area(&self, site: &LandingSite, extent: f64, own: &[&Ring], lowest_only: bool) -> Option<Row> {
        if !self.page.writes_whole_area() {
            return None;
        }
        let around = circles_for(site, self.settings).into_iter().find(|circle| circle.radius_km >= extent)?;
        if own.iter().any(|ring| ring.circle.radius_km == around.radius_km && ring.shows_in(self.layout)) {
            return None;
        }
        let lowest = self.settings.lowest_ratio();
        let kept = around.altitudes.iter().filter(|(ratio, _)| !lowest_only || *ratio == lowest).copied().collect();
        let mut row = vec![(format!("{}:", self.page.language.texts().whole), BLACK)];
        row.extend(altitudes(&Circle { altitudes: kept, ..around }, self.settings));
        Some(row)
    }
}

fn contender(layout: &Layout, site: &LandingSite, elevation_m: f64, ground: Option<Reach>) -> Contender {
    let place = layout.from_geographic(site.lon, site.lat);
    // True north is up only in the middle of a projection.
    let towards_north = layout.from_geographic(site.lon, site.lat + 0.01);
    let north = (towards_north.1 - place.1).atan2(towards_north.0 - place.0).to_degrees();
    Contender { place: layout.to_plane(place), elevation_m, ground, north }
}

fn no_circles(site: &LandingSite, ground: &Reach) -> Message {
    let mut values = vec![("site", site.name.as_str().into())];
    if ground.zones.is_empty() {
        return Message::new("{site}: no circles, because of the terrain or of sites nearby that need less", values);
    }
    // Named, so that the pilot can allow the ones that are open to them.
    values.push(("zones", ground.zones.join(", ").into()));
    Message::new("{site}: no circles. Blocked airspace close to it: {zones}", values)
}

fn draw_site_mark(canvas: &mut Canvas, kind: SiteKind, (x, y): (f64, f64)) {
    canvas.line_colour(Colour::WHITE);
    canvas.fill_colour(CIRCLE_COLOUR);
    canvas.line_width(0.8);
    if kind == SiteKind::Outlanding {
        canvas.rectangle(x - 2.4, y - 2.4, 4.8, 4.8, Paint::Both);
    } else {
        canvas.disc(x, y, MARK_RADIUS, Paint::Both);
    }
}

fn name_row(site: &LandingSite, settings: &GlideSettings) -> Row {
    let unit = settings.unit();
    let elevation = site.elevation_m.map_or("?".to_owned(), |elevation| format!("{:.0}", unit.convert(elevation)));
    vec![(format!("{}  {elevation} {}", site.name, unit.symbol()), BLACK)]
}

/// Write the name beside its site, where it hides no other name. False when there is no such place.
fn draw_site_name(
    canvas: &mut Canvas,
    placer: &mut LabelPlacer<'_>,
    place: (f64, f64),
    rows: &[Row],
    chart: Option<&str>,
) -> bool {
    let labels = Label::new(rows, placer.lettering, place).numbered(chart, CHART_NUMBER).beside(NAME_GAP);
    let free = labels.iter().find(|label| placer.fits(label, Some(place)));
    let label = free.or_else(|| labels.iter().find(|label| !placer.is_split(label))).unwrap_or(&labels[0]);
    label.draw(canvas);
    placer.take(label);
    free.is_some()
}
