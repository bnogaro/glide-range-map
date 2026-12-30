//! Draws the map of a form, as the PDF to print and as a picture of that same PDF to show.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};
use jiff::civil::Date;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

use crate::charts::{ChartSheet, file_digest, identify_chart};
use crate::form::{Form, load_sites};
use crate::library::{Library, read_placed};
use crate::messages::{Error, Message};
use crate::render::{Centre, Layout, Map, MapRequest, render_map};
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
    /// Every site in the frame, also those that are switched off.
    pub in_frame: Vec<LandingSite>,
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

pub fn draw(form: &Form, library: &Library, created: Date) -> Result<Outcome, Error> {
    let mut stages = Vec::new();
    let mut start = Instant::now();
    let mut stage = |name| {
        stages.push((name, start.elapsed().as_secs_f64()));
        start = Instant::now();
    };
    let (sites, mut warnings) = load_sites(form, library);
    stage("read_sites");
    if form.chart.is_empty() || sites.is_empty() {
        return Ok(Outcome { sites, warnings, drawing: None, stages });
    }
    let chart = library.file_path(&form.chart);
    let sheet = match known_chart(&chart) {
        Err(error) if error.is_missing_file() => {
            let values = vec![("file", form.chart.as_str().into())];
            warnings.push(Message::new("{file}: this file is missing, add it again", values));
            return Ok(Outcome { sites, warnings, drawing: None, stages });
        }
        found => found?,
    };
    stage("identify_chart");

    let settings = form.glide_settings()?;
    let centre = form.centre(&sites, &sheet).ok_or_else(|| Error::plain("no site to put at the centre of the map"))?;
    let page = form.page_settings(library, centre.clone(), created)?;
    let drawn: Vec<LandingSite> = sites.iter().filter(|site| form.draws(site)).cloned().collect();
    let request = MapRequest {
        chart: &chart,
        sheet: &sheet,
        sites: &drawn,
        settings: &settings,
        page: &page,
        explained_on: None,
    };
    let Map { pdf, layout, warnings: more_warnings } = render_map(&request)?;
    let is_in_frame = |site: &&LandingSite| layout.contains(layout.from_geographic(site.lon, site.lat));
    let in_frame: Vec<LandingSite> = sites.iter().filter(is_in_frame).cloned().collect();
    // A file for all of France has remarks about sites that this map does not show.
    warnings.retain(|warning| warning.text_of("site").is_none_or(|name| in_frame.iter().any(|site| site.name == name)));
    warnings.extend(more_warnings);
    stage("write_pdf");
    let pdf = Arc::new(pdf);
    let picture = Paper::open(Arc::clone(&pdf))?.picture()?;
    stage("make_picture");
    Ok(Outcome { sites, warnings, drawing: Some(Drawing { pdf, picture, layout, centre, in_frame }), stages })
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

/// The first page of a file, ready to be drawn at any size.
pub struct Paper(Pdf);

impl Paper {
    pub fn open(pdf: Arc<Vec<u8>>) -> Result<Self, Error> {
        let pdf = Pdf::new(pdf).map_err(|_| not_drawn())?;
        if pdf.pages().is_empty() { Err(not_drawn()) } else { Ok(Self(pdf)) }
    }

    fn page(&self) -> &Page<'_> {
        &self.0.pages()[0]
    }

    /// The whole page, as the user sees it next to the settings.
    fn picture(&self) -> Result<Picture, Error> {
        self.whole(PICTURE_SCALE)
    }

    /// The whole page, with this many pixels on its longest side.
    pub fn overview(&self, pixels: f64) -> Result<Picture, Error> {
        let (width, height) = self.page().render_dimensions();
        self.whole(pixels / f64::from(width.max(height)))
    }

    fn whole(&self, scale: f64) -> Result<Picture, Error> {
        let (width, height) = self.page().render_dimensions();
        let pixels = |side: f32| (f64::from(side) * scale).ceil();
        self.part((0.0, 0.0), (pixels(width), pixels(height)), scale)
    }

    /// A part of the page: its corner in points from the top left, its size in pixels, and pixels per point.
    pub fn part(&self, (left, top): (f64, f64), (width, height): (f64, f64), scale: f64) -> Result<Picture, Error> {
        let fits = |side: f64| (1.0..=f64::from(u16::MAX)).contains(&side);
        if !fits(width) || !fits(height) {
            return Err(not_drawn());
        }
        // One thread reads the page while others draw it. Drawing it in bands, each from the start, is not faster.
        let mut context = RenderContext::new(width as u16, height as u16);
        let page = self.page();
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
