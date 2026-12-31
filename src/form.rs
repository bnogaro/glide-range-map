//! What the page asks for, and how it becomes a map.

use std::path::PathBuf;

use jiff::civil::Date;
use serde_json::{Map, Value, json};

use crate::airspace::{ALLOWED, Airspace, CLASSES};
use crate::booklet::Vac;
use crate::charts::ChartSheet;
use crate::glide::{GlideSettings, Unit, spaced_radii};
use crate::library::Library;
use crate::messages::{Error, Message};
use crate::render::{Centre, LetterWidth, Lettering, PageSettings, Paper};
use crate::sites::{LandingSite, SiteKind, add_sites, read_sites};
use crate::terrain::{CLEARANCE_M, Ground};
use crate::texts::Language;

pub const SCALES: [f64; 3] = [125_000.0, 250_000.0, 500_000.0];
pub const SPACINGS_KM: [f64; 3] = [2.5, 5.0, 10.0];
/// Beyond this, a typing mistake would only make the computer draw thousands of circles.
pub const LARGEST_KM: f64 = 200.0;
const RATIOS: usize = 3;

/// Restricted and prohibited areas can only be allowed one by one.
pub fn offered_groups() -> impl Iterator<Item = &'static str> {
    CLASSES.into_iter().chain(["RMZ", "TMZ", "ASRA", "GSEC", "Q"])
}

/// The sizes that the pages of a booklet can have.
pub const PAGES: [Paper; 2] = [Paper::A5, Paper::A6];

/// How a map lies in a booklet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pages {
    /// Over two facing pages.
    pub facing: bool,
    /// Only for two pages: one is always portrait.
    pub landscape: bool,
}

impl Pages {
    fn paper(self, page: Paper) -> Paper {
        if self.facing { page.facing() } else { page }
    }

    fn save(self) -> Value {
        json!({"facing": self.facing, "landscape": self.landscape})
    }

    fn load(value: &Value) -> Option<Self> {
        let fields = value.as_object().filter(|fields| fields.len() == 2)?;
        Some(Self { facing: fields.get("facing")?.as_bool()?, landscape: fields.get("landscape")?.as_bool()? })
    }
}

/// The second map of a booklet. Everything else is as on the first one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SecondMap {
    /// Its settings are kept when it is not.
    pub is_there: bool,
    pub pages: Pages,
    pub scale: f64,
    pub spacing_km: f64,
    pub largest_km: Option<f64>,
    /// How far its middle is from that of the first map.
    pub north_km: Option<f64>,
    pub east_km: Option<f64>,
}

/// What a booklet has besides the settings of a map.
#[derive(Clone, Debug, PartialEq)]
pub struct BookletForm {
    /// Otherwise, the form makes one map on its own sheet, and the rest waits here.
    pub is_on: bool,
    /// The size of its pages: one of `PAGES`.
    pub page: Paper,
    /// Of the first map.
    pub pages: Pages,
    pub second: SecondMap,
    pub vac: Vac,
    pub checklists: Vec<String>,
    /// Whether the file is for a print shop, with an edge to cut off.
    pub to_the_edge: bool,
}

impl Default for BookletForm {
    fn default() -> Self {
        Self {
            is_on: false,
            page: Paper::A5,
            pages: Pages { facing: false, landscape: true },
            second: SecondMap {
                is_there: false,
                pages: Pages { facing: true, landscape: true },
                scale: 500_000.0,
                spacing_km: 10.0,
                largest_km: Some(40.0),
                north_km: Some(0.0),
                east_km: Some(0.0),
            },
            vac: Vac::Landing,
            checklists: Vec::new(),
            to_the_edge: false,
        }
    }
}

impl BookletForm {
    fn save(&self) -> Value {
        let second = &self.second;
        json!({
            "is_on": self.is_on,
            "page": self.page.code(),
            "pages": self.pages.save(),
            "second": {
                "is_there": second.is_there,
                "pages": second.pages.save(),
                "scale": saved(second.scale),
                "spacing_km": saved(second.spacing_km),
                "largest_km": saved_or_null(second.largest_km),
                "north_km": saved_or_null(second.north_km),
                "east_km": saved_or_null(second.east_km),
            },
            "vac": self.vac.code(),
            "checklists": self.checklists,
            "to_the_edge": self.to_the_edge,
        })
    }

    fn load(value: &Value) -> Option<Self> {
        let mut booklet = Self::default();
        for (name, value) in value.as_object()? {
            match name.as_str() {
                "is_on" => booklet.is_on = value.as_bool()?,
                "page" => booklet.page = PAGES.into_iter().find(|page| Some(page.code()) == value.as_str())?,
                "pages" => booklet.pages = Pages::load(value)?,
                "second" => booklet.second = SecondMap::load(value)?,
                "vac" => booklet.vac = Vac::from_code(value.as_str()?)?,
                "checklists" => booklet.checklists = texts(value)?,
                "to_the_edge" => booklet.to_the_edge = value.as_bool()?,
                _ => return None,
            }
        }
        Some(booklet)
    }
}

impl SecondMap {
    fn load(value: &Value) -> Option<Self> {
        let mut second = BookletForm::default().second;
        for (name, value) in value.as_object()? {
            match name.as_str() {
                "is_there" => second.is_there = value.as_bool()?,
                "pages" => second.pages = Pages::load(value)?,
                "scale" => second.scale = finite(value).filter(|scale| SCALES.contains(scale))?,
                "spacing_km" => second.spacing_km = finite(value).filter(|spacing| SPACINGS_KM.contains(spacing))?,
                "largest_km" => second.largest_km = optional(value)?,
                "north_km" => second.north_km = optional(value)?,
                "east_km" => second.east_km = optional(value)?,
                _ => return None,
            }
        }
        Some(second)
    }
}

/// The settings of a map, as simple values that can be saved to a file.
#[derive(Clone, Debug, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "each of these is a switch of the page")]
pub struct Form {
    pub language: Language,
    pub chart: String,
    pub site_files: Vec<String>,
    /// An `XCSoar` map file, or nothing to ignore the terrain.
    pub terrain: String,
    pub clearance_m: Option<f64>,
    /// Whether the lines count with detours around the terrain and airspace, or only with straight glides.
    pub detours: bool,
    /// An `OpenAir` file, or nothing to ignore the airspace.
    pub airspace: String,
    pub allowed: Vec<String>,
    pub allowed_zones: Vec<String>,
    pub qnh_hpa: Option<f64>,
    /// A site, by its key, or a point clicked on the map: longitude and latitude. Neither means the first site.
    pub centre_site: String,
    pub centre_point: Option<[f64; 2]>,
    pub paper: Paper,
    pub landscape: bool,
    pub scale: f64,
    /// 0 means the radii are typed one by one.
    pub spacing_km: f64,
    pub largest_km: Option<f64>,
    pub radii: Vec<String>,
    pub glide_ratios: [Option<f64>; RATIOS],
    /// Which of them the lines between sites are for, counted from 1 as on the page.
    pub line_ratio_number: usize,
    pub margin_m: Option<f64>,
    pub feet: bool,
    pub overlap: bool,
    pub whole_area: bool,
    pub middle_lines: bool,
    /// Whether sites just outside the map have the part of their circles that is on it.
    pub off_map: bool,
    pub letter_width: LetterWidth,
    /// In points.
    pub letter_size: Option<f64>,
    pub label_background: bool,
    pub kinds: Vec<SiteKind>,
    /// Either all sites but the hidden ones are drawn, or only the shown ones, wherever the map moves.
    pub all_sites: bool,
    pub hidden: Vec<String>,
    pub shown: Vec<String>,
    /// Typed for sites whose file gives no elevation.
    pub elevations_m: Vec<(String, f64)>,
    pub booklet: BookletForm,
}

impl Default for Form {
    fn default() -> Self {
        let lettering = Lettering::default();
        Self {
            language: Language::French,
            chart: String::new(),
            site_files: Vec::new(),
            terrain: String::new(),
            clearance_m: Some(CLEARANCE_M),
            detours: true,
            airspace: String::new(),
            allowed: ALLOWED.map(str::to_owned).to_vec(),
            allowed_zones: Vec::new(),
            qnh_hpa: Some(1013.0),
            centre_site: String::new(),
            centre_point: None,
            paper: Paper::A3,
            landscape: true,
            scale: 250_000.0,
            spacing_km: 5.0,
            largest_km: Some(20.0),
            radii: Vec::new(),
            glide_ratios: [Some(10.0), Some(20.0), None],
            line_ratio_number: 1,
            margin_m: Some(300.0),
            feet: false,
            overlap: true,
            whole_area: false,
            middle_lines: true,
            off_map: false,
            letter_width: lettering.width,
            letter_size: Some(lettering.size),
            label_background: lettering.background,
            kinds: SiteKind::ALL.to_vec(),
            all_sites: true,
            hidden: Vec::new(),
            shown: Vec::new(),
            elevations_m: Vec::new(),
            booklet: BookletForm::default(),
        }
    }
}

/// A number as it is saved: whole when it can be.
fn saved(number: f64) -> Value {
    if number.fract() == 0.0 && number.abs() < 1e15 { json!(number as i64) } else { json!(number) }
}

fn saved_or_null(number: Option<f64>) -> Value {
    number.map_or(Value::Null, saved)
}

impl Form {
    pub fn save(&self) -> Value {
        let optional = saved_or_null;
        json!({
            "language": self.language.code(),
            "chart": self.chart,
            "site_files": self.site_files,
            "terrain": self.terrain,
            "clearance_m": optional(self.clearance_m),
            "detours": self.detours,
            "airspace": self.airspace,
            "allowed": self.allowed,
            "allowed_zones": self.allowed_zones,
            "qnh_hpa": optional(self.qnh_hpa),
            "centre_site": self.centre_site,
            "centre_point": self.centre_point.map_or(Vec::new(), |point| point.to_vec()),
            "paper": self.paper.code(),
            "landscape": self.landscape,
            "scale": saved(self.scale),
            "spacing_km": saved(self.spacing_km),
            "largest_km": optional(self.largest_km),
            "radii": self.radii,
            "glide_ratios": self.glide_ratios.map(optional),
            "line_ratio_number": self.line_ratio_number,
            "margin_m": optional(self.margin_m),
            "feet": self.feet,
            "overlap": self.overlap,
            "whole_area": self.whole_area,
            "middle_lines": self.middle_lines,
            "off_map": self.off_map,
            "letter_width": self.letter_width.code(),
            "letter_size": optional(self.letter_size),
            "label_background": self.label_background,
            "kinds": self.kinds.iter().map(|kind| *kind as i64).collect::<Vec<_>>(),
            "all_sites": self.all_sites,
            "hidden": self.hidden,
            "shown": self.shown,
            "elevations_m": self.elevations_m.iter().map(|(key, typed)| (key.clone(), saved(*typed))).collect::<Map<_, _>>(),
            "booklet": self.booklet.save(),
        })
    }

    /// Read saved settings. Anything unexpected is refused, rather than drawn into a wrong map.
    pub fn load(data: &Value) -> Result<Self, Error> {
        let mut form = Self::default();
        let read =
            data.as_object().is_some_and(|fields| fields.iter().all(|(name, value)| form.set(name, value).is_some()));
        if read { Ok(form) } else { Err(Error::plain("this is not a settings file")) }
    }

    /// Set one field. None when there is no such field, or it cannot have this value.
    fn set(&mut self, name: &str, value: &Value) -> Option<()> {
        match name {
            "language" => self.language = Language::from_code(value.as_str()?)?,
            "chart" => value.as_str()?.clone_into(&mut self.chart),
            "site_files" => self.site_files = texts(value)?,
            "terrain" => value.as_str()?.clone_into(&mut self.terrain),
            "clearance_m" => self.clearance_m = optional(value)?,
            "detours" => self.detours = value.as_bool()?,
            "airspace" => value.as_str()?.clone_into(&mut self.airspace),
            "allowed" => {
                self.allowed = texts(value)?;
                self.allowed.iter().all(|group| offered_groups().any(|offered| offered == group)).then_some(())?;
            }
            "allowed_zones" => self.allowed_zones = texts(value)?,
            "qnh_hpa" => self.qnh_hpa = optional(value)?,
            "centre_site" => value.as_str()?.clone_into(&mut self.centre_site),
            "centre_point" => {
                self.centre_point = match value.as_array()?.as_slice() {
                    [] => None,
                    [lon, lat] => Some([finite(lon)?, finite(lat)?]),
                    _ => return None,
                }
            }
            "paper" => self.paper = Paper::from_code(value.as_str()?)?,
            "landscape" => self.landscape = value.as_bool()?,
            "scale" => self.scale = finite(value).filter(|scale| SCALES.contains(scale))?,
            "spacing_km" => {
                self.spacing_km = finite(value).filter(|spacing| *spacing == 0.0 || SPACINGS_KM.contains(spacing))?;
            }
            "largest_km" => self.largest_km = optional(value)?,
            "radii" => self.radii = texts(value)?,
            "glide_ratios" => {
                let ratios: Vec<Option<f64>> = value.as_array()?.iter().map(optional).collect::<Option<_>>()?;
                self.glide_ratios = ratios.try_into().ok()?;
            }
            "line_ratio_number" => {
                self.line_ratio_number =
                    value.as_u64().and_then(|number| number.try_into().ok()).filter(|n| (1..=RATIOS).contains(n))?;
            }
            "margin_m" => self.margin_m = optional(value)?,
            "feet" => self.feet = value.as_bool()?,
            "overlap" => self.overlap = value.as_bool()?,
            "whole_area" => self.whole_area = value.as_bool()?,
            "middle_lines" => self.middle_lines = value.as_bool()?,
            "off_map" => self.off_map = value.as_bool()?,
            "letter_width" => self.letter_width = LetterWidth::from_code(value.as_str()?)?,
            "letter_size" => self.letter_size = optional(value)?,
            "label_background" => self.label_background = value.as_bool()?,
            "kinds" => {
                let kind = |value: &Value| value.as_i64().and_then(SiteKind::from_style);
                self.kinds = value.as_array()?.iter().map(kind).collect::<Option<_>>()?;
            }
            "all_sites" => self.all_sites = value.as_bool()?,
            "hidden" => self.hidden = texts(value)?,
            "shown" => self.shown = texts(value)?,
            "elevations_m" => {
                let pair = |(key, value): (&String, &Value)| Some((key.clone(), finite(value)?));
                self.elevations_m = value.as_object()?.iter().map(pair).collect::<Option<_>>()?;
            }
            "booklet" => self.booklet = BookletForm::load(value)?,
            _ => return None,
        }
        Some(())
    }

    /// The glide ratio that the lines are for: the first one when the chosen field is empty.
    pub fn line_ratio(&self) -> Option<f64> {
        let chosen = self.line_ratio_number.checked_sub(1).and_then(|index| *self.glide_ratios.get(index)?);
        chosen.or_else(|| self.glide_ratios.iter().copied().flatten().next())
    }

    pub fn glide_settings(&self) -> Result<GlideSettings, Error> {
        let radii = if self.spacing_km > 0.0 {
            evenly_spaced(self.spacing_km, self.largest_km)?
        } else {
            let mut typed: Vec<f64> = self.radii.iter().map(|text| radius(text)).collect::<Result<_, _>>()?;
            typed.sort_by(f64::total_cmp);
            typed.dedup();
            check_largest(typed.last().copied().unwrap_or(0.0))?;
            typed
        };
        self.glide_settings_with(&radii)
    }

    fn glide_settings_with(&self, radii: &[f64]) -> Result<GlideSettings, Error> {
        let margin_m = self.margin_m.ok_or_else(|| Error::plain("the margin is missing"))?;
        let ratios: Vec<f64> = self.glide_ratios.iter().copied().flatten().collect();
        let settings = GlideSettings::new(radii, &ratios, margin_m, if self.feet { Unit::Feet } else { Unit::Metres })?;
        match self.line_ratio() {
            Some(ratio) => settings.with_line_ratio(ratio),
            None => Ok(settings),
        }
    }

    fn ground(&self, library: &Library) -> Result<Option<Ground>, Error> {
        if self.terrain.is_empty() {
            if self.airspace.is_empty() {
                return Ok(None);
            }
            return Err(Error::plain("the airspace needs the terrain too: add an XCSoar map (XCM)"));
        }
        let clearance_m = self.clearance_m.ok_or_else(|| Error::plain("the clearance above the ground is missing"))?;
        let path = kept(library, &self.terrain)?;
        Ok(Some(Ground { path, clearance_m, airspace: self.airspace(library)?, detours: self.detours }))
    }

    fn airspace(&self, library: &Library) -> Result<Option<Airspace>, Error> {
        if self.airspace.is_empty() {
            return Ok(None);
        }
        let qnh_hpa = self.qnh_hpa.ok_or_else(|| Error::plain("the pressure is missing"))?;
        let path = kept(library, &self.airspace)?;
        Ok(Some(Airspace { path, allowed: self.allowed.clone(), allowed_zones: self.allowed_zones.clone(), qnh_hpa }))
    }

    pub fn page_settings(&self, library: &Library, centre: Centre, created: Date) -> Result<PageSettings, Error> {
        let size = self.letter_size.ok_or_else(|| Error::plain("the size of the letters is missing"))?;
        Ok(PageSettings {
            centre,
            created,
            paper: self.paper,
            landscape: self.landscape,
            to_the_edge: false,
            scale: self.scale,
            language: self.language,
            overlap: self.overlap,
            whole_area: self.whole_area && !self.overlap,
            moved_km: (0.0, 0.0),
            middle_lines: self.middle_lines,
            off_map: self.off_map,
            lettering: Lettering { width: self.letter_width, size, background: self.label_background },
            ground: self.ground(library)?,
        })
    }

    /// How each map of the booklet is drawn, from how the only map would be.
    pub fn booklet_maps(
        &self,
        settings: GlideSettings,
        page: PageSettings,
    ) -> Result<Vec<(GlideSettings, PageSettings)>, Error> {
        let on = |pages: Pages, page: PageSettings| PageSettings {
            paper: pages.paper(self.booklet.page),
            landscape: pages.facing && pages.landscape,
            to_the_edge: self.booklet.to_the_edge,
            ..page
        };
        let second = &self.booklet.second;
        let mut maps = vec![(settings, on(self.booklet.pages, page.clone()))];
        if second.is_there {
            let radii = evenly_spaced(second.spacing_km, second.largest_km)?;
            let (Some(north), Some(east)) = (second.north_km, second.east_km) else {
                return Err(Error::plain("how far the second map moves is missing"));
            };
            let page = PageSettings { scale: second.scale, moved_km: (east, north), ..page };
            maps.push((self.glide_settings_with(&radii)?, on(second.pages, page)));
        }
        Ok(maps)
    }

    /// The checklists of the booklet, or an error when one is missing.
    pub fn checklists(&self, library: &Library) -> Result<Vec<PathBuf>, Error> {
        let kept = |name: &String| {
            let path = library.checklist_path(name);
            if path.exists() { Ok(path) } else { Err(Error::Refused(missing(name))) }
        };
        self.booklet.checklists.iter().map(kept).collect()
    }

    /// Where the map is centred, or None without any site.
    pub fn centre(&self, sites: &[LandingSite], sheet: &ChartSheet) -> Option<Centre> {
        if let Some([lon, lat]) = self.centre_point {
            return Some(Centre { lon, lat, name: String::new() });
        }
        let chosen = sites.iter().find(|site| key(site) == self.centre_site);
        // A file for all of France starts with a site far from the chart.
        let on_chart = || sites.iter().find(|site| sheet.shows(site.lon, site.lat));
        chosen.or_else(on_chart).or(sites.first()).map(Centre::from)
    }

    pub fn draws(&self, site: &LandingSite) -> bool {
        self.kinds.contains(&site.kind) && self.is_on(&key(site))
    }

    pub fn switch(&mut self, site: &str, on: bool) {
        let (list, is_listed) = if self.all_sites { (&mut self.hidden, !on) } else { (&mut self.shown, on) };
        list.retain(|known| known != site);
        if is_listed {
            list.push(site.to_owned());
        }
    }

    pub fn switch_all(&mut self, on: bool) {
        self.all_sites = on;
        self.hidden.clear();
        self.shown.clear();
    }

    pub fn is_on(&self, site: &str) -> bool {
        let is_in = |list: &[String]| list.iter().any(|known| known == site);
        if self.all_sites { !is_in(&self.hidden) } else { is_in(&self.shown) }
    }
}

fn finite(value: &Value) -> Option<f64> {
    value.as_f64().filter(|number| number.is_finite())
}

/// A number, or nothing for a field that the user emptied.
#[expect(clippy::option_option, reason = "an emptied field is not a value of the wrong kind")]
fn optional(value: &Value) -> Option<Option<f64>> {
    if value.is_null() { Some(None) } else { finite(value).map(Some) }
}

fn texts(value: &Value) -> Option<Vec<String>> {
    value.as_array()?.iter().map(|text| text.as_str().map(str::to_owned)).collect()
}

fn evenly_spaced(spacing_km: f64, largest_km: Option<f64>) -> Result<Vec<f64>, Error> {
    let largest = largest_km.unwrap_or(0.0);
    check_largest(largest)?;
    spaced_radii(spacing_km, largest)
}

fn check_largest(largest_km: f64) -> Result<(), Error> {
    if largest_km <= LARGEST_KM {
        return Ok(());
    }
    Err(Error::new("a circle cannot be larger than {largest} km", vec![("largest", LARGEST_KM.into())]))
}

fn radius(text: &str) -> Result<f64, Error> {
    text.trim().replace(',', ".").parse().map_err(|_| Error::plain("every radius must be a number"))
}

fn missing(name: &str) -> Message {
    Message::new("{file}: this file is missing, add it again", vec![("file", name.into())])
}

/// An added file. Never a map without it: circles that suddenly ignore it would look just as right.
fn kept(library: &Library, name: &str) -> Result<PathBuf, Error> {
    let path = library.file_path(name);
    if path.exists() { Ok(path) } else { Err(Error::Refused(missing(name))) }
}

/// Names a site in saved settings. The position is part of it, because names repeat.
pub fn key(site: &LandingSite) -> String {
    format!("{} ({:.4}, {:.4})", site.name, site.lat, site.lon)
}

/// Read and merge the site files. A file that cannot be used becomes a warning, and the others still count.
pub fn load_sites(form: &Form, library: &Library) -> (Vec<LandingSite>, Vec<Message>) {
    let mut sites: Vec<LandingSite> = Vec::new();
    let mut warnings = Vec::new();
    for name in &form.site_files {
        let loaded = match read_sites(&library.file_path(name)) {
            Ok(loaded) => loaded,
            Err(error) => {
                warnings.push(if error.is_missing_file() { missing(name) } else { error.message() });
                continue;
            }
        };
        let file = ("file", name.as_str().into());
        if loaded.sites.is_empty() {
            warnings.push(Message::new("{file}: no landing site found", vec![file.clone()]));
        }
        if !loaded.skipped.is_empty() {
            let values = vec![file, ("count", loaded.skipped.len().into())];
            warnings.push(Message::new("{file}: lines that could not be read: {count}", values));
        }
        let (merged, differing) = add_sites(&sites, &loaded.sites);
        sites = merged;
        warnings.extend(differing);
    }
    if !form.elevations_m.is_empty() {
        // A typed elevation never replaces one that a file gives.
        for site in sites.iter_mut().filter(|site| site.elevation_m.is_none()) {
            let key = key(site);
            site.elevation_m = form.elevations_m.iter().find(|(known, _)| *known == key).map(|(_, typed)| *typed);
        }
    }
    (sites, warnings)
}
