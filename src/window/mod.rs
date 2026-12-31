//! The window: settings on the left, the map as it will print on the right.
//!
//! The settings are the values of a `Form`. When they have stood still for a moment, the map is drawn again.

pub mod downloads;
pub mod files;
mod look;
mod placing;
mod settings;
pub mod sources;
mod widgets;
pub mod words;

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{
    self, Align, CentralPanel, Color32, ColorImage, Context, Frame, Layout, Margin, Panel, Popup, PopupCloseBehavior,
    RichText, ScrollArea, Spinner, Stroke, TextureFilter, TextureHandle, TextureOptions, Ui, ViewportCommand, vec2,
};
use regex::Regex;

use crate::airspace::read_airspace;
use crate::booklet::Page;
use crate::canvas::MM;
use crate::form::{Form, key};
use crate::internet::{Internet, Progress, Web};
use crate::library::Library;
use crate::messages::{Error, Message, Value};
use crate::preview::{OpenBooklet, Outcome, Picture, Shown, draw, draw_booklet};
use crate::render::{self, CUT, Paper, in_thousands};
use crate::sites::LandingSite;
use downloads::Area;
use files::{Added, Chart, Dialogs, Role, SystemDialogs};
use look::Icon;
use placing::Placing;
use widgets::{Typed, Zoomed, cross, icon_button, icon_only};

/// In the order they are tried. Only OpenGL draws a map smaller than it is without losing its small print, but some
/// Windows computers do not have it.
const RENDERERS: &[eframe::Renderer] = &[
    eframe::Renderer::Glow,
    #[cfg(windows)]
    eframe::Renderer::Wgpu,
];
const SETTLE_S: f64 = 0.6;

/// What a thread has to tell the window.
enum Event {
    Drawn(Box<Drawn>),
    Added(Result<Added, Error>),
    Saved(Result<Message, Error>),
    /// The areas whose files can be downloaded.
    Areas(Result<Vec<Area>, Error>),
    /// The files of an area, with its name.
    Downloaded(Result<(Vec<Added>, String), Error>),
    /// The chart being placed is kept.
    Placed(Result<Chart, Error>),
    /// Another opening of the booklet in this file.
    Turned {
        pdf: Arc<Vec<u8>>,
        opening: usize,
        picture: Result<ColorImage, Error>,
    },
    Placing(placing::Loaded),
    /// A mistake in this program.
    Crashed,
}

struct Drawn {
    form: Form,
    outcome: Result<Outcome, Error>,
    picture: Option<ColorImage>,
}

/// A part of the settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    Files,
    Map,
    /// Only when the map goes in a booklet.
    Booklet,
    Circles,
    Airspace,
    Sites,
}

pub struct App {
    form: Form,
    library: Library,
    dialogs: Arc<dyn Dialogs>,
    internet: Arc<dyn Internet>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    typed: Typed,
    /// One at a time, so that all their names stay in sight.
    open: Option<Section>,
    /// What the listed sites are searched for.
    search: String,
    /// Names of the zones in the airspace file.
    zones: Vec<String>,
    /// To choose from, once the user asked for them.
    areas: Vec<Area>,
    /// Of what is being downloaded, the list of areas included.
    downloading: Option<Arc<Progress>>,

    outcome: Outcome,
    picture: Option<TextureHandle>,
    /// Those of the other openings of the booklet that were looked at. None while one is being drawn.
    openings: HashMap<usize, Option<TextureHandle>>,
    /// What the next drawing shows of the booklet, when that is not what is shown now.
    wanted: Option<Shown>,
    error: Option<Message>,
    /// About the last file, and whether it is a problem.
    notice: Option<(Message, bool)>,
    placing: Option<Placing>,
    busy: bool,
    zoom: f32,
    title: String,
    has_look: bool,
    /// The settings last looked at and since when, and those the map was drawn with.
    seen: Form,
    since: f64,
    drawn: Option<Form>,
}

/// `--check` opens the window with nothing in it and closes it again: whether a download works on this computer.
pub fn main() -> ExitCode {
    let is_check = std::env::args().any(|argument| argument == "--check");
    match if is_check { check() } else { open() } {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            let said = format!("The window could not be opened: {reason}");
            eprintln!("Error: {said}");
            // Started with a double click, nobody would see the line above.
            if !is_check {
                rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_description(said).show();
            }
            ExitCode::FAILURE
        }
    }
}

fn open() -> Result<(), String> {
    let library = Library::of_user().ok_or("no folder to keep the files in")?;
    run(|| App::new(library.clone(), Arc::new(SystemDialogs), Arc::new(Web)))
}

fn check() -> Result<(), String> {
    /// Drawn a few times, for its fonts and pictures to reach the graphics card.
    struct Checked(App, usize);

    impl eframe::App for Checked {
        fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
            self.0.ui(ui, frame);
            self.1 += 1;
            if self.1 >= 10 {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
            ui.ctx().request_repaint();
        }
    }

    let nothing_kept = std::env::temp_dir().join(format!("glide-range-map-check-{}", std::process::id()));
    let done = run(|| Checked(App::new(Library::new(nothing_kept.clone()), Arc::new(SystemDialogs), Arc::new(Web)), 0));
    // There is none when nothing was kept in it.
    let _ = std::fs::remove_dir_all(nothing_kept);
    done
}

fn run<A: eframe::App + 'static>(new: impl Fn() -> A) -> Result<(), String> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon.png"));
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("glide-range-map")
        .with_icon(icon.map_err(|error| error.to_string())?)
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([760.0, 480.0]);
    let mut reasons = Vec::new();
    for renderer in RENDERERS {
        let options = eframe::NativeOptions { viewport: viewport.clone(), renderer: *renderer, ..Default::default() };
        let app = new();
        match eframe::run_native("glide-range-map", options, Box::new(|_| Ok(Box::new(app)))) {
            Ok(()) => return Ok(()),
            Err(error) => reasons.push(format!("{renderer}: {error}")),
        }
    }
    Err(reasons.join("; "))
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
}

impl App {
    pub fn new(library: Library, dialogs: Arc<dyn Dialogs>, internet: Arc<dyn Internet>) -> Self {
        let (sender, events) = channel();
        // Settings of another version are ignored.
        let form = library.read_last().unwrap_or_default();
        // Someone new starts with the files, and anyone else with what changes most.
        let has_files = !form.chart.is_empty() && !form.site_files.is_empty();
        let mut app = Self {
            open: Some(if has_files { Section::Map } else { Section::Files }),
            search: String::new(),
            has_look: false,
            seen: form.clone(),
            form,
            library,
            dialogs,
            internet,
            sender,
            events,
            typed: Typed::new(),
            zones: Vec::new(),
            areas: Vec::new(),
            downloading: None,
            outcome: Outcome { sites: Vec::new(), warnings: Vec::new(), drawing: None, stages: Vec::new() },
            picture: None,
            openings: HashMap::new(),
            wanted: None,
            error: None,
            notice: None,
            placing: None,
            busy: false,
            zoom: 1.0,
            title: String::new(),
            since: f64::NEG_INFINITY,
            drawn: None,
        };
        app.read_zones();
        app
    }

    pub fn form(&self) -> &Form {
        &self.form
    }

    /// The picture matches the settings, and nothing is wrong with them.
    pub fn is_ready(&self) -> bool {
        self.is_settled() && self.error.is_none() && self.outcome.drawing.is_some()
    }

    /// Nothing more will happen without the user.
    pub fn is_settled(&self) -> bool {
        !self.busy && self.drawn.as_ref() == Some(&self.form)
    }

    pub fn show(&mut self, ui: &mut Ui) {
        if !self.has_look {
            // New fonts are there from the next frame on.
            look::apply(ui.ctx());
            self.has_look = true;
            ui.ctx().request_repaint();
            return;
        }
        while let Ok(event) = self.events.try_recv() {
            self.receive(ui.ctx(), event);
        }
        let dropped = ui.input(|input| input.raw.dropped_files.clone());
        self.add_dropped(ui.ctx(), dropped.iter().map(|file| file.path().to_owned()).collect());

        let left = Panel::left("settings").resizable(false).exact_size(340.0);
        left.frame(Frame::new().fill(Color32::WHITE)).show(ui, |ui| self.settings(ui));
        let desk = Frame::new().fill(look::DESK).inner_margin(Margin::symmetric(12, 10));
        CentralPanel::default().frame(desk).show(ui, |ui| self.right(ui));
        self.watch(ui);

        let title = self.say("Glide range map");
        if title != self.title {
            ui.ctx().send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    // Words

    fn say(&self, text: &'static str) -> String {
        debug_assert!(words::french(text).is_some(), "no French for {text:?}");
        self.tell(&Message::plain(text))
    }

    fn say_with(&self, text: &'static str, name: &'static str, value: impl Into<Value>) -> String {
        self.tell(&Message::new(text, vec![(name, value.into())]))
    }

    fn tell(&self, message: &Message) -> String {
        words::translate(message, self.form.language)
    }

    // Threads

    /// Do something that takes time, and hear about it later.
    fn start(&self, ctx: &Context, work: impl FnOnce() -> Option<Event> + Send + 'static) {
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            // Without this, a mistake here would leave the window waiting forever.
            let event = std::panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or(Some(Event::Crashed));
            if let Some(event) = event {
                // It fails when the window is closed: nobody is waiting any more.
                let _ = sender.send(event);
                ctx.request_repaint();
            }
        });
    }

    fn receive(&mut self, ctx: &Context, event: Event) {
        match event {
            Event::Drawn(drawn) => self.receive_map(ctx, *drawn),
            Event::Added(Ok(added)) => self.receive_file(ctx, added),
            Event::Added(Err(error)) | Event::Saved(Err(error)) => self.notice = Some((error.message(), true)),
            Event::Areas(areas) => {
                self.downloading = None;
                match areas {
                    Ok(areas) => self.areas = areas,
                    Err(error) => self.notice = Some((error.message(), true)),
                }
            }
            Event::Downloaded(Ok((files, area))) => {
                self.downloading = None;
                self.areas.clear();
                for added in files {
                    self.receive_file(ctx, added);
                }
                let area = words::area(&area, self.form.language).to_owned();
                self.notice = Some((Message::new("Files added: {area}", vec![("area", area.into())]), false));
            }
            Event::Downloaded(Err(error)) => {
                self.downloading = None;
                self.notice = Some((error.message(), true));
            }
            Event::Saved(Ok(message)) => self.notice = Some((message, false)),
            Event::Turned { pdf, opening, picture } => {
                // The booklet can be another one by now.
                if self.outcome.drawing.as_ref().is_some_and(|drawing| Arc::ptr_eq(&drawing.pdf, &pdf)) {
                    match picture {
                        Ok(picture) => {
                            self.openings.insert(opening, Some(texture(ctx, "opening", picture)));
                        }
                        Err(error) => self.notice = Some((error.message(), true)),
                    }
                }
            }
            Event::Placed(Ok(chart)) => {
                self.placing = None;
                self.use_chart(chart);
            }
            Event::Placed(Err(error)) => {
                self.notice = Some((error.message(), true));
                if let Some(placing) = &mut self.placing {
                    placing.saving = false;
                }
            }
            Event::Placing(loaded) => {
                if let Some(Err(error)) = self.placing.as_mut().map(|placing| placing.receive(ctx, loaded)) {
                    self.placing = None;
                    self.notice = Some((error.message(), true));
                }
            }
            Event::Crashed => {
                self.notice = Some((Message::plain("something went wrong with these files: please report it"), true));
                self.placing = None;
                self.downloading = None;
                if self.busy {
                    // Drawing the same again would only fail again.
                    self.busy = false;
                    self.drawn = Some(self.seen.clone());
                    self.outcome.drawing = None;
                    self.picture = None;
                }
            }
        }
    }

    // Files

    fn ask(&self, ctx: &Context, role: Role) {
        let (dialogs, library, sender, waiting) =
            (Arc::clone(&self.dialogs), self.library.clone(), self.sender.clone(), ctx.clone());
        self.start(ctx, move || {
            for path in dialogs.open(role) {
                let _ = sender.send(Event::Added(files::add(role, &path, &library)));
                waiting.request_repaint();
            }
            None
        });
    }

    /// Do something with the internet, unless the user has stopped it before it is done.
    fn download(&mut self, ctx: &Context, work: impl FnOnce(&dyn Internet, &Progress) -> Event + Send + 'static) {
        let (internet, progress) = (Arc::clone(&self.internet), Arc::new(Progress::default()));
        self.downloading = Some(Arc::clone(&progress));
        self.start(ctx, move || {
            let event = work(&*internet, &progress);
            (!progress.is_cancelled.load(Ordering::Relaxed)).then_some(event)
        });
    }

    fn list_areas(&mut self, ctx: &Context) {
        self.download(ctx, |internet, _| Event::Areas(downloads::read_areas(internet)));
    }

    fn download_area(&mut self, ctx: &Context, area: Area) {
        let library = self.library.clone();
        self.download(ctx, move |internet, progress| {
            let done = tempfile::tempdir().map_err(Error::on(&std::env::temp_dir())).and_then(|folder| {
                let files = downloads::fetch(&area, internet, folder.path(), progress)?;
                let added: Result<_, _> = files.iter().map(|(role, path)| files::add(*role, path, &library)).collect();
                Ok((added?, area.name))
            });
            Event::Downloaded(done)
        });
    }

    fn add_dropped(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        for path in paths {
            let library = self.library.clone();
            // A PDF file is a chart, except where the checklists are.
            let takes_checklists = self.form.booklet.is_on && self.open == Some(Section::Booklet);
            let role = Role::of(&path);
            let role = if takes_checklists && role == Some(Role::Chart) { Some(Role::Checklist) } else { role };
            if let Some(role) = role {
                self.start(ctx, move || Some(Event::Added(files::add(role, &path, &library))));
            } else {
                let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let refused = Message::new("{file}: this kind of file is not used here", vec![("file", file.into())]);
                self.notice = Some((refused, true));
            }
        }
    }

    fn receive_file(&mut self, ctx: &Context, added: Added) {
        self.notice = None;
        // The same name may hold something else now.
        self.drawn = None;
        match added {
            Added::Chart(chart) => {
                self.placing = None;
                self.use_chart(chart);
            }
            Added::Unknown { source, pages } => {
                let placing = Placing::new(&source, *pages);
                self.start(ctx, placing.load());
                self.placing = Some(placing);
            }
            Added::Sites(name) => {
                if !self.form.site_files.contains(&name) {
                    self.form.site_files.push(name);
                }
            }
            Added::Terrain(name) => self.form.terrain = name,
            Added::Airspace(name) => {
                self.form.airspace = name;
                self.read_zones();
            }
            Added::Checklist(name) => {
                if !self.form.booklet.checklists.contains(&name) {
                    self.form.booklet.checklists.push(name);
                }
            }
            Added::Settings(form) => {
                self.form = *form;
                self.read_zones();
            }
        }
    }

    /// Draw on this chart from now on.
    fn use_chart(&mut self, chart: Chart) {
        let chosen = self.outcome.sites.iter().find(|site| key(site) == self.form.centre_site);
        let centre = self.form.centre_point.or(chosen.map(|site| [site.lon, site.lat]));
        if centre.is_some_and(|[lon, lat]| !chart.sheet.shows(lon, lat)) {
            self.form.centre_site.clear();
            self.form.centre_point = None;
        }
        self.form.chart = chart.name;
        self.drawn = None;
    }

    fn read_zones(&mut self) {
        // The map says what is wrong with the file.
        let zones = if self.form.airspace.is_empty() {
            Vec::new()
        } else {
            read_airspace(&self.library.file_path(&self.form.airspace)).unwrap_or_default()
        };
        self.zones = zones.into_iter().map(|zone| zone.name).collect();
        self.zones.sort();
        self.zones.dedup();
    }

    fn save(&self, ctx: &Context, name: String, data: Arc<Vec<u8>>) {
        let dialogs = Arc::clone(&self.dialogs);
        self.start(ctx, move || files::save(&*dialogs, &name, &data).map(Event::Saved));
    }

    // The map

    /// Draw the map again once changed settings have stood still for a moment.
    fn watch(&mut self, ui: &Ui) {
        let now = ui.input(|input| input.time);
        if self.form != self.seen {
            self.wanted = self.changed_map().or(self.wanted);
            (self.seen, self.since) = (self.form.clone(), now);
        }
        if self.busy || self.drawn.as_ref() == Some(&self.seen) {
            return;
        }
        let left = self.since + SETTLE_S - now;
        if left > 0.0 {
            ui.ctx().request_repaint_after_secs(left as f32);
            return;
        }
        self.busy = true;
        // Asked for again while it is drawn, as when a file is replaced, it is drawn once more.
        self.drawn = Some(self.form.clone());
        let (form, library, internet) = (self.form.clone(), self.library.clone(), Arc::clone(&self.internet));
        let shown = self.wanted.take().or(self.opening().map(Shown::Opening)).unwrap_or(Shown::Map(0));
        self.start(ui.ctx(), move || {
            let today = jiff::ZonedDateTime::now().date();
            let mut outcome = if form.booklet.is_on {
                draw_booklet(&form, &library, today, &*internet, shown)
            } else {
                draw(&form, &library, today)
            };
            // The window has its own copy on the graphics card, so the pixels are not kept twice.
            let drawing = outcome.as_mut().ok().and_then(|outcome| outcome.drawing.as_mut());
            let picture = drawing.map(|drawing| {
                let empty = Picture { width: 0, height: 0, rgba: Vec::new() };
                image(&std::mem::replace(&mut drawing.picture, empty))
            });
            if outcome.is_ok() {
                // Only the next start would miss it.
                let _ = library.write_last(&form);
            }
            Some(Event::Drawn(Box::new(Drawn { form, outcome, picture })))
        });
        // The spinner turns.
        ui.ctx().request_repaint();
    }

    /// The map of the booklet that was just changed, to show it.
    fn changed_map(&self) -> Option<Shown> {
        let (now, before) = (&self.form, &self.seen);
        if now.booklet.second != before.booklet.second {
            return Some(Shown::Map(usize::from(now.booklet.second.is_there)));
        }
        let of_first = |form: &Form| (form.booklet.is_on, form.booklet.page, form.booklet.pages, form.scale.to_bits());
        (of_first(now) != of_first(before)).then_some(Shown::Map(0))
    }

    /// Of the booklet, the pages that are shown.
    fn opening(&self) -> Option<usize> {
        self.outcome.drawing.as_ref()?.booklet.as_ref().map(|booklet| booklet.opening)
    }

    /// Show other pages of the booklet.
    fn turn_to(&mut self, ctx: &Context, opening: usize) {
        let Some(drawing) = &mut self.outcome.drawing else { return };
        let Some(booklet) = &mut drawing.booklet else { return };
        booklet.opening = opening;
        self.zoom = 1.0;
        if self.openings.contains_key(&opening) {
            return;
        }
        self.openings.insert(opening, None);
        let (booklet, pdf) = (booklet.clone(), Arc::clone(&drawing.pdf));
        self.start(ctx, move || {
            let picture = booklet.picture(&pdf, opening).map(|picture| image(&picture));
            Some(Event::Turned { pdf, opening, picture })
        });
    }

    fn receive_map(&mut self, ctx: &Context, drawn: Drawn) {
        self.busy = false;
        match drawn.outcome {
            Ok(outcome) => {
                self.outcome = outcome;
                self.error = None;
                self.picture = drawn.picture.map(|picture| texture(ctx, "map", picture));
                self.openings = self.opening().map(|opening| (opening, self.picture.clone())).into_iter().collect();
            }
            Err(error) => self.error = Some(error.message()),
        }
        // None when a file was replaced meanwhile.
        self.drawn = self.drawn.take().map(|_| drawn.form);
    }

    fn centre_on(&mut self, site: &LandingSite) {
        self.form.centre_site = key(site);
        self.form.centre_point = None;
    }

    fn right(&mut self, ui: &mut Ui) {
        self.notices(ui);
        if self.placing.is_some() {
            self.show_placing(ui);
        } else {
            self.show_map(ui);
        }
    }

    fn notices(&mut self, ui: &mut Ui) {
        let Some((message, is_problem)) = &self.notice else { return };
        let (text, colour) = (self.tell(message), if *is_problem { look::RED } else { look::GREEN });
        let close = self.say("Close");
        card(ui, |ui| {
            ui.horizontal_top(|ui| {
                let text = RichText::new(text).font(look::bold(14.0)).color(colour);
                let width = ui.available_width() - 40.0;
                ui.allocate_ui(vec2(width, 0.0), |ui| {
                    ui.set_width(width);
                    ui.add(egui::Label::new(text).wrap());
                });
                if cross(ui, &close) {
                    self.notice = None;
                }
            });
        });
    }

    fn save_pdf(&self, ctx: &Context) {
        if let Some(drawing) = &self.outcome.drawing {
            self.save(ctx, file_name_for(&drawing.centre.name, &self.form), Arc::clone(&drawing.pdf));
        }
    }

    fn show_map(&mut self, ui: &mut Ui) {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), Layout::left_to_right(Align::Center), |ui| {
            if self.error.is_none() {
                self.warnings(ui);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.state(ui));
        });
        if let Some(error) = &self.error {
            let text = RichText::new(self.tell(error)).font(look::bold(15.0)).color(look::RED);
            // A map that no longer matches the settings must not look current.
            card(ui, |ui| ui.label(text));
            return;
        }
        if let Some(booklet) = self.outcome.drawing.as_ref().and_then(|drawing| drawing.booklet.clone()) {
            self.show_booklet(ui, &booklet);
            return;
        }
        let (Some(picture), Some(drawing)) = (&self.picture, &self.outcome.drawing) else {
            if !self.busy {
                let text = self.say("Add a chart and a site file to see the map.");
                ui.centered_and_justified(|ui| ui.label(RichText::new(text).size(16.0).color(look::SOFT)));
            }
            return;
        };
        let name = self.say("Map");
        let names = self.zoom_names();
        let view = Zoomed { name: &name, picture, zoom: &mut self.zoom };
        let clicked = view.show(ui, names.each_ref().map(String::as_str), |_, _| ());
        if let Some((lon, lat)) = clicked.and_then(|(x, y)| drawing.point_at(x, y)) {
            self.form.centre_site.clear();
            self.form.centre_point = Some([lon, lat]);
        }
    }

    /// Two pages at a time, as in the printed booklet.
    fn show_booklet(&mut self, ui: &mut Ui, booklet: &OpenBooklet) {
        let (opening, last) = (booklet.opening, booklet.openings() - 1);
        let pages = booklet.pages_at(opening);
        let total = booklet.pages.len();
        let numbers = if pages.len() == 1 {
            let values = vec![("page", (pages.start + 1).into()), ("total", total.into())];
            self.tell(&Message::new("Page {page} of {total}", values))
        } else {
            let values = vec![("first", (pages.start + 1).into()), ("last", pages.end.into()), ("total", total.into())];
            self.tell(&Message::new("Pages {first} and {last} of {total}", values))
        };
        let mut names: Vec<String> = booklet.pages[pages].iter().map(|page| self.name_of(page, booklet)).collect();
        names.dedup();
        let mut wanted = opening;
        ui.horizontal(|ui| {
            for (icon, name, is_there, to) in [
                (Icon::Left, "Previous pages", opening > 0, opening.saturating_sub(1)),
                (Icon::Right, "Next pages", opening < last, opening + 1),
            ] {
                let name = self.say(name);
                let is_clicked = ui.add_enabled_ui(is_there, |ui| icon_only(ui, icon, &name, 32.0)).inner;
                let key = if icon == Icon::Left { egui::Key::PageUp } else { egui::Key::PageDown };
                if is_there && (is_clicked || ui.input(|input| input.key_pressed(key))) {
                    wanted = to;
                }
            }
            ui.label(RichText::new(numbers).font(look::bold(14.0)));
            ui.add(egui::Label::new(RichText::new(names.join(", ")).color(look::SOFT)).truncate());
        });
        if wanted != opening {
            self.turn_to(ui.ctx(), wanted);
        }
        let Some(Some(picture)) = self.openings.get(&opening) else {
            ui.centered_and_justified(|ui| ui.add(Spinner::new().size(32.0).color(look::ACCENT)));
            return;
        };
        let name = self.say(if booklet.has_map_at(opening) { "Map" } else { "Pages of the booklet" });
        let zoom_names = self.zoom_names();
        let view = Zoomed { name: &name, picture, zoom: &mut self.zoom };
        let clicked = view.show(ui, zoom_names.each_ref().map(String::as_str), |_, _| ());
        if let Some((number, point)) = clicked.and_then(|pixel| booklet.point_at(opening, pixel)) {
            self.centre_map_at(number, &booklet.maps[number].layout, point);
        }
    }

    /// Centre a map of the booklet on a point of its page. The second one stays beside the first one's centre.
    fn centre_map_at(&mut self, number: usize, map: &render::Layout, point: (f64, f64)) {
        if number == 0 {
            let (lon, lat) = map.to_geographic(point.0, point.1);
            self.form.centre_site.clear();
            self.form.centre_point = Some([lon, lat]);
        } else if let Some(drawing) = &self.outcome.drawing {
            let centre = map.to_plane(map.from_geographic(drawing.centre.lon, drawing.centre.lat));
            let point = map.to_plane(point);
            // Whole kilometres are easier to read, and as good as a click. Without -0.
            let whole = |km: f64| Some(km.round() + 0.0);
            self.form.booklet.second.east_km = whole(point.0 - centre.0);
            self.form.booklet.second.north_km = whole(point.1 - centre.1);
        }
    }

    fn name_of(&self, page: &Page, booklet: &OpenBooklet) -> String {
        match page {
            Page::Map(number) => {
                let scale = in_thousands(booklet.maps[*number].layout.scale());
                self.say_with("Map at 1:{scale}", "scale", scale)
            }
            Page::Explanations => self.say("Explanations and contents"),
            Page::Blank => self.say("Blank page"),
            Page::Added(mark, name) => format!("{mark} {name}"),
        }
    }

    fn zoom_names(&self) -> [String; 3] {
        [self.say("Zoom out"), self.say("Fit"), self.say("Zoom in")]
    }

    /// Whether the picture shows the settings as they are now.
    fn state(&self, ui: &mut Ui) {
        if !self.is_settled() {
            let doing = if self.form.booklet.is_on { "Making the booklet…" } else { "Drawing the map…" };
            ui.label(RichText::new(self.say(doing)).color(look::INK));
            ui.add(Spinner::new().size(18.0).color(look::ACCENT));
        } else if self.is_ready() {
            let done = if self.form.booklet.is_on { "Booklet up to date" } else { "Map up to date" };
            ui.label(RichText::new(self.say(done)).color(look::GREEN));
            let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            Icon::Done.paint(ui.painter(), rect, look::GREEN);
        }
    }

    /// Many sites can have a remark, so they are one click away instead of above the map.
    fn warnings(&self, ui: &mut Ui) {
        let (without, others): (Vec<&Message>, Vec<&Message>) =
            self.outcome.warnings.iter().partition(|warning| says_no_circles(warning));
        let name = match (without.len(), others.len()) {
            (0, 0) => return,
            (0, count) => self.say_with("Remarks: {count}", "count", count),
            (count, 0) => self.say_with("Sites without circles: {count}", "count", count),
            (count, others) => {
                let counts = vec![("count", count.into()), ("others", others.into())];
                self.tell(&Message::new("Sites without circles: {count}, other remarks: {others}", counts))
            }
        };
        let colours = (look::ORANGE, look::WARNING_FILL, look::WARNING_EDGE);
        let button = icon_button(ui, Icon::Warning, &name, colours, vec2(0.0, 34.0));
        let popup = Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside).width(460.0);
        popup.show(|ui| {
            // The menu would stretch the lines to its width.
            let lines = Layout::top_down(Align::Min);
            ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                ui.with_layout(lines, |ui| {
                    for (title, messages) in [("Sites without circles", without), ("Other remarks", others)] {
                        if !messages.is_empty() {
                            widgets::title(ui, &self.say(title));
                        }
                        for message in messages {
                            ui.label(self.tell(message));
                            ui.separator();
                        }
                    }
                })
            });
        });
    }
}

fn says_no_circles(warning: &Message) -> bool {
    warning.core().template.contains("no circles")
}

/// The width and height of a page for a print shop, before it is cut.
fn uncut_mm(page: Paper) -> (f64, f64) {
    let (width, height) = page.sides();
    let uncut = |side: f64| ((side + 2.0 * CUT) / MM).round();
    (uncut(width), uncut(height))
}

/// Something to read on the desk.
fn card<R>(ui: &mut Ui, inside: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = Frame::new().fill(Color32::WHITE).stroke(Stroke::new(1.0, look::LINE)).corner_radius(9.0);
    let shown = frame.inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        inside(ui)
    });
    shown.inner
}

fn file_name_for(centre: &str, form: &Form) -> String {
    static OTHERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w-]+").unwrap());
    let centre = OTHERS.replace_all(centre, "-");
    let centre = centre.trim_matches('-');
    let kind = if form.booklet.is_on { "livret" } else { "carte" };
    let start = if centre.is_empty() { kind.to_owned() } else { format!("{kind}_{centre}") };
    if form.booklet.is_on {
        let page = form.booklet.page.code().to_uppercase();
        if form.booklet.to_the_edge {
            let (width, height) = uncut_mm(form.booklet.page);
            return format!("{start}_{page}_{width}x{height}mm.pdf");
        }
        return format!("{start}_{page}.pdf");
    }
    format!("{start}_{}_{}.pdf", form.paper.code().to_uppercase(), form.scale)
}

fn image(picture: &Picture) -> ColorImage {
    ColorImage::from_rgba_premultiplied([picture.width, picture.height], &picture.rgba)
}

fn texture(ctx: &Context, name: &str, picture: ColorImage) -> TextureHandle {
    // Small print is still there when the whole map is shown much smaller than it is.
    let options = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
    ctx.load_texture(name, picture, options)
}
