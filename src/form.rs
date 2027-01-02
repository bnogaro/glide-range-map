//! What the page asks for, and how it becomes a map.

use std::path::PathBuf;

use jiff::civil::Date;
use serde_json::{Map, Value, json};

use crate::airspace::{ALLOWED, Airspace, CLASSES};
use crate::booklet::{Checklist, MicrolightCards, Vac};
use crate::charts::ChartSheet;
use crate::glide::{GlideSettings, Unit, spaced_radii};
use crate::library::Library;
use crate::messages::{Error, Message};
use crate::render::{Centre, GlideRulers, LetterWidth, Lettering, PageSettings, Paper, Sheet};
use crate::sites::{LandingSite, SiteKind, add_sites, read_sites};
use crate::terrain::{CLEARANCE_M, Ground};
use crate::texts::Language;

pub const SCALES: [f64; 3] = [125_000.0, 250_000.0, 500_000.0];
pub const SPACINGS_KM: [f64; 3] = [2.5, 5.0, 10.0];
/// Beyond this, a typing mistake would only make the computer draw thousands of circles.
pub const LARGEST_KM: f64 = 200.0;
const RATIOS: usize = 3;
/// Of a new glide ratio ruler.
pub const RULER_RATIOS: [f64; 3] = [10.0, 15.0, 20.0];

/// Restricted and prohibited areas can only be allowed one by one.
pub fn offered_groups() -> impl Iterator<Item = &'static str> {
    CLASSES.into_iter().chain(["RMZ", "TMZ", "ASRA", "GSEC", "Q"])
}

/// The sizes that the pages of a booklet can have.
pub const PAGES: [Paper; 2] = [Paper::A5, Paper::A6];

/// The settings of one map, whatever it is printed on.
#[derive(Clone, Debug, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "each of these is a switch of the window")]
pub struct MapForm {
    pub clearance_m: Option<f64>,
    /// Whether the lines count with detours around the terrain and airspace, or only with straight glides.
    pub detours: bool,
    pub allowed: Vec<String>,
    pub allowed_zones: Vec<String>,
    pub qnh_hpa: Option<f64>,
    /// A site, by its key, or a point clicked on the map: longitude and latitude. Neither means the first site.
    pub centre_site: String,
    pub centre_point: Option<[f64; 2]>,
    /// In a booklet, only for a map over two pages: one page is always portrait.
    pub landscape: bool,
    pub scale: f64,
    /// 0 means the radii are typed one by one.
    pub spacing_km: f64,
    pub largest_km: Option<f64>,
    pub radii: Vec<String>,
    pub glide_ratios: [Option<f64>; RATIOS],
    /// Which of them the lines between sites are for, counted from 1 as in the window.
    pub line_ratio_number: usize,
    pub margin_m: Option<f64>,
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
}

impl Default for MapForm {
    fn default() -> Self {
        let lettering = Lettering::default();
        Self {
            clearance_m: Some(CLEARANCE_M),
            detours: true,
            allowed: ALLOWED.map(str::to_owned).to_vec(),
            allowed_zones: Vec::new(),
            qnh_hpa: Some(1013.0),
            centre_site: String::new(),
            centre_point: None,
            landscape: true,
            scale: 250_000.0,
            spacing_km: 5.0,
            largest_km: Some(20.0),
            radii: Vec::new(),
            glide_ratios: [Some(10.0), Some(20.0), None],
            line_ratio_number: 1,
            margin_m: Some(300.0),
            // Overlapping circles hide the chart where there are many sites.
            overlap: false,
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
        }
    }
}

/// A map of a booklet: all of its settings are its own.
#[derive(Clone, Debug, PartialEq)]
pub struct BookletMap {
    /// Over two facing pages.
    pub facing: bool,
    /// How far its middle is from its centre.
    pub north_km: Option<f64>,
    pub east_km: Option<f64>,
    pub map: MapForm,
}

impl BookletMap {
    pub fn new(map: MapForm) -> Self {
        Self { facing: false, north_km: Some(0.0), east_km: Some(0.0), map }
    }

    /// The name of the site at its centre, or nothing when the user did not choose one.
    pub fn site(&self) -> &str {
        if self.map.centre_point.is_some() {
            return "";
        }
        self.map.centre_site.rsplit_once(" (").map_or(self.map.centre_site.as_str(), |(name, _)| name)
    }

    /// To the east and to the north.
    pub fn moved_km(&self) -> Result<(f64, f64), Error> {
        self.east_km.zip(self.north_km).ok_or_else(|| Error::plain("how far the map moves is missing"))
    }

    fn save(&self) -> Value {
        let mut fields = Map::new();
        fields.insert("facing".to_owned(), self.facing.into());
        fields.insert("north_km".to_owned(), saved_or_null(self.north_km));
        fields.insert("east_km".to_owned(), saved_or_null(self.east_km));
        fields.append(&mut self.map.save());
        Value::Object(fields)
    }

    fn load(value: &Value) -> Option<Self> {
        let mut map = Self::new(MapForm::default());
        for (name, value) in value.as_object()? {
            match name.as_str() {
                "facing" => map.facing = value.as_bool()?,
                "north_km" => map.north_km = optional(value)?,
                "east_km" => map.east_km = optional(value)?,
                name => map.map.set(name, value)?,
            }
        }
        Some(map)
    }
}

/// A kept PDF file of the booklet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChecklistForm {
    pub file: String,
    /// In the table of contents. Empty for the name of the file.
    pub name: String,
}

impl ChecklistForm {
    fn save(&self) -> Value {
        json!({"file": self.file, "name": self.name})
    }

    /// Only the name of the file was saved when that was the only name.
    fn load(value: &Value) -> Option<Self> {
        if let Some(file) = value.as_str() {
            return Some(Self { file: file.to_owned(), ..Self::default() });
        }
        let text = |name| value.get(name)?.as_str().map(str::to_owned);
        Some(Self { file: text("file")?, name: text("name")? })
    }
}

/// What a booklet has besides the files.
#[derive(Clone, Debug, PartialEq)]
pub struct BookletForm {
    /// Whether the last thing made with this form was its booklet, or its map on a sheet.
    pub is_on: bool,
    /// The size of its pages: one of `PAGES`.
    pub page: Paper,
    /// In their order. None until a booklet is begun.
    pub maps: Vec<BookletMap>,
    pub vac: Vac,
    pub microlight_cards: MicrolightCards,
    pub checklists: Vec<ChecklistForm>,
    /// Whether the file is for a print shop, with an edge to cut off.
    pub to_the_edge: bool,
}

impl Default for BookletForm {
    fn default() -> Self {
        Self {
            is_on: false,
            page: Paper::A5,
            maps: Vec::new(),
            vac: Vac::Landing,
            microlight_cards: MicrolightCards::None,
            checklists: Vec::new(),
            to_the_edge: false,
        }
    }
}

impl BookletForm {
    pub fn paper_of(&self, map: &BookletMap) -> Paper {
        if map.facing { self.page.facing() } else { self.page }
    }

    fn save(&self) -> Value {
        json!({
            "is_on": self.is_on,
            "page": self.page.code(),
            "maps": self.maps.iter().map(BookletMap::save).collect::<Vec<_>>(),
            "vac": self.vac.code(),
            "microlight_cards": self.microlight_cards.code(),
            "checklists": self.checklists.iter().map(ChecklistForm::save).collect::<Vec<_>>(),
            "to_the_edge": self.to_the_edge,
        })
    }

    fn load(value: &Value) -> Option<Self> {
        let mut booklet = Self::default();
        for (name, value) in value.as_object()? {
            match name.as_str() {
                "is_on" => booklet.is_on = value.as_bool()?,
                "page" => booklet.page = PAGES.into_iter().find(|page| Some(page.code()) == value.as_str())?,
                "maps" => booklet.maps = value.as_array()?.iter().map(BookletMap::load).collect::<Option<_>>()?,
                "vac" => booklet.vac = Vac::from_code(value.as_str()?)?,
                "microlight_cards" => booklet.microlight_cards = MicrolightCards::from_code(value.as_str()?)?,
                "checklists" => {
                    booklet.checklists = value.as_array()?.iter().map(ChecklistForm::load).collect::<Option<_>>()?;
                }
                "to_the_edge" => booklet.to_the_edge = value.as_bool()?,
                // Of the time when a booklet had one or two maps: see `maps_of_before`.
                "pages" | "second" => {}
                _ => return None,
            }
        }
        Some(booklet)
    }
}

/// The glide ratio rulers, which are printed on a sheet of their own.
#[derive(Clone, Debug, PartialEq)]
pub struct RulerForm {
    /// Whether they are the last thing made with this form.
    pub is_on: bool,
    pub sheet: Sheet,
    /// Some of `SCALES`.
    pub scales: Vec<f64>,
    pub glide_ratios: Vec<Option<f64>>,
}

impl Default for RulerForm {
    fn default() -> Self {
        Self {
            is_on: false,
            sheet: Sheet::Clear,
            scales: vec![250_000.0, 500_000.0],
            glide_ratios: RULER_RATIOS.map(Some).to_vec(),
        }
    }
}

impl RulerForm {
    pub fn switch(&mut self, scale: f64, on: bool) {
        self.scales.retain(|known| *known != scale);
        if on {
            self.scales.push(scale);
            self.scales.sort_by(f64::total_cmp);
        }
    }

    fn save(&self) -> Value {
        json!({
            "is_on": self.is_on,
            "sheet": self.sheet.code(),
            "scales": self.scales.iter().copied().map(saved).collect::<Vec<_>>(),
            "glide_ratios": self.glide_ratios.iter().copied().map(saved_or_null).collect::<Vec<_>>(),
        })
    }

    fn load(value: &Value) -> Option<Self> {
        let mut ruler = Self::default();
        for (name, value) in value.as_object()? {
            match name.as_str() {
                "is_on" => ruler.is_on = value.as_bool()?,
                "sheet" => ruler.sheet = Sheet::from_code(value.as_str()?)?,
                "scales" => {
                    let scale = |value: &Value| finite(value).filter(|scale| SCALES.contains(scale));
                    ruler.scales = value.as_array()?.iter().map(scale).collect::<Option<_>>()?;
                }
                "glide_ratios" => {
                    ruler.glide_ratios = value.as_array()?.iter().map(optional).collect::<Option<_>>()?;
                }
                _ => return None,
            }
        }
        Some(ruler)
    }
}

/// The maps of a booklet saved when it had at most two: the first had the settings of the only map, and the second
/// a few of its own. None when they cannot be read.
fn maps_of_before(booklet: &Value, first: &MapForm) -> Option<Vec<BookletMap>> {
    let lying = |map: &mut BookletMap, pages: &Value| {
        map.facing = pages.get("facing")?.as_bool()?;
        map.map.landscape = pages.get("landscape")?.as_bool()?;
        Some(())
    };
    let mut maps = vec![BookletMap::new(first.clone())];
    if let Some(pages) = booklet.get("pages") {
        lying(&mut maps[0], pages)?;
    }
    if let Some(second) = booklet.get("second").filter(|second| second.get("is_there") == Some(&Value::Bool(true))) {
        let mut map = maps[0].clone();
        lying(&mut map, second.get("pages")?)?;
        map.north_km = optional(second.get("north_km")?)?;
        map.east_km = optional(second.get("east_km")?)?;
        for name in ["scale", "spacing_km", "largest_km"] {
            map.map.set(name, second.get(name)?)?;
        }
        maps.push(map);
    }
    Some(maps)
}

/// All the settings, as simple values that can be saved to a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    // For every map.
    pub language: Language,
    pub feet: bool,
    pub chart: String,
    pub site_files: Vec<String>,
    /// An `XCSoar` map file, or nothing to ignore the terrain.
    pub terrain: String,
    /// An `OpenAir` file, or nothing to ignore the airspace.
    pub airspace: String,
    /// Typed for sites whose file gives no elevation.
    pub elevations_m: Vec<(String, f64)>,

    /// Of the map on its own sheet, as is the next one.
    pub paper: Paper,
    pub map: MapForm,
    pub booklet: BookletForm,
    pub ruler: RulerForm,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            language: Language::French,
            feet: false,
            chart: String::new(),
            site_files: Vec::new(),
            terrain: String::new(),
            airspace: String::new(),
            elevations_m: Vec::new(),
            paper: Paper::A4,
            map: MapForm::default(),
            booklet: BookletForm::default(),
            ruler: RulerForm::default(),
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

impl MapForm {
    fn save(&self) -> Map<String, Value> {
        let optional = saved_or_null;
        let fields = json!({
            "clearance_m": optional(self.clearance_m),
            "detours": self.detours,
            "allowed": self.allowed,
            "allowed_zones": self.allowed_zones,
            "qnh_hpa": optional(self.qnh_hpa),
            "centre_site": self.centre_site,
            "centre_point": self.centre_point.map_or(Vec::new(), |point| point.to_vec()),
            "landscape": self.landscape,
            "scale": saved(self.scale),
            "spacing_km": saved(self.spacing_km),
            "largest_km": optional(self.largest_km),
            "radii": self.radii,
            "glide_ratios": self.glide_ratios.map(optional),
            "line_ratio_number": self.line_ratio_number,
            "margin_m": optional(self.margin_m),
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
        });
        if let Value::Object(fields) = fields { fields } else { Map::new() }
    }

    /// Set one field. None when there is no such field, or it cannot have this value.
    fn set(&mut self, name: &str, value: &Value) -> Option<()> {
        match name {
            "clearance_m" => self.clearance_m = optional(value)?,
            "detours" => self.detours = value.as_bool()?,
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
            _ => return None,
        }
        Some(())
    }

    /// The glide ratio that the lines are for: the first one when the chosen field is empty.
    pub fn line_ratio(&self) -> Option<f64> {
        let chosen = self.line_ratio_number.checked_sub(1).and_then(|index| *self.glide_ratios.get(index)?);
        chosen.or_else(|| self.glide_ratios.iter().copied().flatten().next())
    }

    pub fn glide_settings(&self, unit: Unit) -> Result<GlideSettings, Error> {
        let radii = if self.spacing_km > 0.0 {
            let largest = self.largest_km.unwrap_or(0.0);
            check_largest(largest)?;
            spaced_radii(self.spacing_km, largest)?
        } else {
            let mut typed: Vec<f64> = self.radii.iter().map(|text| radius(text)).collect::<Result<_, _>>()?;
            typed.sort_by(f64::total_cmp);
            typed.dedup();
            check_largest(typed.last().copied().unwrap_or(0.0))?;
            typed
        };
        let margin_m = self.margin_m.ok_or_else(|| Error::plain("the margin is missing"))?;
        let ratios: Vec<f64> = self.glide_ratios.iter().copied().flatten().collect();
        let settings = GlideSettings::new(&radii, &ratios, margin_m, unit)?;
        match self.line_ratio() {
            Some(ratio) => settings.with_line_ratio(ratio),
            None => Ok(settings),
        }
    }

    /// Where the map is centred, or None when no site is on the chart. A centre from another chart does not count.
    pub fn centre(&self, sites: &[LandingSite], sheet: &ChartSheet) -> Option<Centre> {
        if let Some([lon, lat]) = self.centre_point.filter(|[lon, lat]| sheet.shows(*lon, *lat)) {
            return Some(Centre { lon, lat, name: String::new() });
        }
        let on_chart = |site: &&LandingSite| sheet.shows(site.lon, site.lat);
        let chosen = sites.iter().filter(on_chart).find(|site| key(site) == self.centre_site);
        chosen.or_else(|| sites.iter().find(on_chart)).map(Centre::from)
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

impl Form {
    pub fn save(&self) -> Value {
        // On one level with the settings of the map, as they have always been.
        let mut fields = Map::new();
        for (name, value) in [
            ("language", self.language.code().into()),
            ("feet", self.feet.into()),
            ("chart", self.chart.as_str().into()),
            ("site_files", json!(self.site_files)),
            ("terrain", self.terrain.as_str().into()),
            ("airspace", self.airspace.as_str().into()),
            (
                "elevations_m",
                self.elevations_m.iter().map(|(key, typed)| (key.clone(), saved(*typed))).collect::<Map<_, _>>().into(),
            ),
            ("paper", self.paper.code().into()),
        ] {
            fields.insert(name.to_owned(), value);
        }
        fields.append(&mut self.map.save());
        fields.insert("booklet".to_owned(), self.booklet.save());
        fields.insert("ruler".to_owned(), self.ruler.save());
        Value::Object(fields)
    }

    /// Read saved settings. Anything unexpected is refused, rather than drawn into a wrong map.
    pub fn load(data: &Value) -> Result<Self, Error> {
        Self::read(data).ok_or_else(|| Error::plain("this is not a settings file"))
    }

    fn read(data: &Value) -> Option<Self> {
        let mut form = Self::default();
        for (name, value) in data.as_object()? {
            form.set(name, value)?;
        }
        if let Some(booklet) = data.get("booklet").filter(|_| form.booklet.is_on && form.booklet.maps.is_empty()) {
            form.booklet.maps = maps_of_before(booklet, &form.map)?;
        }
        Some(form)
    }

    fn set(&mut self, name: &str, value: &Value) -> Option<()> {
        match name {
            "language" => self.language = Language::from_code(value.as_str()?)?,
            "feet" => self.feet = value.as_bool()?,
            "chart" => value.as_str()?.clone_into(&mut self.chart),
            "site_files" => self.site_files = texts(value)?,
            "terrain" => value.as_str()?.clone_into(&mut self.terrain),
            "airspace" => value.as_str()?.clone_into(&mut self.airspace),
            "elevations_m" => {
                let pair = |(key, value): (&String, &Value)| Some((key.clone(), finite(value)?));
                self.elevations_m = value.as_object()?.iter().map(pair).collect::<Option<_>>()?;
            }
            "paper" => self.paper = Paper::from_code(value.as_str()?)?,
            "booklet" => self.booklet = BookletForm::load(value)?,
            "ruler" => self.ruler = RulerForm::load(value)?,
            name => self.map.set(name, value)?,
        }
        Some(())
    }

    pub fn unit(&self) -> Unit {
        if self.feet { Unit::Feet } else { Unit::Metres }
    }

    /// The glide ratio rulers, or why they cannot be made.
    pub fn rulers(&self) -> Result<GlideRulers, Error> {
        let ratios: Vec<f64> = self.ruler.glide_ratios.iter().copied().flatten().collect();
        GlideRulers::new(&self.ruler.scales, &ratios, self.ruler.sheet, self.unit(), self.language)
    }

    fn ground(&self, map: &MapForm, library: &Library) -> Result<Option<Ground>, Error> {
        if self.terrain.is_empty() {
            if self.airspace.is_empty() {
                return Ok(None);
            }
            return Err(Error::plain("the airspace needs the terrain too: add an XCSoar map (XCM)"));
        }
        let clearance_m = map.clearance_m.ok_or_else(|| Error::plain("the clearance above the ground is missing"))?;
        let path = kept(library, &self.terrain)?;
        Ok(Some(Ground { path, clearance_m, airspace: self.airspace(map, library)?, detours: map.detours }))
    }

    fn airspace(&self, map: &MapForm, library: &Library) -> Result<Option<Airspace>, Error> {
        if self.airspace.is_empty() {
            return Ok(None);
        }
        let qnh_hpa = map.qnh_hpa.ok_or_else(|| Error::plain("the pressure is missing"))?;
        let path = kept(library, &self.airspace)?;
        Ok(Some(Airspace { path, allowed: map.allowed.clone(), allowed_zones: map.allowed_zones.clone(), qnh_hpa }))
    }

    /// Of a map on its own sheet.
    pub fn page_settings(
        &self,
        map: &MapForm,
        library: &Library,
        centre: Centre,
        created: Date,
    ) -> Result<PageSettings, Error> {
        let size = map.letter_size.ok_or_else(|| Error::plain("the size of the letters is missing"))?;
        Ok(PageSettings {
            centre,
            created,
            paper: self.paper,
            landscape: map.landscape,
            to_the_edge: false,
            scale: map.scale,
            language: self.language,
            overlap: map.overlap,
            whole_area: map.whole_area && !map.overlap,
            moved_km: (0.0, 0.0),
            middle_lines: map.middle_lines,
            off_map: map.off_map,
            lettering: Lettering { width: map.letter_width, size, background: map.label_background },
            ground: self.ground(map, library)?,
        })
    }

    /// The same map in the booklet.
    pub fn booklet_page(&self, of: &BookletMap, page: PageSettings) -> Result<PageSettings, Error> {
        Ok(PageSettings {
            paper: self.booklet.paper_of(of),
            landscape: of.facing && of.map.landscape,
            to_the_edge: self.booklet.to_the_edge,
            moved_km: of.moved_km()?,
            ..page
        })
    }

    /// The checklists of the booklet, or an error when one is missing.
    pub fn checklists(&self, library: &Library) -> Result<Vec<Checklist>, Error> {
        let kept = |list: &ChecklistForm| {
            let path = library.checklist_path(&list.file);
            if path.exists() { Ok(Checklist::new(path, &list.name)) } else { Err(Error::Refused(missing(&list.file))) }
        };
        self.booklet.checklists.iter().map(kept).collect()
    }

    /// What is wrong with the numbers of a map, without drawing it.
    pub fn problem(&self, of: &BookletMap) -> Option<Error> {
        let map = &of.map;
        map.glide_settings(self.unit()).err().or_else(|| of.moved_km().err())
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
