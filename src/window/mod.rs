//! The window: a choice between a map, a booklet and a glide ratio ruler, then settings on the left, and what will print on the right.
//!
//! The settings are the values of a `Form`. When they have stood still for a moment, what is shown is drawn again.

mod assistant;
pub mod downloads;
pub mod files;
mod look;
mod placing;
mod ruler;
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
use crate::booklet::{MicrolightCards, Page, Vac};
use crate::canvas::MM;
use crate::form::{BookletForm, BookletMap, ChecklistForm, Form, MapForm, RulerForm, key};
use crate::internet::{Internet, Progress, Web};
use crate::library::Library;
use crate::messages::{DETAIL, Error, Message, Value};
use crate::preview::{OpenBooklet, Outcome, Picture, Shown, draw, draw_booklet};
use crate::render::{self, CUT, Paper, in_thousands};
use crate::sites::LandingSite;
use downloads::Area;
use files::{Added, Chart, Dialogs, Role, SystemDialogs};
use look::Icon;
use placing::Placing;
use ruler::{Ruled, Ruling};
use widgets::{Chooser, Typed, Zoomed, cross, icon_button, icon_only, link};

/// In the order they are tried. Only OpenGL draws a map smaller than it is without losing its small print, but some
/// Windows computers do not have it.
const RENDERERS: &[eframe::Renderer] = &[
    eframe::Renderer::Glow,
    #[cfg(windows)]
    eframe::Renderer::Wgpu,
];
/// Where the user can tell what went wrong.
const REPORTS: &str = "https://github.com/bnogaro/glide-range-map/issues/new";
const SETTLE_S: f64 = 0.6;
const SETTINGS_WIDTH: f32 = 340.0;

/// What a thread has to tell the window.
enum Event {
    Drawn(Box<Drawn>),
    Ruled(Box<Ruled>),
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
    /// A mistake in this program, with what it says.
    Crashed(String),
}

struct Drawn {
    job: Job,
    outcome: Result<Outcome, Error>,
    picture: Option<ColorImage>,
}

/// Where the user is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    /// The choice of what to make.
    Start,
    /// The settings of a map on its own sheet.
    Map,
    Booklet(Step),
    /// The settings of the glide ratio rulers.
    Ruler,
}

/// A step of the assistant that makes a booklet.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Step {
    /// What all of its maps share.
    Files,
    /// The settings of one of its maps, from 0.
    Map(usize),
    /// The charts of the airfields, and the checklists.
    Extras,
    Review,
}

/// What is shown on the right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    /// The map on its own sheet.
    Sheet,
    /// Only this map of the booklet, from 0.
    One(usize),
    /// The whole booklet.
    Whole,
}

/// Something to draw. Two that are equal give the same picture.
#[derive(Clone, PartialEq)]
struct Job {
    view: View,
    /// Only the settings that count for this view: the others are as in a new form.
    form: Form,
    /// How many files had been added. The same name can hold something else after that.
    files: usize,
}

/// What was drawn last for a view.
struct Shot {
    /// None before anything was.
    job: Option<Job>,
    /// Of the last time that all went well.
    outcome: Outcome,
    picture: Option<TextureHandle>,
    /// Those of the other openings of the booklet that were looked at. None while one is being drawn.
    openings: HashMap<usize, Option<TextureHandle>>,
    error: Option<Message>,
}

impl Shot {
    fn empty() -> Self {
        Self {
            job: None,
            outcome: Outcome {
                sites: Vec::new(),
                sheet: None,
                warnings: Vec::new(),
                drawing: None,
                stages: Vec::new(),
            },
            picture: None,
            openings: HashMap::new(),
            error: None,
        }
    }

    /// Nothing drawn yet, from the same files.
    fn blank(&self) -> Self {
        let mut blank = Self::empty();
        blank.outcome.sites.clone_from(&self.outcome.sites);
        blank.outcome.sheet.clone_from(&self.outcome.sheet);
        blank
    }

    /// Of the booklet, the pages that are shown.
    fn opening(&self) -> Option<usize> {
        self.outcome.drawing.as_ref()?.booklet.as_ref().map(|booklet| booklet.opening)
    }

    fn update(&mut self, ctx: &Context, Drawn { job, outcome, picture }: Drawn) {
        match outcome {
            Ok(outcome) => {
                self.outcome = outcome;
                self.error = None;
                self.picture = picture.map(|picture| texture(ctx, "map", picture));
                self.openings = self.opening().map(|opening| (opening, self.picture.clone())).into_iter().collect();
            }
            Err(error) => self.error = Some(error.message()),
        }
        self.job = Some(job);
    }
}

/// What the user can take back.
enum Undo {
    /// The map of the booklet that was at this place.
    Map(usize, Box<BookletMap>),
    /// The booklet before a new one was begun.
    Booklet(Box<BookletForm>),
    /// Where this map was before a click on it. None for the map on its own sheet.
    Centre(Option<usize>, Centred),
}

/// Where the middle of a map is.
#[derive(Clone)]
struct Centred {
    site: String,
    point: Option<[f64; 2]>,
    north_km: Option<f64>,
    east_km: Option<f64>,
}

/// A part of the settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Section {
    Files,
    Map,
    Circles,
    Airspace,
    Sites,
}

pub struct App {
    form: Form,
    place: Place,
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

    /// The view on the right, with what was drawn for it.
    looking: Option<View>,
    shot: Shot,
    /// Those of the other views, so that coming back to one takes no time.
    kept: Vec<(View, Shot)>,
    /// Where the user has opened the whole booklet, also while it is being drawn.
    wanted: Shown,
    /// What is being drawn for the view on the right.
    busy: Option<Job>,
    files_added: usize,
    /// About the last file, and whether it is a problem.
    notice: Option<(Message, bool)>,
    /// What the button of the notice brings back.
    undo: Option<Undo>,
    /// The problem whose technical details are shown, in a box over everything.
    details: Option<String>,
    placing: Option<Placing>,
    ruling: Ruling,
    zoom: f32,
    title: String,
    has_look: bool,
    /// The step of the assistant has changed, and is not in sight yet.
    has_moved: bool,
    /// What was to be drawn when the settings last changed, and when that was.
    seen: Option<Job>,
    since: f64,
    /// As they are kept for the next start.
    saved: Form,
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
    let (log, usual) = (library.clone(), std::panic::take_hook());
    std::panic::set_hook(Box::new(move |mistake| {
        log.log(&format!("mistake in the program: {mistake}"));
        usual(mistake);
    }));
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
        let mut app = Self {
            place: Place::Start,
            open: None,
            search: String::new(),
            has_look: false,
            has_moved: false,
            saved: form.clone(),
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
            looking: None,
            shot: Shot::empty(),
            kept: Vec::new(),
            wanted: Shown::Opening(0),
            busy: None,
            files_added: 0,
            notice: None,
            undo: None,
            details: None,
            placing: None,
            ruling: Ruling::default(),
            zoom: 1.0,
            title: String::new(),
            seen: None,
            since: f64::NEG_INFINITY,
        };
        app.read_zones();
        app
    }

    pub fn form(&self) -> &Form {
        &self.form
    }

    // Where the user is

    fn go(&mut self, ctx: &Context, place: Place) {
        // The same step can be about another map now.
        if self.place == place && self.looking == self.view() {
            return;
        }
        self.place = place;
        self.has_moved = true;
        self.zoom = 1.0;
        if self.undo.take().is_some() {
            self.notice = None;
        }
        if place != Place::Start {
            self.form.ruler.is_on = place == Place::Ruler;
        }
        match place {
            Place::Start => {}
            Place::Ruler => self.form.booklet.is_on = false,
            Place::Map => {
                self.form.booklet.is_on = false;
                // Someone new starts with the files, and anyone else with what changes most.
                let has_files = !self.form.chart.is_empty() && !self.form.site_files.is_empty();
                self.open = Some(if has_files { Section::Map } else { Section::Files });
            }
            Place::Booklet(step) => {
                self.form.booklet.is_on = true;
                if self.form.booklet.maps.is_empty() {
                    self.form.booklet.maps.push(BookletMap::new(self.form.map.clone()));
                }
                if matches!(step, Step::Map(_)) && matches!(self.open, None | Some(Section::Files)) {
                    self.open = Some(Section::Map);
                }
            }
        }
        self.look();
        let shown = match place {
            Place::Booklet(Step::Extras) => Shown::Added,
            Place::Booklet(Step::Review) => Shown::Opening(0),
            _ => return,
        };
        self.wanted = shown;
        self.turn_to_wanted(ctx);
    }

    /// Show the pages of the booklet that the user is at, if they are drawn.
    fn turn_to_wanted(&mut self, ctx: &Context) {
        let booklet = self.shot.outcome.drawing.as_ref().and_then(|drawing| drawing.booklet.as_ref());
        let Some(booklet) = booklet.filter(|_| self.looking == Some(View::Whole)) else { return };
        let opening = match self.wanted {
            Shown::Added => booklet.first_added(),
            Shown::Opening(opening) => opening.min(booklet.openings() - 1),
            Shown::Map(_) => return,
        };
        if opening != booklet.opening || !self.shot.openings.contains_key(&opening) {
            self.show_opening(ctx, opening);
        }
    }

    fn turn_to(&mut self, ctx: &Context, opening: usize) {
        self.wanted = Shown::Opening(opening);
        self.turn_to_wanted(ctx);
    }

    /// The map whose settings are shown.
    fn map(&self) -> &MapForm {
        self.booklet_map().map_or(&self.form.map, |of| &of.map)
    }

    fn map_mut(&mut self) -> &mut MapForm {
        match self.place {
            Place::Booklet(Step::Map(number)) if number < self.form.booklet.maps.len() => {
                &mut self.form.booklet.maps[number].map
            }
            _ => &mut self.form.map,
        }
    }

    /// The same, when it is one of the booklet.
    fn booklet_map(&self) -> Option<&BookletMap> {
        let Place::Booklet(Step::Map(number)) = self.place else { return None };
        self.form.booklet.maps.get(number)
    }

    fn booklet_map_mut(&mut self) -> Option<&mut BookletMap> {
        let Place::Booklet(Step::Map(number)) = self.place else { return None };
        self.form.booklet.maps.get_mut(number)
    }

    fn view(&self) -> Option<View> {
        match self.place {
            Place::Start | Place::Ruler => None,
            Place::Map => Some(View::Sheet),
            Place::Booklet(Step::Files) => Some(View::One(0)),
            Place::Booklet(Step::Map(number)) => Some(View::One(number)),
            Place::Booklet(Step::Extras | Step::Review) => Some(View::Whole),
        }
    }

    /// What the view on the right should show.
    fn job(&self) -> Option<Job> {
        let view = self.view()?;
        let mut form = Form { ruler: RulerForm::default(), ..self.form.clone() };
        match view {
            View::Sheet => form.booklet = BookletForm::default(),
            View::Whole => (form.paper, form.map) = (Paper::A3, MapForm::default()),
            View::One(number) => {
                (form.paper, form.map) = (Paper::A3, MapForm::default());
                (form.booklet.vac, form.booklet.microlight_cards) = (Vac::None, MicrolightCards::None);
                form.booklet.checklists.clear();
                for (n, of) in form.booklet.maps.iter_mut().enumerate() {
                    if n != number {
                        // They only decide on which page this map is, and whether its scale is enough to name it.
                        let map = MapForm { scale: of.map.scale, ..MapForm::default() };
                        *of = BookletMap { facing: of.facing, ..BookletMap::new(map) };
                    }
                }
            }
        }
        Some(Job { view, form, files: self.files_added })
    }

    /// Show what was last drawn for the view on the right, if anything.
    fn look(&mut self) {
        let view = self.view();
        // From the start, one mostly comes back to the same.
        if view.is_none() || view == self.looking {
            return;
        }
        let known = self.kept.iter().position(|(known, _)| Some(*known) == view);
        let shot = known.map(|at| self.kept.swap_remove(at).1);
        let shot = shot.unwrap_or_else(|| self.shot.blank());
        let mut before = std::mem::replace(&mut self.shot, shot);
        // The pictures that are still being drawn would not find their place.
        before.openings.retain(|_, picture| picture.is_some());
        if let Some(looking) = self.looking {
            self.kept.push((looking, before));
        }
        self.looking = view;
        self.busy = None;
        self.seen = self.job();
        self.since = f64::NEG_INFINITY;
    }

    /// The maps of the booklet have changed places: where each of them is now, or None when it is gone. What was drawn
    /// for it goes with it, to be seen until it is drawn again.
    fn renumber(&mut self, to: impl Fn(usize) -> Option<usize>) {
        let renumbered = |view: View| match view {
            View::One(number) => to(number).map(View::One),
            other => Some(other),
        };
        self.busy = None;
        self.looking = self.looking.and_then(renumbered);
        if self.looking.is_none() {
            self.shot = self.shot.blank();
        }
        self.kept = std::mem::take(&mut self.kept)
            .into_iter()
            .filter_map(|(view, shot)| renumbered(view).map(|view| (view, shot)))
            .collect();
    }

    /// Another booklet: nothing of the last one is shown any more.
    fn forget_booklet(&mut self) {
        self.renumber(|_| None);
        self.kept.retain(|(view, _)| *view != View::Whole);
        if self.looking == Some(View::Whole) {
            self.looking = None;
            self.shot = self.shot.blank();
        }
    }

    /// The picture matches the settings, and nothing is wrong with them.
    pub fn is_ready(&self) -> bool {
        if self.place == Place::Ruler {
            return self.is_ruler_ready();
        }
        self.is_settled() && self.shot.error.is_none() && self.shot.outcome.drawing.is_some()
    }

    /// Nothing more will happen without the user.
    pub fn is_settled(&self) -> bool {
        match self.place {
            Place::Start => true,
            Place::Ruler => self.is_ruler_settled(),
            _ => self.busy.is_none() && self.shot.job == self.job(),
        }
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

        match self.place {
            Place::Start => self.show_start(ui),
            Place::Map => {
                let left = Panel::left("settings").resizable(false).exact_size(SETTINGS_WIDTH);
                left.frame(Frame::new().fill(Color32::WHITE)).show(ui, |ui| self.settings(ui));
            }
            Place::Booklet(step) => self.show_assistant(ui, step),
            Place::Ruler => {
                let left = Panel::left("settings").resizable(false).exact_size(SETTINGS_WIDTH);
                left.frame(Frame::new().fill(Color32::WHITE)).show(ui, |ui| self.ruler_settings(ui));
            }
        }
        let desk = Frame::new().fill(look::DESK).inner_margin(Margin::symmetric(12, 10));
        if self.place == Place::Ruler {
            CentralPanel::default().frame(desk).show(ui, |ui| self.show_ruler(ui));
            self.watch_ruler(ui.ctx());
        } else if self.looking.is_some() && self.place != Place::Start {
            CentralPanel::default().frame(desk).show(ui, |ui| self.right(ui));
        }
        self.watch(ui);
        self.show_details(ui.ctx());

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

    /// Say something above the map. Problems are also written in the log.
    fn notify(&mut self, message: Message, is_problem: bool) {
        if is_problem {
            self.library.log(&written(&message));
        }
        self.notice = Some((message, is_problem));
        self.undo = None;
    }

    // Threads

    /// Do something that takes time, and hear about it later.
    fn start(&self, ctx: &Context, work: impl FnOnce() -> Option<Event> + Send + 'static) {
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            // Without this, a mistake here would leave the window waiting forever.
            let event = std::panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|said| {
                let said = said.downcast_ref::<&str>().map(ToString::to_string).or(said.downcast_ref().cloned());
                Some(Event::Crashed(said.unwrap_or_default()))
            });
            if let Some(event) = event {
                // It fails when the window is closed: nobody is waiting any more.
                let _ = sender.send(event);
                ctx.request_repaint();
            }
        });
    }

    fn receive(&mut self, ctx: &Context, event: Event) {
        match event {
            Event::Drawn(drawn) => self.receive_drawing(ctx, *drawn),
            Event::Ruled(ruled) => self.receive_ruler(ctx, *ruled),
            Event::Added(Ok(added)) => self.receive_file(ctx, added),
            Event::Added(Err(error)) | Event::Saved(Err(error)) => self.notify(error.message(), true),
            Event::Areas(areas) => {
                self.downloading = None;
                match areas {
                    Ok(areas) => self.areas = areas,
                    Err(error) => self.notify(error.message(), true),
                }
            }
            Event::Downloaded(Ok((files, area))) => {
                self.downloading = None;
                self.areas.clear();
                for added in files {
                    self.receive_file(ctx, added);
                }
                let area = words::area(&area, self.form.language).to_owned();
                self.notify(Message::new("Files added: {area}", vec![("area", area.into())]), false);
            }
            Event::Downloaded(Err(error)) => {
                self.downloading = None;
                self.notify(error.message(), true);
            }
            Event::Saved(Ok(message)) => self.notify(message, false),
            Event::Turned { pdf, opening, picture } => {
                // The booklet can be another one by now.
                if self.shot.outcome.drawing.as_ref().is_some_and(|drawing| Arc::ptr_eq(&drawing.pdf, &pdf)) {
                    match picture {
                        Ok(picture) => {
                            self.shot.openings.insert(opening, Some(texture(ctx, "opening", picture)));
                        }
                        Err(error) => self.notify(error.message(), true),
                    }
                }
            }
            Event::Placed(Ok(chart)) => {
                self.placing = None;
                self.use_chart(chart);
            }
            Event::Placed(Err(error)) => {
                self.notify(error.message(), true);
                if let Some(placing) = &mut self.placing {
                    placing.saving = false;
                }
            }
            Event::Placing(loaded) => {
                if let Some(Err(error)) = self.placing.as_mut().map(|placing| placing.receive(ctx, loaded)) {
                    self.placing = None;
                    self.notify(error.message(), true);
                }
            }
            Event::Crashed(said) => {
                let problem = "something went wrong in this program: open the details to report it";
                self.notify(Message::new(problem, vec![(DETAIL, said.into())]), true);
                self.placing = None;
                self.downloading = None;
                self.give_up_ruler();
                if let Some(job) = self.busy.take() {
                    // Drawing the same again would only fail again.
                    self.shot = Shot { job: Some(job), ..self.shot.blank() };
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
            let takes_checklists = self.place == Place::Booklet(Step::Extras);
            let role = Role::of(&path);
            let role = if takes_checklists && role == Some(Role::Chart) { Some(Role::Checklist) } else { role };
            if let Some(role) = role {
                self.start(ctx, move || Some(Event::Added(files::add(role, &path, &library))));
            } else {
                let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let refused = Message::new("{file}: this kind of file is not used here", vec![("file", file.into())]);
                self.notify(refused, true);
            }
        }
    }

    fn receive_file(&mut self, ctx: &Context, added: Added) {
        self.notice = None;
        self.undo = None;
        // The same name may hold something else now.
        self.files_added += 1;
        match added {
            Added::Chart(chart) => {
                self.placing = None;
                self.use_chart(chart);
            }
            Added::Unknown { source, pages } => {
                if matches!(self.place, Place::Start | Place::Ruler) {
                    self.go(ctx, Place::Map);
                }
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
                if !self.form.booklet.checklists.iter().any(|list| list.file == name) {
                    self.form.booklet.checklists.push(ChecklistForm { file: name, ..ChecklistForm::default() });
                }
            }
            Added::Settings(form) => {
                self.form = *form;
                self.read_zones();
                self.forget_booklet();
                self.place = Place::Start;
                let step = self.first_step();
                let place = match (self.form.ruler.is_on, self.form.booklet.is_on) {
                    (true, _) => Place::Ruler,
                    (_, true) => Place::Booklet(step),
                    _ => Place::Map,
                };
                self.go(ctx, place);
            }
        }
    }

    /// Draw on this chart from now on.
    fn use_chart(&mut self, chart: Chart) {
        let sites = &self.shot.outcome.sites;
        for map in std::iter::once(&mut self.form.map).chain(self.form.booklet.maps.iter_mut().map(|of| &mut of.map)) {
            let chosen = sites.iter().find(|site| key(site) == map.centre_site);
            let centre = map.centre_point.or(chosen.map(|site| [site.lon, site.lat]));
            if centre.is_some_and(|[lon, lat]| !chart.sheet.shows(lon, lat)) {
                map.centre_site.clear();
                map.centre_point = None;
            }
        }
        self.form.chart = chart.name;
        self.files_added += 1;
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

    /// Draw again once changed settings have stood still for a moment.
    fn watch(&mut self, ui: &Ui) {
        let Some(job) = self.job() else { return };
        let now = ui.input(|input| input.time);
        if self.seen.as_ref() != Some(&job) {
            (self.seen, self.since) = (Some(job.clone()), now);
        }
        if self.busy.is_some() {
            return;
        }
        if self.shot.job.as_ref() == Some(&job) {
            if self.shot.error.is_none() {
                self.remember();
            }
            return;
        }
        let left = self.since + SETTLE_S - now;
        if left > 0.0 {
            ui.ctx().request_repaint_after_secs(left as f32);
            return;
        }
        self.busy = Some(job.clone());
        let (library, internet) = (self.library.clone(), Arc::clone(&self.internet));
        let shown = match job.view {
            View::One(number) => Shown::Map(number),
            _ => self.wanted,
        };
        self.start(ui.ctx(), move || {
            let today = jiff::ZonedDateTime::now().date();
            let mut outcome = if job.view == View::Sheet {
                draw(&job.form, &library, today)
            } else {
                draw_booklet(&job.form, &library, today, &*internet, shown)
            };
            // The window has its own copy on the graphics card, so the pixels are not kept twice.
            let drawing = outcome.as_mut().ok().and_then(|outcome| outcome.drawing.as_mut());
            let picture = drawing.map(|drawing| {
                let empty = Picture { width: 0, height: 0, rgba: Vec::new() };
                image(&std::mem::replace(&mut drawing.picture, empty))
            });
            Some(Event::Drawn(Box::new(Drawn { job, outcome, picture })))
        });
        // The spinner turns.
        ui.ctx().request_repaint();
    }

    /// Keep the settings for the next start, once something was drawn with them.
    fn remember(&mut self) {
        if self.saved != self.form {
            self.saved = self.form.clone();
            // Only the next start would miss it.
            let _ = self.library.write_last(&self.form);
        }
    }

    /// Show other pages of the booklet.
    fn show_opening(&mut self, ctx: &Context, opening: usize) {
        let Some(drawing) = &mut self.shot.outcome.drawing else { return };
        let Some(booklet) = &mut drawing.booklet else { return };
        booklet.opening = opening;
        self.zoom = 1.0;
        if self.shot.openings.contains_key(&opening) {
            return;
        }
        self.shot.openings.insert(opening, None);
        let (booklet, pdf) = (booklet.clone(), Arc::clone(&drawing.pdf));
        self.start(ctx, move || {
            let picture = booklet.picture(&pdf, opening).map(|picture| image(&picture));
            Some(Event::Turned { pdf, opening, picture })
        });
    }

    fn receive_drawing(&mut self, ctx: &Context, drawn: Drawn) {
        if self.busy.as_ref() == Some(&drawn.job) {
            self.busy = None;
        }
        if let Err(error) = &drawn.outcome
            && error.message().detail().is_some()
        {
            self.library.log(&error.to_string());
        }
        if self.looking == Some(drawn.job.view) {
            self.shot.update(ctx, drawn);
            // The user may have turned the pages meanwhile.
            self.turn_to_wanted(ctx);
        } else if let Some((_, shot)) = self.kept.iter_mut().find(|(view, _)| *view == drawn.job.view) {
            // The user went on before it was done. It is there when they come back.
            shot.update(ctx, drawn);
        }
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
        let Some((message, is_problem)) = self.notice.clone() else { return };
        let message = &message;
        let (text, colour) = (self.tell(message), if is_problem { look::RED } else { look::GREEN });
        let (close, undo) = (self.say("Close"), self.say("Undo"));
        card(ui, |ui| {
            ui.horizontal_top(|ui| {
                let text = RichText::new(text).font(look::bold(14.0)).color(colour);
                let has_link = self.undo.is_some() || message.detail().is_some();
                let width = ui.available_width() - if has_link { 120.0 } else { 40.0 };
                ui.allocate_ui(vec2(width, 0.0), |ui| {
                    ui.set_width(width);
                    ui.add(egui::Label::new(text).wrap());
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if cross(ui, &close) {
                        (self.notice, self.undo) = (None, None);
                    }
                    if self.undo.is_some() && link(ui, &undo, &undo) {
                        self.take_back(ui.ctx());
                    }
                    self.details_link(ui, message);
                });
            });
        });
    }

    /// Opens what only helps to repair this program, when there is something.
    fn details_link(&mut self, ui: &mut Ui, message: &Message) {
        let name = self.say("Details");
        if message.detail().is_some() && link(ui, &name, &name) {
            self.details = Some(written(message));
        }
    }

    /// The details of a problem, to send to someone who can help.
    fn show_details(&mut self, ctx: &Context) {
        let Some(problem) = &self.details else { return };
        let system = std::env::consts::OS;
        let mut text = format!("Glide Range Map {}, {system}\n{problem}", env!("CARGO_PKG_VERSION"));
        let log = self.say_with(
            "Every problem is also written in {file}",
            "file",
            self.library.log_path().display().to_string(),
        );
        let shown = egui::Modal::new(egui::Id::unique("details")).show(ctx, |ui| {
            ui.set_width(520.0);
            ui.heading(self.say("Details of the problem"));
            ui.label(self.say("If it happens again, send this text with what you were doing."));
            ui.add(egui::TextEdit::multiline(&mut text.as_str()).desired_width(f32::INFINITY).desired_rows(4));
            ui.label(RichText::new(log).small().color(look::SOFT));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(self.say("Copy the text")).clicked() {
                    ui.ctx().copy_text(std::mem::take(&mut text));
                }
                ui.hyperlink_to(self.say("Report a problem"), REPORTS).on_hover_text(REPORTS);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.button(self.say("Close the details")).clicked()
                })
                .inner
            })
            .inner
        });
        if shown.inner || shown.should_close() {
            self.details = None;
        }
    }

    fn save_pdf(&self, ctx: &Context) {
        if self.place == Place::Ruler {
            if let Some(pdf) = &self.ruling.pdf {
                self.save(ctx, "regle_de_finesse_A4.pdf".to_owned(), Arc::clone(pdf));
            }
        } else if let Some(drawing) = &self.shot.outcome.drawing {
            self.save(ctx, file_name_for(&drawing.centre.name, &self.form), Arc::clone(&drawing.pdf));
        }
    }

    fn show_map(&mut self, ui: &mut Ui) {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), Layout::left_to_right(Align::Center), |ui| {
            if self.shot.error.is_none() {
                self.warnings(ui);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.state(ui));
        });
        if let Some(error) = self.shot.error.clone() {
            let text = RichText::new(self.tell(&error)).font(look::bold(15.0)).color(look::RED);
            // A map that no longer matches the settings must not look current.
            let again = self.say("Try again");
            // Another setting starts it by itself, but not a site that answers again.
            if card(ui, |ui| {
                ui.label(text);
                ui.horizontal(|ui| {
                    let is_clicked = ui.button(again).clicked();
                    self.details_link(ui, &error);
                    is_clicked
                })
                .inner
            }) {
                self.shot.job = None;
            }
            return;
        }
        self.ask_centre(ui);
        if let Some(booklet) = self.shot.outcome.drawing.as_ref().and_then(|drawing| drawing.booklet.clone()) {
            self.show_booklet(ui, &booklet);
            return;
        }
        let (Some(picture), Some(drawing)) = (&self.shot.picture, &self.shot.outcome.drawing) else {
            if self.busy.is_some() {
                ui.centered_and_justified(|ui| ui.add(Spinner::new().size(32.0).color(look::ACCENT)));
            } else if self.is_settled() {
                let text = self.say(match (self.form.chart.is_empty(), self.form.site_files.is_empty()) {
                    (true, false) => "Only the chart is missing: add it under Files, on the left.",
                    (false, true) => "Only the site list is missing: add it under Files, on the left.",
                    _ => "Add a chart and a site list to see the map.",
                });
                ui.centered_and_justified(|ui| ui.label(RichText::new(text).size(16.0).color(look::SOFT)));
            }
            return;
        };
        let name = self.say("Map");
        let names = self.zoom_names();
        let view = Zoomed { name: &name, picture, zoom: &mut self.zoom, is_clickable: true };
        let clicked = view.show(ui, names.each_ref().map(String::as_str), |_, _| ());
        if let Some((lon, lat)) = clicked.and_then(|(x, y)| drawing.point_at(x, y)) {
            let before = self.centred();
            self.form.map.centre_site.clear();
            self.form.map.centre_point = Some([lon, lat]);
            self.say_moved(before);
        }
    }

    /// The sites that a map can be centred on.
    fn centres(&self) -> Vec<&LandingSite> {
        let Outcome { sites, sheet, .. } = &self.shot.outcome;
        let is_there = |site: &&LandingSite| sheet.as_ref().is_none_or(|sheet| sheet.shows(site.lon, site.lat));
        sites.iter().filter(is_there).collect()
    }

    /// Put a site in the middle of the map whose settings are shown.
    fn centre_on(&mut self, site: &LandingSite) {
        let map = self.map_mut();
        (map.centre_site, map.centre_point) = (key(site), None);
        if let Some(of) = self.booklet_map_mut() {
            (of.north_km, of.east_km) = (Some(0.0), Some(0.0));
        }
    }

    /// Until the user says for which airfield the map is, it is around any of them, and this says so.
    fn ask_centre(&mut self, ui: &mut Ui) {
        let (map, Some(drawing)) = (self.map(), &self.shot.outcome.drawing) else { return };
        let is_shown = self.place == Place::Map || self.booklet_map().is_some();
        let centres = self.centres();
        if !is_shown || map.centre_point.is_some() || centres.iter().any(|site| key(site) == map.centre_site) {
            return;
        }
        let names: Vec<&str> = centres.iter().map(|site| site.name.as_str()).collect();
        let now = self.say_with("For now, it shows {site}.", "site", drawing.centre.name.as_str());
        let chooser = Chooser {
            name: &self.say("Which airfield is the map for?"),
            chosen: &self.say("Choose your airfield…"),
            search: &self.say("Type to search"),
            nothing: &self.say("No such site on this chart"),
        };
        let chosen = card(ui, |ui| {
            let width = ui.available_width().min(460.0);
            let chosen = ui
                .allocate_ui(vec2(width, 0.0), |ui| {
                    ui.set_width(width);
                    chooser.show(ui, &names)
                })
                .inner;
            ui.label(RichText::new(now).color(look::SOFT));
            chosen
        });
        if let Some(site) = chosen.and_then(|chosen| centres.get(chosen)).map(|site| (*site).clone()) {
            self.centre_on(&site);
        }
        ui.add_space(6.0);
    }

    /// Where the middle of the map is whose settings are shown.
    fn centred(&self) -> Centred {
        let (map, of) = (self.map(), self.booklet_map());
        let (north_km, east_km) = of.map_or((None, None), |of| (of.north_km, of.east_km));
        Centred { site: map.centre_site.clone(), point: map.centre_point, north_km, east_km }
    }

    /// After a click on the map, which may have been by mistake.
    fn say_moved(&mut self, before: Centred) {
        let number = if let Place::Booklet(Step::Map(number)) = self.place { Some(number) } else { None };
        self.notify(Message::plain("The middle of the map is now where you clicked."), false);
        self.undo = Some(Undo::Centre(number, before));
    }

    /// Two pages at a time, as in the printed booklet.
    fn show_booklet(&mut self, ui: &mut Ui, booklet: &OpenBooklet) {
        let is_whole = self.looking == Some(View::Whole);
        if is_whole {
            self.turning(ui, booklet);
        } else {
            let hint = self.say("As in the booklet. The numbers of the VAC charts are added at the end.");
            ui.label(RichText::new(hint).color(look::SOFT));
        }
        let opening = self.shot.opening().unwrap_or(booklet.opening);
        let Some(Some(picture)) = self.shot.openings.get(&opening) else {
            ui.centered_and_justified(|ui| ui.add(Spinner::new().size(32.0).color(look::ACCENT)));
            return;
        };
        let name = self.say(if booklet.has_map_at(opening) { "Map" } else { "Pages of the booklet" });
        let zoom_names = self.zoom_names();
        // The maps are only changed in their own step, where their settings are in sight.
        let is_clickable = self.booklet_map().is_some();
        let view = Zoomed { name: &name, picture, zoom: &mut self.zoom, is_clickable };
        let clicked = view.show(ui, zoom_names.each_ref().map(String::as_str), |_, _| ());
        if let Some((number, point)) = clicked.and_then(|pixel| booklet.point_at(opening, pixel)) {
            self.move_map_to(&booklet.maps[number].layout, point);
        }
    }

    /// Which pages are shown, and the way to the others.
    fn turning(&mut self, ui: &mut Ui, booklet: &OpenBooklet) {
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
    }

    /// Move the map in the middle of the settings so that this point of its page is in its middle. It keeps the name of
    /// its site.
    fn move_map_to(&mut self, map: &render::Layout, point: (f64, f64)) {
        let Some(drawing) = &self.shot.outcome.drawing else { return };
        let centre = map.to_plane(map.from_geographic(drawing.centre.lon, drawing.centre.lat));
        let point = map.to_plane(point);
        let before = self.centred();
        if let Some(of) = self.booklet_map_mut() {
            // Whole kilometres are easier to read, and as good as a click. Without -0.
            let whole = |km: f64| Some(km.round() + 0.0);
            of.east_km = whole(point.0 - centre.0);
            of.north_km = whole(point.1 - centre.1);
            self.say_moved(before);
        }
    }

    fn name_of(&self, page: &Page, booklet: &OpenBooklet) -> String {
        match page {
            Page::Map(number) => {
                let scale = in_thousands(booklet.maps[*number].layout.scale());
                let values = vec![("number", (number + 1).into()), ("scale", scale.into())];
                self.tell(&Message::new("Map {number} at 1:{scale}", values))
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
            let is_whole = self.looking == Some(View::Whole);
            let doing = if is_whole { "Making the booklet…" } else { "Drawing the map…" };
            ui.label(RichText::new(self.say(doing)).color(look::INK));
            ui.add(Spinner::new().size(18.0).color(look::ACCENT));
        } else if self.is_ready() {
            let done = if self.looking == Some(View::Whole) { "Booklet up to date" } else { "Map up to date" };
            ui.label(RichText::new(self.say(done)).color(look::GREEN));
            let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            Icon::Done.paint(ui.painter(), rect, look::GREEN);
        }
    }

    /// Many sites can have a remark, so they are one click away instead of above the map.
    fn warnings(&self, ui: &mut Ui) {
        let (without, others): (Vec<&Message>, Vec<&Message>) =
            self.shot.outcome.warnings.iter().partition(|warning| says_no_circles(warning));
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

/// A problem in English, with its technical details, for whoever repairs this program.
fn written(problem: &Message) -> String {
    let detail = problem.detail().map_or(String::new(), |detail| format!("\n{detail}"));
    format!("{problem}{detail}")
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
    format!("{start}_{}_{}.pdf", form.paper.code().to_uppercase(), form.map.scale)
}

fn image(picture: &Picture) -> ColorImage {
    ColorImage::from_rgba_premultiplied([picture.width, picture.height], &picture.rgba)
}

fn texture(ctx: &Context, name: &str, picture: ColorImage) -> TextureHandle {
    // Small print is still there when the whole map is shown much smaller than it is.
    let options = TextureOptions { mipmap_mode: Some(TextureFilter::Linear), ..TextureOptions::LINEAR };
    ctx.load_texture(name, picture, options)
}
