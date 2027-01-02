//! The command: altitudes as text, or a map to print.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};

use crate::airspace::{ALLOWED, Airspace, GROUPS, read_airspace};
use crate::booklet::{Booklet, Checklist, Extras, MicrolightCards, Vac, make_booklet};
use crate::charts::{ChartSheet, file_digest, identify_chart};
use crate::form::RULER_RATIOS;
use crate::glide::{GlideSettings, Unit, circles_for, spaced_radii};
use crate::internet::{Internet, Web};
use crate::messages::{Error, Message, short};
use crate::render::{
    Centre, GlideRulers, LetterWidth, Lettering, Map, MapRequest, PageSettings, Paper, Sheet, render_map,
};
use crate::sites::{LandingSite, add_sites, read_sites};
use crate::terrain::{CLEARANCE_M, Ground};
use crate::texts::Language;

/// Calculate glide range altitudes for landing sites, as text or on a printable map.
#[derive(Debug, Parser)]
#[command(name = "glide-range-map", version, allow_negative_numbers = true)]
struct Arguments {
    /// CUP or CUPX site files
    #[arg(required_unless_present = "ruler")]
    files: Vec<PathBuf>,
    /// Only these sites, by code or part of the name
    #[arg(long, num_args = 1..)]
    site: Vec<String>,
    /// Glide ratios [default: 10 20, and 10 15 20 with --ruler]
    #[arg(long, num_args = 1..)]
    glide: Vec<f64>,
    /// Metres above the field
    #[arg(long, default_value_t = 300.0)]
    margin: f64,
    /// Kilometres between circles. In a booklet with several maps, one for both or one for each
    #[arg(long, value_delimiter = ',', default_value = "5")]
    spacing: Vec<f64>,
    /// Kilometres. In a booklet with several maps, one for both or one for each
    #[arg(long, value_delimiter = ',', default_value = "20")]
    largest: Vec<f64>,
    /// Altitudes in feet
    #[arg(long)]
    feet: bool,
    /// Make a sheet of glide ratio rulers to cut out instead, one for each of these map scales. They need no file
    #[arg(long, value_name = "SCALE", value_delimiter = ',', value_parser = ["125000", "250000", "500000"],
        conflicts_with_all = ["files", "chart"])]
    ruler: Vec<String>,
    /// With --ruler, what it is printed on: thick lines for a transparent sheet, or thin ones for paper [default: clear]
    #[arg(long, value_parser = Sheet::ALL.map(Sheet::code))]
    ruler_sheet: Option<String>,
    #[command(flatten, next_help_heading = "Draw a map instead of printing the altitudes")]
    map: MapArguments,
}

#[derive(Debug, clap::Args)]
#[expect(clippy::struct_excessive_bools, reason = "each of these is an option of the command")]
struct MapArguments {
    /// Chart PDF to draw on
    #[arg(long)]
    chart: Option<PathBuf>,
    /// PDF to write [default: map.pdf, or ruler.pdf with --ruler]
    #[arg(long)]
    output: Option<PathBuf>,
    /// Name or code of the site at the centre [default: the first site on the chart]
    #[arg(long)]
    centre: Option<String>,
    /// Kilometres to move the map to the north, or to the south below zero. In a booklet with several maps, one for both
    /// or one for each: 0,15 moves only the second of two
    #[arg(long, value_name = "KM", value_delimiter = ',', default_value = "0", allow_hyphen_values = true)]
    north: Vec<f64>,
    /// The same to the east, or to the west below zero
    #[arg(long, value_name = "KM", value_delimiter = ',', default_value = "0", allow_hyphen_values = true)]
    east: Vec<f64>,
    #[arg(long, default_value = "a3", value_parser = ["a5", "a4", "a3"])]
    paper: String,
    /// In a booklet, only for a map over two pages: turn the booklet to read it
    #[arg(long)]
    portrait: bool,
    /// Make a booklet of A5 or A6 pages, with the map on one page or over two facing ones, then the VAC chart of each
    /// airfield on the map, downloaded from the SIA, then the checklists. Several numbers make as many maps: 1,2 is one on
    /// one page, then one over two
    #[arg(long, value_name = "MAP PAGES", value_parser = clap::value_parser!(u8).range(1..=2),
        value_delimiter = ',', conflicts_with = "paper")]
    booklet: Vec<u8>,
    /// With --booklet, the size of its pages when it is closed
    #[arg(long, default_value = "a5", value_parser = ["a5", "a6"], requires = "booklet")]
    booklet_page: String,
    /// With --booklet, a file for a print shop: 5 mm more on each side of the pages, to cut off. Maps go to the edge
    /// of the paper, text stays away from it, and blank pages at the end make a multiple of four
    #[arg(long, requires = "booklet")]
    print_shop: bool,
    /// With --booklet, every page of the VAC charts, not only the first landing chart of each airfield
    #[arg(long, requires = "booklet")]
    all_vac_pages: bool,
    /// With --booklet, also the card of each French microlight field on the map, downloaded from BASULM: its front, or
    /// both sides, each on a page
    #[arg(long, value_name = "SIDES", requires = "booklet", value_parser = ["front", "both"])]
    microlight_cards: Option<String>,
    /// With --booklet, PDF files to put at its end, without their white margins
    #[arg(long, num_args = 1.., value_name = "PDF", requires = "booklet")]
    checklist: Vec<PathBuf>,
    /// For example 250000, or 125000,250000 in a booklet with several maps [default: the scale of the chart]
    #[arg(long, value_delimiter = ',')]
    scale: Vec<u32>,
    /// Cut the circles of neighbouring sites where both need the same altitude
    #[arg(long)]
    no_overlap: bool,
    /// With --no-overlap, leave out the lines where the circles of two sites stop
    #[arg(long)]
    no_lines: bool,
    /// With --no-overlap, the one of the glide ratios that decides where the circles of two sites stop, and that the
    /// lines there are for [default: the first]
    #[arg(long, value_name = "GLIDE")]
    line_glide: Option<f64>,
    /// With --no-overlap, write beside a site the altitude good for all of its ground
    #[arg(long)]
    whole_area: bool,
    /// Also draw the circles of sites outside the map, where they reach it. An arrow at the edge names each site
    #[arg(long)]
    off_map: bool,
    /// `XCSoar` map file (.xcm), to cut the circles where the terrain blocks the glide
    #[arg(long)]
    terrain: Option<PathBuf>,
    /// Metres above the terrain
    #[arg(long, default_value_t = CLEARANCE_M)]
    clearance: f64,
    /// With --terrain, only count with straight glides, and cut the circles instead of going around obstacles
    #[arg(long)]
    straight: bool,
    /// `OpenAir` file, to cut the circles where the glide enters blocked airspace; needs --terrain
    #[arg(long)]
    airspace: Option<PathBuf>,
    /// Airspace to fly in
    #[arg(long, num_args = 1.., value_name = "CLASS", default_values = ALLOWED, value_parser = GROUPS)]
    allow: Vec<String>,
    /// Zones allowed one by one
    #[arg(long, num_args = 1.., value_name = "NAME")]
    allow_zone: Vec<String>,
    /// Pressure in hPa, for flight levels
    #[arg(long, default_value_t = 1013.0)]
    qnh: f64,
    /// Width of the letters of names and altitudes
    #[arg(long, default_value = "narrow", value_parser = LetterWidth::ALL.map(LetterWidth::code))]
    letters: String,
    /// Their size in points
    #[arg(long, default_value_t = Lettering::default().size)]
    letter_size: f64,
    /// Write names and altitudes on white, which hides the chart under them
    #[arg(long)]
    label_background: bool,
    /// Language of the legend
    #[arg(long, default_value = "fr", value_parser = ["fr", "en"])]
    language: String,
}

impl Arguments {
    fn glide_ratios(&self) -> Vec<f64> {
        match &self.glide[..] {
            [] if self.ruler.is_empty() => vec![10.0, 20.0],
            [] => RULER_RATIOS.to_vec(),
            typed => typed.to_vec(),
        }
    }

    /// Why some of the options do not go together, or None when they do.
    fn conflict(&self) -> Option<&'static str> {
        let map = &self.map;
        let maps = map.booklet.len().max(1);
        let fits = |values: usize| values <= 1 || values == maps;
        if ![map.scale.len(), self.spacing.len(), self.largest.len(), map.north.len(), map.east.len()]
            .into_iter()
            .all(fits)
        {
            Some("--scale, --spacing, --largest, --north and --east take one value, or one for each map of --booklet")
        } else if map.portrait && !map.booklet.is_empty() && !map.booklet.contains(&2) {
            Some("in a booklet, --portrait is for a map over two pages")
        } else if maps > 1 && map.scale.len() < 2 {
            Some("several maps in a booklet need a scale each, for example --scale 125000,250000")
        } else if self.ruler_sheet.is_some() && self.ruler.is_empty() {
            Some("--ruler-sheet only works with --ruler")
        } else if map.whole_area && !map.no_overlap {
            Some("--whole-area only works with --no-overlap")
        } else if map.no_lines && !map.no_overlap {
            Some("--no-lines only works with --no-overlap")
        } else if map.line_glide.is_some() && !map.no_overlap {
            Some("--line-glide only works with --no-overlap")
        } else if !map.booklet.is_empty() && map.chart.is_none() {
            Some("--booklet only works with --chart")
        } else if map.terrain.is_some() && map.chart.is_none() {
            Some("--terrain only works with --chart")
        } else if map.straight && map.terrain.is_none() {
            Some("--straight only works with --terrain")
        } else if map.airspace.is_some() && map.terrain.is_none() {
            Some("--airspace needs --terrain, because some of its limits are heights above the ground")
        } else {
            None
        }
    }
}

/// What the command says: results, and notes about how they were made.
#[derive(Debug, Default, PartialEq)]
pub struct Said {
    pub results: String,
    pub notes: String,
}

impl Said {
    fn result(&mut self, line: &str) {
        self.results.push_str(line);
        self.results.push('\n');
    }

    fn note(&mut self, line: &str) {
        self.notes.push_str(line);
        self.notes.push('\n');
    }
}

pub fn main() -> ExitCode {
    let (said, code) = run(std::env::args_os(), identify_chart, &Web);
    print!("{}", said.results);
    eprint!("{}", said.notes);
    ExitCode::from(code)
}

/// Finds the position of a chart file, given its digest.
pub type Identify = fn(&Path, &str) -> Result<ChartSheet, Error>;

/// Run the command, and return what it says with its exit code.
pub fn run(arguments: impl IntoIterator<Item = OsString>, identify: Identify, internet: &dyn Internet) -> (Said, u8) {
    let mut said = Said::default();
    let arguments = Arguments::try_parse_from(arguments).and_then(|arguments| match arguments.conflict() {
        Some(problem) => Err(Arguments::command().error(ErrorKind::ArgumentConflict, problem)),
        None => Ok(arguments),
    });
    let arguments = match arguments {
        Ok(arguments) => arguments,
        Err(error) => {
            let text = error.render().to_string();
            if error.use_stderr() {
                said.notes = text;
            } else {
                said.results = text;
            }
            return (said, u8::try_from(error.exit_code()).unwrap_or(2));
        }
    };
    match answer(&arguments, identify, internet, &mut said) {
        Ok(()) => (said, 0),
        Err(error) => {
            said.note(&format!("Error: {error}"));
            (said, 1)
        }
    }
}

fn answer(arguments: &Arguments, identify: Identify, internet: &dyn Internet, said: &mut Said) -> Result<(), Error> {
    let unit = if arguments.feet { Unit::Feet } else { Unit::Metres };
    if !arguments.ruler.is_empty() {
        return write_rulers(arguments, unit, said);
    }
    let glide_ratios = arguments.glide_ratios();
    let settings: Vec<GlideSettings> = (0..arguments.map.booklet.len().max(1))
        .map(|n| {
            let radii = spaced_radii(of_map(&arguments.spacing, n), of_map(&arguments.largest, n))?;
            let settings = GlideSettings::new(&radii, &glide_ratios, arguments.margin, unit)?;
            arguments.map.line_glide.map_or(Ok(settings.clone()), |ratio| settings.with_line_ratio(ratio))
        })
        .collect::<Result<_, Error>>()?;
    let mut sites = load(&arguments.files, said)?;
    if !arguments.site.is_empty() {
        sites.retain(|site| arguments.site.iter().any(|text| matches(site, text)));
    }
    if let Some(chart) = &arguments.map.chart {
        let sheet = identify(chart, &file_digest(chart)?)?;
        return write_map(&arguments.map, (chart, &sheet), &sites, &settings, internet, said);
    }
    for site in &sites {
        say_site(site, &settings[0], said);
    }
    Ok(())
}

fn write_rulers(arguments: &Arguments, unit: Unit, said: &mut Said) -> Result<(), Error> {
    // The command line has refused anything else.
    let scales: Vec<f64> = arguments.ruler.iter().filter_map(|scale| scale.parse().ok()).collect();
    let sheet = arguments.ruler_sheet.as_deref().and_then(Sheet::from_code).unwrap_or(Sheet::Clear);
    let language = Language::from_code(&arguments.map.language).unwrap_or(Language::French);
    let rulers = GlideRulers::new(&scales, &arguments.glide_ratios(), sheet, unit, language)?;
    let output = arguments.map.output.clone().unwrap_or_else(|| "ruler.pdf".into());
    write(&output, &rulers.pdf(), &[], said)?;
    said.result(&format!("{} written: print it on A4 at 100%, without fitting it to the page", output.display()));
    Ok(())
}

/// The value for this map: there is one for all of them, or one for each.
fn of_map<T: Copy>(values: &[T], map: usize) -> T {
    values[map.min(values.len() - 1)]
}

fn write_map(
    map: &MapArguments,
    (chart, sheet): (&Path, &ChartSheet),
    sites: &[LandingSite],
    settings: &[GlideSettings],
    internet: &dyn Internet,
    said: &mut Said,
) -> Result<(), Error> {
    let output = map.output.clone().unwrap_or_else(|| "map.pdf".into());
    let centre = sites
        .iter()
        .find(|site| match &map.centre {
            Some(text) => matches(site, text),
            None => sheet.shows(site.lon, site.lat),
        })
        .ok_or_else(|| Error::plain("no site to put at the centre of the map"))?;
    let ground = match &map.terrain {
        None => None,
        Some(path) => Some(Ground {
            path: path.clone(),
            clearance_m: map.clearance,
            airspace: airspace(map)?,
            detours: !map.straight,
        }),
    };
    let leaf = if map.booklet_page == "a6" { Paper::A6 } else { Paper::A5 };
    let page_of = |n: usize| PageSettings {
        centre: Centre::from(centre),
        moved_km: (of_map(&map.east, n), of_map(&map.north, n)),
        created: jiff::ZonedDateTime::now().date(),
        // The command line has refused anything else.
        paper: match map.booklet.get(n) {
            None => Paper::from_code(&map.paper).unwrap_or(Paper::A3),
            Some(1) => leaf,
            Some(_) => leaf.facing(),
        },
        landscape: !map.portrait && map.booklet.get(n) != Some(&1),
        to_the_edge: map.print_shop,
        scale: if map.scale.is_empty() { sheet.scale.round() } else { f64::from(of_map(&map.scale, n)) },
        language: Language::from_code(&map.language).unwrap_or(Language::French),
        overlap: !map.no_overlap,
        whole_area: map.whole_area,
        middle_lines: !map.no_lines,
        off_map: map.off_map,
        lettering: Lettering {
            width: LetterWidth::from_code(&map.letters).unwrap_or(LetterWidth::Narrow),
            size: map.letter_size,
            background: map.label_background,
        },
        ground: ground.clone(),
    };
    let pages: Vec<PageSettings> = (0..settings.len()).map(page_of).collect();
    let requests: Vec<MapRequest<'_>> = settings
        .iter()
        .zip(&pages)
        .map(|(settings, page)| MapRequest { chart, sheet, sites, settings, page, explained_on: None, number: None })
        .collect();
    if !map.booklet.is_empty() {
        let checklists: Vec<_> = map.checklist.iter().map(|path| Checklist::new(path.clone(), "")).collect();
        let extras = Extras {
            vac: if map.all_vac_pages { Vac::AllPages } else { Vac::Landing },
            microlight_cards: map
                .microlight_cards
                .as_deref()
                .and_then(MicrolightCards::from_code)
                .unwrap_or(MicrolightCards::None),
            checklists: &checklists,
            kept: None,
        };
        let Booklet { pdf, pages, warnings, .. } = make_booklet(&requests, extras, internet)?;
        write(&output, &pdf, &warnings, said)?;
        said.result(&format!(
            "{} written, with {} pages of {}",
            output.display(),
            pages.len(),
            leaf.code().to_uppercase()
        ));
        said.result(if map.print_shop {
            "Send it to a print shop as it is: each page has 5 mm on every side to cut off"
        } else if leaf == Paper::A6 {
            "Print it at 100% on both sides of A6 paper, or as a booklet on A5 paper"
        } else {
            "Print it at 100% on both sides of A5 paper, or as a booklet on A4 paper"
        });
        return Ok(());
    }
    let Map { pdf, warnings, .. } = render_map(&requests[0])?;
    write(&output, &pdf, &warnings, said)?;
    said.result(&format!("{} written: print it at 100%, without fitting it to the page", output.display()));
    if pages[0].paper.explains_on_back() {
        said.result("Print on both sides: the explanations are on the back, page 2");
    }
    Ok(())
}

fn write(output: &Path, pdf: &[u8], warnings: &[Message], said: &mut Said) -> Result<(), Error> {
    std::fs::write(output, pdf).map_err(Error::on(output))?;
    for warning in warnings {
        said.note(&format!("Warning: {warning}"));
    }
    Ok(())
}

fn airspace(map: &MapArguments) -> Result<Option<Airspace>, Error> {
    let Some(path) = &map.airspace else { return Ok(None) };
    // A mistyped name would leave its zone blocked without a word.
    let zones = read_airspace(path)?;
    let mut unknown: Vec<&str> = map
        .allow_zone
        .iter()
        .filter(|name| !zones.iter().any(|zone| zone.name == **name))
        .map(String::as_str)
        .collect();
    unknown.sort_unstable();
    if !unknown.is_empty() {
        let values = vec![("file", path.display().to_string().into()), ("zones", unknown.join(", ").into())];
        return Err(Error::new("{file}: no zone named {zones}", values));
    }
    Ok(Some(Airspace {
        path: path.clone(),
        allowed: map.allow.clone(),
        allowed_zones: map.allow_zone.clone(),
        qnh_hpa: map.qnh,
    }))
}

fn matches(site: &LandingSite, text: &str) -> bool {
    let text = text.to_lowercase();
    site.name.to_lowercase().contains(&text) || site.code.to_lowercase() == text
}

fn load(paths: &[PathBuf], said: &mut Said) -> Result<Vec<LandingSite>, Error> {
    let mut sites = Vec::new();
    for path in paths {
        let loaded = read_sites(path)?;
        let name = path.display();
        if loaded.sites.is_empty() {
            return Err(Error::new("{file}: no landing site found", vec![("file", name.to_string().into())]));
        }
        said.note(&format!(
            "{name}: {} landing sites, {} other points, {} skipped",
            loaded.sites.len(),
            loaded.not_landable,
            loaded.skipped.len()
        ));
        for skipped in &loaded.skipped {
            said.note(&format!("  line {} skipped: {}", skipped.line_number, skipped.reason));
        }
        let (merged, warnings) = add_sites(&sites, &loaded.sites);
        sites = merged;
        for warning in warnings {
            said.note(&format!("  {warning}"));
        }
    }
    Ok(sites)
}

fn say_site(site: &LandingSite, settings: &GlideSettings, said: &mut Said) {
    let Some(elevation_m) = site.elevation_m else {
        said.result(&format!("\n{}: elevation unknown, no circles", site.name));
        return;
    };
    said.result(&format!("\n{} ({elevation_m:.0} m)", site.name));
    for circle in circles_for(site, settings) {
        let altitudes: Vec<String> = circle
            .altitudes
            .iter()
            .map(|(ratio, altitude)| format!("glide {}: {altitude} {}", short(*ratio), settings.unit().symbol()))
            .collect();
        said.result(&format!("  {} km   {}", short(circle.radius_km), altitudes.join("   ")));
    }
}
