//! The settings, on the left of the window.

use eframe::egui::{ComboBox, Frame, RichText, ScrollArea, TextEdit, Ui};

use super::App;
use super::files::Role;
use super::widgets::{Chooser, cross, number, number_field, toggle};
use crate::form::{SCALES, SPACINGS_KM, key, offered_groups};
use crate::messages::{Message, short};
use crate::render::Paper;
use crate::sites::{LandingSite, SiteKind};
use crate::texts::Language;

const KINDS: [(SiteKind, &str); 4] = [
    (SiteKind::GlidingAirfield, "Gliding airfields"),
    (SiteKind::GrassAirfield, "Grass airfields"),
    (SiteKind::PavedAirfield, "Paved airfields"),
    (SiteKind::Outlanding, "Outlanding fields"),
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

fn card(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(title).strong());
        content(ui);
    });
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
        ui.horizontal(|ui| {
            ui.heading(self.say("Glide range map"));
            let languages =
                [Language::French, Language::English].map(|language| (language, language.code().to_owned()));
            toggle(ui, &mut self.form.language, &languages);
        });
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            card(ui, &self.say("Files"), |ui| self.files(ui));
            card(ui, &self.say("Map"), |ui| self.sheet(ui));
            card(ui, &self.say("Circles"), |ui| self.circles(ui));
            if !self.form.airspace.is_empty() {
                card(ui, &self.say("Airspace"), |ui| self.airspace(ui));
            }
            card(ui, &self.say("Sites"), |ui| self.sites(ui));
        });
    }

    fn files(&mut self, ui: &mut Ui) {
        for (role, text) in [
            (Role::Chart, "Choose the chart (PDF)…"),
            (Role::Sites, "Add site files (CUP or CUPX)…"),
            (Role::Terrain, "Add the terrain (XCSoar map, XCM)…"),
            (Role::Airspace, "Add the airspace (OpenAir, TXT)…"),
        ] {
            if ui.button(self.say(text)).clicked() {
                self.ask(ui.ctx(), role);
            }
        }
        ui.weak(self.say("You can also drop files on this window."));

        if !self.form.chart.is_empty() {
            ui.label(self.say_with("Chart: {name}", "name", self.form.chart.as_str()));
        }
        let mut removed = None;
        for name in &self.form.site_files {
            if self.file_row(ui, name, name) {
                removed = Some(name.clone());
            }
        }
        if let Some(name) = removed {
            self.form.site_files.retain(|known| *known != name);
        }
        let terrain = self.form.terrain.as_str();
        if !terrain.is_empty() && self.file_row(ui, terrain, &self.say_with("Terrain: {name}", "name", terrain)) {
            self.form.terrain.clear();
        }
        let airspace = self.form.airspace.as_str();
        if !airspace.is_empty() && self.file_row(ui, airspace, &self.say_with("Airspace: {name}", "name", airspace)) {
            self.form.airspace.clear();
        }

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button(self.say("Save the settings…")).clicked() {
                let content = format!("{:#}", self.form.save()).into_bytes();
                self.save(ui.ctx(), "glide-range-map.json".to_owned(), content.into());
            }
            if ui.button(self.say("Open settings…")).clicked() {
                self.ask(ui.ctx(), Role::Settings);
            }
        });
    }

    /// A file with a cross to take it off. True when it was clicked.
    fn file_row(&self, ui: &mut Ui, name: &str, text: &str) -> bool {
        ui.horizontal_wrapped(|ui| {
            let remove = cross(ui, &self.say_with("Remove {name}", "name", name));
            ui.label(text);
            remove
        })
        .inner
    }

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
        ui.weak(self.say("Or click on the map to centre it there."));
        ui.horizontal(|ui| {
            toggle(ui, &mut self.form.paper, &[Paper::A4, Paper::A3].map(|paper| (paper, paper.code().to_uppercase())));
            ui.separator();
            let ways = [(true, self.say("Landscape")), (false, self.say("Portrait"))];
            toggle(ui, &mut self.form.landscape, &ways);
        });
        let label = ui.label(self.say("Scale"));
        let scales = SCALES.map(|scale| (scale, format!("1:{}\u{a0}000", scale / 1000.0)));
        select(ui, "scale", &mut self.form.scale, &scales, label.id);
    }

    fn circles(&mut self, ui: &mut Ui) {
        let french = self.form.language == Language::French;
        let decimal = |number: f64| if french { short(number).replace('.', ",") } else { short(number) };
        let every = self.say("Every");
        let mut spacings: Vec<(f64, String)> =
            SPACINGS_KM.iter().map(|&km| (km, format!("{every} {} km", decimal(km)))).collect();
        spacings.push((0.0, self.say("Chosen radii")));
        let label = ui.label(self.say("Circles"));
        select(ui, "spacing", &mut self.form.spacing_km, &spacings, label.id);
        if self.form.spacing_km > 0.0 {
            let name = self.say("Largest circle (km)");
            number(ui, &mut self.typed, &name, &mut self.form.largest_km);
        } else {
            self.radii(ui);
        }

        let names = [1_usize, 2, 3].map(|count| self.say_with("Glide ratio {number}", "number", count));
        ui.horizontal(|ui| {
            for (name, ratio) in names.iter().zip(&mut self.form.glide_ratios) {
                number(ui, &mut self.typed, name, ratio);
            }
        });
        let name = self.say("Margin above the field (m)");
        number(ui, &mut self.typed, &name, &mut self.form.margin_m);
        if !self.form.terrain.is_empty() {
            let name = self.say("Clearance above the terrain (m)");
            number(ui, &mut self.typed, &name, &mut self.form.clearance_m);
        }
        let units = [(false, self.say("Metres")), (true, self.say("Feet"))];
        toggle(ui, &mut self.form.feet, &units);

        ui.label(self.say("Circles of neighbouring sites"));
        let modes = [(true, self.say("Overlap")), (false, self.say("Stop at equal altitude"))];
        toggle(ui, &mut self.form.overlap, &modes);
        if !self.form.overlap {
            let name = self.say("Altitude for the whole area");
            // One altitude for a whole area could be inside blocked airspace in a part of it.
            ui.add_enabled_ui(self.form.airspace.is_empty(), |ui| ui.checkbox(&mut self.form.whole_area, name));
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
        if ui.add(TextEdit::singleline(text)).labelled_by(label.id).changed() {
            self.form.radii = parts(text);
        }
    }

    /// What a glider may fly in.
    fn airspace(&mut self, ui: &mut Ui) {
        ui.label(self.say("Circles stop where the glide would enter anything else than:"));
        ui.horizontal_wrapped(|ui| {
            for group in offered_groups() {
                let mut on = self.form.allowed.iter().any(|allowed| allowed == group);
                if ui.checkbox(&mut on, self.tell(&group_name(group))).changed() {
                    switch(&mut self.form.allowed, group.to_owned(), on);
                }
            }
        });
        let names: Vec<&str> = self.zones.iter().map(String::as_str).collect();
        let chooser = Chooser {
            name: &self.say("Zones allowed one by one"),
            chosen: "",
            search: &self.say("Type to search"),
            nothing: &self.say("Nothing found"),
        };
        if let Some(zone) = chooser.show(ui, &names).and_then(|chosen| self.zones.get(chosen)).cloned() {
            switch(&mut self.form.allowed_zones, zone, true);
        }
        // A zone allowed for another file stays listed, so that it can be taken off.
        let mut removed = None;
        for zone in &self.form.allowed_zones {
            if self.file_row(ui, zone, zone) {
                removed = Some(zone.clone());
            }
        }
        if let Some(zone) = removed {
            switch(&mut self.form.allowed_zones, zone, false);
        }
        let name = self.say("Pressure (QNH, hPa), for flight levels");
        number(ui, &mut self.typed, &name, &mut self.form.qnh_hpa);
    }

    /// The sites in the frame, each with a switch.
    fn sites(&mut self, ui: &mut Ui) {
        for (kind, name) in KINDS {
            let mut on = self.form.kinds.contains(&kind);
            if ui.checkbox(&mut on, self.say(name)).changed() {
                switch(&mut self.form.kinds, kind, on);
            }
        }
        let Some(drawing) = &self.outcome.drawing else { return };
        let mut sites: Vec<LandingSite> = drawing.in_frame.clone();
        sites.sort_by(|one, other| one.name.cmp(&other.name));
        let shown = sites.iter().filter(|site| self.form.draws(site)).count();
        ui.label(self.tell(&Message::new(
            "{shown} of {total} sites on the map are drawn",
            vec![("shown", shown.into()), ("total", sites.len().into())],
        )));
        ui.horizontal(|ui| {
            for (text, on) in [("Select all", true), ("Select none", false)] {
                if ui.button(self.say(text)).clicked() {
                    self.form.switch_all(on);
                }
            }
        });
        ScrollArea::vertical().id_salt("sites").max_height(280.0).auto_shrink([false, true]).show(ui, |ui| {
            for site in &sites {
                self.site(ui, site);
            }
        });
    }

    fn site(&mut self, ui: &mut Ui, site: &LandingSite) {
        let name = key(site);
        ui.horizontal(|ui| {
            let mut on = self.form.is_on(&name);
            let is_offered = self.form.kinds.contains(&site.kind);
            let clicked = ui.add_enabled_ui(is_offered, |ui| ui.checkbox(&mut on, &site.name).changed()).inner;
            if clicked {
                self.form.switch(&name, on);
            }
            let typed = self.form.elevations_m.iter().position(|(known, _)| *known == name);
            if site.elevation_m.is_none() || typed.is_some() {
                let label = ui.label(self.say("Elevation (m)"));
                let before = typed.map(|number| self.form.elevations_m[number].1);
                let mut elevation = before;
                number_field(ui, &mut self.typed, &name, &mut elevation).labelled_by(label.id);
                if elevation != before {
                    self.form.elevations_m.retain(|(known, _)| *known != name);
                    self.form.elevations_m.extend(elevation.map(|elevation| (name, elevation)));
                }
            }
        });
    }
}

/// One of a few values, from a list that opens.
fn select(ui: &mut Ui, id: &str, value: &mut f64, choices: &[(f64, String)], label: eframe::egui::Id) {
    let chosen = choices.iter().find(|(choice, _)| choice == value).map_or("", |(_, text)| text.as_str());
    let list = ComboBox::from_id_salt(id).selected_text(chosen).show_ui(ui, |ui| {
        for (choice, text) in choices {
            ui.selectable_value(value, *choice, text);
        }
    });
    list.response.labelled_by(label);
}
