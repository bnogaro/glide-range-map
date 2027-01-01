//! The steps to place an unknown chart: find a few airfields on it, and click on each of them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    Align, Button, Color32, ColorImage, Context, CursorIcon, Id, Image, Layout, Modal, RichText, Sense, Spinner,
    Stroke, TextEdit, TextStyle, TextureHandle, Ui,
};

use super::files::Chart;
use super::widgets::{Chooser, FIELD_MARGIN, Zoomed, cross, title, toggle};
use super::{App, Event, card, image, look, texture};
use crate::library::{Library, Placed, keep_placed};
use crate::messages::{Error, Message};
use crate::pdf::Pages;
use crate::placement::{ControlPoint, MIN_POINTS, Placement, TOLERANCE_MM, parse_degrees, place, points_needed};
use crate::preview::Paper;
use crate::sites::LandingSite;

/// The overview is for finding an airfield, the detail for clicking exactly on it.
const OVERVIEW_PIXELS: f64 = 3000.0;
const DETAIL_POINTS: f64 = 120.0;
const DETAIL_PIXELS: f64 = 720.0;
const MARK: eframe::egui::Color32 = eframe::egui::Color32::from_rgb(0xB0, 0x00, 0x9A);

/// What a thread has prepared. The number tells whether it is still wanted.
pub(super) enum Loaded {
    Page { page: usize, content: Result<(Arc<Vec<u8>>, ColorImage), Error> },
    Detail { number: usize, picture: Result<ColorImage, Error> },
}

/// What the next click is.
#[derive(Clone)]
struct Target {
    name: String,
    lon: f64,
    lat: f64,
}

/// The surroundings of a point of the page, much larger.
struct Detail {
    left: f64,
    top: f64,
    picture: Option<TextureHandle>,
}

/// One chart being placed.
pub(super) struct Placing {
    source: PathBuf,
    pages: Arc<Mutex<Pages>>,
    sizes: Vec<(f64, f64)>,
    page: usize,
    title: String,
    /// The page on its own, as it will be kept: what is clicked on is what will be printed.
    content: Option<Arc<Vec<u8>>>,
    overview: Option<TextureHandle>,
    zoom: f32,
    points: Vec<ControlPoint>,
    target: Option<Target>,
    detail: Option<Detail>,
    details: usize,
    latitude: String,
    longitude: String,
    pub saving: bool,
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

impl Placing {
    pub fn new(source: &Path, pages: Pages) -> Self {
        let sizes = pages.sizes.clone();
        // Usually the largest page. On a two-sided chart, the first side is the cover and the key.
        let area = |page: &usize| (sizes[*page].0 * sizes[*page].1).round() as i64;
        let page = (0..sizes.len()).max_by_key(area).unwrap_or(0);
        Self {
            source: source.to_owned(),
            pages: Arc::new(Mutex::new(pages)),
            page,
            title: stem(source).replace('_', " "),
            sizes,
            content: None,
            overview: None,
            zoom: 1.0,
            points: Vec::new(),
            target: None,
            detail: None,
            details: 0,
            latitude: String::new(),
            longitude: String::new(),
            saving: false,
        }
    }

    fn size(&self) -> (f64, f64) {
        self.sizes[self.page]
    }

    fn placement(&self) -> Option<Placement> {
        place(&self.points, self.size())
    }

    /// Work for a thread: the chosen page, and its picture.
    pub fn load(&self) -> impl FnOnce() -> Option<Event> + Send + use<> {
        let (pages, page, title) = (Arc::clone(&self.pages), self.page, self.title.clone());
        move || {
            let content = pages.lock().unwrap_or_else(PoisonError::into_inner).extract(page, &title);
            let content =
                content.map(Arc::new).ok_or_else(|| Error::plain("the picture of the map could not be drawn"));
            let content = content.and_then(|content| {
                let picture = Paper::open(Arc::clone(&content))?.overview(OVERVIEW_PIXELS)?;
                Ok((content, image(&picture)))
            });
            Some(Event::Placing(Loaded::Page { page, content }))
        }
    }

    pub fn receive(&mut self, ctx: &Context, loaded: Loaded) -> Result<(), Error> {
        match loaded {
            Loaded::Page { page, content } if page == self.page => {
                let (content, picture) = content?;
                self.content = Some(content);
                self.overview = Some(texture(ctx, "overview", picture));
            }
            Loaded::Detail { number, picture } if number == self.details => {
                if let Some(detail) = &mut self.detail {
                    detail.picture = Some(texture(ctx, "detail", picture?));
                }
            }
            // Another one was chosen meanwhile.
            _ => {}
        }
        Ok(())
    }

    fn turn_to(&mut self, page: usize) {
        self.page = page;
        self.points.clear();
        (self.content, self.overview, self.target, self.detail) = (None, None, None, None);
    }

    /// Show the surroundings of a point of the page, to click exactly on the symbol. Work for a thread.
    fn zoom_in(&mut self, x: f64, y: f64) -> Option<impl FnOnce() -> Option<Event> + Send + use<>> {
        let content = Arc::clone(self.content.as_ref()?);
        let (left, top) = (x - DETAIL_POINTS / 2.0, y - DETAIL_POINTS / 2.0);
        self.detail = Some(Detail { left, top, picture: None });
        self.details += 1;
        let number = self.details;
        Some(move || {
            let side = (DETAIL_PIXELS, DETAIL_PIXELS);
            let picture =
                Paper::open(content).and_then(|paper| paper.part((left, top), side, DETAIL_PIXELS / DETAIL_POINTS));
            Some(Event::Placing(Loaded::Detail { number, picture: picture.map(|picture| image(&picture)) }))
        })
    }

    /// The target is here, in points of the page.
    fn found(&mut self, x: f64, y: f64) {
        self.detail = None;
        if let Some(Target { name, lon, lat }) = self.target.take() {
            self.points.push(ControlPoint { name, lon, lat, x, y });
        }
    }

    /// Sites not clicked yet. Once the chart is roughly placed, only those on it.
    fn candidates<'a>(&self, sites: &'a [LandingSite]) -> Vec<&'a LandingSite> {
        let sheet = self.placement().map(|placement| placement.sheet("", self.size()));
        let is_new =
            |site: &LandingSite| !self.points.iter().any(|point| (point.lon, point.lat) == (site.lon, site.lat));
        let is_on = |site: &LandingSite| sheet.as_ref().is_none_or(|sheet| sheet.shows(site.lon, site.lat));
        let mut found: Vec<&LandingSite> = sites.iter().filter(|site| is_new(site) && is_on(site)).collect();
        found.sort_by(|one, other| one.name.cmp(&other.name));
        found
    }

    /// Work for a thread: keep the chart with its position.
    fn finish(&mut self, library: Library) -> Option<impl FnOnce() -> Option<Event> + Send + use<>> {
        let placement = self.placement().filter(|placement| placement.problem().is_none())?;
        let content = Arc::clone(self.content.as_ref()?);
        self.saving = true;
        let name = format!("{}.pdf", stem(&self.source));
        let title = self.title.trim();
        let title = if title.is_empty() { stem(&self.source) } else { title.to_owned() };
        let (sheet, points) = (placement.sheet(&title, self.size()), self.points.clone());
        Some(move || {
            let placed = Placed { sheet, crs: &placement.crs, points: &points };
            let kept = keep_placed(&library, &content, &name, &placed).and_then(|()| Chart::kept(&library, name));
            Some(Event::Placed(kept))
        })
    }
}

impl App {
    pub(super) fn show_placing(&mut self, ui: &mut Ui) {
        // Taken out, so that the window can still be asked for its words.
        let Some(mut placing) = self.placing.take() else { return };
        if self.place(ui, &mut placing) {
            self.placing = Some(placing);
        }
    }

    /// False when the user gives up.
    fn place(&mut self, ui: &mut Ui, placing: &mut Placing) -> bool {
        let mut goes_on = true;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading(self.say("Place the chart"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    goes_on = !ui.button(self.say("Cancel")).clicked();
                });
            });
            let steps = "This chart is new here. Show at least {count} places on it, far from each other.";
            ui.label(self.say_with(steps, "count", MIN_POINTS));
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(self.say("Name of the chart, with its edition"));
                ui.add(TextEdit::singleline(&mut placing.title).margin(FIELD_MARGIN).desired_width(320.0))
                    .labelled_by(label.id);
                if placing.sizes.len() > 1 {
                    let mut page = placing.page;
                    let name = |page: usize| self.say_with("Page {number}", "number", page + 1);
                    let pages: Vec<_> = (0..placing.sizes.len()).map(|page| (page, name(page))).collect();
                    toggle(ui, &mut page, &pages, 90.0 * pages.len() as f32);
                    if page != placing.page {
                        placing.turn_to(page);
                        self.start(ui.ctx(), placing.load());
                    }
                }
            });
            self.choose_target(ui, placing);
            self.progress(ui, placing);
        });
        self.overview(ui, placing);
        self.detail(ui.ctx(), placing);
        goes_on
    }

    // What to click next

    fn choose_target(&mut self, ui: &mut Ui, placing: &mut Placing) {
        if self.shot.outcome.sites.is_empty() {
            ui.colored_label(look::ORANGE, self.say("Add a site file to choose places by name."));
        }
        let sites = std::mem::take(&mut self.shot.outcome.sites);
        let candidates = placing.candidates(&sites);
        let names: Vec<&str> = candidates.iter().map(|site| site.name.as_str()).collect();
        let mut target = None;
        let mut use_point = false;
        ui.horizontal_wrapped(|ui| {
            // Every part is a name with its field below, so that they stand on one line.
            let part = |ui: &mut Ui, width: f32, inside: &mut dyn FnMut(&mut Ui)| {
                ui.allocate_ui([width, 56.0].into(), |ui| ui.vertical(|ui| inside(ui)));
            };
            part(ui, 270.0, &mut |ui| {
                let chooser = Chooser {
                    name: &self.say("Site to find on the chart"),
                    chosen: placing.target.as_ref().map_or("", |target| target.name.as_str()),
                    search: &self.say("Type to search"),
                    nothing: &self.say("Nothing found"),
                };
                let site = chooser.show(ui, &names).map(|chosen| candidates[chosen]);
                target = site.map(|site| Target { name: site.name.clone(), lon: site.lon, lat: site.lat });
            });
            part(ui, 185.0, &mut |ui| {
                ui.add_space(33.0);
                ui.label(self.say("or a point of the grid:"));
            });
            for (name, text) in [("Latitude", &mut placing.latitude), ("Longitude", &mut placing.longitude)] {
                part(ui, 80.0, &mut |ui| {
                    let label = title(ui, &self.say(name));
                    let field = TextEdit::singleline(text).hint_text("43°30'").margin(FIELD_MARGIN).desired_width(80.0);
                    ui.add(field).labelled_by(label.id);
                });
            }
            part(ui, 130.0, &mut |ui| {
                ui.add_space(26.0);
                use_point = ui.button(self.say("Use this point")).clicked();
            });
            if use_point {
                let read = |text: &str, limit| parse_degrees(text, limit);
                match read(&placing.latitude, 90.0).and_then(|lat| Ok((read(&placing.longitude, 180.0)?, lat))) {
                    Ok((lon, lat)) => {
                        target = Some(Target { name: format!("{} {}", placing.latitude, placing.longitude), lon, lat });
                    }
                    Err(error) => self.notice = Some((error.message(), true)),
                }
            }
        });
        self.shot.outcome.sites = sites;
        if let Some(target) = target {
            self.aim(ui.ctx(), placing, target);
        }
        // Always there, so that the chart does not move just before it is clicked.
        let text = placing.target.as_ref().map_or_else(
            || self.say("Choose a site, click near it on the chart, then click exactly on its symbol."),
            |target| self.say_with("Now click near {name} on the chart.", "name", target.name.as_str()),
        );
        ui.label(RichText::new(text).font(look::bold(14.0)).color(look::ACCENT));
    }

    fn aim(&mut self, ctx: &Context, placing: &mut Placing, target: Target) {
        self.notice = None;
        // Two points are enough to know roughly where the next one is.
        if let Some(sheet) = placing.placement().map(|placement| placement.sheet("", placing.size())) {
            let (east, north) = sheet.projection.forward(target.lon, target.lat);
            if sheet.holds(east, north) {
                let (x, y) = sheet.to_page(east, north);
                placing.zoom_in(x, y).into_iter().for_each(|work| self.start(ctx, work));
            } else {
                let name = vec![("name", target.name.as_str().into())];
                self.notice = Some((Message::new("{name} should be outside this chart", name), true));
            }
        }
        placing.target = Some(target);
    }

    // The chart

    fn overview(&mut self, ui: &mut Ui, placing: &mut Placing) {
        let Some(overview) = &placing.overview else {
            ui.horizontal(|ui| {
                ui.add(Spinner::new());
                ui.label(self.say("Reading the chart…"));
            });
            return;
        };
        let per_point = f64::from(overview.resolution_vec2().x) / placing.sizes[placing.page].0;
        let name = self.say("Map");
        let view = Zoomed { name: &name, picture: overview, zoom: &mut placing.zoom, is_clickable: true };
        let points = &placing.points;
        let names = self.zoom_names();
        let clicked = view.show(ui, names.each_ref().map(String::as_str), |ui, place| {
            for point in points {
                let centre = place(point.x * per_point, point.y * per_point);
                ui.painter().circle_stroke(centre, 9.0, Stroke::new(3.0, MARK));
            }
        });
        let Some((x, y)) = clicked else { return };
        if placing.target.is_some() {
            placing.zoom_in(x / per_point, y / per_point).into_iter().for_each(|work| self.start(ui.ctx(), work));
        } else {
            self.notice = Some((Message::plain("Choose a site first"), true));
        }
    }

    fn detail(&self, ctx: &Context, placing: &mut Placing) {
        let (Some(detail), Some(target)) = (&placing.detail, &placing.target) else { return };
        let mut found = None;
        let shown = Modal::new(Id::unique("detail")).show(ctx, |ui| {
            let text = "Click exactly on the middle of the symbol of {name}.";
            let text = self.say_with(text, "name", target.name.as_str());
            ui.label(RichText::new(&text).font(look::bold(14.0)));
            let side = (ctx.content_rect().height() * 0.75).min(DETAIL_PIXELS as f32);
            if let Some(picture) = &detail.picture {
                let image = Image::from_texture(picture).fit_to_exact_size([side, side].into());
                let image = ui.add(image.alt_text(text).sense(Sense::click())).on_hover_cursor(CursorIcon::Crosshair);
                let line = Stroke::new(1.0, MARK);
                if let Some(pointer) = image.hover_pos() {
                    ui.painter().hline(image.rect.x_range(), pointer.y, line);
                    ui.painter().vline(pointer.x, image.rect.y_range(), line);
                }
                if let Some(place) = image.interact_pointer_pos().filter(|_| image.clicked()) {
                    let points = |pixels: f32| f64::from(pixels / side) * DETAIL_POINTS;
                    let from_corner = place - image.rect.min;
                    found = Some((detail.left + points(from_corner.x), detail.top + points(from_corner.y)));
                }
            } else {
                ui.allocate_ui([side, side].into(), |ui| ui.centered_and_justified(|ui| ui.add(Spinner::new())));
            }
            ui.button(self.say("It is not here")).clicked()
        });
        if let Some((x, y)) = found {
            placing.found(x, y);
        } else if shown.inner || shown.should_close() {
            placing.detail = None;
        }
    }

    // How good it is

    fn progress(&mut self, ui: &mut Ui, placing: &mut Placing) {
        let placement = placing.placement();
        let mut forgotten = None;
        let points = |ui: &mut Ui| {
            for (number, point) in placing.points.iter().enumerate() {
                let mut text = LayoutJob::default();
                let font = TextStyle::Body.resolve(ui.style());
                text.append(&point.name, 0.0, TextFormat::simple(font.clone(), ui.visuals().text_color()));
                if let Some(error) = placement.as_ref().and_then(|placement| placement.errors_mm[number]) {
                    let colour = if error > TOLERANCE_MM { look::RED } else { look::GREEN };
                    let error = self.say_with("{error} mm off", "error", format!("{error:.1}"));
                    text.append(&error, 8.0, TextFormat::simple(font, colour));
                }
                // The cross stays on the same line as its point.
                let text = ui.painter().layout_job(text);
                ui.allocate_ui([text.size().x + 50.0, text.size().y].into(), |ui| {
                    ui.horizontal(|ui| {
                        if cross(ui, &self.say_with("Remove {name}", "name", point.name.as_str())) {
                            forgotten = Some(number);
                        }
                        ui.label(text);
                    });
                });
            }
        };
        if !placing.points.is_empty() {
            ui.horizontal_wrapped(points);
        }
        if let Some(placement) = &placement {
            let scale = thousands(placement.printed_scale(&placing.points));
            let text = "Scale found: 1:{scale}. Compare it with the one printed on the chart.";
            ui.label(self.say_with(text, "scale", scale));
        }
        let problem = match &placement {
            Some(placement) => placement.problem(),
            None => Some(points_needed(placing.points.len())),
        };
        if let Some(problem) = problem {
            ui.colored_label(look::ORANGE, self.tell(&problem));
        } else {
            let text = RichText::new(self.say("Use this chart")).font(look::bold(14.0)).color(Color32::WHITE);
            let button = Button::new(text).fill(look::ACCENT).stroke(Stroke::NONE);
            if ui.add_enabled(!placing.saving, button).clicked() {
                placing.finish(self.library.clone()).into_iter().for_each(|work| self.start(ui.ctx(), work));
            }
        }
        if let Some(number) = forgotten {
            placing.points.remove(number);
        }
    }
}

/// A whole number that is easy to read: 250 000.
fn thousands(number: f64) -> String {
    let digits = format!("{number:.0}");
    let mut text = String::new();
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place) % 3 == 0 {
            text.push('\u{a0}');
        }
        text.push(digit);
    }
    text
}
