//! Draws the map of a form, as the PDF to print and as a picture of that same PDF to show.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::Page as PdfPage;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};
use jiff::civil::Date;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

use crate::booklet::{Booklet, Extras, Page, PlacedMap, make_booklet};
use crate::charts::{ChartSheet, file_digest, identify_chart};
use crate::form::{Form, load_sites};
use crate::glide::GlideSettings;
use crate::internet::Internet;
use crate::library::{Library, read_placed};
use crate::messages::{Error, Message};
use crate::render::{Centre, ExplainedOn, Layout, Map, MapRequest, PageSettings, off_map_km, render_map};
use crate::sites::LandingSite;

/// Pixels per point: the chart's small print stays readable when zoomed in.
pub const PICTURE_SCALE: f64 = 2.0;
const PICTURE_QUALITY: u8 = 88;

pub struct Drawing {
    /// The whole file.
    pub pdf: Arc<Vec<u8>>,
    /// Of that same file: what is seen is what prints.
    pub picture: Picture,
    pub layout: Layout,
    pub centre: Centre,
    /// Every site in the frame, also those that are switched off. With circles from outside the map, also the sites close
    /// enough for them.
    pub in_frame: Vec<LandingSite>,
    /// When it is one. The layout is then that of its first map.
    pub booklet: Option<OpenBooklet>,
}

impl Drawing {
    /// Longitude and latitude of a pixel of the picture, or None outside the map.
    pub fn point_at(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let point = (x / PICTURE_SCALE, self.layout.page_size.1 - y / PICTURE_SCALE);
        self.layout.contains(point).then(|| self.layout.to_geographic(point.0, point.1))
    }
}

pub struct Outcome {
    pub sites: Vec<LandingSite>,
    pub warnings: Vec<Message>,
    /// None when a chart or sites are still missing.
    pub drawing: Option<Drawing>,
    /// Seconds spent in each stage, for the benchmark.
    pub stages: Vec<(&'static str, f64)>,
}

/// Everything that a map is made of.
struct Ready {
    chart: PathBuf,
    sheet: Arc<ChartSheet>,
    settings: GlideSettings,
    page: PageSettings,
    /// Those that are switched on.
    drawn: Vec<LandingSite>,
}

impl Ready {
    fn request<'a>(&'a self, settings: &'a GlideSettings, page: &'a PageSettings) -> MapRequest<'a> {
        MapRequest {
            chart: &self.chart,
            sheet: &self.sheet,
            sites: &self.drawn,
            settings,
            page,
            explained_on: ExplainedOn::Back,
        }
    }
}

struct Stages {
    done: Vec<(&'static str, f64)>,
    start: Instant,
}

impl Stages {
    fn new() -> Self {
        Self { done: Vec::new(), start: Instant::now() }
    }

    fn end(&mut self, name: &'static str) {
        self.done.push((name, self.start.elapsed().as_secs_f64()));
        self.start = Instant::now();
    }
}

/// The sites, what is wrong with their files, and the rest when nothing is missing.
type Prepared = (Vec<LandingSite>, Vec<Message>, Option<Ready>);

fn prepare(form: &Form, library: &Library, created: Date, stages: &mut Stages) -> Result<Prepared, Error> {
    let (sites, mut warnings) = load_sites(form, library);
    stages.end("read_sites");
    if form.chart.is_empty() || sites.is_empty() {
        return Ok((sites, warnings, None));
    }
    let chart = library.file_path(&form.chart);
    let sheet = match known_chart(&chart) {
        Err(error) if error.is_missing_file() => {
            let values = vec![("file", form.chart.as_str().into())];
            warnings.push(Message::new("{file}: this file is missing, add it again", values));
            return Ok((sites, warnings, None));
        }
        found => found?,
    };
    stages.end("identify_chart");
    let settings = form.glide_settings()?;
    let centre = form.centre(&sites, &sheet).ok_or_else(|| Error::plain("no site to put at the centre of the map"))?;
    let page = form.page_settings(library, centre, created)?;
    let drawn = sites.iter().filter(|site| form.draws(site)).cloned().collect();
    Ok((sites, warnings, Some(Ready { chart, sheet, settings, page, drawn })))
}

/// The sites that are on one of these maps. The remarks about others, as from a file for all of France, are dropped.
///
/// Each map comes with the reach of the sites outside it, when their circles are drawn too.
fn in_frame(sites: &[LandingSite], maps: &[(&Layout, Option<f64>)], warnings: &mut Vec<Message>) -> Vec<LandingSite> {
    let is_in = |site: &&LandingSite| maps.iter().any(|(layout, off_map_km)| layout.is_in_reach(site, *off_map_km));
    let found: Vec<LandingSite> = sites.iter().filter(is_in).cloned().collect();
    warnings.retain(|warning| warning.text_of("site").is_none_or(|name| found.iter().any(|site| site.name == name)));
    found
}

/// The map of a form, on its own sheet.
pub fn draw(form: &Form, library: &Library, created: Date) -> Result<Outcome, Error> {
    let mut stages = Stages::new();
    let (sites, mut warnings, ready) = prepare(form, library, created, &mut stages)?;
    let Some(ready) = ready else { return Ok(Outcome { sites, warnings, drawing: None, stages: stages.done }) };
    let Map { pdf, layout, warnings: more_warnings } = render_map(&ready.request(&ready.settings, &ready.page))?;
    let in_frame = in_frame(&sites, &[(&layout, off_map_km(&ready.settings, &ready.page))], &mut warnings);
    warnings.extend(more_warnings);
    stages.end("write_pdf");
    let pdf = Arc::new(pdf);
    let picture = Paper::open(Arc::clone(&pdf))?.picture()?;
    stages.end("make_picture");
    let drawing = Drawing { pdf, picture, layout, centre: ready.page.centre, in_frame, booklet: None };
    Ok(Outcome { sites, warnings, drawing: Some(drawing), stages: stages.done })
}

/// What to show of a booklet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// One of its maps, from 0.
    Map(usize),
    Opening(usize),
}

/// The booklet of a form, with a picture of one of its openings.
pub fn draw_booklet(
    form: &Form,
    library: &Library,
    created: Date,
    internet: &dyn Internet,
    shown: Shown,
) -> Result<Outcome, Error> {
    let mut stages = Stages::new();
    let (sites, mut warnings, ready) = prepare(form, library, created, &mut stages)?;
    let Some(ready) = ready else { return Ok(Outcome { sites, warnings, drawing: None, stages: stages.done }) };
    let checklists = form.checklists(library)?;
    let maps = form.booklet_maps(ready.settings.clone(), ready.page.clone())?;
    let requests: Vec<MapRequest<'_>> = maps.iter().map(|(settings, page)| ready.request(settings, page)).collect();
    let extras = Extras { vac: form.booklet.vac, checklists: &checklists, kept: Some(&library.vac()) };
    let Booklet { pdf, pages, maps: placed, warnings: more_warnings } = make_booklet(&requests, extras, internet)?;
    let reached: Vec<(&Layout, Option<f64>)> =
        placed.iter().zip(&maps).map(|(map, (settings, page))| (&map.layout, off_map_km(settings, page))).collect();
    let in_frame = in_frame(&sites, &reached, &mut warnings);
    warnings.extend(more_warnings);
    stages.end("write_pdf");
    let pdf = Arc::new(pdf);
    let layout = placed[0].layout.clone();
    let mut open = OpenBooklet { pages, maps: placed, opening: 0 };
    open.opening = match shown {
        Shown::Map(number) => open.maps.get(number).unwrap_or(&open.maps[0]).first_page.div_ceil(2),
        Shown::Opening(opening) => opening.min(open.openings() - 1),
    };
    let picture = open.picture(&pdf, open.opening)?;
    stages.end("make_picture");
    let drawing = Drawing { pdf, picture, layout, centre: ready.page.centre, in_frame, booklet: Some(open) };
    Ok(Outcome { sites, warnings, drawing: Some(drawing), stages: stages.done })
}

/// A booklet as it lies open: its first page alone, then two pages at a time.
#[derive(Clone)]
pub struct OpenBooklet {
    pub pages: Vec<Page>,
    pub maps: Vec<PlacedMap>,
    /// The one in the picture.
    pub opening: usize,
}

impl OpenBooklet {
    pub fn openings(&self) -> usize {
        self.pages.len() / 2 + 1
    }

    /// The pages that are seen together, from 0.
    pub fn pages_at(&self, opening: usize) -> std::ops::Range<usize> {
        (2 * opening).saturating_sub(1)..(2 * opening + 1).min(self.pages.len())
    }

    /// All pages have the same, in points.
    fn page_size(&self) -> (f64, f64) {
        self.maps[0].layout.one_page()
    }

    /// The maps that are there.
    fn maps_at(&self, opening: usize) -> impl Iterator<Item = (usize, &PlacedMap)> {
        let pages = self.pages_at(opening);
        self.maps.iter().enumerate().filter(move |(_, map)| pages.contains(&map.first_page))
    }

    pub fn has_map_at(&self, opening: usize) -> bool {
        self.maps_at(opening).next().is_some()
    }

    /// Whether the reader turns the booklet there.
    fn is_turned_at(&self, opening: usize) -> bool {
        self.maps_at(opening).any(|(_, map)| map.layout.is_turned())
    }

    /// The pages side by side, upright for who reads them.
    pub fn picture(&self, pdf: &Arc<Vec<u8>>, opening: usize) -> Result<Picture, Error> {
        let paper = Paper::open(Arc::clone(pdf))?;
        let pages: Vec<Picture> =
            self.pages_at(opening).map(|page| paper.after_the_cut(page, self.page_size())).collect::<Result<_, _>>()?;
        let picture = beside(&pages);
        Ok(if self.is_turned_at(opening) { turned(&picture) } else { picture })
    }

    /// The map at a pixel of that picture, by its number, with where it is on the page of the map. None beside a map.
    pub fn point_at(&self, opening: usize, (x, y): (f64, f64)) -> Option<(usize, (f64, f64))> {
        let (x, y) = (x / PICTURE_SCALE, y / PICTURE_SCALE);
        let page = self.page_size();
        // From the bottom left of the pages as they are printed.
        let (x, y) = if self.is_turned_at(opening) { (y, x) } else { (x, page.1 - y) };
        let first = self.pages_at(opening).start;
        self.maps_at(opening).find_map(|(number, map)| {
            let left = (map.first_page - first) as f64 * page.0;
            let is_on_page = x >= left && (map.layout.is_facing() || x < left + page.0);
            let point = is_on_page.then(|| map.on_map((x - left, y)))?;
            map.layout.contains(point).then_some((number, point))
        })
    }
}

/// Pages of the same height, from left to right.
fn beside(pages: &[Picture]) -> Picture {
    let (width, height) = (pages.iter().map(|page| page.width).sum(), pages.iter().map(|page| page.height).max());
    let height = height.unwrap_or(0);
    let mut rgba = Vec::with_capacity(4 * width * height);
    for row in 0..height {
        for page in pages {
            rgba.extend_from_slice(&page.rgba[4 * row * page.width..][..4 * page.width]);
        }
    }
    Picture { width, height, rgba }
}

/// A quarter turn to the right.
fn turned(picture: &Picture) -> Picture {
    let (width, height) = (picture.height, picture.width);
    let mut rgba = Vec::with_capacity(picture.rgba.len());
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&picture.rgba[4 * ((picture.height - 1 - x) * picture.width + y)..][..4]);
        }
    }
    Picture { width, height, rgba }
}

struct Known {
    path: PathBuf,
    modified: Option<SystemTime>,
    size: u64,
    sheet: Arc<ChartSheet>,
}

static LAST: Mutex<Option<Known>> = Mutex::new(None);

/// The position of a chart. Its whole file must be read to know it, so this is done only when the file changes.
pub fn known_chart(path: &Path) -> Result<Arc<ChartSheet>, Error> {
    let status = std::fs::metadata(path).map_err(Error::on(path))?;
    let (modified, size) = (status.modified().ok(), status.len());
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(known) = &*last
        && (known.path.as_path(), known.modified, known.size) == (path, modified, size)
    {
        return Ok(Arc::clone(&known.sheet));
    }
    let digest = file_digest(path)?;
    let sheet = Arc::new(identify_chart(path, &digest).or_else(|error| read_placed(path, &digest).ok_or(error))?);
    *last = Some(Known { path: path.to_owned(), modified, size, sheet: Arc::clone(&sheet) });
    Ok(sheet)
}

/// Pixels with red, green, blue and an opacity that is always full.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn write_jpeg(&self, path: &Path) -> Result<(), Error> {
        let mut encoder = Encoder::new_file(path, PICTURE_QUALITY).map_err(|_| not_drawn())?;
        encoder.set_sampling_factor(SamplingFactor::F_2_2);
        encoder.encode(&self.rgba, self.width as u16, self.height as u16, ColorType::Rgba).map_err(|_| not_drawn())
    }
}

fn not_drawn() -> Error {
    Error::plain("the picture of the map could not be drawn")
}

/// The pages of a file, ready to be drawn at any size.
pub struct Paper(Pdf);

impl Paper {
    pub fn open(pdf: Arc<Vec<u8>>) -> Result<Self, Error> {
        let pdf = Pdf::new(pdf).map_err(|_| not_drawn())?;
        if pdf.pages().is_empty() { Err(not_drawn()) } else { Ok(Self(pdf)) }
    }

    fn page(&self, number: usize) -> Result<&PdfPage<'_>, Error> {
        self.0.pages().get(number).ok_or_else(not_drawn)
    }

    /// The whole first page, as the user sees it next to the settings.
    fn picture(&self) -> Result<Picture, Error> {
        self.whole(0, PICTURE_SCALE)
    }

    /// The whole first page, with this many pixels on its longest side.
    pub fn overview(&self, pixels: f64) -> Result<Picture, Error> {
        let (width, height) = self.page(0)?.render_dimensions();
        self.whole(0, pixels / f64::from(width.max(height)))
    }

    fn whole(&self, number: usize, scale: f64) -> Result<Picture, Error> {
        let page = self.page(number)?;
        let (width, height) = page.render_dimensions();
        let pixels = |side: f32| (f64::from(side) * scale).ceil();
        Self::part_of(page, (0.0, 0.0), (pixels(width), pixels(height)), scale)
    }

    /// A page as it is once a print shop has cut it to this size, in points.
    fn after_the_cut(&self, number: usize, (width, height): (f64, f64)) -> Result<Picture, Error> {
        let page = self.page(number)?;
        let whole = page.render_dimensions();
        let corner = ((f64::from(whole.0) - width) / 2.0, (f64::from(whole.1) - height) / 2.0);
        let pixels = |side: f64| (side * PICTURE_SCALE - 1e-3).ceil();
        Self::part_of(page, corner, (pixels(width), pixels(height)), PICTURE_SCALE)
    }

    /// A part of the first page: its corner in points from the top left, its size in pixels, and pixels per point.
    pub fn part(&self, corner: (f64, f64), size: (f64, f64), scale: f64) -> Result<Picture, Error> {
        Self::part_of(self.page(0)?, corner, size, scale)
    }

    fn part_of(
        page: &PdfPage<'_>,
        (left, top): (f64, f64),
        (width, height): (f64, f64),
        scale: f64,
    ) -> Result<Picture, Error> {
        let fits = |side: f64| (1.0..=f64::from(u16::MAX)).contains(&side);
        if !fits(width) || !fits(height) {
            return Err(not_drawn());
        }
        // One thread reads the page while others draw it. Drawing it in bands, each from the start, is not faster.
        let mut context = RenderContext::new(width as u16, height as u16);
        let transform = Affine::translate((-left * scale, -top * scale))
            * Affine::scale(scale)
            * page.initial_transform(true).to_kurbo();
        let cache = RenderCache::new();
        let (interpreter, settings) = (InterpreterSettings::default(), RenderSettings::default());
        render_into(page, &cache, &interpreter, &settings, &mut context, transform);
        context.flush();
        let mut pixmap = Pixmap::new(context.width(), context.height());
        let onto_white = RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..RasterizerSettings::default() };
        context.render_with(&mut pixmap, &mut Resources::default(), onto_white);
        let (width, height) = (usize::from(pixmap.width()), usize::from(pixmap.height()));
        Ok(Picture { width, height, rgba: pixmap.data_as_u8_slice().to_vec() })
    }
}
