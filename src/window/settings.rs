//! The settings, on the left of the window: sections, of which one is open. A closed one still says what is set.
//!
//! Those of a map are the same on its own sheet and in a booklet.

use std::sync::atomic::Ordering;

use eframe::egui::{
    Align, Color32, Frame, Layout, Margin, Panel, Popup, PopupCloseBehavior, RichText, ScrollArea, Spinner, TextEdit,
    Ui, vec2,
};

use super::files::Role;
use super::look::{self, Icon};
use super::sources::source;
use super::widgets::{
    Chooser, FIELD_MARGIN, chip, cross, icon_button, icon_only, link, link_button, number_field, number_row, plain,
    section, title, toggle,
};
use super::{App, Place, Section, words};
use crate::form::{MapForm, SCALES, SPACINGS_KM, key, offered_groups};
use crate::messages::{Message, short};
use crate::render::{LetterWidth, Paper};
use crate::sites::{LandingSite, METRES_PER_FOOT, SiteKind};
use crate::texts::Language;
use crate::vac::Cycle;

/// With the short name that is shown, and the whole one.
const KINDS: [(SiteKind, &str, &str); 4] = [
    (SiteKind::GlidingAirfield, "Gliding", "Gliding airfields"),
    (SiteKind::GrassAirfield, "Grass", "Grass airfields"),
    (SiteKind::PavedAirfield, "Paved", "Paved airfields"),
    (SiteKind::Outlanding, "Outlanding", "Outlanding fields"),
];

fn group_name(group: &'static str) -> Message {
    match group {
        "RMZ" => Message::plain("RMZ (radio)"),
        "TMZ" => Message::plain("TMZ (transponder)"),
        "ASRA" => Message::plain("Parachuting and aerobatics"),
        "GSEC" => Message::plain("Glider sectors (club agreement)"),
        "Q" => Message::plain("Danger areas (D)"),
        letter => Message::new("Class {letter}", vec![("letter", letter.into())]),
    }
}

/// Put something in a list, or take it out.
fn switch<T: PartialEq>(values: &mut Vec<T>, value: T, on: bool) {
    values.retain(|known| *known != value);
    if on {
        values.push(value);
    }
}

impl App {
    /// Of a map on its own sheet.
    pub(super) fn settings(&mut self, ui: &mut Ui) {
        Panel::top("name").frame(Frame::new().inner_margin(Margin::symmetric(16, 9))).show(ui, |ui| self.header(ui));
        Panel::bottom("save")
            .frame(Frame::new().inner_margin(Margin::symmetric(16, 12)))
            .show(ui, |ui| self.save_map(ui));
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            self.sections(ui, &[Section::Files, Section::Map, Section::Circles, Section::Airspace, Section::Sites]);
        });
    }

    /// One under the other, with the open one spread out.
    pub(super) fn sections(&mut self, ui: &mut Ui, sections: &[Section]) {
        ui.spacing_mut().item_spacing.y = 0.0;
        for &which in sections {
            let (icon, name) = match which {
                Section::Files => (Icon::Files, self.say("Files")),
                Section::Map => (Icon::Map, self.say("Centre and page")),
                Section::Circles => (Icon::Circles, self.say("Circles")),
                Section::Airspace => (Icon::Airspace, self.say("Airspace")),
                Section::Sites => (Icon::Sites, self.say("Sites on the map")),
            };
            let is_open = self.open == Some(which);
            let (summary, colour) = self.summary(which);
            if section(ui, icon, &name, (&summary, colour), is_open) {
                self.open = (!is_open).then_some(which);
            }
            if is_open {
                let inside = Frame::new().inner_margin(Margin { left: 16, right: 16, top: 2, bottom: 14 });
                inside.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 5.0;
                    // A copy, because drawing the fields also needs the rest of the window.
                    let mut map = self.map().clone();
                    match which {
                        Section::Files => self.files(ui),
                        Section::Map => self.sheet(ui, &mut map),
                        Section::Circles => self.circles(ui, &mut map),
                        Section::Airspace => self.airspace(ui, &mut map),
                        Section::Sites => self.sites(ui, &mut map),
                    }
                    *self.map_mut() = map;
                });
            }
            let line = ui.max_rect().x_range();
            ui.painter().hline(line, ui.cursor().min.y, (1.0, look::LINE));
            ui.add_space(1.0);
        }
    }

    pub(super) fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            self.home_button(ui);
            ui.heading(self.say("Glide range map"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.menu_button(ui));
        });
    }

    /// Back to the choice of what to make.
    pub(super) fn home_button(&mut self, ui: &mut Ui) {
        if icon_only(ui, Icon::Home, &self.say("Back to the start"), 32.0) {
            self.go(ui.ctx(), Place::Start);
        }
    }

    pub(super) fn menu_button(&mut self, ui: &mut Ui) {
        let name = self.say("Language, units and saved settings");
        let (rect, menu) = ui.allocate_exact_size(vec2(36.0, 34.0), eframe::egui::Sense::click());
        menu.widget_info(|| eframe::egui::WidgetInfo::labeled(eframe::egui::Role::Button, true, &name));
        if menu.hovered() || menu.has_focus() {
            ui.painter().rect_filled(rect, 7.0, look::PALE);
        }
        Icon::Menu.paint(ui.painter(), rect.shrink2(vec2(8.0, 7.0)), look::SOFT);
        let menu = menu.on_hover_text(name);
        let popup = Popup::menu(&menu).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(260.0);
        popup.show(|ui| self.menu(ui));
    }

    fn menu(&mut self, ui: &mut Ui) {
        // The names of the languages are in their own.
        let languages = [(Language::French, "Français".to_owned()), (Language::English, "English".to_owned())];
        title(ui, &self.say("Language"));
        toggle(ui, &mut self.form.language, &languages, 260.0);
        title(ui, &self.say("Altitudes on the map"));
        let units = [(false, self.say("Metres")), (true, self.say("Feet"))];
        toggle(ui, &mut self.form.feet, &units, 260.0);
        title(ui, &self.say("Settings"));
        if ui.button(self.say("Save the settings…")).clicked() {
            let content = format!("{:#}", self.form.save()).into_bytes();
            self.save(ui.ctx(), "glide-range-map.json".to_owned(), content.into());
            ui.close();
        }
        if ui.button(self.say("Open settings…")).clicked() {
            self.ask(ui.ctx(), Role::Settings);
            ui.close();
        }
        title(ui, &self.say("Help"));
        self.guide_link(ui);
        ui.hyperlink_to(self.say("Report a problem"), super::REPORTS).on_hover_text(super::REPORTS);
        ui.separator();
        let version = self.say_with("Version {number}", "number", env!("CARGO_PKG_VERSION"));
        ui.label(RichText::new(version).small().color(look::SOFT));
    }

    /// The French guide has pictures. In English, there is the description of the program.
    pub(super) fn guide_link(&self, ui: &mut Ui) {
        let page = match self.form.language {
            Language::French => "https://github.com/bnogaro/glide-range-map/blob/main/docs/mode-d-emploi.md",
            Language::English => "https://github.com/bnogaro/glide-range-map#readme",
        };
        ui.hyperlink_to(self.say("User guide"), page).on_hover_text(page);
    }

    /// At any other size, distances measured on the paper would be wrong.
    pub(super) fn print_at_full_size(&self, ui: &mut Ui) {
        let text = RichText::new(self.say("Print it at 100%, without fitting it to the page."));
        ui.label(text.font(look::bold(13.0)).color(look::INK));
        self.hint(ui, "Then measure the scale bar with a ruler: its length is printed beside it.");
    }

    fn save_map(&mut self, ui: &mut Ui) {
        self.save_button(ui);
        ui.vertical_centered(|ui| {
            self.print_at_full_size(ui);
            if self.form.paper.explains_on_back() {
                self.hint(ui, "Print on both sides: the explanations are on the back, page 2.");
            }
        });
    }

    pub(super) fn save_button(&mut self, ui: &mut Ui) {
        let is_ready = self.is_ready() && self.placing.is_none();
        let colours = (Color32::WHITE, look::ACCENT, look::ACCENT);
        let size = vec2(ui.available_width(), 44.0);
        let button =
            ui.add_enabled_ui(is_ready, |ui| icon_button(ui, Icon::Save, &self.say("Save the PDF…"), colours, size));
        if button.inner.clicked() {
            self.save_pdf(ui.ctx());
        }
    }

    /// What is set in a section, the most important first since the end may be cut off.
    fn summary(&self, which: Section) -> (String, Color32) {
        let (form, map) = (&self.form, self.map());
        let text = match which {
            Section::Files if form.chart.is_empty() || form.site_files.is_empty() => {
                let text = match (form.chart.is_empty(), form.site_files.is_empty()) {
                    (true, false) => "The chart is missing",
                    (false, true) => "The site list is missing",
                    _ => "A chart and a site list are needed",
                };
                return (self.say(text), look::ORANGE);
            }
            Section::Files => {
                let others = [&form.terrain, &form.airspace].into_iter().filter(|name| !name.is_empty()).count();
                self.say_with("{count} files", "count", 1 + form.site_files.len() + others)
            }
            Section::Map => {
                let way = self.say(if map.landscape { "Landscape" } else { "Portrait" }).to_lowercase();
                let paper = match self.booklet_map() {
                    Some(of) if !of.facing => self.say("One page").to_lowercase(),
                    Some(_) => format!("{} {way}", self.say("Two facing pages").to_lowercase()),
                    None => format!("{} {way}", form.paper.code().to_uppercase()),
                };
                let centre = self.shot.outcome.drawing.as_ref().map_or("", |drawing| drawing.centre.name.as_str());
                let parts = [scale_name(map.scale), paper, centre.to_owned()];
                parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
            }
            Section::Circles => {
                let ratios: Vec<String> = map.glide_ratios.iter().flatten().map(|&ratio| self.decimal(ratio)).collect();
                let (Some(margin), false) = (map.margin_m, ratios.is_empty()) else {
                    return (self.say("A margin and a glide ratio are needed"), look::ORANGE);
                };
                let values = vec![("margin", self.decimal(margin).into()), ("ratios", ratios.join(" / ").into())];
                self.tell(&Message::new("Margin {margin} m, glide ratio {ratios}", values))
            }
            Section::Airspace if form.airspace.is_empty() => self.say("Not taken into account"),
            Section::Airspace => {
                let groups = offered_groups().filter(|group| map.allowed.iter().any(|allowed| allowed == group));
                let groups = groups.map(|group| short_name(group).map_or(group.to_owned(), |name| self.say(name)));
                let allowed: Vec<String> = groups.chain(map.allowed_zones.iter().cloned()).collect();
                if allowed.is_empty() {
                    self.say("Nothing allowed")
                } else {
                    self.say_with("Allowed: {names}", "names", allowed.join(", "))
                }
            }
            Section::Sites => self.drawing_sites().map_or_else(
                || self.say("No map yet"),
                |(shown, total)| {
                    let counts = vec![("shown", shown.into()), ("total", total.into())];
                    self.tell(&Message::new("{shown} of {total} drawn", counts))
                },
            ),
        };
        (text, look::SOFT)
    }

    /// How many sites in the frame are drawn, and how many there are.
    fn drawing_sites(&self) -> Option<(usize, usize)> {
        let sites = &self.shot.outcome.drawing.as_ref()?.in_frame;
        Some((sites.iter().filter(|site| self.map().draws(site)).count(), sites.len()))
    }

    fn decimal(&self, number: f64) -> String {
        if self.form.language == Language::French { short(number).replace('.', ",") } else { short(number) }
    }

    // Files

    pub(super) fn files(&mut self, ui: &mut Ui) {
        ui.spacing_mut().interact_size.y = 24.0;
        self.files_of_an_area(ui);
        ui.add_space(6.0);
        let form = &self.form;
        let one = |name: &String| if name.is_empty() { Vec::new() } else { vec![name.clone()] };
        let mut removed = None;
        for (role, kind, names, action) in [
            (Role::Chart, "Chart", one(&form.chart), "Choose the chart (PDF)…"),
            (Role::Sites, "Site list", form.site_files.clone(), "Add site files (CUP or CUPX)…"),
            (Role::Terrain, "Terrain", one(&form.terrain), "Add the terrain (XCSoar map, XCM)…"),
            (Role::Airspace, "Airspace", one(&form.airspace), "Add the airspace (OpenAir, TXT)…"),
        ] {
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.say(kind)).font(look::bold(13.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let is_first = names.is_empty() || role == Role::Sites;
                    let shown = self.say(if is_first { "Add…" } else { "Replace…" });
                    if link(ui, &shown, &self.say(action)) {
                        self.ask(ui.ctx(), role);
                    }
                    self.where_to_find(ui, role);
                });
            });
            for name in &names {
                // Nothing can be drawn without a chart, so it is only replaced.
                if role == Role::Chart {
                    ui.add(eframe::egui::Label::new(name).truncate());
                } else if self.file_row(ui, name) {
                    removed = Some((role, name.clone()));
                }
                if let Some((text, is_old)) = self.age(role, name) {
                    let colour = if is_old { look::ORANGE } else { look::SOFT };
                    ui.label(RichText::new(text).small().color(colour));
                }
            }
            if names.is_empty() {
                let is_needed = matches!(role, Role::Chart | Role::Sites);
                let colour = if is_needed { look::ORANGE } else { look::SOFT };
                ui.colored_label(colour, self.say(if is_needed { "Needed" } else { "Optional" }));
            }
        }
        match removed {
            Some((Role::Sites, name)) => self.form.site_files.retain(|known| *known != name),
            Some((Role::Terrain, _)) => self.form.terrain.clear(),
            Some((Role::Airspace, _)) => self.form.airspace.clear(),
            _ => {}
        }
        self.hint(ui, "You can also drop files on this window.");
    }

    /// From when a file is, and whether there may be a newer one.
    fn age(&self, role: Role, name: &str) -> Option<(String, bool)> {
        /// The SIA prints its charts about twice a year.
        const EDITION_DAYS: i32 = 183;
        let today = jiff::ZonedDateTime::now().date();
        let sheet = self.shot.outcome.sheet.as_ref().filter(|_| role == Role::Chart);
        let (date, text, old, is_old) = if let Some(date) = sheet.and_then(|sheet| sheet.valid_from) {
            let is_old = date.until(today).is_ok_and(|age| age.get_days() > EDITION_DAYS);
            let old = "In force since {date:%d/%m/%Y}: look for a newer edition";
            (date, "In force since {date:%d/%m/%Y}", old, is_old)
        } else {
            let date = self.library.added_on(name)?;
            // Airspace changes on the same days as the VAC charts.
            let is_old = role == Role::Airspace && date < Cycle::on(today).from;
            let old = "Added on {date:%d/%m/%Y}: airspace may have changed, download it again";
            (date, "Added on {date:%d/%m/%Y}", old, is_old)
        };
        Some((self.say_with(if is_old { old } else { text }, "date", date), is_old))
    }

    /// Everything but the chart, in a few clicks.
    fn files_of_an_area(&mut self, ui: &mut Ui) {
        let credit =
            "The sites, terrain and airspace, from XCSoar, planeur.net and openAIP (CC BY-NC 4.0). Not the chart.";
        if let Some(progress) = self.downloading.clone() {
            let [file, files] = [&progress.file, &progress.files].map(|count| count.load(Ordering::Relaxed));
            let megabytes = progress.bytes.load(Ordering::Relaxed) as f64 / 1e6;
            let text = if files == 0 {
                self.say("Reading the list of areas…")
            } else {
                let done = format!("{megabytes:.0}");
                let values = vec![("file", file.into()), ("files", files.into()), ("done", done.into())];
                self.tell(&Message::new("Downloading file {file} of {files}: {done} MB", values))
            };
            ui.horizontal(|ui| {
                ui.add(Spinner::new().size(16.0));
                ui.label(text);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if link(ui, &self.say("Cancel"), &self.say("Cancel the download")) {
                        progress.is_cancelled.store(true, Ordering::Relaxed);
                        self.downloading = None;
                    }
                });
            });
            ui.ctx().request_repaint_after_secs(0.2);
        } else if self.areas.is_empty() {
            let name = self.say("Download the files of an area…");
            // The quickest way to begin, so it stands out until there are files.
            let is_new = self.form.site_files.is_empty();
            let (words, fill) = if is_new { (Color32::WHITE, look::ACCENT) } else { (look::INK, Color32::WHITE) };
            let edge = if is_new { look::ACCENT } else { look::LINE };
            let size = vec2(ui.available_width(), 36.0);
            if icon_button(ui, Icon::Save, &name, (words, fill, edge), size).clicked() {
                self.list_areas(ui.ctx());
            }
            ui.label(RichText::new(self.say(credit)).small().color(look::SOFT));
        } else {
            let mut names: Vec<(&str, usize)> = self
                .areas
                .iter()
                .enumerate()
                .map(|(number, area)| (words::area(&area.name, self.form.language), number))
                .collect();
            let is_french = self.form.language == Language::French;
            names
                .sort_by_key(|&(name, number)| (is_french.then(|| words::rank(&self.areas[number].name)), plain(name)));
            let shown: Vec<&str> = names.iter().map(|(name, _)| *name).collect();
            let chooser = Chooser {
                name: &self.say("Files of an area"),
                chosen: &self.say("Choose an area…"),
                search: &self.say("Type to search"),
                nothing: &self.say("Nothing found"),
            };
            if let Some(chosen) = chooser.show(ui, &shown) {
                let area = self.areas[names[chosen].1].clone();
                self.download_area(ui.ctx(), area);
            }
            ui.label(RichText::new(self.say(credit)).small().color(look::SOFT));
        }
    }

    /// The pages where this kind of file can be downloaded, behind a question so that they take no room.
    fn where_to_find(&self, ui: &mut Ui, role: Role) {
        let Some(source) = source(role) else { return };
        ui.add_space(8.0);
        let question = link_button(ui, &self.say("Where to find it?"), &self.say(source.question));
        // It stays open while the browser is in front, to be read again there.
        let popup = Popup::menu(&question).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(290.0);
        let popup = popup.layout(Layout::top_down(Align::Min));
        popup.show(|ui| {
            ui.label(self.say(source.tip));
            for (name, address) in source.pages {
                ui.hyperlink_to(self.say(name), *address).on_hover_text(*address);
            }
        });
    }

    /// Something in a list, with a cross to take it off. True when that was clicked.
    pub(super) fn file_row(&self, ui: &mut Ui, name: &str) -> bool {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let remove = cross(ui, &self.say_with("Remove {name}", "name", name));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(eframe::egui::Label::new(name).truncate());
                });
                remove
            })
            .inner
        })
        .inner
    }

    // Map

    fn sheet(&mut self, ui: &mut Ui, map: &mut MapForm) {
        let centres = self.centres();
        let names: Vec<&str> = centres.iter().map(|site| site.name.as_str()).collect();
        let centre = self.shot.outcome.drawing.as_ref().map_or("", |drawing| drawing.centre.name.as_str());
        let chooser = Chooser {
            name: &self.say("Centre on a site"),
            chosen: centre,
            search: &self.say("Type to search"),
            nothing: &self.say("No such site on this chart"),
        };
        let chosen = chooser.show(ui, &names).and_then(|chosen| centres.get(chosen)).map(|site| (*site).clone());
        if let Some(site) = &chosen {
            (map.centre_site, map.centre_point) = (key(site), None);
            if let Some(of) = self.booklet_map_mut() {
                (of.north_km, of.east_km) = (Some(0.0), Some(0.0));
            }
        }
        self.hint(ui, "Or click on the map to centre it there.");
        let width = ui.available_width();
        let ways = [(true, self.say("Landscape")), (false, self.say("Portrait"))];
        if let Some(mut of) = self.booklet_map().cloned() {
            let (north, name) = (self.say("Moved to the north"), self.say("Kilometres to the north"));
            number_row(ui, &mut self.typed, &north, (&name, "km"), &mut of.north_km);
            let (east, name) = (self.say("Moved to the east"), self.say("Kilometres to the east"));
            number_row(ui, &mut self.typed, &east, (&name, "km"), &mut of.east_km);
            title(ui, &self.say("In the booklet"));
            let pages = [(false, self.say("One page")), (true, self.say("Two facing pages"))];
            toggle(ui, &mut of.facing, &pages, width);
            if of.facing {
                toggle(ui, &mut map.landscape, &ways, width);
                if !map.landscape {
                    self.hint(ui, "Turn the booklet to the right to read it.");
                }
            }
            if let Some(kept) = self.booklet_map_mut() {
                *kept = of;
            }
        } else {
            title(ui, &self.say("Paper"));
            let papers = [Paper::A5, Paper::A4, Paper::A3].map(|paper| (paper, paper.code().to_uppercase()));
            toggle(ui, &mut self.form.paper, &papers, width);
            toggle(ui, &mut map.landscape, &ways, width);
        }
        title(ui, &self.say("Scale"));
        toggle(ui, &mut map.scale, &SCALES.map(|scale| (scale, scale_name(scale))), width);
        title(ui, &self.say("Names and altitudes"));
        let widths = LetterWidth::ALL.into_iter().zip(["Narrow", "Medium", "Wide"]);
        let widths: Vec<(LetterWidth, String)> = widths.map(|(width, name)| (width, self.say(name))).collect();
        toggle(ui, &mut map.letter_width, &widths, width);
        let (shown, name) = (self.say("Size"), self.say("Size of the letters (points)"));
        number_row(ui, &mut self.typed, &shown, (&name, "pt"), &mut map.letter_size);
        let name = self.say("White background");
        ui.checkbox(&mut map.label_background, name);
    }

    pub(super) fn hint(&self, ui: &mut Ui, text: &'static str) {
        ui.label(RichText::new(self.say(text)).small().color(look::SOFT));
    }

    // Circles

    fn circles(&mut self, ui: &mut Ui, map: &mut MapForm) {
        let width = ui.available_width();
        title(ui, &self.say("Glide ratios"));
        let names = [1_usize, 2, 3].map(|count| self.say_with("Glide ratio {number}", "number", count));
        ui.horizontal(|ui| {
            for (name, ratio) in names.iter().zip(&mut map.glide_ratios) {
                number_field(ui, &mut self.typed, name, "", ratio, (width - 16.0) / 3.0);
            }
        });

        title(ui, &self.say("A circle every"));
        let mut spacings: Vec<(f64, String)> =
            SPACINGS_KM.iter().map(|&km| (km, format!("{} km", self.decimal(km)))).collect();
        spacings.push((0.0, self.say("Other")));
        toggle(ui, &mut map.spacing_km, &spacings, width);
        if map.spacing_km > 0.0 {
            let (shown, name) = (self.say("Up to"), self.say("Largest circle (km)"));
            number_row(ui, &mut self.typed, &shown, (&name, "km"), &mut map.largest_km);
        } else {
            self.radii(ui, map);
        }

        title(ui, &self.say("Safety margins"));
        let (shown, name) = (self.say("Above the field"), self.say("Margin above the field (m)"));
        number_row(ui, &mut self.typed, &shown, (&name, "m"), &mut map.margin_m);
        if !self.form.terrain.is_empty() {
            let (shown, name) = (self.say("Above the terrain"), self.say("Clearance above the terrain (m)"));
            number_row(ui, &mut self.typed, &shown, (&name, "m"), &mut map.clearance_m);
            title(ui, &self.say("When the terrain is in the way"));
            let ways = [(true, self.say("Go around it")), (false, self.say("Cut the circles"))];
            toggle(ui, &mut map.detours, &ways, width);
            let hint = self.say("Going around takes longer to draw.");
            ui.label(RichText::new(hint).small().color(look::SOFT));
        }

        title(ui, &self.say("Circles of neighbouring sites"));
        let modes = [(true, self.say("Overlap")), (false, self.say("Separate"))];
        toggle(ui, &mut map.overlap, &modes, width);
        if !map.overlap {
            let hint = self.say("They stop at equal altitude.");
            ui.label(RichText::new(hint).small().color(look::SOFT));
            let name = self.say("Middle lines");
            ui.checkbox(&mut map.middle_lines, name);
            self.line_ratio(ui, map);
            let name = self.say("Altitude for the whole area");
            // One altitude for a whole area could be inside blocked airspace in a part of it.
            ui.add_enabled_ui(self.form.airspace.is_empty(), |ui| {
                let why = self.say("Not with an airspace file: a part of the area could be in a blocked zone.");
                ui.checkbox(&mut map.whole_area, name).on_disabled_hover_text(why)
            });
        }
    }

    /// Which glide ratio the lines between sites are for, when there is a choice. The circles stop there even when
    /// the lines are not drawn.
    fn line_ratio(&self, ui: &mut Ui, map: &mut MapForm) {
        let mut choices: Vec<(usize, f64)> = Vec::new();
        for (index, ratio) in map.glide_ratios.iter().enumerate() {
            if let Some(ratio) = ratio.filter(|ratio| choices.iter().all(|(_, known)| known != ratio)) {
                choices.push((index + 1, ratio));
            }
        }
        if choices.len() < 2 {
            return;
        }
        let name = if map.middle_lines {
            self.say("Glide ratio of the middle lines")
        } else {
            self.say("Glide ratio where the circles stop")
        };
        title(ui, &name);
        let line_ratio = map.line_ratio();
        let current = choices.iter().find(|(_, ratio)| Some(*ratio) == line_ratio).map_or(1, |(number, _)| *number);
        let mut chosen = current;
        let names: Vec<(usize, String)> =
            choices.into_iter().map(|(number, ratio)| (number, self.decimal(ratio))).collect();
        toggle(ui, &mut chosen, &names, ui.available_width());
        // Until it is clicked, an emptied field keeps its choice, for when it is filled again.
        if chosen != current {
            map.line_ratio_number = chosen;
        }
    }

    /// The radii as one line of text. "2,5" is a decimal, so only spaces separate them.
    fn radii(&mut self, ui: &mut Ui, map: &mut MapForm) {
        let label = ui.label(self.say("Radii in km, separated by spaces"));
        let parts = |text: &str| -> Vec<String> {
            text.split([' ', ';']).filter(|part| !part.is_empty()).map(str::to_owned).collect()
        };
        let text = self.typed.entry("radii".to_owned()).or_default();
        if parts(text) != map.radii {
            *text = map.radii.join(" ");
        }
        let field = TextEdit::singleline(text).margin(FIELD_MARGIN).desired_width(f32::INFINITY);
        if ui.add(field).labelled_by(label.id).changed() {
            map.radii = parts(text);
        }
    }

    // Airspace

    /// What a glider may fly in.
    fn airspace(&mut self, ui: &mut Ui, map: &mut MapForm) {
        if self.form.airspace.is_empty() {
            ui.label(self.say("Add an airspace file to stop the circles where the glide would enter a zone."));
            if ui.button(self.say("Add the airspace (OpenAir, TXT)…")).clicked() {
                self.ask(ui.ctx(), Role::Airspace);
            }
            return;
        }
        title(ui, &self.say("The glide may cross"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for group in offered_groups() {
                let is_on = map.allowed.iter().any(|allowed| allowed == group);
                let name = self.tell(&group_name(group));
                // A class is known by its letter.
                let shown = if group.len() == 1 && group != "Q" { group } else { &name };
                if chip(ui, is_on, shown, &name) {
                    switch(&mut map.allowed, group.to_owned(), !is_on);
                }
            }
        });
        self.hint(ui, "Circles stop where it would enter anything else.");
        let names: Vec<&str> = self.zones.iter().map(String::as_str).collect();
        let chooser = Chooser {
            name: &self.say("Zones allowed one by one"),
            chosen: &self.say("Add a zone…"),
            search: &self.say("Type to search"),
            nothing: &self.say("Nothing found"),
        };
        if let Some(zone) = chooser.show(ui, &names).and_then(|chosen| self.zones.get(chosen)).cloned() {
            switch(&mut map.allowed_zones, zone, true);
        }
        // A zone allowed for another file stays listed, so that it can be taken off.
        let mut removed = None;
        for zone in &map.allowed_zones {
            if self.file_row(ui, zone) {
                removed = Some(zone.clone());
            }
        }
        if let Some(zone) = removed {
            switch(&mut map.allowed_zones, zone, false);
        }
        let (shown, name) = (self.say("Pressure (QNH)"), self.say("Pressure (QNH, hPa), for flight levels"));
        number_row(ui, &mut self.typed, &shown, (&name, "hPa"), &mut map.qnh_hpa);
    }

    // Sites

    /// The sites in the frame, each with a switch.
    fn sites(&mut self, ui: &mut Ui, map: &mut MapForm) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (kind, shown, name) in KINDS {
                let is_on = map.kinds.contains(&kind);
                if chip(ui, is_on, &self.say(shown), &self.say(name)) {
                    switch(&mut map.kinds, kind, !is_on);
                }
            }
        });
        let name = self.say("Also sites just outside the map");
        ui.checkbox(&mut map.off_map, name);
        let Some(drawing) = &self.shot.outcome.drawing else { return };
        let mut sites: Vec<LandingSite> = drawing.in_frame.clone();
        sites.sort_by(|one, other| one.name.cmp(&other.name));
        let name = self.say("Find a site on the map");
        let field = TextEdit::singleline(&mut self.search).hint_text(name.clone()).margin(FIELD_MARGIN);
        let field = ui.add(field.desired_width(f32::INFINITY));
        field.widget_info(|| eframe::egui::WidgetInfo::labeled(eframe::egui::Role::TextInput, true, &name));
        ui.horizontal(|ui| {
            for (text, on) in [("Select all", true), ("Select none", false)] {
                if link(ui, &self.say(text), &self.say(text)) {
                    map.switch_all(on);
                }
            }
        });
        let wanted = plain(&self.search);
        let mut found = sites.iter().filter(|site| plain(&site.name).contains(&wanted)).peekable();
        if found.peek().is_none() {
            ui.weak(self.say("Nothing found"));
        }
        ui.spacing_mut().interact_size.y = 26.0;
        for site in found {
            self.site(ui, map, site);
        }
    }

    fn site(&mut self, ui: &mut Ui, map: &mut MapForm, site: &LandingSite) {
        let name = key(site);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let typed = self.form.elevations_m.iter().position(|(known, _)| *known == name);
                if site.elevation_m.is_none() || typed.is_some() {
                    let before = typed.map(|number| self.form.elevations_m[number].1);
                    let mut elevation = before;
                    let label = self.say_with("Elevation of {name} (m)", "name", site.name.as_str());
                    number_field(ui, &mut self.typed, &label, "m", &mut elevation, 84.0);
                    if elevation != before {
                        self.form.elevations_m.retain(|(known, _)| *known != name);
                        self.form.elevations_m.extend(elevation.map(|elevation| (name.clone(), elevation)));
                    }
                    if elevation.is_none() {
                        ui.label(RichText::new(self.say("elevation?")).small().color(look::ORANGE));
                    }
                } else if self.is_without_circles(site) {
                    ui.label(RichText::new(self.say("no circles")).small().color(look::ORANGE));
                } else if let Some(elevation) = site.elevation_m {
                    // Rounded up, as every altitude here.
                    let (number, unit) =
                        if self.form.feet { (elevation / METRES_PER_FOOT, "ft") } else { (elevation, "m") };
                    let text = format!("{} {unit}", (number - 1e-6).ceil());
                    ui.label(RichText::new(text).small().color(look::SOFT));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let mut on = map.is_on(&name);
                    let is_offered = map.kinds.contains(&site.kind);
                    ui.style_mut().wrap_mode = Some(eframe::egui::TextWrapMode::Truncate);
                    if ui.add_enabled_ui(is_offered, |ui| ui.checkbox(&mut on, &site.name).changed()).inner {
                        map.switch(&name, on);
                    }
                });
            });
        });
    }

    fn is_without_circles(&self, site: &LandingSite) -> bool {
        let is_about = |warning: &&Message| warning.core().text_of("site") == Some(site.name.as_str());
        self.shot.outcome.warnings.iter().filter(is_about).any(super::says_no_circles)
    }
}

pub(super) fn scale_name(scale: f64) -> String {
    format!("1:{}\u{a0}000", scale / 1000.0)
}

/// As it is written among the others.
fn short_name(group: &'static str) -> Option<&'static str> {
    match group {
        "ASRA" => Some("parachuting"),
        "GSEC" => Some("glider sectors"),
        "Q" => Some("D areas"),
        // Known by its letters.
        _ => None,
    }
}
