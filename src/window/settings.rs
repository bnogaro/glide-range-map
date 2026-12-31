//! The settings, on the left of the window: five sections, of which one is open. A closed one still says what is set.

use std::sync::atomic::Ordering;

use eframe::egui::{
    Align, Button, Color32, Frame, Layout, Margin, Panel, Popup, PopupCloseBehavior, RichText, ScrollArea, Spinner,
    TextEdit, Ui, vec2,
};

use super::files::Role;
use super::look::{self, Icon};
use super::sources::source;
use super::widgets::{
    Chooser, FIELD_MARGIN, chip, cross, icon_button, icon_only, link, link_button, number_field, number_row, plain,
    section, title, toggle,
};
use super::{App, Section, uncut_mm, words};
use crate::booklet::{Vac, letter};
use crate::form::{PAGES, Pages, SCALES, SPACINGS_KM, key, offered_groups};
use crate::messages::{Message, short};
use crate::render::{LetterWidth, Paper};
use crate::sites::{LandingSite, METRES_PER_FOOT, SiteKind};
use crate::texts::Language;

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
    pub(super) fn settings(&mut self, ui: &mut Ui) {
        Panel::top("name").frame(Frame::new().inner_margin(Margin::symmetric(16, 9))).show(ui, |ui| self.header(ui));
        Panel::bottom("save")
            .frame(Frame::new().inner_margin(Margin::symmetric(16, 12)))
            .show(ui, |ui| self.save_map(ui));
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let has_booklet = self.form.booklet.is_on;
            for (which, icon, name) in [
                (Section::Files, Icon::Files, "Files"),
                (Section::Map, Icon::Map, "Map"),
                (Section::Booklet, Icon::Booklet, "Booklet"),
                (Section::Circles, Icon::Circles, "Circles"),
                (Section::Airspace, Icon::Airspace, "Airspace"),
                (Section::Sites, Icon::Sites, "Sites"),
            ]
            .into_iter()
            .filter(|(which, ..)| has_booklet || *which != Section::Booklet)
            {
                let is_open = self.open == Some(which);
                let (summary, colour) = self.summary(which);
                if section(ui, icon, &self.say(name), (&summary, colour), is_open) {
                    self.open = (!is_open).then_some(which);
                }
                if is_open {
                    let inside = Frame::new().inner_margin(Margin { left: 16, right: 16, top: 2, bottom: 14 });
                    inside.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 5.0;
                        match which {
                            Section::Files => self.files(ui),
                            Section::Map => self.sheet(ui),
                            Section::Booklet => self.booklet(ui),
                            Section::Circles => self.circles(ui),
                            Section::Airspace => self.airspace(ui),
                            Section::Sites => self.sites(ui),
                        }
                    });
                }
                let line = ui.max_rect().x_range();
                ui.painter().hline(line, ui.cursor().min.y, (1.0, look::LINE));
                ui.add_space(1.0);
            }
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.heading(self.say("Glide range map"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
            });
        });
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
        ui.separator();
        let version = self.say_with("Version {number}", "number", env!("CARGO_PKG_VERSION"));
        ui.label(RichText::new(version).small().color(look::SOFT));
    }

    fn save_map(&mut self, ui: &mut Ui) {
        let is_ready = self.is_ready() && self.placing.is_none();
        let colours = (Color32::WHITE, look::ACCENT, look::ACCENT);
        let size = vec2(ui.available_width(), 44.0);
        let button =
            ui.add_enabled_ui(is_ready, |ui| icon_button(ui, Icon::Save, &self.say("Save the PDF…"), colours, size));
        if button.inner.clicked() {
            self.save_pdf(ui.ctx());
        }
        let uncut = |page| {
            let (width, height) = uncut_mm(page);
            let values = vec![("width", width.into()), ("height", height.into())];
            self.tell(&Message::new("For a print shop: pages of {width} × {height} mm, with 5 mm to cut off.", values))
        };
        let hint = if self.form.booklet.is_on && self.form.booklet.to_the_edge {
            uncut(self.form.booklet.page)
        } else {
            self.say(match (self.form.booklet.is_on, self.form.booklet.page) {
                (true, Paper::A6) => "Print it at 100% on both sides of A6 paper, or as a booklet on A5 paper.",
                (true, _) => "Print it at 100% on both sides of A5 paper, or as a booklet on A4 paper.",
                (false, _) => "Print it at 100%, without fitting it to the page.",
            })
        };
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(hint).small().color(look::SOFT));
            if !self.form.booklet.is_on && self.form.paper.explains_on_back() {
                let hint = self.say("Print on both sides: the explanations are on the back, page 2.");
                ui.label(RichText::new(hint).small().color(look::SOFT));
            }
        });
    }

    /// What is set in a section, the most important first since the end may be cut off.
    fn summary(&self, which: Section) -> (String, Color32) {
        let form = &self.form;
        let text = match which {
            Section::Files if form.chart.is_empty() || form.site_files.is_empty() => {
                return (self.say("A chart and a site file are needed"), look::ORANGE);
            }
            Section::Files => {
                let others = [&form.terrain, &form.airspace].into_iter().filter(|name| !name.is_empty()).count();
                self.say_with("{count} files", "count", 1 + form.site_files.len() + others)
            }
            Section::Map => {
                let way = self.say(if form.landscape { "Landscape" } else { "Portrait" }).to_lowercase();
                let paper = if form.booklet.is_on {
                    format!("{} {}", self.say("Booklet").to_lowercase(), form.booklet.page.code().to_uppercase())
                } else {
                    format!("{} {way}", form.paper.code().to_uppercase())
                };
                let centre = self.outcome.drawing.as_ref().map_or("", |drawing| drawing.centre.name.as_str());
                let parts = [scale_name(form.scale), paper, centre.to_owned()];
                parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
            }
            Section::Booklet => {
                let booklet = &form.booklet;
                let maps = if booklet.second.is_there { "Two maps" } else { "One map" };
                let vac = (booklet.vac != Vac::None).then(|| self.say("with VAC charts"));
                let count = booklet.checklists.len();
                let lists = (count > 0).then(|| self.say_with("checklists: {count}", "count", count));
                let parts = [Some(self.say(maps)), vac, lists];
                parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
            }
            Section::Circles => {
                let ratios: Vec<String> =
                    form.glide_ratios.iter().flatten().map(|&ratio| self.decimal(ratio)).collect();
                let (Some(margin), false) = (form.margin_m, ratios.is_empty()) else {
                    return (self.say("A margin and a glide ratio are needed"), look::ORANGE);
                };
                let values = vec![("margin", self.decimal(margin).into()), ("ratios", ratios.join(" / ").into())];
                self.tell(&Message::new("Margin {margin} m, glide ratio {ratios}", values))
            }
            Section::Airspace if form.airspace.is_empty() => self.say("Not taken into account"),
            Section::Airspace => {
                let groups = offered_groups().filter(|group| form.allowed.iter().any(|allowed| allowed == group));
                let groups = groups.map(|group| short_name(group).map_or(group.to_owned(), |name| self.say(name)));
                let allowed: Vec<String> = groups.chain(form.allowed_zones.iter().cloned()).collect();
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
        let sites = &self.outcome.drawing.as_ref()?.in_frame;
        Some((sites.iter().filter(|site| self.form.draws(site)).count(), sites.len()))
    }

    fn decimal(&self, number: f64) -> String {
        if self.form.language == Language::French { short(number).replace('.', ",") } else { short(number) }
    }

    // Files

    fn files(&mut self, ui: &mut Ui) {
        ui.spacing_mut().interact_size.y = 24.0;
        let form = &self.form;
        let one = |name: &String| if name.is_empty() { Vec::new() } else { vec![name.clone()] };
        let mut removed = None;
        for (role, kind, names, action) in [
            (Role::Chart, "Chart", one(&form.chart), "Choose the chart (PDF)…"),
            (Role::Sites, "Sites", form.site_files.clone(), "Add site files (CUP or CUPX)…"),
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
        ui.label(RichText::new(self.say("You can also drop files on this window.")).small().color(look::SOFT));
        self.files_of_an_area(ui);
    }

    /// Everything but the chart, in a few clicks.
    fn files_of_an_area(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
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
            if ui.add_sized([ui.available_width(), 34.0], Button::new(name)).clicked() {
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
            names.sort_by_key(|(name, _)| plain(name));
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
    fn file_row(&self, ui: &mut Ui, name: &str) -> bool {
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

    fn sheet(&mut self, ui: &mut Ui) {
        let names: Vec<&str> = self.outcome.sites.iter().map(|site| site.name.as_str()).collect();
        let centre = self.outcome.drawing.as_ref().map_or("", |drawing| drawing.centre.name.as_str());
        let chooser = Chooser {
            name: &self.say("Centre on a site"),
            chosen: centre,
            search: &self.say("Type to search"),
            nothing: &self.say("Nothing found"),
        };
        if let Some(site) = chooser.show(ui, &names).and_then(|chosen| self.outcome.sites.get(chosen)).cloned() {
            self.centre_on(&site);
        }
        ui.label(RichText::new(self.say("Or click on the map to centre it there.")).small().color(look::SOFT));
        let width = ui.available_width();
        title(ui, &self.say("Paper"));
        // The booklet is one more kind of paper, so that a simple map has nothing more to look at.
        let papers = [Paper::A5, Paper::A4, Paper::A3].map(|paper| (Some(paper), paper.code().to_uppercase()));
        let papers: Vec<_> = papers.into_iter().chain([(None, self.say("Booklet"))]).collect();
        let mut paper = (!self.form.booklet.is_on).then_some(self.form.paper);
        toggle(ui, &mut paper, &papers, width);
        self.form.booklet.is_on = paper.is_none();
        self.form.paper = paper.unwrap_or(self.form.paper);
        if self.form.booklet.is_on {
            let sizes = PAGES.map(|page| (page, self.say_with("{size} pages", "size", page.code().to_uppercase())));
            toggle(ui, &mut self.form.booklet.page, &sizes, width);
            let mut pages = self.form.booklet.pages;
            self.pages(ui, &mut pages);
            self.form.booklet.pages = pages;
            let name = self.say("Second map, VAC charts, checklists…");
            if link(ui, &name, &name) {
                self.open = Some(Section::Booklet);
            }
        } else {
            let ways = [(true, self.say("Landscape")), (false, self.say("Portrait"))];
            toggle(ui, &mut self.form.landscape, &ways, width);
        }
        title(ui, &self.say("Scale"));
        toggle(ui, &mut self.form.scale, &SCALES.map(|scale| (scale, scale_name(scale))), width);
        title(ui, &self.say("Names and altitudes"));
        let widths = LetterWidth::ALL.into_iter().zip(["Narrow", "Medium", "Wide"]);
        let widths: Vec<(LetterWidth, String)> = widths.map(|(width, name)| (width, self.say(name))).collect();
        toggle(ui, &mut self.form.letter_width, &widths, width);
        let (shown, name) = (self.say("Size"), self.say("Size of the letters (points)"));
        number_row(ui, &mut self.typed, &shown, (&name, "pt"), &mut self.form.letter_size);
        let name = self.say("White background");
        ui.checkbox(&mut self.form.label_background, name);
    }

    // Booklet

    /// How a map lies on the pages.
    fn pages(&self, ui: &mut Ui, pages: &mut Pages) {
        let width = ui.available_width();
        toggle(ui, &mut pages.facing, &[(false, self.say("One page")), (true, self.say("Two facing pages"))], width);
        if pages.facing {
            let ways = [(true, self.say("Landscape")), (false, self.say("Portrait"))];
            toggle(ui, &mut pages.landscape, &ways, width);
            if !pages.landscape {
                self.hint(ui, "Turn the booklet to the right to read it.");
            }
        }
    }

    fn hint(&self, ui: &mut Ui, text: &'static str) {
        ui.label(RichText::new(self.say(text)).small().color(look::SOFT));
    }

    /// What a booklet has besides the first map, in the order of its pages.
    fn booklet(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        title(ui, &self.say("Second map"));
        let name = self.say("Add a map at another scale");
        ui.checkbox(&mut self.form.booklet.second.is_there, name);
        if self.form.booklet.second.is_there {
            self.second_map(ui);
        }

        title(ui, &self.say("VAC charts"));
        let names = Vac::ALL.into_iter().zip(["Landing", "All pages", "None"]);
        let names: Vec<(Vac, String)> = names.map(|(vac, name)| (vac, self.say(name))).collect();
        toggle(ui, &mut self.form.booklet.vac, &names, width);
        if self.form.booklet.vac != Vac::None {
            self.hint(ui, "Of each airfield on the maps, downloaded from the SIA. France only.");
        }

        ui.horizontal(|ui| {
            ui.label(RichText::new(self.say("Checklists")).font(look::bold(13.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if link(ui, &self.say("Add…"), &self.say("Add checklists (PDF)…")) {
                    self.ask(ui.ctx(), Role::Checklist);
                }
            });
        });
        self.checklists(ui);
        self.hint(ui, "Drop PDF files here to add them. Their white margins are cut off.");

        title(ui, &self.say("Printing"));
        let name = self.say("For a print shop");
        ui.checkbox(&mut self.form.booklet.to_the_edge, name);
        self.hint(ui, "The maps go to the edge of the paper, with 5 mm more to cut off, and text stays away from it.");
    }

    fn second_map(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let mut pages = self.form.booklet.second.pages;
        self.pages(ui, &mut pages);
        self.form.booklet.second.pages = pages;
        title(ui, &self.say("Scale"));
        toggle(ui, &mut self.form.booklet.second.scale, &SCALES.map(|scale| (scale, scale_name(scale))), width);
        title(ui, &self.say("A circle every"));
        let spacings = SPACINGS_KM.map(|km| (km, format!("{} km", self.decimal(km))));
        toggle(ui, &mut self.form.booklet.second.spacing_km, &spacings, width);
        let (up_to, largest) = (self.say("Up to"), self.say("Largest circle of the second map (km)"));
        number_row(ui, &mut self.typed, &up_to, (&largest, "km"), &mut self.form.booklet.second.largest_km);
        title(ui, &self.say("Moved from the centre of the first map"));
        self.hint(ui, "Or click on the second map to centre it there.");
        let rows = [
            ("To the north", "Second map: kilometres to the north"),
            ("To the east", "Second map: kilometres to the east"),
        ];
        let rows = rows.map(|(shown, name)| (self.say(shown), self.say(name)));
        let second = &mut self.form.booklet.second;
        for ((shown, name), value) in rows.iter().zip([&mut second.north_km, &mut second.east_km]) {
            number_row(ui, &mut self.typed, shown, (name, "km"), value);
        }
        ui.add_space(6.0);
    }

    /// Each with its letter, a way up and a way out.
    fn checklists(&mut self, ui: &mut Ui) {
        let names = self.form.booklet.checklists.clone();
        for (n, name) in names.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(letter(n)).font(look::bold(13.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if cross(ui, &self.say_with("Remove {name}", "name", name.as_str())) {
                        self.form.booklet.checklists.retain(|known| known != name);
                    }
                    if n > 0 && icon_only(ui, Icon::Up, &self.say_with("Move {name} up", "name", name.as_str()), 24.0) {
                        self.form.booklet.checklists.swap(n - 1, n);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(eframe::egui::Label::new(name.as_str()).truncate());
                    });
                });
            });
        }
    }

    // Circles

    fn circles(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        title(ui, &self.say("Glide ratios"));
        let names = [1_usize, 2, 3].map(|count| self.say_with("Glide ratio {number}", "number", count));
        ui.horizontal(|ui| {
            for (name, ratio) in names.iter().zip(&mut self.form.glide_ratios) {
                number_field(ui, &mut self.typed, name, "", ratio, (width - 16.0) / 3.0);
            }
        });

        title(ui, &self.say("A circle every"));
        if self.form.booklet.is_on && self.form.booklet.second.is_there {
            self.hint(ui, "On the first map. Those of the second one are set in the Booklet section.");
        }
        let mut spacings: Vec<(f64, String)> =
            SPACINGS_KM.iter().map(|&km| (km, format!("{} km", self.decimal(km)))).collect();
        spacings.push((0.0, self.say("Other")));
        toggle(ui, &mut self.form.spacing_km, &spacings, width);
        if self.form.spacing_km > 0.0 {
            let (shown, name) = (self.say("Up to"), self.say("Largest circle (km)"));
            number_row(ui, &mut self.typed, &shown, (&name, "km"), &mut self.form.largest_km);
        } else {
            self.radii(ui);
        }

        title(ui, &self.say("Safety margins"));
        let (shown, name) = (self.say("Above the field"), self.say("Margin above the field (m)"));
        number_row(ui, &mut self.typed, &shown, (&name, "m"), &mut self.form.margin_m);
        if !self.form.terrain.is_empty() {
            let (shown, name) = (self.say("Above the terrain"), self.say("Clearance above the terrain (m)"));
            number_row(ui, &mut self.typed, &shown, (&name, "m"), &mut self.form.clearance_m);
            title(ui, &self.say("When the terrain is in the way"));
            let ways = [(true, self.say("Go around it")), (false, self.say("Cut the circles"))];
            toggle(ui, &mut self.form.detours, &ways, width);
            let hint = self.say("Going around takes longer to draw.");
            ui.label(RichText::new(hint).small().color(look::SOFT));
        }

        title(ui, &self.say("Circles of neighbouring sites"));
        let modes = [(true, self.say("Overlap")), (false, self.say("Separate"))];
        toggle(ui, &mut self.form.overlap, &modes, width);
        if !self.form.overlap {
            let hint = self.say("They stop at equal altitude.");
            ui.label(RichText::new(hint).small().color(look::SOFT));
            let name = self.say("Middle lines");
            ui.checkbox(&mut self.form.middle_lines, name);
            self.line_ratio(ui);
            let name = self.say("Altitude for the whole area");
            // One altitude for a whole area could be inside blocked airspace in a part of it.
            ui.add_enabled_ui(self.form.airspace.is_empty(), |ui| {
                let why = self.say("Not with an airspace file: a part of the area could be in a blocked zone.");
                ui.checkbox(&mut self.form.whole_area, name).on_disabled_hover_text(why)
            });
        }
    }

    /// Which glide ratio the lines between sites are for, when there is a choice. The circles stop there even when
    /// the lines are not drawn.
    fn line_ratio(&mut self, ui: &mut Ui) {
        let mut choices: Vec<(usize, f64)> = Vec::new();
        for (index, ratio) in self.form.glide_ratios.iter().enumerate() {
            if let Some(ratio) = ratio.filter(|ratio| choices.iter().all(|(_, known)| known != ratio)) {
                choices.push((index + 1, ratio));
            }
        }
        if choices.len() < 2 {
            return;
        }
        let name = if self.form.middle_lines {
            self.say("Glide ratio of the middle lines")
        } else {
            self.say("Glide ratio where the circles stop")
        };
        title(ui, &name);
        let line_ratio = self.form.line_ratio();
        let current = choices.iter().find(|(_, ratio)| Some(*ratio) == line_ratio).map_or(1, |(number, _)| *number);
        let mut chosen = current;
        let names: Vec<(usize, String)> =
            choices.into_iter().map(|(number, ratio)| (number, self.decimal(ratio))).collect();
        toggle(ui, &mut chosen, &names, ui.available_width());
        // Until it is clicked, an emptied field keeps its choice, for when it is filled again.
        if chosen != current {
            self.form.line_ratio_number = chosen;
        }
    }

    /// The radii as one line of text. "2,5" is a decimal, so only spaces separate them.
    fn radii(&mut self, ui: &mut Ui) {
        let label = ui.label(self.say("Radii in km, separated by spaces"));
        let parts = |text: &str| -> Vec<String> {
            text.split([' ', ';']).filter(|part| !part.is_empty()).map(str::to_owned).collect()
        };
        let text = self.typed.entry("radii".to_owned()).or_default();
        if parts(text) != self.form.radii {
            *text = self.form.radii.join(" ");
        }
        let field = TextEdit::singleline(text).margin(FIELD_MARGIN).desired_width(f32::INFINITY);
        if ui.add(field).labelled_by(label.id).changed() {
            self.form.radii = parts(text);
        }
    }

    // Airspace

    /// What a glider may fly in.
    fn airspace(&mut self, ui: &mut Ui) {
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
                let is_on = self.form.allowed.iter().any(|allowed| allowed == group);
                let name = self.tell(&group_name(group));
                // A class is known by its letter.
                let shown = if group.len() == 1 && group != "Q" { group } else { &name };
                if chip(ui, is_on, shown, &name) {
                    switch(&mut self.form.allowed, group.to_owned(), !is_on);
                }
            }
        });
        ui.label(RichText::new(self.say("Circles stop where it would enter anything else.")).small().color(look::SOFT));
        let names: Vec<&str> = self.zones.iter().map(String::as_str).collect();
        let chooser = Chooser {
            name: &self.say("Zones allowed one by one"),
            chosen: &self.say("Add a zone…"),
            search: &self.say("Type to search"),
            nothing: &self.say("Nothing found"),
        };
        if let Some(zone) = chooser.show(ui, &names).and_then(|chosen| self.zones.get(chosen)).cloned() {
            switch(&mut self.form.allowed_zones, zone, true);
        }
        // A zone allowed for another file stays listed, so that it can be taken off.
        let mut removed = None;
        for zone in &self.form.allowed_zones {
            if self.file_row(ui, zone) {
                removed = Some(zone.clone());
            }
        }
        if let Some(zone) = removed {
            switch(&mut self.form.allowed_zones, zone, false);
        }
        let (shown, name) = (self.say("Pressure (QNH)"), self.say("Pressure (QNH, hPa), for flight levels"));
        number_row(ui, &mut self.typed, &shown, (&name, "hPa"), &mut self.form.qnh_hpa);
    }

    // Sites

    /// The sites in the frame, each with a switch.
    fn sites(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (kind, shown, name) in KINDS {
                let is_on = self.form.kinds.contains(&kind);
                if chip(ui, is_on, &self.say(shown), &self.say(name)) {
                    switch(&mut self.form.kinds, kind, !is_on);
                }
            }
        });
        let name = self.say("Also sites just outside the map");
        ui.checkbox(&mut self.form.off_map, name);
        let Some(drawing) = &self.outcome.drawing else { return };
        let mut sites: Vec<LandingSite> = drawing.in_frame.clone();
        sites.sort_by(|one, other| one.name.cmp(&other.name));
        let name = self.say("Find a site on the map");
        let field = TextEdit::singleline(&mut self.search).hint_text(name.clone()).margin(FIELD_MARGIN);
        let field = ui.add(field.desired_width(f32::INFINITY));
        field.widget_info(|| eframe::egui::WidgetInfo::labeled(eframe::egui::Role::TextInput, true, &name));
        ui.horizontal(|ui| {
            for (text, on) in [("Select all", true), ("Select none", false)] {
                if link(ui, &self.say(text), &self.say(text)) {
                    self.form.switch_all(on);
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
            self.site(ui, site);
        }
    }

    fn site(&mut self, ui: &mut Ui, site: &LandingSite) {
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
                    let mut on = self.form.is_on(&name);
                    let is_offered = self.form.kinds.contains(&site.kind);
                    ui.style_mut().wrap_mode = Some(eframe::egui::TextWrapMode::Truncate);
                    if ui.add_enabled_ui(is_offered, |ui| ui.checkbox(&mut on, &site.name).changed()).inner {
                        self.form.switch(&name, on);
                    }
                });
            });
        });
    }

    fn is_without_circles(&self, site: &LandingSite) -> bool {
        let is_about = |warning: &&Message| warning.core().text_of("site") == Some(site.name.as_str());
        self.outcome.warnings.iter().filter(is_about).any(super::says_no_circles)
    }
}

fn scale_name(scale: f64) -> String {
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
