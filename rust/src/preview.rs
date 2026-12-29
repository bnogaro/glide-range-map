//! Draws the map of a form, as the PDF to print and as a picture of that same PDF to show.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_syntax::Pdf;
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
use crate::render::{Centre, Layout, MapRequest, render_map};
use crate::sites::LandingSite;

/// Pixels per point: the chart's small print stays readable when zoomed in.
pub const PICTURE_SCALE: f64 = 2.0;
const PICTURE_QUALITY: u8 = 88;

pub struct Drawing {
    pub pdf: PathBuf,
    pub picture: PathBuf,
    pub layout: Layout,
    pub centre: Centre,
    /// Every site in the frame, also those that are switched off.
    pub in_frame: Vec<LandingSite>,
}

pub struct Outcome {
    pub sites: Vec<LandingSite>,
    pub warnings: Vec<Message>,
    /// None when a chart or sites are still missing.
    pub drawing: Option<Drawing>,
    /// Seconds spent in each stage, for the benchmark.
    pub stages: Vec<(&'static str, f64)>,
}

/// Draw the map into the folder. Each one has its own number, so that the browser never shows an older picture.
pub fn draw(form: &Form, library: &Library, folder: &Path, number: usize, created: Date) -> Result<Outcome, Error> {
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
    let layout = Layout::new(&page, &sheet);
    let is_in_frame = |site: &&LandingSite| layout.contains(layout.from_geographic(site.lon, site.lat));
    let in_frame: Vec<LandingSite> = sites.iter().filter(is_in_frame).cloned().collect();
    // A file for all of France has remarks about sites that this map does not show.
    warnings.retain(|warning| warning.text_of("site").is_none_or(|name| in_frame.iter().any(|site| site.name == name)));
    let drawn: Vec<LandingSite> = sites.iter().filter(|site| form.draws(site)).cloned().collect();
    let request = MapRequest { chart: &chart, sheet: &sheet, sites: &drawn, settings: &settings, page: &page };
    let (file, more_warnings) = render_map(&request)?;
    warnings.extend(more_warnings);
    let (pdf, picture) = (folder.join(format!("map-{number}.pdf")), folder.join(format!("map-{number}.jpg")));
    std::fs::write(&pdf, &file).map_err(Error::on(&pdf))?;
    stage("write_pdf");
    write_picture(file, &picture)?;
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
fn known_chart(path: &Path) -> Result<Arc<ChartSheet>, Error> {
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

fn write_picture(pdf: Vec<u8>, picture: &Path) -> Result<(), Error> {
    let failed = || Error::plain("the picture of the map could not be drawn");
    let pdf = Pdf::new(pdf).map_err(|_| failed())?;
    let page = pdf.pages().first().ok_or_else(failed)?;
    let (width, height) = page.render_dimensions();
    let pixels = |side: f32| (f64::from(side) * PICTURE_SCALE).ceil() as u16;
    // One thread reads the page while others draw it. Drawing it in bands, each from the start, is not faster.
    let mut context = RenderContext::new(pixels(width), pixels(height));
    let transform = Affine::scale(PICTURE_SCALE) * page.initial_transform(true).to_kurbo();
    let cache = RenderCache::new();
    let (interpreter, settings) = (InterpreterSettings::default(), RenderSettings::default());
    render_into(page, &cache, &interpreter, &settings, &mut context, transform);
    context.flush();
    let mut pixmap = Pixmap::new(context.width(), context.height());
    let onto_white = RasterizerSettings { target_init: TargetInit::Clear(WHITE), ..RasterizerSettings::default() };
    context.render_with(&mut pixmap, &mut Resources::default(), onto_white);

    let mut encoder = Encoder::new_file(picture, PICTURE_QUALITY).map_err(|_| failed())?;
    encoder.set_sampling_factor(SamplingFactor::F_2_2);
    encoder.encode(pixmap.data_as_u8_slice(), pixmap.width(), pixmap.height(), ColorType::Rgba).map_err(|_| failed())
}
