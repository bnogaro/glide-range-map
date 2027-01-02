use std::path::Path;
use std::sync::Arc;

use rayon::prelude::*;

use super::key::Key;
use super::labels::{Corners, Label, LabelPlacer, MARK_RADIUS, Row};
use super::layout::{Layout, PageSettings, check_place, side_for};
use super::legend::{Contents, Legend, draw_back, title};
use super::lines::{Stretch, draw_marked_points, marked_points, shared_stretches};
use super::rings::{CIRCLE_POINTS, Ring, Style, altitudes, draw_circle_labels, rings_of};
use super::ruler::Ruler;
use super::{BLACK, CHART_NUMBER, CIRCLE_COLOUR, HALO, RATIO_COLOURS, ratio_colour};
use crate::canvas::{Canvas, Colour, MM, Paint};
use crate::charts::ChartSheet;
use crate::fonts::Font;
use crate::glide::{Circle, GlideSettings, circles_for};
use crate::messages::{Error, Message, fill};
use crate::pdf::{ChartForm, Sheet, write_page};
use crate::sites::{LandingSite, SiteKind, without_repeats};
use crate::terrain::Reach;
use crate::territories::{Contender, Territories};
use crate::{basulm, vac};

/// Space between a site and its name.
const NAME_GAP: f64 = 8.0;

/// Of the arrow at the edge of the map, from its middle to its tip.
const ARROW: f64 = 5.0;
/// An arrow without room for its name moves this far along the edge, in points.
const ARROW_MOVE: f64 = 40.0 * MM;

/// Of a line that only follows the side of a mountain.
const FAINT_WIDTH: f64 = 0.35;

/// Everything that decides what a map shows.
#[derive(Clone, Copy, Debug)]
pub struct MapRequest<'a> {
    pub chart: &'a Path,
    pub sheet: &'a ChartSheet,
    pub sites: &'a [LandingSite],
    pub settings: &'a GlideSettings,
    pub page: &'a PageSettings,
    /// The page of a booklet that explains the map. Without a booklet, it is the back of the map.
    pub explained_on: Option<usize>,
    /// Among the maps of a booklet, from 1, when it goes by that and not by its scale.
    pub number: Option<usize>,
}

/// What is known about the sites in the frame. Each one goes by its position in the lists.
struct Scene<'a> {
    layout: Layout,
    settings: &'a GlideSettings,
    page: &'a PageSettings,
    sites: Vec<&'a LandingSite>,
    /// How many of them are on the map. The others come after, and only have circles there.
    on_map: usize,
    grounds: Vec<Option<Reach>>,
    /// The number of each site among those that share the ground: none without an elevation.
    numbers: Vec<Option<usize>>,
    /// Only when the circles do not overlap.
    territories: Option<Territories>,
    ruler: Ruler,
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
    let side = side_for(request.sheet, [request.page].into_iter());
    check_place(request.sheet, side, request.page)?;
    let request = &MapRequest { sheet: side, ..*request };
    let Drawn { chart, title, under, drawing, font, layout, warnings } = Plan::new(request)?.draw(&[])?;
    let back =
        request.page.paper.explains_on_back().then(|| back_of(std::slice::from_ref(request), &Contents::default()));
    let sheet =
        Sheet { title: &title, size: layout.page_size, under: &under, drawing: &drawing, font, back: back.as_deref() };
    let pdf = write_page(&chart, &sheet);
    Ok(Map { pdf, layout, warnings })
}

/// The instructions of the page that explains these maps. They have the same chart, unit and language.
pub fn back_of(requests: &[MapRequest<'_>], contents: &Contents) -> Vec<u8> {
    let Some(first) = requests.first() else { return Vec::new() };
    let maps: Vec<_> = requests.iter().map(|request| (request.settings, request.page)).collect();
    let sites: Vec<&LandingSite> = requests.iter().flat_map(|request| request.sites).collect();
    draw_back(first.sheet, &sites, &maps, contents)
}

/// How far outside the map a site can be for its circles to reach it. None when they are not wanted.
pub fn off_map_km(settings: &GlideSettings, page: &PageSettings) -> Option<f64> {
    page.off_map.then(|| settings.largest_km())
}

fn arrange(request: &MapRequest<'_>) -> (Explained, Layout) {
    let MapRequest { sheet, sites, settings, page, .. } = *request;
    if page.paper.explains_on_back() {
        let key = Key::new(settings, page, request.explained_on, request.number);
        let layout = Layout::new(page, sheet, 0.0).clear_of_fold(sheet, &page.centre, sites).with_key(
            key.size,
            &page.centre,
            sites,
        );
        (Explained::Over(key), layout)
    } else {
        let legend = Legend::new(sheet, &sites.iter().collect::<Vec<_>>(), settings, page);
        let layout = Layout::new(page, sheet, legend.height);
        (Explained::Under(legend), layout)
    }
}

/// What a map will show, before it is drawn.
pub struct Plan<'a> {
    pub request: MapRequest<'a>,
    explained: Explained,
    scene: Scene<'a>,
    rings: Vec<Ring>,
    /// How far the ground of each site goes, when they share it.
    extents: Vec<Option<f64>>,
    /// Whether each site has its mark on the map, or an arrow because something of its circles or ground is there.
    named: Vec<bool>,
}

impl<'a> Plan<'a> {
    pub fn new(request: &MapRequest<'a>) -> Result<Self, Error> {
        let MapRequest { sites, settings, page, .. } = *request;
        page.check()?;
        if settings.glide_ratios().len() > RATIO_COLOURS.len() {
            let values = vec![("count", RATIO_COLOURS.len().into())];
            return Err(Error::new("a map shows at most {count} glide ratios", values));
        }
        let (explained, layout) = arrange(request);
        let scene = Scene::new(layout, sites, settings, page)?;
        let (rings, extents) = (scene.rings(), scene.extents());
        let mut named: Vec<bool> = (0..scene.sites.len()).map(|n| n < scene.on_map || extents[n].is_some()).collect();
        for ring in &rings {
            named[ring.site] = named[ring.site] || ring.is_seen_in(&scene.layout);
        }
        Ok(Self { request: *request, explained, scene, rings, extents, named })
    }

    /// Those that the key hides, and that nothing on the map names.
    fn hidden(&self) -> Vec<&'a LandingSite> {
        let layout = &self.scene.layout;
        let is_named =
            |site: &LandingSite| self.scene.sites.iter().zip(&self.named).any(|(&known, &on)| on && known == site);
        without_repeats(self.request.sites)
            .into_iter()
            .filter(|site| layout.hides(layout.from_geographic(site.lon, site.lat)) && !is_named(site))
            .collect()
    }

    /// Those where the chart has printed something over its map.
    fn under_panels(&self) -> Vec<&'a LandingSite> {
        let layout = &self.scene.layout;
        let is_under = |site: &&LandingSite| {
            let place = layout.from_geographic(site.lon, site.lat);
            layout.draws(place) && layout.panels().any(|panel| panel.holds(place))
        };
        without_repeats(self.request.sites).into_iter().filter(is_under).collect()
    }

    /// The sites that the map names, and those that its key hides.
    pub fn sites(&self) -> Vec<&'a LandingSite> {
        let named = self.scene.sites.iter().zip(&self.named).filter(|(_, named)| **named).map(|(site, _)| *site);
        named.chain(self.hidden()).collect()
    }

    /// A site whose code, at the SIA or in BASULM, is among these has the number of its chart before its name.
    pub fn draw(self, charts: &[(String, String)]) -> Result<Drawn, Error> {
        let MapRequest { chart, sheet, settings, page, .. } = self.request;
        let (scene, layout) = (&self.scene, &self.scene.layout);
        let mut warnings = Vec::new();
        let about = |template, site: &LandingSite| Message::new(template, vec![("site", site.name.as_str().into())]);
        for site in self.hidden() {
            warnings.push(about("{site}: under the text box, so it is not on the map", site));
        }
        for site in self.under_panels() {
            warnings.push(about("{site}: under the legend of the chart, so it is not on the map", site));
        }
        for site in scene.sites.iter().filter(|site| site.elevation_m.is_none()) {
            warnings.push(about("{site}: elevation unknown, no circles", site));
        }
        for (n, site) in scene.sites.iter().enumerate() {
            if self.named[n] && scene.grounds[n].as_ref().is_some_and(|ground| !ground.known) {
                warnings.push(about(
                    "{site}: the terrain file does not cover all of its circles, so they are cut there",
                    site,
                ));
            }
        }

        let lines_of = scene.territories.as_ref().filter(|_| page.draws_lines());
        let stretches = lines_of.map_or(Vec::new(), |shared| shared_stretches(layout, shared, settings));
        let mut canvas = Canvas::default();
        warnings.extend(self.draw_scene(&mut canvas, &stretches, charts));
        match &self.explained {
            Explained::Under(legend) => legend.draw(&mut canvas, layout, settings, page, scene.ruler),
            Explained::Over(key) => {
                if let Some(area) = layout.key {
                    key.draw(&mut canvas, area, page);
                }
            }
        }

        Ok(Drawn {
            chart: ChartForm::read(chart, sheet.page)?,
            title: title(page),
            under: place_chart(sheet, layout),
            drawing: canvas.into_content(),
            font: page.lettering.font(),
            layout: self.scene.layout,
            warnings,
        })
    }
}

/// Instructions that draw the chart where the map needs it.
fn place_chart(sheet: &ChartSheet, layout: &Layout) -> String {
    let (sin, cos) = sheet.turn.sin_cos();
    let zoom = sheet.metres_per_point() / layout.projected_per_point;
    let (east, north) = sheet.to_projected(-sheet.beside.0, sheet.height_pt + sheet.beside.1);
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
        layout: Layout,
        sites: &'a [LandingSite],
        settings: &'a GlideSettings,
        page: &'a PageSettings,
    ) -> Result<Self, Error> {
        let off_map_km = off_map_km(settings, page);
        let in_reach = |site: &&LandingSite| layout.is_in_reach(site, off_map_km);
        let (mut sites, outside): (Vec<_>, Vec<_>) = without_repeats(sites)
            .into_iter()
            .filter(in_reach)
            .partition(|site| layout.contains(layout.from_geographic(site.lon, site.lat)));
        let on_map = sites.len();
        sites.extend(outside);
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
                    contenders.push(contender(&layout, site, elevation_m, grounds[n].take()));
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
        Ok(Self { layout, settings, page, sites, on_map, grounds, numbers, territories, ruler })
    }

    fn rings(&self) -> Vec<Ring> {
        (0..self.sites.len())
            .into_par_iter()
            .flat_map_iter(|n| {
                let owns = |point| match (&self.territories, self.numbers[n]) {
                    (Some(territories), Some(number)) => territories.owns(number, self.layout.to_plane(point)),
                    _ => true,
                };
                rings_of(&self.layout, n, self.sites[n], self.settings, self.grounds[n].as_ref(), owns)
            })
            .collect()
    }

    /// How far the ground of each site goes on the map, when they share it.
    ///
    /// Nobody needs the extent of a site without circles: the search for it is the longest.
    fn extents(&self) -> Vec<Option<f64>> {
        let layout = &self.layout;
        (0..self.sites.len())
            .into_par_iter()
            .map(|n| {
                let on_map = |point| {
                    let point = layout.from_plane(point);
                    layout.contains(point) || layout.around > 0.0 && layout.draws(point)
                };
                self.territories.as_ref().zip(self.numbers[n])?.0.extent_km(self.numbers[n]?, on_map)
            })
            .collect()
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
        if own.iter().any(|ring| ring.circle.radius_km == around.radius_km && ring.shows_in(&self.layout)) {
            return None;
        }
        let lowest = self.settings.lowest_ratio();
        let kept = around.altitudes.iter().filter(|(ratio, _)| !lowest_only || *ratio == lowest).copied().collect();
        let mut row = vec![(format!("{}:", self.page.language.texts().whole), BLACK)];
        row.extend(altitudes(&Circle { altitudes: kept, ..around }, self.settings));
        Some(row)
    }
}

impl Plan<'_> {
    fn draw_scene(&self, canvas: &mut Canvas, stretches: &[Stretch], charts: &[(String, String)]) -> Vec<Message> {
        let (layout, page, rings) = (&self.scene.layout, self.scene.page, &self.rings);
        let (labels, places, warnings) = self.labels(stretches, charts);
        let drawn = layout.drawn();
        let frame = (drawn.left, drawn.bottom, drawn.width, drawn.height);
        canvas.save();
        canvas.clip(frame.0, frame.1, frame.2, frame.3);
        for panel in layout.panels() {
            canvas.clip_around(frame, &[panel.corners()]);
        }
        canvas.save();
        if !page.lettering.background {
            // A line through an altitude could make it look like another one.
            canvas.clip_around(frame, &places);
        }
        for (colour, width) in [(HALO, 3.2), (CIRCLE_COLOUR, 1.3)] {
            for ring in rings {
                // Where the lines are not circles, colours tell the glide ratios apart.
                canvas.dashes(if ring.partial && ring.is_round { &[1.5, 2.5] } else { &[] });
                // Each glide ratio has its own lines there, which can cross.
                canvas.line_colour(match &ring.circle.altitudes[..] {
                    [(ratio, _)] if colour == CIRCLE_COLOUR && ring.partial && !ring.is_round => {
                        ratio_colour(self.scene.settings, *ratio)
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
        self.scene.ruler.draw(canvas, layout, stretches);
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
    fn labels(&self, stretches: &[Stretch], charts: &[(String, String)]) -> (Canvas, Vec<Corners>, Vec<Message>) {
        let Scene { layout, settings, page, ruler, territories, sites, on_map, .. } = &self.scene;
        let mut canvas = Canvas::default();
        let mut placer = LabelPlacer::new(layout, page.lettering);
        let mut warnings = self.draw_marks_and_names(&mut canvas, &mut placer, charts);
        let marked = territories
            .as_ref()
            .map_or(Vec::new(), |territories| marked_points(layout, territories, stretches, settings, *ruler));
        // A circle has many places for its label, and these points only one.
        for point in &marked {
            placer.take_mark(point.place);
        }
        // Small circles have the fewest places for a label, so they choose first. Those from outside the map take what
        // is left.
        let mut in_order: Vec<&Ring> = self.rings.iter().collect();
        in_order.sort_by(|a, b| {
            (a.site >= *on_map).cmp(&(b.site >= *on_map)).then(a.circle.radius_km.total_cmp(&b.circle.radius_km))
        });
        for ring in in_order {
            if !draw_circle_labels(&mut canvas, &mut placer, ring, settings) {
                warnings.push(Message::new(
                    "{site}: no room for the altitudes on the {radius:g} km circle",
                    vec![("site", sites[ring.site].name.as_str().into()), ("radius", ring.circle.radius_km.into())],
                ));
            }
        }
        // Last, because the circles are needed on every map.
        let written = draw_marked_points(&mut canvas, &mut placer, &marked, stretches, settings);
        let without = ruler.label_the_others(&mut canvas, &mut placer, stretches, &written, settings);
        ruler.number_long_bars(&mut canvas, &mut placer, stretches, settings);
        warnings.extend(without.into_iter().map(|number| self.no_altitude(&stretches[number])));
        (canvas, placer.labels, warnings)
    }

    fn no_altitude(&self, stretch: &Stretch) -> Message {
        let [site, other] = stretch.line.sites.map(|wanted| {
            let n = self.scene.numbers.iter().position(|number| *number == Some(wanted));
            n.map_or("", |n| self.scene.sites[n].name.as_str())
        });
        let values = vec![("site", site.into()), ("other", other.into())];
        Message::new("{site} and {other}: no room for an altitude on the line between them", values)
    }

    fn draw_marks_and_names(
        &self,
        canvas: &mut Canvas,
        placer: &mut LabelPlacer<'_>,
        charts: &[(String, String)],
    ) -> Vec<Message> {
        let Scene { layout, settings, page, sites, on_map, grounds, numbers, territories, .. } = &self.scene;
        let places: Vec<(f64, f64)> = sites.iter().map(|site| layout.from_geographic(site.lon, site.lat)).collect();
        for (site, &place) in sites.iter().zip(&places).take(*on_map) {
            draw_site_mark(canvas, site.kind, place);
            placer.take_mark(place);
        }
        let mut warnings = Vec::new();
        for (n, site) in sites.iter().enumerate() {
            let is_outside = n >= *on_map;
            let mut rows = vec![name_row(site, settings)];
            let code = vac::code_of(site).or_else(|| basulm::code_of(site));
            let chart =
                charts.iter().find(|(known, _)| Some(known.as_str()) == code).map(|(_, number)| number.as_str());
            let own: Vec<&Ring> = self.rings.iter().filter(|ring| ring.site == n).collect();
            let about = |template| Message::new(template, vec![("site", site.name.as_str().into())]);
            // That a neighbour needs less everywhere is only worth a word about a site that is on the map.
            if let Some(ground) = grounds[n].as_ref().filter(|_| own.is_empty()) {
                if !is_outside || page.overlap {
                    warnings.push(no_circles(site, ground));
                }
            } else if territories.is_some() && numbers[n].is_some() {
                match self.extents[n] {
                    None if is_outside => {}
                    None => {
                        warnings.push(about("{site}: no circles, because sites nearby need less altitude everywhere"));
                    }
                    Some(extent) => rows.extend(self.scene.whole_area(site, extent, &own, grounds[n].is_some())),
                }
            }
            let has_room = if !is_outside {
                draw_site_name(canvas, placer, places[n], &rows, chart)
            } else if self.named[n] {
                draw_arrow(canvas, placer, places[n], &rows, chart, page.language.texts().away)
            } else {
                true
            };
            if !has_room {
                warnings.push(about("{site}: no room for its name, which may cover another label"));
            }
        }
        warnings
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

/// Name a site outside the map, beside an arrow towards it at the nearest place of the edge that is free. Its name has
/// the distance from there: nobody must take the arrow for the site. False when there is no room.
fn draw_arrow(
    canvas: &mut Canvas,
    placer: &mut LabelPlacer<'_>,
    site: (f64, f64),
    rows: &[Row],
    chart: Option<&str>,
    away: &str,
) -> bool {
    let layout = placer.layout;
    let edge = layout.edge_places(site, ARROW);
    let Some(&nearest) = edge.first() else { return false };
    let rows_at = |(x, y): (f64, f64)| {
        // Rounded up, as the altitudes are.
        let distance = ((x - site.0).hypot(y - site.1) * layout.metres_per_point / 1000.0).ceil();
        let mut rows = rows.to_vec();
        rows[0].push((fill(away, &[("distance", (distance as usize).into())]), BLACK));
        rows
    };
    let is_near = |place: &(f64, f64)| (place.0 - nearest.0).hypot(place.1 - nearest.1) <= ARROW_MOVE;
    let free = edge.iter().copied().filter(|place| is_near(place) && placer.is_free(*place, ARROW)).find(|&place| {
        let rows = rows_at(place);
        let label = Label::new(&rows, placer.lettering, place).numbered(chart, CHART_NUMBER);
        label.beside(NAME_GAP).iter().any(|label| placer.fits(label, None))
    });
    let place = free.unwrap_or(nearest);
    let angle = (site.1 - place.1).atan2(site.0 - place.0);
    let corner = |along: f64, aside: f64| {
        let (sin, cos) = angle.sin_cos();
        (place.0 + along * cos - aside * sin, place.1 + along * sin + aside * cos)
    };
    canvas.line_colour(Colour::WHITE);
    canvas.fill_colour(CIRCLE_COLOUR);
    canvas.line_width(0.8);
    canvas.polygon(
        &[corner(ARROW, 0.0), corner(-0.7 * ARROW, 0.7 * ARROW), corner(-0.7 * ARROW, -0.7 * ARROW)],
        Paint::Both,
    );
    placer.take_disc(place, ARROW);
    draw_site_name(canvas, placer, place, &rows_at(place), chart)
}

#[cfg(test)]
mod tests {
    use super::super::layout::tests::{page, sheet};
    use super::*;
    use crate::glide::Unit;
    use crate::sites::SiteKind;

    #[test]
    fn a_site_under_the_legend_of_the_chart_is_not_named() {
        let site = LandingSite {
            name: "Montagne Noire".to_owned(),
            code: String::new(),
            lat: 43.40638,
            lon: 1.98917,
            elevation_m: Some(447.0),
            kind: SiteKind::GlidingAirfield,
            description: String::new(),
            source: String::new(),
        };
        let settings = GlideSettings::new(&[10.0], &[10.0], 300.0, Unit::Metres).unwrap();
        let (page, sites) = (page(), [site]);
        let (x, y) = {
            let (east, north) = sheet().projection.forward(sites[0].lon, sites[0].lat);
            sheet().to_page(east, north)
        };
        let covered = ChartSheet { panels: vec![[x - 20.0, y - 20.0, x + 20.0, y + 20.0]], ..sheet() };
        for (sheet, is_named) in [(&sheet(), true), (&covered, false)] {
            let request = MapRequest {
                chart: "unread.pdf".as_ref(),
                sheet,
                sites: &sites,
                settings: &settings,
                page: &page,
                explained_on: None,
                number: None,
            };
            let plan = Plan::new(&request).unwrap();
            assert_eq!((plan.sites().len(), plan.under_panels().len()), if is_named { (1, 0) } else { (0, 1) });
        }
    }
}
