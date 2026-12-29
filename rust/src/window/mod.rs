//! The window: settings on the left, the map as it will print on the right.
//!
//! The settings are the values of a `Form`. When they have stood still for a moment, the map is drawn again.

pub mod files;
mod placing;
mod settings;
mod widgets;
pub mod words;

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{
    self, CentralPanel, ColorImage, Context, Panel, RichText, Spinner, TextureFilter, TextureHandle, TextureOptions,
    Ui, ViewportCommand,
};
use regex::Regex;

use crate::airspace::read_airspace;
use crate::form::{Form, key};
use crate::library::Library;
use crate::messages::{Error, Message, Value};
use crate::preview::{Outcome, Picture, draw};
use crate::sites::LandingSite;
use files::{Added, Chart, Dialogs, Role, SystemDialogs};
use placing::Placing;
use widgets::{Typed, Zoomed, cross, red, toggle};

const SETTLE_S: f64 = 0.6;

/// What a thread has to tell the window.
enum Event {
    Drawn(Box<Drawn>),
    Added(Result<Added, Error>),
    Saved(Result<Message, Error>),
    /// The chart being placed is kept.
    Placed(Result<Chart, Error>),
    Placing(placing::Loaded),
    /// A mistake in this program.
    Crashed,
}

struct Drawn {
    form: Form,
    outcome: Result<Outcome, Error>,
    picture: Option<ColorImage>,
}

pub struct App {
    form: Form,
    library: Library,
    dialogs: Arc<dyn Dialogs>,
    sender: Sender<Event>,
    events: Receiver<Event>,
    typed: Typed,
    /// Names of the zones in the airspace file.
    zones: Vec<String>,

    outcome: Outcome,
    picture: Option<TextureHandle>,
    error: Option<Message>,
    /// About the last file, and whether it is a problem.
    notice: Option<(Message, bool)>,
    placing: Option<Placing>,
    busy: bool,
    zoom: f32,
    title: String,
    /// The settings last looked at and since when, and those the map was drawn with.
    seen: Form,
    since: f64,
    drawn: Option<Form>,
}

pub fn main() -> ExitCode {
    let Some(library) = Library::of_user() else {
        eprintln!("Error: no folder to keep the files in");
        return ExitCode::FAILURE;
    };
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("glide-range-map")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([760.0, 480.0]);
    let options = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    let app = App::new(library, Arc::new(SystemDialogs));
    match eframe::run_native("glide-range-map", options, Box::new(|_| Ok(Box::new(app)))) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: the window could not be opened: {error}");
            ExitCode::FAILURE
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
}

impl App {
    pub fn new(library: Library, dialogs: Arc<dyn Dialogs>) -> Self {
        let (sender, events) = channel();
        // Settings of another version are ignored.
        let form = library.read_last().unwrap_or_default();
        let mut app = Self {
            seen: form.clone(),
            form,
            library,
            dialogs,
            sender,
            events,
            typed: Typed::new(),
            zones: Vec::new(),
            outcome: Outcome { sites: Vec::new(), warnings: Vec::new(), drawing: None, stages: Vec::new() },
            picture: None,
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
        while let Ok(event) = self.events.try_recv() {
            self.receive(ui.ctx(), event);
        }
        let dropped = ui.input(|input| input.raw.dropped_files.clone());
        self.add_dropped(ui.ctx(), dropped.iter().map(|file| file.path().to_owned()).collect());

        Panel::left("settings").default_size(350.0).min_size(300.0).show(ui, |ui| self.settings(ui));
        CentralPanel::default().show(ui, |ui| self.right(ui));
        self.watch(ui);

        let title = self.say("Glide range map");
        if title != self.title {
            ui.ctx().send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    // Words

    fn say(&self, text: &'static str) -> String {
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
            Event::Saved(Ok(message)) => self.notice = Some((message, false)),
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

    fn add_dropped(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        for path in paths {
            let library = self.library.clone();
            if let Some(role) = Role::of(&path) {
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
        let (form, library) = (self.form.clone(), self.library.clone());
        self.start(ui.ctx(), move || {
            let mut outcome = draw(&form, &library, jiff::ZonedDateTime::now().date());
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

    fn receive_map(&mut self, ctx: &Context, drawn: Drawn) {
        self.busy = false;
        match drawn.outcome {
            Ok(outcome) => {
                self.outcome = outcome;
                self.error = None;
                self.picture = drawn.picture.map(|picture| texture(ctx, "map", picture));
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
        let (text, colour) = (self.tell(message), is_problem.then(|| red(ui)));
        let close = self.say("Close");
        ui.horizontal_wrapped(|ui| {
            if cross(ui, &close) {
                self.notice = None;
            }
            let text = RichText::new(text).strong();
            ui.label(if let Some(colour) = colour { text.color(colour) } else { text });
        });
        ui.separator();
    }

    fn show_map(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let save = egui::Button::new(RichText::new(self.say("Save the PDF…")).strong());
            if ui.add_enabled(self.is_ready(), save).clicked()
                && let Some(drawing) = &self.outcome.drawing
            {
                self.save(ui.ctx(), file_name_for(&drawing.centre.name, &self.form), Arc::clone(&drawing.pdf));
            }
            ui.label(self.say("Print it at 100%, without fitting it to the page."));
            ui.separator();
            toggle(ui, &mut self.zoom, &[1.0, 2.0, 3.0].map(|zoom| (zoom, format!("x{zoom}"))));
            if self.busy {
                ui.add(Spinner::new());
                ui.label(self.say("Drawing the map…"));
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(red(ui), self.tell(error));
            // A map that no longer matches the settings must not look current.
            return;
        }
        self.warnings(ui);
        let (Some(picture), Some(drawing)) = (&self.picture, &self.outcome.drawing) else {
            if !self.busy {
                ui.weak(self.say("Add a chart and a site file to see the map."));
            }
            return;
        };
        let name = words::translate(&Message::plain("Map"), self.form.language);
        let view = Zoomed { name: &name, picture, zoom: &mut self.zoom };
        if let Some((lon, lat)) = view.show(ui, |_, _| ()).and_then(|(x, y)| drawing.point_at(x, y)) {
            self.form.centre_site.clear();
            self.form.centre_point = Some([lon, lat]);
        }
    }

    fn warnings(&self, ui: &mut Ui) {
        let warnings = &self.outcome.warnings;
        if warnings.is_empty() {
            return;
        }
        // Many sites can have a remark: they must not push the map out of the window.
        egui::ScrollArea::vertical().id_salt("warnings").max_height(80.0).auto_shrink([false, true]).show(ui, |ui| {
            for warning in warnings {
                ui.colored_label(widgets::orange(ui), self.tell(warning));
            }
        });
    }
}

fn file_name_for(centre: &str, form: &Form) -> String {
    static OTHERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\w-]+").unwrap());
    let centre = OTHERS.replace_all(centre, "-");
    let centre = centre.trim_matches('-');
    let start = if centre.is_empty() { "carte".to_owned() } else { format!("carte_{centre}") };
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
