//! The three ways in, and the assistant that makes a booklet: its steps are above, and each can be opened at any time.

use std::path::Path;

use eframe::egui::{
    self, Align, Align2, CentralPanel, Color32, Context, CursorIcon, Frame, Layout, Margin, Panel, RichText,
    ScrollArea, Sense, Shadow, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, WidgetInfo, vec2,
};

use super::files::Role;
use super::look::{self, Icon};
use super::settings::scale_name;
use super::widgets::{
    FIELD_MARGIN, Label, STEP_HEIGHT, cross, icon_button, icon_only, link, step, title, toggle, wide_link,
};
use super::{App, Place, Section, Step, Undo, uncut_mm};
use crate::booklet::{MicrolightCards, Page, Vac, letter, title_of};
use crate::form::{BookletForm, BookletMap, PAGES};
use crate::messages::Message;
use crate::preview::OpenBooklet;
use crate::render::Paper;

/// The largest. They are narrower in a small window, where their texts take more lines.
const CARD: egui::Vec2 = vec2(330.0, 230.0);

impl App {
    // The start

    /// What to make: a map on a sheet, a booklet, or a glide ratio ruler.
    pub(super) fn show_start(&mut self, ui: &mut Ui) {
        CentralPanel::default().frame(Frame::new().fill(look::DESK).inner_margin(Margin::symmetric(12, 10))).show(
            ui,
            |ui| {
                let top = vec2(ui.available_width(), 34.0);
                ui.allocate_ui_with_layout(top, Layout::right_to_left(Align::Center), |ui| {
                    self.menu_button(ui);
                    ui.add_space(8.0);
                    self.guide_link(ui);
                });
                self.notices(ui);
                ui.add_space(((ui.available_height() - CARD.y - 170.0) / 2.0).max(8.0));
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(self.say("Glide range map")).font(look::bold(28.0)));
                    ui.label(RichText::new(self.say("What do you want to make?")).size(16.0).color(look::SOFT));
                    ui.add_space(22.0);
                });
                let gap = 24.0;
                let width = ((ui.available_width() - 2.0 * gap) / 3.0).min(CARD.x);
                let room = (ui.available_width() - 3.0 * width - 2.0 * gap).max(0.0) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(room);
                    let map = self.say("A single map, on a sheet of A5, A4 or A3 paper.");
                    if self.card(ui, width, Icon::Map, "Simple map", &map) {
                        self.go(ui.ctx(), Place::Map);
                    }
                    ui.add_space(gap);
                    ui.allocate_ui(vec2(width, 0.0), |ui| {
                        ui.vertical(|ui| {
                            let booklet =
                                self.say("Maps, VAC charts and your checklists on A5 or A6 pages, step by step.");
                            if self.card(ui, width, Icon::Booklet, "Flight booklet", &booklet) {
                                let step = self.first_step();
                                self.go(ui.ctx(), Place::Booklet(step));
                            }
                            if !self.form.booklet.maps.is_empty() {
                                ui.add_space(10.0);
                                ui.label(RichText::new(self.last_booklet()).color(look::SOFT));
                                let name = self.say("Start a new booklet");
                                if link(ui, &name, &name) {
                                    self.begin_again(ui.ctx());
                                }
                            }
                        })
                    });
                    ui.add_space(gap);
                    let ruler =
                        self.say("Distances and altitude lost, on a transparent sheet or paper to lay on a map.");
                    if self.card(ui, width, Icon::Ruler, "Glide ratio ruler", &ruler) {
                        self.go(ui.ctx(), Place::Ruler);
                    }
                });
            },
        );
    }

    /// One of the ways, as a large button. True when it was clicked.
    fn card(&self, ui: &mut Ui, width: f32, icon: Icon, name: &'static str, text: &str) -> bool {
        let name = self.say(name);
        let (rect, response) = ui.allocate_exact_size(vec2(width, CARD.y), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
        ui.ctx().accesskit_node_builder(response.id, |node| node.set_description(text));
        let is_looked_at = response.hovered() || response.has_focus();
        ui.painter().add(Shadow { blur: if is_looked_at { 18 } else { 10 }, ..look::SHADOW }.as_shape(rect, 12.0));
        let edge = if is_looked_at { Stroke::new(2.0, look::ACCENT) } else { Stroke::new(1.0, look::LINE) };
        ui.painter().rect(rect, 12.0, Color32::WHITE, edge, StrokeKind::Inside);
        let mut inside =
            ui.new_child(UiBuilder::new().max_rect(rect.shrink(24.0)).layout(Layout::top_down(Align::Min)));
        let (picture, _) = inside.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
        inside.painter().rect_filled(picture, 12.0, look::PALE);
        icon.paint(inside.painter(), picture.shrink(14.0), look::ACCENT);
        inside.add_space(10.0);
        inside.painter().text(inside.cursor().min, Align2::LEFT_TOP, &name, look::bold(20.0), look::INK);
        inside.add_space(32.0);
        // It would take the click from the card, and be read twice.
        let words = inside.painter().layout(
            text.to_owned(),
            egui::FontId::proportional(14.0),
            look::SOFT,
            inside.available_width(),
        );
        inside.painter().galley(inside.cursor().min, words, look::SOFT);
        response.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }

    /// What is in the booklet that is still there.
    fn last_booklet(&self) -> String {
        let maps = &self.form.booklet.maps;
        let count = maps.len();
        match maps.first().map(BookletMap::site).filter(|site| !site.is_empty()) {
            Some(site) => {
                let values = vec![("count", count.into()), ("site", site.into())];
                self.tell(&Message::new("Your last booklet: {site}, maps: {count}", values))
            }
            None => self.say_with("Your last booklet, maps: {count}", "count", count),
        }
    }

    // The steps

    fn steps(&self) -> Vec<Step> {
        let maps = (0..self.form.booklet.maps.len()).map(Step::Map);
        std::iter::once(Step::Files).chain(maps).chain([Step::Extras, Step::Review]).collect()
    }

    /// The first map, once there is something to draw it with.
    pub(super) fn first_step(&self) -> Step {
        if self.form.chart.is_empty() || self.form.site_files.is_empty() { Step::Files } else { Step::Map(0) }
    }

    /// Put the last booklet aside, and begin another one with the settings of the simple map.
    fn begin_again(&mut self, ctx: &Context) {
        let before = std::mem::take(&mut self.form.booklet);
        // The checklists of a pilot are the same from one flight to the next.
        self.form.booklet = BookletForm {
            page: before.page,
            to_the_edge: before.to_the_edge,
            vac: before.vac,
            microlight_cards: before.microlight_cards,
            checklists: before.checklists.clone(),
            ..BookletForm::default()
        };
        self.forget_booklet();
        let step = self.first_step();
        self.go(ctx, Place::Booklet(step));
        self.notify(Message::plain("The last booklet was replaced by a new one."), false);
        self.undo = Some(Undo::Booklet(Box::new(before)));
    }

    /// A copy of this map right after it.
    fn add_map(&mut self, ctx: &Context, after: usize) {
        let Some(map) = self.form.booklet.maps.get(after).cloned() else { return };
        self.form.booklet.maps.insert(after + 1, map);
        self.renumber(|n| Some(if n > after { n + 1 } else { n }));
        self.open = Some(Section::Map);
        self.go(ctx, Place::Booklet(Step::Map(after + 1)));
    }

    fn remove_map(&mut self, ctx: &Context, number: usize) {
        let map = self.form.booklet.maps.remove(number);
        self.renumber(|n| if n == number { None } else { Some(if n > number { n - 1 } else { n }) });
        self.go(ctx, Place::Booklet(Step::Map(number.saturating_sub(1))));
        self.notify(Message::new("Map {number} was removed.", vec![("number", (number + 1).into())]), false);
        self.undo = Some(Undo::Map(number, Box::new(map)));
    }

    /// Bring back what was just removed.
    pub(super) fn take_back(&mut self, ctx: &Context) {
        let Some(undo) = self.undo.take() else { return };
        self.notice = None;
        let step = match undo {
            Undo::Booklet(booklet) => {
                self.form.booklet = *booklet;
                self.forget_booklet();
                self.first_step()
            }
            Undo::Map(number, map) => {
                let number = number.min(self.form.booklet.maps.len());
                self.form.booklet.maps.insert(number, *map);
                self.renumber(|n| Some(if n >= number { n + 1 } else { n }));
                Step::Map(number)
            }
            Undo::Centre(number, before) => {
                let map = if let Some(number) = number {
                    let Some(of) = self.form.booklet.maps.get_mut(number) else { return };
                    (of.north_km, of.east_km) = (before.north_km, before.east_km);
                    &mut of.map
                } else {
                    &mut self.form.map
                };
                (map.centre_site, map.centre_point) = (before.site, before.point);
                return;
            }
        };
        self.go(ctx, Place::Booklet(step));
    }

    fn name_of_step(&self, which: Step) -> String {
        match which {
            Step::Files => self.say("Files and pages"),
            Step::Map(number) => self.say_with("Map {number}", "number", number + 1),
            Step::Extras => self.say("VAC charts and checklists"),
            Step::Review => self.say("Review"),
        }
    }

    /// What is set in a step, and whether something is wrong there.
    fn summary_of_step(&self, which: Step) -> (String, bool) {
        let booklet = &self.form.booklet;
        match which {
            Step::Files => {
                let is_missing = self.form.chart.is_empty() || self.form.site_files.is_empty();
                let size = self.say_with("{size} pages", "size", booklet.page.code().to_uppercase());
                (if is_missing { self.say("Files needed") } else { size }, is_missing)
            }
            Step::Map(number) => {
                let Some(map) = booklet.maps.get(number) else { return (String::new(), false) };
                if self.form.problem(map).is_some() {
                    return (self.say("To be corrected"), true);
                }
                let parts = [scale_name(map.map.scale), map.site().to_owned()];
                (parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", "), false)
            }
            Step::Extras => {
                let vac = (booklet.vac != Vac::None).then(|| self.say("VAC"));
                let cards = (booklet.microlight_cards != MicrolightCards::None).then(|| self.say("microlight cards"));
                let count = booklet.checklists.len();
                let lists = (count > 0).then(|| self.say_with("checklists: {count}", "count", count));
                let parts: Vec<String> = [vac, cards, lists].into_iter().flatten().collect();
                (if parts.is_empty() { self.say("Nothing added") } else { parts.join(", ") }, false)
            }
            Step::Review => (self.say("Save the PDF"), false),
        }
    }

    pub(super) fn show_assistant(&mut self, ui: &mut Ui, current: Step) {
        let bar = Frame::new().fill(Color32::WHITE).inner_margin(Margin::symmetric(8, 6));
        Panel::top("steps").frame(bar).show(ui, |ui| self.step_bar(ui, current));
        let left = Panel::left("settings").resizable(false).exact_size(super::SETTINGS_WIDTH);
        left.frame(Frame::new().fill(Color32::WHITE)).show(ui, |ui| {
            Panel::bottom("ways").frame(Frame::new().inner_margin(Margin::symmetric(16, 12))).show(ui, |ui| {
                self.ways_on(ui, current);
            });
            if let Step::Map(number) = current {
                let top = Frame::new().inner_margin(Margin::symmetric(16, 8));
                Panel::top("which map").frame(top).show(ui, |ui| self.map_title(ui, number));
            }
            // Each step begins at its top.
            ScrollArea::vertical().id_salt(current).auto_shrink(false).show(ui, |ui| {
                if let Step::Map(_) = current {
                    self.sections(ui, &[Section::Map, Section::Circles, Section::Airspace, Section::Sites]);
                    return;
                }
                Frame::new().inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.heading(self.name_of_step(current));
                    match current {
                        Step::Files => self.files_and_pages(ui),
                        Step::Extras => self.extras(ui),
                        _ => self.review(ui),
                    }
                });
            });
        });
    }

    fn step_bar(&mut self, ui: &mut Ui, current: Step) {
        let mut wanted = None;
        let whole = vec2(ui.available_width(), STEP_HEIGHT);
        ui.allocate_ui_with_layout(whole, Layout::left_to_right(Align::Center), |ui| {
            self.home_button(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.menu_button(ui);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ScrollArea::horizontal().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let steps = self.steps();
                        let last_map = self.form.booklet.maps.len() - 1;
                        // Three maps fit in the smallest window: then only the code of the site is left.
                        let widest = if last_map < 2 { 170.0 } else { 105.0 };
                        for (n, &which) in steps.iter().enumerate() {
                            let (summary, is_wrong) = self.summary_of_step(which);
                            let label = Label { number: n + 1, name: &self.name_of_step(which), summary: &summary };
                            let button = step(ui, &label, widest, which == current, is_wrong);
                            if which == current && self.has_moved {
                                button.scroll_to_me(None);
                                self.has_moved = false;
                            }
                            if button.clicked() {
                                wanted = Some(which);
                            }
                            if which == Step::Map(last_map) && icon_only(ui, Icon::Add, &self.say("Add a map"), 32.0) {
                                self.add_map(ui.ctx(), last_map);
                            }
                        }
                    });
                });
            });
        });
        if let Some(step) = wanted {
            self.go(ui.ctx(), Place::Booklet(step));
        }
    }

    /// To the step before and the one after.
    fn ways_on(&mut self, ui: &mut Ui, current: Step) {
        let steps = self.steps();
        let at = steps.iter().position(|step| *step == current).unwrap_or(0);
        let mut wanted = None;
        let whole = ui.available_width();
        match current {
            Step::Map(number) => {
                let colours = (look::ACCENT, Color32::WHITE, look::ACCENT);
                if icon_button(ui, Icon::Add, &self.say("Add another map"), colours, vec2(whole, 36.0)).clicked() {
                    self.add_map(ui.ctx(), number);
                    return;
                }
                self.hint(ui, "It begins with the same settings as this one.");
            }
            Step::Review => {
                self.save_button(ui);
                self.how_to_print(ui);
            }
            _ => {}
        }
        ui.horizontal(|ui| {
            let half = (whole - 8.0) / 2.0;
            if at > 0 {
                let colours = (look::INK, Color32::WHITE, look::LINE);
                if icon_button(ui, Icon::Left, &self.say("Back"), colours, vec2(half, 40.0)).clicked() {
                    wanted = Some(steps[at - 1]);
                }
            }
            if let Some(next) = steps.get(at + 1) {
                let colours = (Color32::WHITE, look::ACCENT, look::ACCENT);
                let width = if at > 0 { half } else { whole };
                if icon_button(ui, Icon::Right, &self.say("Next"), colours, vec2(width, 40.0)).clicked() {
                    wanted = Some(*next);
                }
            }
        });
        if let Some(step) = wanted {
            self.go(ui.ctx(), Place::Booklet(step));
        }
    }

    fn how_to_print(&self, ui: &mut Ui) {
        let booklet = &self.form.booklet;
        if !booklet.to_the_edge {
            self.print_at_full_size(ui);
        }
        if booklet.to_the_edge {
            let (width, height) = uncut_mm(booklet.page);
            let values = vec![("width", width.into()), ("height", height.into())];
            let text = "For a print shop: pages of {width} × {height} mm, with 5 mm to cut off.";
            let text = self.tell(&Message::new(text, values));
            ui.label(RichText::new(text).small().color(look::SOFT));
        } else if booklet.page == Paper::A6 {
            self.hint(ui, "On both sides of A6 paper, or as a booklet on A5 paper.");
        } else {
            self.hint(ui, "On both sides of A5 paper, or as a booklet on A4 paper.");
        }
    }

    // What is in each step

    fn files_and_pages(&mut self, ui: &mut Ui) {
        self.hint(ui, "For the whole booklet.");
        title(ui, &self.say("Pages"));
        let sizes = PAGES.map(|page| (page, self.say_with("{size} pages", "size", page.code().to_uppercase())));
        let width = ui.available_width();
        toggle(ui, &mut self.form.booklet.page, &sizes, width);
        let name = self.say("For a print shop");
        ui.checkbox(&mut self.form.booklet.to_the_edge, name);
        self.hint(ui, "The maps go to the edge of the paper, with 5 mm more to cut off, and text stays away from it.");
        ui.add_space(6.0);
        self.files(ui);
    }

    /// Which map it is, with a way to move it and to take it out.
    fn map_title(&mut self, ui: &mut Ui, number: usize) {
        let count = self.form.booklet.maps.len();
        ui.horizontal(|ui| {
            ui.heading(self.name_of_step(Step::Map(number)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if count > 1 && cross(ui, &self.say("Remove this map")) {
                    self.remove_map(ui.ctx(), number);
                    return;
                }
                for (icon, name, is_there, to) in [
                    (Icon::Right, "Move this map after the next one", number + 1 < count, number + 1),
                    (Icon::Left, "Move this map before the previous one", number > 0, number.saturating_sub(1)),
                ] {
                    if count > 1 && ui.add_enabled_ui(is_there, |ui| icon_only(ui, icon, &self.say(name), 28.0)).inner {
                        self.form.booklet.maps.swap(number, to);
                        self.renumber(|n| {
                            Some(if n == number {
                                to
                            } else if n == to {
                                number
                            } else {
                                n
                            })
                        });
                        self.go(ui.ctx(), Place::Booklet(Step::Map(to)));
                    }
                }
            });
        });
    }

    fn extras(&mut self, ui: &mut Ui) {
        title(ui, &self.say("VAC charts"));
        let names = Vac::ALL.into_iter().zip(["Landing", "All pages", "None"]);
        let names: Vec<(Vac, String)> = names.map(|(vac, name)| (vac, self.say(name))).collect();
        let width = ui.available_width();
        toggle(ui, &mut self.form.booklet.vac, &names, width);
        if self.form.booklet.vac != Vac::None {
            self.hint(ui, "Of each airfield on the maps, downloaded from the SIA. France only.");
        }
        ui.add_space(6.0);
        title(ui, &self.say("Cards of microlight fields"));
        let names = MicrolightCards::ALL.into_iter().zip(["Front", "Both sides", "No card"]);
        let names: Vec<(MicrolightCards, String)> = names.map(|(cards, name)| (cards, self.say(name))).collect();
        toggle(ui, &mut self.form.booklet.microlight_cards, &names, width);
        if self.form.booklet.microlight_cards != MicrolightCards::None {
            self.hint(ui, "Of each microlight field on the maps, downloaded from BASULM. France only.");
        }
        ui.add_space(6.0);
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
    }

    /// Each with its letter, its name in the table of contents, a way up and a way out.
    fn checklists(&mut self, ui: &mut Ui) {
        /// A longer name makes the letters of the explanations smaller, since they share a page.
        const LONGEST: usize = 40;
        let files: Vec<String> = self.form.booklet.checklists.iter().map(|list| list.file.clone()).collect();
        for (n, file) in files.iter().enumerate() {
            let say = |template| self.say_with(template, "name", file.as_str());
            let (remove, up, named) =
                (say("Remove {name}"), say("Move {name} up"), say("Name of {name} in the contents"));
            let mut is_removed = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(letter(n)).font(look::bold(13.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    is_removed = cross(ui, &remove);
                    if n > 0 && icon_only(ui, Icon::Up, &up, 24.0) {
                        self.form.booklet.checklists.swap(n - 1, n);
                        return;
                    }
                    let field = TextEdit::singleline(&mut self.form.booklet.checklists[n].name)
                        .id_salt(("checklist", file))
                        .hint_text(title_of(Path::new(file)))
                        .char_limit(LONGEST)
                        .margin(FIELD_MARGIN)
                        .desired_width(f32::INFINITY);
                    let field = ui.add(field).on_hover_text(&named);
                    ui.ctx().accesskit_node_builder(field.id, |node| node.set_label(named.as_str()));
                });
            });
            ui.add(egui::Label::new(RichText::new(file).size(12.0).color(look::SOFT)).truncate());
            if is_removed {
                self.form.booklet.checklists.remove(n);
                // The others have moved: they are shown again in the next frame.
                ui.ctx().request_repaint();
                break;
            }
        }
        if !files.is_empty() {
            self.hint(ui, "Type the name each one has in the table of contents.");
        }
    }

    /// Everything in the booklet, to look at it and to go back to where it is set.
    fn review(&mut self, ui: &mut Ui) {
        self.hint(ui, "Click on a line to see its pages. You can still change every step.");
        let mut step = None;
        let mut opening = None;
        let booklet = self.shot.outcome.drawing.as_ref().and_then(|drawing| drawing.booklet.as_ref());
        let shown = booklet.map(|booklet| booklet.pages_at(booklet.opening));
        let pages = booklet.map_or(Vec::new(), OpenBooklet::contents);
        let maps = (0..self.form.booklet.maps.len()).map(|n| (n, self.name_of_step(Step::Map(n))));
        title(ui, &self.say("Maps"));
        let row = |ui: &mut Ui, name: &str, first: Option<usize>, last: Option<usize>| {
            let is_shown = first
                .zip(last)
                .zip(shown.as_ref())
                .is_some_and(|((first, last), shown)| first < shown.end && last >= shown.start);
            let pages = match (first, last) {
                (Some(first), Some(last)) if last > first => format!("{}-{}", first + 1, last + 1),
                (Some(first), _) => (first + 1).to_string(),
                _ => String::new(),
            };
            wide_link(ui, name, &pages, is_shown).then_some(first).flatten().map(OpenBooklet::opening_of)
        };
        for (n, name) in maps {
            let found = pages.iter().find(|(page, _)| *page == Page::Map(n)).map(|(_, at)| at);
            let text = format!("{name} · {}", self.summary_of_step(Step::Map(n)).0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if link(ui, &self.say("Change"), &self.say_with("Change {name}", "name", name.as_str())) {
                        step = Some(Step::Map(n));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        opening = opening.or(row(ui, &text, found.map(|at| at.start), found.map(|at| at.end - 1)));
                    });
                });
            });
        }
        if let Some((_, at)) = pages.iter().find(|(page, _)| *page == Page::Explanations) {
            let name = self.say("Explanations and contents");
            opening = opening.or(row(ui, &name, Some(at.start), Some(at.end - 1)));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.say("VAC charts and checklists")).font(look::bold(13.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let name = self.say("Change the VAC charts and checklists");
                if link(ui, &self.say("Change"), &name) {
                    step = Some(Step::Extras);
                }
            });
        });
        let mut has_added = false;
        for (page, at) in &pages {
            if let Page::Added(mark, name) = page {
                has_added = true;
                opening = opening.or(row(ui, &format!("{mark} · {name}"), Some(at.start), Some(at.end - 1)));
            }
        }
        if !has_added && booklet.is_some() {
            self.hint(ui, "Nothing added");
        }
        if let Some(opening) = opening {
            self.turn_to(ui.ctx(), opening);
        }
        if let Some(step) = step {
            self.go(ui.ctx(), Place::Booklet(step));
        }
    }
}
