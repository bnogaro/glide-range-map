//! Clicks through the window as a user does, on the made-up files.

mod common;

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::pdf;
use eframe::egui::{self, DroppedFile, Event, Key, Modifiers, PointerButton, Pos2, accesskit::Role as Widget};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use glide_range_map::booklet::{MicrolightCards, Vac};
use glide_range_map::form::{BookletForm, BookletMap, Form, MapForm};
use glide_range_map::geo::Projection;
use glide_range_map::internet::{Failure, Internet, Progress, copy};
use glide_range_map::library::Library;
use glide_range_map::messages::Error;
use glide_range_map::render::{LetterWidth, Paper, Sheet};
use glide_range_map::texts::Language;
use glide_range_map::vac::Cycle;
use glide_range_map::window::App;
use glide_range_map::window::files::{Dialogs, Role};
use glide_range_map::window::sources::source;
use glide_range_map::window::words::french;
use lopdf::Document;
use serde_json::json;

/// Answers in the place of the user, and remembers under which name a file was to be saved.
#[derive(Default)]
struct Answers {
    open: Mutex<Vec<PathBuf>>,
    save: Mutex<Option<PathBuf>>,
    name: Mutex<String>,
    /// A mistake in the program.
    crash: AtomicBool,
    /// What the sites have, by address.
    sites: Mutex<HashMap<String, Vec<u8>>>,
    /// A site that does not answer yet.
    is_slow: AtomicBool,
}

impl Internet for Answers {
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), Failure> {
        while self.is_slow.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let content = self.sites.lock().unwrap().get(address).cloned().ok_or(Failure::NotFound)?;
        let length = content.len() as u64;
        Ok((Box::new(Cursor::new(content)), Some(length)))
    }
}

impl Dialogs for Answers {
    fn open(&self, _: Role) -> Vec<PathBuf> {
        std::mem::take(&mut self.open.lock().unwrap())
    }

    fn save(&self, name: &str) -> Option<PathBuf> {
        assert!(!self.crash.load(Ordering::Relaxed), "on purpose");
        name.clone_into(&mut self.name.lock().unwrap());
        self.save.lock().unwrap().take()
    }
}

/// Fails once in this way.
struct Failing(Mutex<Option<Failure>>);

impl Internet for Failing {
    fn open(&self, _: &str) -> Result<(Box<dyn Read>, Option<u64>), Failure> {
        Err(self.0.lock().unwrap().take().unwrap())
    }
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|error| error.to_string())
    }
}

struct Window {
    harness: Harness<'static, App>,
    answers: Arc<Answers>,
    folder: tempfile::TempDir,
}

fn made_up(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/library/files").join(name)
}

fn centred() -> Form {
    Form {
        language: Language::English,
        chart: "blank.pdf".to_owned(),
        site_files: vec!["made-up.cup".to_owned()],
        paper: Paper::A3,
        map: MapForm {
            centre_site: "Montagne Noire (43.4064, 1.9892)".to_owned(),
            overlap: true,
            ..MapForm::default()
        },
        ..Form::default()
    }
}

impl Window {
    /// The settings of a simple map, or the first step of a booklet, with these settings from last time.
    fn new(form: &Form) -> Self {
        let mut window = Self::started(form);
        window.click(match (form.booklet.is_on, form.language) {
            (true, Language::French) => "Livret de vol",
            (true, Language::English) => "Flight booklet",
            (false, Language::French) => "Carte simple",
            (false, Language::English) => "Simple map",
        });
        window
    }

    /// Opened with the made-up files kept, and these settings from last time.
    fn started(form: &Form) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let library = Library::new(folder.path().join("data"));
        std::fs::create_dir_all(folder.path().join("data/files")).unwrap();
        for file in std::fs::read_dir(made_up("")).unwrap() {
            let file = file.unwrap();
            std::fs::copy(file.path(), folder.path().join("data/files").join(file.file_name())).unwrap();
        }
        library.write_last(form).unwrap();
        let answers = Arc::new(Answers::default());
        let app = App::new(library, Arc::<Answers>::clone(&answers), Arc::<Answers>::clone(&answers));
        // Any graphics card of the last fifteen years can show pictures of this size.
        let card = egui::RawInput { max_texture_side: Some(4096), ..egui::RawInput::default() };
        let harness = Harness::builder()
            // Tall, so that every setting can be clicked on without scrolling to it.
            .with_size([1400.0, 1700.0])
            .with_context_setup(|ctx| ctx.run_ui(card, |_| ()).textures_delta.clear())
            .build_ui_state(|ui, app: &mut App| app.show(ui), app);
        let mut window = Self { harness, answers, folder };
        window.harness.run_steps(3);
        window
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// Threads work in real time, whatever the time in the window.
    fn wait(&mut self, what: &str, is_done: impl Fn(&Harness<'static, App>) -> bool) {
        let start = Instant::now();
        self.harness.step();
        while !is_done(&self.harness) {
            assert!(start.elapsed() < Duration::from_mins(1), "still waiting: {what}\n{:?}", self.harness.root());
            std::thread::sleep(Duration::from_millis(5));
            self.harness.step();
        }
        self.harness.run_steps(2);
    }

    fn wait_for_map(&mut self) {
        self.wait("the map", |harness| harness.state().is_settled());
    }

    fn wait_for_text(&mut self, text: &str) {
        self.wait(text, |harness| harness.query_all_by_label_contains(text).next().is_some());
    }

    /// The one being placed.
    fn wait_for_chart(&mut self) {
        self.wait_for_text("Place the chart");
        self.wait("the chart", |harness| harness.query_by_role_and_label(Widget::Image, "Map").is_some());
    }

    fn click(&mut self, name: &str) {
        self.harness.get_by_label(name).click();
        self.harness.run_steps(3);
    }

    /// Click on the name of a section.
    fn open(&mut self, section: &str) {
        self.harness.get_by_role_and_label(Widget::Button, section).click();
        self.harness.run_steps(3);
    }

    fn open_menu(&mut self) {
        self.click("Language, units and saved settings");
    }

    fn click_at(&mut self, place: Pos2) {
        self.harness.hover_at(place);
        self.harness.step();
        for pressed in [true, false] {
            let (button, modifiers) = (PointerButton::Primary, Modifiers::default());
            self.harness.event(Event::PointerButton { pos: place, button, pressed, modifiers });
            self.harness.step();
        }
        self.harness.run_steps(2);
    }

    /// Replace what a field holds.
    fn fill(&mut self, name: &str, text: &str) {
        self.harness.get_by_role_and_label(Widget::TextInput, name).focus();
        self.harness.step();
        self.harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        self.harness.key_press(Key::Delete);
        self.harness.step();
        if !text.is_empty() {
            self.harness.event(Event::Text(text.to_owned()));
        }
        self.harness.run_steps(2);
    }

    /// Open a list, and choose from it by typing.
    fn choose(&mut self, list: &str, text: &str) {
        self.harness.get_by_role_and_label(Widget::ComboBox, list).click();
        self.harness.run_steps(3);
        self.fill("Type to search", text);
        self.harness.key_press(Key::Enter);
        self.harness.run_steps(3);
    }

    fn drop_files(&mut self, paths: &[PathBuf]) {
        let files = paths.iter().map(|path| Arc::new(Dropped(path.clone())) as egui::DroppedFileHandle);
        self.harness.input_mut().dropped_files = files.collect();
        self.harness.step();
        self.harness.input_mut().dropped_files.clear();
    }

    fn has(&self, text: &str) -> bool {
        self.harness.query_all_by_label_contains(text).next().is_some()
    }

    /// What is written under the name of a section.
    fn summary(&self, section: &str) -> String {
        let section = self.harness.get_by_role_and_label(Widget::Button, section);
        section.accesskit_node().description().unwrap_or_default()
    }

    fn form(&self) -> &Form {
        self.harness.state().form()
    }

    fn view(&self) -> egui::Rect {
        self.harness.get_by_role_and_label(Widget::Image, "Map").rect()
    }
}

// The map

#[test]
fn an_empty_window_says_what_to_add() {
    let mut window = Window::new(&Form { language: Language::English, ..Form::default() });
    window.wait_for_map();
    assert!(window.has("Add a chart and a site list to see the map."));
    assert!(!window.harness.state().is_ready());
    window.drop_files(&[made_up("made-up.cup")]);
    window.wait_for_text("Only the chart is missing");
    assert_eq!(window.summary("Files"), "The chart is missing");
    let mut window = Window::new(&Form { site_files: Vec::new(), ..centred() });
    window.wait_for_text("Only the site list is missing");
}

#[test]
fn the_last_settings_are_drawn_again_at_the_next_start() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    assert!(window.harness.state().is_ready(), "{:?}", window.harness.root());
    window.open("Circles");
    window.fill("Margin above the field (m)", "350");
    window.wait_for_map();
    let kept = Library::new(window.path("data")).read_last().unwrap();
    assert_eq!((kept.map.margin_m, &kept), (Some(350.0), window.form()));
}

#[test]
fn a_click_on_the_map_centres_it_there() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    let view = window.view();
    window.click_at(view.min + view.size() * egui::vec2(0.75, 0.25));
    let [lon, lat] = window.form().map.centre_point.unwrap();
    assert_eq!(window.form().map.centre_site, "");
    // An A3 sheet is 105 km wide at 1:250 000: the click is a quarter of it to the east, and north of the middle.
    assert!((lon - 1.989 - 26.25 / 80.9).abs() < 0.02 && (lat - 43.56).abs() < 0.06, "{lon} {lat}");
    window.wait_for_map();
    assert!(window.harness.state().is_ready());

    window.choose("Centre on a site", "vallee");
    assert_eq!(
        (window.form().map.centre_site.as_str(), window.form().map.centre_point),
        ("Vallée Est (43.3050, 2.2967)", None)
    );
}

#[test]
fn a_click_on_the_map_can_be_taken_back() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    let view = window.view();
    window.click_at(view.min + view.size() * egui::vec2(0.75, 0.25));
    assert!(window.form().map.centre_point.is_some() && window.has("The middle of the map is now where you clicked."));
    window.click("Undo");
    assert_eq!(window.form().map, centred().map);
    assert!(!window.has("where you clicked"));

    // The same for a map of a booklet, which moves by kilometres.
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    let view = window.view();
    window.click_at(view.min + view.size() * egui::vec2(0.75, 0.4));
    assert_ne!(window.form().booklet.maps[0].east_km, Some(0.0));
    window.click("Undo");
    assert_eq!(window.form().booklet.maps, in_a_booklet().booklet.maps);
}

#[test]
fn someone_new_is_asked_for_their_airfield() {
    let new = Form { map: MapForm::default(), ..Form::default() };
    assert_eq!((new.paper, new.map.overlap), (Paper::A4, false));
    let files = centred();
    let mut window =
        Window::new(&Form { language: files.language, chart: files.chart, site_files: files.site_files, ..new });
    window.wait_for_map();
    // There is a map at once, which says for which airfield it is.
    assert!(window.harness.state().is_ready() && window.has("For now, it shows Montagne Noire."));
    let question = "Which airfield is the map for?";
    // The chart does not show this one, more than 600 km away.
    window.choose(question, "loin");
    assert!(window.has("No such site on this chart") && window.form().map.centre_site.is_empty());
    window.fill("Type to search", "nord");
    window.harness.key_press(Key::Enter);
    window.harness.run_steps(3);
    assert!(window.form().map.centre_site.starts_with("Nord "));
    window.wait_for_map();
    assert!(!window.has(question));
}

#[test]
fn the_files_say_how_old_they_are() {
    let mut window =
        Window::new(&Form { terrain: "made-up.xcm".to_owned(), airspace: "made-up.txt".to_owned(), ..centred() });
    window.wait_for_map();
    window.open("Files");
    let today = jiff::ZonedDateTime::now().date().strftime("%d/%m/%Y").to_string();
    assert!(window.has(&format!("Added on {today}")) && !window.has("airspace may have changed"));
    let old = std::time::SystemTime::now() - Duration::from_hours(24 * 40);
    let file = std::fs::File::options().write(true).open(window.path("data/files/made-up.txt")).unwrap();
    file.set_modified(old).unwrap();
    window.harness.run_steps(3);
    assert!(window.has("airspace may have changed, download it again"));
    // A file from long ago counts from when it is added.
    let source = window.path("old.txt");
    std::fs::copy(made_up("made-up.txt"), &source).unwrap();
    std::fs::File::options().write(true).open(&source).unwrap().set_modified(old).unwrap();
    window.drop_files(&[source]);
    window.wait_for_text("old.txt");
    window.harness.run_steps(3);
    assert!(!window.has("airspace may have changed"));
}

#[test]
fn a_wrong_setting_hides_the_map_until_it_is_corrected() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    window.open("Circles");
    window.fill("Glide ratio 1", "");
    window.fill("Glide ratio 2", "abc");
    window.wait_for_map();
    assert!(!window.harness.state().is_ready());
    assert!(window.harness.query_by_role_and_label(Widget::Image, "Map").is_none());
    window.fill("Glide ratio 1", "12,5");
    window.wait_for_map();
    assert_eq!(window.form().map.glide_ratios, [Some(12.5), None, None]);
    assert!(window.harness.state().is_ready());
}

#[test]
fn the_middle_lines_can_be_for_another_glide_ratio() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    window.open("Circles");
    let title = "Glide ratio of the middle lines";
    assert!(!window.has(title));
    window.click("Separate");
    assert!(window.has(title));
    assert_eq!(window.form().map.line_ratio(), Some(10.0));
    window.click("20");
    window.wait_for_map();
    assert!(window.harness.state().is_ready());
    assert_eq!(window.form().map.line_ratio(), Some(20.0));
    // Without the lines, it still decides where the circles stop.
    window.click("Middle lines");
    assert!(!window.form().map.middle_lines && !window.has(title) && window.has("Glide ratio where the circles stop"));
    window.wait_for_map();
    assert!(window.harness.state().is_ready());
    window.click("Middle lines");
    // The choice follows its field.
    window.fill("Glide ratio 2", "25");
    assert_eq!(window.form().map.line_ratio(), Some(25.0));
    // One glide ratio leaves no choice.
    window.fill("Glide ratio 2", "");
    assert!(!window.has(title));
    assert_eq!(window.form().map.line_ratio(), Some(10.0));
}

#[test]
fn the_wheel_enlarges_the_map_around_the_pointer() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    let before = window.view();
    let place = before.min + before.size() * egui::vec2(0.75, 0.75);
    window.harness.hover_at(place);
    window.harness.step();
    window.harness.event(Event::Zoom(2.0));
    window.harness.run_steps(4);
    let after = window.view();
    assert!((after.width() / before.width() - 2.0).abs() < 0.01, "{before} {after}");
    let still = after.min + after.size() * egui::vec2(0.75, 0.75);
    assert!((still.x - place.x).abs() < 2.0, "{place} {still}");

    window.click("Fit");
    assert!((window.view().width() - before.width()).abs() < 0.5);
    window.click("Zoom in");
    let middle = window.view().center();
    assert!((window.view().width() / before.width() - 1.5).abs() < 0.01);
    assert!((middle.x - before.center().x).abs() < 2.0, "{middle} {before}");
    window.click("Zoom out");
    assert!((window.view().width() - before.width()).abs() < 0.5);
    // All of it is already shown.
    window.click("Zoom out");
    assert!((window.view().width() - before.width()).abs() < 0.5);
}

#[test]
fn the_pdf_is_saved_where_the_user_says() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    // The user changes their mind.
    window.click("Save the PDF…");
    let target = window.path("map.pdf");
    *window.answers.save.lock().unwrap() = Some(target.clone());
    window.click("Save the PDF…");
    window.wait_for_text("Saved: ");
    assert_eq!(*window.answers.name.lock().unwrap(), "carte_Montagne-Noire_A3_250000.pdf");
    assert!(std::fs::read(target).unwrap().starts_with(b"%PDF"));
    window.click("Close");
    assert!(!window.has("Saved: "));

    *window.answers.save.lock().unwrap() = Some(window.path("no such folder/map.pdf"));
    window.click("Save the PDF…");
    window.wait_for_text("map.pdf: this file or its folder does not exist");
}

// The booklet

/// The settings of a booklet with one map, without what is downloaded.
fn in_a_booklet() -> Form {
    let form = centred();
    let maps = vec![BookletMap::new(form.map.clone())];
    Form { booklet: BookletForm { is_on: true, maps, vac: Vac::None, ..BookletForm::default() }, ..form }
}

/// Where the SIA has a file today.
fn at_the_sia(path: &str) -> String {
    let from = Cycle::on(jiff::ZonedDateTime::now().date()).from.strftime("%d_%b_%Y").to_string().to_uppercase();
    format!("https://www.sia.aviation-civile.gouv.fr/media/dvd/eAIP_{from}/Atlas-VAC/{path}")
}

/// The step of the assistant after the maps.
const EXTRAS: &str = "VAC charts and checklists";

impl Window {
    /// The file and the name of each checklist.
    fn checklists(&self) -> Vec<(&str, &str)> {
        let lists = &self.form().booklet.checklists;
        lists.iter().map(|list| (list.file.as_str(), list.name.as_str())).collect()
    }

    fn save_as(&mut self, name: &str) -> PathBuf {
        let target = self.path(name);
        *self.answers.save.lock().unwrap() = Some(target.clone());
        self.click("Save the PDF…");
        self.wait_for_text(name);
        target
    }

    fn scales(&self) -> Vec<f64> {
        self.form().booklet.maps.iter().map(|of| of.map.scale).collect()
    }
}

#[test]
fn the_start_leads_to_a_map_or_a_booklet() {
    let mut window = Window::started(&centred());
    assert!(window.has("Simple map") && window.has("Flight booklet") && !window.has("Your last booklet"));
    window.click("Simple map");
    window.wait_for_map();
    // A simple map has nothing of a booklet.
    assert!(!window.has("Two facing pages") && !window.has("VAC") && !window.has("Next"));
    window.click("A4");
    window.wait_for_map();
    window.click("Back to the start");
    window.click("Flight booklet");
    window.wait_for_map();
    // The first map begins as the simple one is.
    assert!(window.has("As in the booklet.") && window.has("Map 1") && !window.has("Map 2"));
    assert_eq!(window.form().booklet.maps, [BookletMap::new(window.form().map.clone())]);
    window.click("1:125\u{a0}000");
    window.wait_for_map();
    assert_eq!((window.scales(), window.form().map.scale), (vec![125_000.0], 250_000.0));

    // What was drawn is still there.
    window.click("Back to the start");
    window.click("Simple map");
    assert!(window.harness.state().is_ready() && window.view().width() > window.view().height());
    assert_eq!(window.summary("Centre and page"), "1:250\u{a0}000, A4 landscape, Montagne Noire");
    window.click("Back to the start");
    assert!(window.has("Your last booklet: Montagne Noire, maps: 1"));
    let kept = Library::new(window.path("data")).read_last().unwrap();
    assert_eq!(kept.booklet.maps, window.form().booklet.maps);
}

#[test]
fn someone_new_starts_a_booklet_with_the_files() {
    let mut window = Window::started(&Form { language: Language::English, ..Form::default() });
    window.click("Flight booklet");
    window.wait_for_map();
    assert!(window.has("For the whole booklet.") && window.has("Add site files (CUP or CUPX)…"));
    assert_eq!(window.summary("Files and pages"), "Files needed");
    window.click("Next");
    assert!(window.has("Centre on a site") && window.has("Add a chart and a site list to see the map."));
    window.click("Back");
    assert!(window.has("For the whole booklet.") && !window.has("Back to the last"));
}

#[test]
fn each_map_begins_as_the_one_before_and_then_has_its_own_settings() {
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    window.open("Circles");
    window.fill("Margin above the field (m)", "350");
    window.click("Add another map");
    window.click("1:500\u{a0}000");
    window.click("Two facing pages");
    window.open("Sites on the map");
    window.wait_for_map();
    window.click("Select none");
    window.click("Nord");
    window.click("Add a map");
    let maps = &window.form().booklet.maps;
    assert_eq!((maps.len(), &maps[1]), (3, &maps[2]));
    assert_eq!(maps.iter().map(|of| of.map.margin_m).collect::<Vec<_>>(), [Some(350.0); 3]);
    assert!(maps[0].map.all_sites && !maps[1].map.all_sites && maps[1].facing && !maps[0].facing);
    window.click("1:125\u{a0}000");
    assert_eq!(window.scales(), [250_000.0, 500_000.0, 125_000.0]);

    // Back to the first one, which has not changed.
    window.open("Map 1");
    window.wait_for_map();
    assert_eq!(window.summary("Sites on the map"), "7 of 7 drawn");
    assert!(window.harness.state().is_ready());
    window.open("Map 2");
    window.wait_for_map();
    assert_eq!(window.summary("Sites on the map").split(' ').next(), Some("1"));
    // Everything that was drawn is still there.
    window.open("Map 1");
    assert!(window.harness.state().is_ready());

    window.open("Review");
    window.wait_for_map();
    // 1 | 2 3 | 4 5 | 6: the maps, of which two are over two pages, then the explanations.
    assert!(window.has("Page 1 of 6"), "{:?}", window.harness.root());
    window.click("Map 3 · 1:125\u{a0}000, Montagne Noire");
    window.wait("the page", |harness| harness.query_by_role_and_label(Widget::Image, "Map").is_some());
    assert!(window.has("Pages 4 and 5 of 6"), "{:?}", window.harness.root());

    // A change of one map from here, and back.
    window.click("Change Map 2");
    window.click("One page");
    window.open("Review");
    window.wait_for_map();
    // 1 | 2 3 | 4 5: the explanations are before the map that needs a left page.
    assert_eq!(Document::load(window.save_as("booklet.pdf")).unwrap().get_pages().len(), 5);
    assert_eq!(*window.answers.name.lock().unwrap(), "livret_Montagne-Noire_A5.pdf");
}

#[test]
fn maps_are_moved_and_removed_and_brought_back() {
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    assert!(!window.has("Remove this map"));
    window.click("Add another map");
    window.click("1:500\u{a0}000");
    window.click("Move this map before the previous one");
    assert_eq!(window.scales(), [500_000.0, 250_000.0]);
    window.wait_for_map();
    window.click("Remove this map");
    assert!(window.has("Map 1 was removed.") && window.scales() == [250_000.0]);
    window.click("Undo");
    assert!(!window.has("was removed") && window.scales() == [500_000.0, 250_000.0]);
    window.wait_for_map();

    window.click("Back to the start");
    window.click("Start a new booklet");
    assert_eq!(window.scales(), [250_000.0]);
    window.click("Undo");
    assert_eq!(window.scales(), [500_000.0, 250_000.0]);
    // It cannot be taken back after going on.
    window.open("Map 2");
    window.click("Remove this map");
    window.open("Review");
    assert!(!window.has("Undo") && !window.has("was removed"));
}

#[test]
fn a_mistake_in_a_map_is_shown_on_its_step_and_stops_only_the_booklet() {
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    window.click("Add another map");
    window.fill("Kilometres to the north", "");
    assert_eq!(window.summary("Map 2"), "To be corrected");
    window.wait_for_map();
    assert!(window.has("how far the map moves is missing") && !window.harness.state().is_ready());
    window.open("Map 1");
    window.wait_for_map();
    assert!(window.harness.state().is_ready());
    window.open("Review");
    window.wait_for_map();
    assert!(window.has("map 2: how far the map moves is missing") && !window.harness.state().is_ready());
    window.click("Change Map 2");
    window.fill("Kilometres to the north", "5");
    window.wait_for_map();
    window.open("Review");
    window.wait_for_map();
    assert!(window.harness.state().is_ready() && window.has("Page 1 of 3"), "{:?}", window.harness.root());
}

#[test]
fn the_pages_of_the_booklet_have_a_size_and_an_edge() {
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    let before = window.view();
    window.open("Files and pages");
    window.click("A6 pages");
    window.wait_for_map();
    // Smaller, with nearly the same shape.
    assert!((window.view().aspect_ratio() - before.aspect_ratio()).abs() < 0.01);
    assert_eq!(window.summary("Files and pages"), "A6 pages");
    window.open("Review");
    window.wait_for_map();
    assert!(window.has("booklet on A5 paper"));
    window.save_as("small.pdf");
    assert_eq!(*window.answers.name.lock().unwrap(), "livret_Montagne-Noire_A6.pdf");

    window.open("Files and pages");
    window.click("For a print shop");
    window.open("Review");
    window.wait_for_map();
    assert!(window.has("pages of 115 × 158 mm") && window.has("Page 1 of 4"), "{:?}", window.harness.root());
    // Shown as it is after the cut.
    assert!((window.view().aspect_ratio() - before.aspect_ratio()).abs() < 0.01);
    window.click("Next pages");
    assert!(window.has("Explanations and contents, Blank page"));
    window.save_as("shop.pdf");
    assert_eq!(*window.answers.name.lock().unwrap(), "livret_Montagne-Noire_A6_115x158mm.pdf");
}

#[test]
fn the_pages_of_the_booklet_are_turned() {
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    assert!(window.view().width() < window.view().height());
    window.click("Two facing pages");
    window.wait_for_map();
    // Only the map, on two pages side by side.
    assert!(!window.has("Next pages") && window.view().width() > window.view().height());
    window.open("Review");
    window.wait_for_map();
    assert!(window.has("Page 1 of 3") && window.has("Explanations and contents"));
    window.click("Next pages");
    window.wait("the map", |harness| harness.query_by_role_and_label(Widget::Image, "Map").is_some());
    assert!(window.has("Pages 2 and 3 of 3") && window.view().width() > window.view().height());
    // Already drawn.
    window.harness.key_press(Key::PageUp);
    window.harness.run_steps(3);
    assert!(window.has("Page 1 of 3") && window.harness.query_by_label("Pages of the booklet").is_some());
    // Here, a click on the map changes nothing.
    window.harness.key_press(Key::PageDown);
    window.harness.run_steps(3);
    let (before, view) = (window.form().clone(), window.view());
    window.click_at(view.min + view.size() * egui::vec2(0.75, 0.25));
    assert_eq!(window.form(), &before);

    window.open("Map 1");
    window.click("Portrait");
    window.wait_for_map();
    assert!(window.view().width() < window.view().height());
    // The top of the portrait map is the left page: a click there goes north, and the map keeps its site.
    let view = window.view();
    window.click_at(view.min + view.size() * egui::vec2(0.5, 0.25));
    let of = &window.form().booklet.maps[0];
    assert!(of.north_km.unwrap() > 10.0 && of.east_km.unwrap().abs() < 8.0, "{of:?}");
    assert_eq!(of.site(), "Montagne Noire");
    window.choose("Centre on a site", "vallee");
    let of = &window.form().booklet.maps[0];
    assert_eq!((of.site(), of.north_km, of.east_km), ("Vallée Est", Some(0.0), Some(0.0)));
}

#[test]
fn checklists_are_added_moved_and_removed() {
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    window.open(EXTRAS);
    assert_eq!(window.summary(EXTRAS), "Nothing added");
    let paths = ["CRIS.pdf", "TVBCR.pdf", "notes.pdf"].map(|name| window.path(name));
    std::fs::write(&paths[0], pdf((420, 595), &["one"])).unwrap();
    std::fs::write(&paths[1], pdf((420, 595), &["two", "three"])).unwrap();
    std::fs::write(&paths[2], "not a PDF file").unwrap();
    window.answers.open.lock().unwrap().push(paths[0].clone());
    window.click("Add checklists (PDF)…");
    window.wait_for_text("Remove CRIS.pdf");
    window.drop_files(&paths[1..2]);
    window.wait_for_text("Remove TVBCR.pdf");
    window.wait_for_map();
    assert!(window.has(" of 5"), "{:?}", window.harness.root());
    window.drop_files(&paths[2..]);
    window.wait_for_text("notes.pdf");
    assert_eq!(window.checklists(), [("CRIS.pdf", ""), ("TVBCR.pdf", "")]);
    window.fill("Name of TVBCR.pdf in the contents", "Before landing");

    window.click("Move TVBCR.pdf up");
    window.open("Review");
    window.wait_for_map();
    window.click("A · Before landing");
    assert!(window.has("B · CRIS") && window.has("A Before landing"), "{:?}", window.harness.root());
    window.click("Change the VAC charts and checklists");
    window.click("Remove TVBCR.pdf");
    window.wait_for_map();
    assert_eq!(window.checklists(), [("CRIS.pdf", "")]);

    std::fs::remove_dir_all(window.path("data/checklists")).unwrap();
    window.open("Map 1");
    window.click("1:500\u{a0}000");
    window.open("Review");
    window.wait_for_map();
    assert!(window.has("CRIS.pdf") && !window.harness.state().is_ready());
}

#[test]
fn the_charts_of_the_airfields_are_downloaded_once() {
    let mut form = in_a_booklet();
    form.booklet.vac = Vac::Landing;
    let mut window = Window::new(&form);
    window.wait_for_map();
    // The maps do not wait for the internet.
    assert!(window.harness.state().is_ready());
    window.open(EXTRAS);
    window.wait_for_map();
    // No booklet is made without its charts.
    assert!(window.has("does not have the file") && !window.harness.state().is_ready());

    let list = br#"("LFMG")"#.to_vec();
    let chart = pdf((420, 595), &["ATTERRISSAGE A VUE"]);
    let files = [("Javascript/AeroArraysVac.js", list), ("PDF_AIPparSSection/VAC/AD/AD-2.LFMG.pdf", chart)];
    *window.answers.sites.lock().unwrap() =
        files.into_iter().map(|(path, content)| (at_the_sia(path), content)).collect();
    let old = window.path("data/vac/eAIP_01_JAN_2020");
    std::fs::create_dir_all(&old).unwrap();
    window.click("Try again");
    window.wait_for_map();
    // Open where the charts begin.
    assert!(window.harness.state().is_ready() && window.has("1 LFMG"), "{:?}", window.harness.root());
    assert!(!old.exists());

    // The internet is not needed any more.
    window.answers.sites.lock().unwrap().clear();
    window.open("Map 1");
    window.click("1:125\u{a0}000");
    window.open("Review");
    window.wait_for_map();
    assert!(window.harness.state().is_ready() && window.has("Page 1 of 3"));
}

#[test]
fn the_cards_of_microlight_fields_are_kept_for_a_day() {
    let mut window = Window::new(&in_a_booklet());
    let fields = window.path("fields.cup");
    std::fs::write(&fields, "\"Bessou\",LF1199,FR,4326.000N,00202.000E,300m,2,,,,\n").unwrap();
    window.drop_files(&[fields]);
    window.wait_for_map();
    window.open(EXTRAS);
    window.click("Front");
    window.wait_for_map();
    window.click("Sites without circles: 1, other remarks: 1");
    assert!(window.has("BASULM has no card of it"));

    let card = ("https://basulm.ffplum.fr/PDF/LF1199.pdf".to_owned(), pdf((842, 595), &["front"]));
    *window.answers.sites.lock().unwrap() = [card].into_iter().collect();
    let old = window.path("data/vac/basulm_2020-01-01");
    let of_the_sia = window.path("data/vac/eAIP_01_JAN_2020");
    for folder in [&old, &of_the_sia] {
        std::fs::create_dir_all(folder).unwrap();
    }
    window.click("Both sides");
    window.wait_for_map();
    assert!(window.harness.state().is_ready() && window.has("1 LF1199"), "{:?}", window.harness.root());
    assert!(!old.exists() && of_the_sia.exists());
    assert_eq!(window.form().booklet.microlight_cards, MicrolightCards::BothSides);

    // The internet is not needed any more that day.
    window.answers.sites.lock().unwrap().clear();
    window.click("Front");
    window.wait_for_map();
    assert!(window.harness.state().is_ready() && window.has("1 LF1199"));
}

// The glide ratio ruler

#[test]
fn a_ruler_is_made_without_any_file() {
    let mut window = Window::started(&Form { language: Language::English, ..Form::default() });
    window.click("Glide ratio ruler");
    window.wait_for_map();
    let has_picture =
        |window: &Window| window.harness.query_by_role_and_label(Widget::Image, "Glide ratio ruler").is_some();
    assert!(window.harness.state().is_ready() && has_picture(&window));
    window.click("1:125\u{a0}000");
    window.click("1:500\u{a0}000");
    window.click("Paper");
    window.fill("Glide ratio 2", "12,5");
    window.click("Add a glide ratio");
    window.fill("Glide ratio 4", "30");
    window.click("Remove glide ratio 1");
    window.wait_for_map();
    let ruler = window.form().ruler.clone();
    assert_eq!((ruler.sheet, ruler.scales), (Sheet::Paper, vec![125_000.0, 250_000.0]));
    assert_eq!(ruler.glide_ratios, [Some(12.5), Some(20.0), Some(30.0)]);
    assert_eq!(Library::new(window.path("data")).read_last().unwrap(), *window.form());
    window.save_as("ruler.pdf");
    assert_eq!(*window.answers.name.lock().unwrap(), "regle_de_finesse_A4.pdf");
    assert_eq!(Document::load(window.path("ruler.pdf")).unwrap().get_pages().len(), 1);

    window.fill("Glide ratio 1", "3");
    window.wait_for_map();
    assert!(window.has("must be between 5 and 100") && !window.harness.state().is_ready() && !has_picture(&window));
    window.fill("Glide ratio 1", "15");
    window.wait_for_map();
    assert!(window.harness.state().is_ready() && has_picture(&window));

    // Opened again, its settings lead back to it. A map does not change them.
    let settings = window.path("ruler.json");
    std::fs::write(&settings, window.form().save().to_string()).unwrap();
    window.click("Back to the start");
    window.click("Simple map");
    window.wait_for_map();
    assert!(!window.form().ruler.is_on && window.form().ruler.scales.len() == 2);
    window.drop_files(&[settings]);
    window.wait_for_text("Scales of your maps");
}

// The files

#[test]
fn files_are_added_with_their_buttons() {
    let mut window = Window::new(&Form { site_files: Vec::new(), map: MapForm::default(), ..centred() });
    for (button, file) in [
        ("Add site files (CUP or CUPX)…", "made-up.cup"),
        ("Add the terrain (XCSoar map, XCM)…", "made-up.xcm"),
        ("Add the airspace (OpenAir, TXT)…", "made-up.txt"),
    ] {
        window.answers.open.lock().unwrap().push(window.path("data/files").join(file));
        window.click(button);
        window.wait_for_text(file);
    }
    let form = window.form();
    assert_eq!(form.site_files, ["made-up.cup"]);
    assert_eq!((form.terrain.as_str(), form.airspace.as_str()), ("made-up.xcm", "made-up.txt"));

    window.open("Centre and page");
    window.choose("Centre on a site", "montagne");
    window.wait_for_map();
    assert!(window.harness.state().is_ready(), "{:?}", window.harness.root());

    window.open("Files");
    window.click("Remove made-up.txt");
    window.click("Remove made-up.xcm");
    window.click("Remove made-up.cup");
    let form = window.form();
    assert!(form.site_files.is_empty() && form.terrain.is_empty() && form.airspace.is_empty());
}

#[test]
fn each_kind_of_file_says_where_to_download_it() {
    for language in [Language::English, Language::French] {
        let mut window = Window::new(&Form { language, ..Form::default() });
        window.wait_for_map();
        let say = |text: &'static str| if language == Language::French { french(text).unwrap() } else { text };
        for role in [Role::Chart, Role::Sites, Role::Terrain, Role::Airspace] {
            let source = source(role).unwrap();
            window.click(say(source.question));
            assert!(window.has(say(source.tip)), "{role:?}");
            for (name, address) in source.pages {
                window.harness.get_by_role_and_label(Widget::Link, say(name)).click();
                // The click is seen in one of the next frames.
                let opened =
                    (0..3).any(|_| {
                        window.harness.step();
                        window.harness.output().platform_output.commands.iter().any(
                            |command| matches!(command, egui::OutputCommand::OpenUrl(open) if open.url == **address),
                        )
                    });
                assert!(opened, "{address}");
            }
            window.click(say(source.question));
            assert!(!window.has(say(source.tip)), "{role:?}");
        }
    }
    assert!(source(Role::Settings).is_none());
}

/// An index with the made-up files for a small country, and what its addresses hold.
fn published(window: &Window) {
    let index = "\
        name=XX_HighRes.xcm\nuri=http://download.xcsoar.org/map/made-up.xcm\narea=xx\n\
        description=Map of the made-up country\nbbox=1,43,3,44\n\n\
        name=XX-WPT-National-XCSoar.cup\nuri=https://download.xcsoar.org/made-up.cup\narea=xx\n\n\
        name=XX-ASP-National-OpenAIP.txt\nuri=https://storage.openaip.net/made-up.txt\nbbox=1,43,3,44\n";
    let mut sites = window.answers.sites.lock().unwrap();
    sites.insert("https://download.xcsoar.org/repository".to_owned(), index.into());
    for (address, file) in [
        ("https://download.xcsoar.org/map/made-up.xcm", "made-up.xcm"),
        ("https://download.xcsoar.org/made-up.cup", "made-up.cup"),
        ("https://storage.openaip.net/made-up.txt", "made-up.txt"),
    ] {
        sites.insert(address.to_owned(), std::fs::read(made_up(file)).unwrap());
    }
}

#[test]
fn the_files_of_an_area_are_downloaded() {
    let mut window = Window::new(&Form { site_files: Vec::new(), map: MapForm::default(), ..centred() });
    published(&window);
    window.click("Download the files of an area…");
    window.wait_for_text("Files of an area");
    window.choose("Files of an area", "made");
    window.wait_for_text("Files added: Made-up country");
    let form = window.form();
    assert_eq!(form.site_files, ["made-up.cup"]);
    assert_eq!((form.terrain.as_str(), form.airspace.as_str()), ("made-up.xcm", "airspace-XX-openAIP.txt"));
    window.open("Centre and page");
    window.choose("Centre on a site", "montagne");
    window.wait_for_map();
    assert!(window.harness.state().is_ready(), "{:?}", window.harness.root());
}

#[test]
fn a_download_that_fails_or_is_cancelled_changes_nothing() {
    let mut window = Window::new(&centred());
    window.open("Files");
    window.click("Download the files of an area…");
    window.wait_for_text("download.xcsoar.org does not have the file repository");

    published(&window);
    window.answers.sites.lock().unwrap().remove("https://download.xcsoar.org/map/made-up.xcm");
    window.click("Download the files of an area…");
    window.wait_for_text("Files of an area");
    window.choose("Files of an area", "made");
    window.wait_for_text("does not have the file made-up.xcm");
    assert_eq!((window.form().terrain.as_str(), window.form().airspace.as_str()), ("", ""));

    published(&window);
    window.answers.is_slow.store(true, Ordering::Relaxed);
    window.choose("Files of an area", "made");
    window.wait_for_text("Downloading file 1 of 3");
    window.click("Cancel the download");
    window.answers.is_slow.store(false, Ordering::Relaxed);
    window.wait_for_map();
    std::thread::sleep(Duration::from_millis(200));
    window.harness.run_steps(3);
    assert!(!window.has("Files added") && !window.has("Downloading"));
    assert_eq!(window.form().airspace, "");
}

#[test]
fn a_dropped_file_goes_where_it_belongs_or_changes_nothing() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    let before = window.form().clone();
    for (name, content, said) in [
        ("notes.docx", "", "notes.docx: this kind of file is not used here"),
        ("empty.cup", "name,code,country,lat,lon,elev,style\n", "empty.cup: no landing site found"),
        ("bad.xcm", "not a map", "bad.xcm"),
        ("bad.txt", "AC C\n", "bad.txt"),
        ("bad.pdf", "not a chart", "bad.pdf"),
        ("bad.json", "[", "this is not a settings file"),
    ] {
        let path = window.path(name);
        std::fs::write(&path, content).unwrap();
        window.drop_files(&[path]);
        window.wait_for_text(said);
        assert_eq!(window.form(), &before, "{name}");
        assert!(!window.path("data/files").join(name).exists(), "{name}");
    }
    window.drop_files(&[made_up("made-up.xcm")]);
    window.open("Files");
    window.wait_for_text("made-up.xcm");
}

#[test]
fn a_file_replaced_by_another_of_the_same_name_is_read_again() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    window.open("Sites on the map");
    assert!(window.has("Plateau"));
    let path = window.path("made-up.cup");
    let sites = std::fs::read_to_string(made_up("made-up.cup")).unwrap();
    std::fs::write(&path, sites.replace("Plateau", "Renamed")).unwrap();
    window.drop_files(&[path]);
    window.wait_for_text("Renamed");
    assert_eq!(window.form().site_files.len(), 1);
}

#[test]
fn settings_are_saved_and_opened_again() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    let target = window.path("settings.json");
    *window.answers.save.lock().unwrap() = Some(target.clone());
    window.open_menu();
    assert!(window.has(concat!("Version ", env!("CARGO_PKG_VERSION"))));
    window.click("Save the settings…");
    window.wait_for_text("Saved: ");
    let saved = window.form().clone();
    window.click("A4");
    window.click("Portrait");
    window.open_menu();
    window.click("Feet");
    assert_ne!(window.form(), &saved);
    window.answers.open.lock().unwrap().push(target);
    window.click("Open settings…");
    window.wait("the settings", |harness| harness.state().form() == &saved);
}

// The settings

#[test]
fn each_setting_changes_the_map() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    let both_sides = "Print on both sides: the explanations are on the back, page 2.";
    assert!(!window.has(both_sides));
    window.click("A5");
    assert!(window.has(both_sides));
    window.click("1:125\u{a0}000");
    window.wait_for_map();
    assert_eq!(window.summary("Centre and page"), "1:125\u{a0}000, A5 landscape, Montagne Noire");
    window.click("1:500\u{a0}000");
    window.click("Wide");
    window.fill("Size of the letters (points)", "6,5");
    window.click("White background");
    let form = window.form();
    assert_eq!(
        (form.map.letter_width, form.map.letter_size, form.map.label_background),
        (LetterWidth::Wide, Some(6.5), true)
    );
    window.open("Circles");
    window.fill("Largest circle (km)", "12");
    window.click("Separate");
    window.click("Altitude for the whole area");
    let form = window.form();
    assert_eq!(
        (form.map.largest_km, form.map.overlap, form.map.whole_area, form.map.scale),
        (Some(12.0), false, true, 500_000.0)
    );

    window.click("Other");
    window.fill("Radii in km, separated by spaces", "2,5 7");
    assert_eq!((window.form().map.spacing_km, window.form().map.radii.join("|")), (0.0, "2,5|7".to_owned()));
    window.wait_for_map();
    assert!(window.harness.state().is_ready(), "{:?}", window.harness.root());

    window.open_menu();
    window.click("Français");
    assert!(window.has("Carte de finesse") && window.has("Enregistrer le PDF…"));
}

#[test]
fn sites_are_switched_one_by_one_or_all_at_once() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    window.open("Sites on the map");
    assert!(window.summary("Sites on the map").starts_with("12 of 12 "), "{:?}", window.harness.root());
    window.click("Plateau");
    assert!(window.summary("Sites on the map").starts_with("11 of 12 "));
    window.click("Select none");
    assert!(window.summary("Sites on the map").starts_with("0 of 12 "));
    window.click("Nord");
    assert!(window.summary("Sites on the map").starts_with("1 of 12 "));
    window.click("Select all");
    window.click("Outlanding fields");
    assert!(window.summary("Sites on the map").starts_with("5 of 12 "));
    window.click("Outlanding fields");
    assert!(window.summary("Sites on the map").starts_with("12 of 12 "));

    assert!(!window.has("Loin"));
    window.click("Also sites just outside the map");
    assert!(window.form().map.off_map);
    window.click("Also sites just outside the map");
    assert!(!window.form().map.off_map);

    window.fill("Find a site on the map", "vallee");
    assert!(window.has("Vallée Est") && !window.has("Plateau"));
    window.fill("Find a site on the map", "nowhere");
    assert!(window.has("Nothing found"));
}

#[test]
fn an_unknown_elevation_can_be_typed() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    window.click("Sites without circles: 1");
    assert!(window.has("Sans altitude: "), "{:?}", window.harness.root());
    window.harness.key_press(Key::Escape);
    window.harness.run_steps(3);
    window.open("Sites on the map");
    assert!(window.has("elevation?"));
    window.fill("Elevation of Sans altitude (m)", "210");
    window.wait_for_map();
    assert_eq!(window.form().elevations_m, [("Sans altitude (43.3500, 2.0667)".to_owned(), 210.0)]);
    assert!(!window.has("Sites without circles"), "{:?}", window.harness.root());
    window.fill("Elevation of Sans altitude (m)", "");
    assert_eq!(window.form().elevations_m, []);
}

#[test]
fn glides_go_around_the_terrain_or_the_circles_are_cut() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    window.open("Circles");
    assert!(!window.has("When the terrain is in the way"));
    let mut window = Window::new(&Form { terrain: "made-up.xcm".to_owned(), ..centred() });
    window.wait_for_map();
    window.open("Circles");
    assert!(window.form().map.detours);
    window.click("Cut the circles");
    assert!(!window.form().map.detours);
    window.wait_for_map();
    window.click("Go around it");
    assert!(window.form().map.detours);
    window.wait_for_map();
}

#[test]
fn airspace_is_allowed_by_class_and_zone_by_zone() {
    let form = Form { terrain: "made-up.xcm".to_owned(), airspace: "made-up.txt".to_owned(), ..centred() };
    let form = Form { map: MapForm { overlap: false, ..form.map }, ..form };
    let mut window = Window::new(&form);
    window.wait_for_map();
    window.open("Airspace");
    window.click("Class D");
    assert!(window.form().map.allowed.iter().any(|class| class == "D"));
    window.click("Class D");
    assert_eq!(window.form().map.allowed, form.map.allowed);
    let zone = glide_range_map::airspace::read_airspace(&made_up("made-up.txt")).unwrap().remove(0).name;
    window.choose("Zones allowed one by one", &zone);
    assert_eq!(window.form().map.allowed_zones, [zone.as_str()]);
    window.click(&format!("Remove {zone}"));
    assert_eq!(window.form().map.allowed_zones, Vec::<String>::new());
    window.fill("Pressure (QNH, hPa), for flight levels", "1000");
    window.wait_for_map();
    assert!(window.harness.state().is_ready(), "{:?}", window.harness.root());
    window.open("Circles");
    // One altitude for a whole area would be wrong next to a zone.
    window.click("Altitude for the whole area");
    assert!(!window.form().map.whole_area);
}

// Placing a chart

/// Where the made-up chart shows this point, in points of its page.
fn on_page(lon: f64, lat: f64) -> (f64, f64) {
    let (east, north) = Projection::lambert_93().forward(lon, lat);
    // 1:250 000, 72 points to the inch.
    let metres = 250_000.0 * 0.0254 / 72.0;
    ((east - 452_750.12) / metres, (6_379_263.27 - north) / metres)
}

/// The same chart, which nobody has placed.
fn unknown_chart(window: &Window) -> PathBuf {
    let path = window.path("New_chart.pdf");
    let mut content = std::fs::read(made_up("blank.pdf")).unwrap();
    content.push(b'\n');
    std::fs::write(&path, content).unwrap();
    path
}

const CROSSINGS: [(&str, &str, f64, f64); 4] = [
    ("44°10'", "0°35'", 0.583_333, 44.166_667),
    ("44°20'", "2°30'", 2.5, 44.333_333),
    ("43°10'", "1°40'", 1.666_667, 43.166_667),
    ("43°10'", "2°40'", 2.666_667, 43.166_667),
];

/// Click on this point of the grid, with the exact click this far beside it, in points of the page.
fn show(window: &mut Window, number: usize, beside: f64) {
    let (latitude, longitude, lon, lat) = CROSSINGS[number];
    window.fill("Latitude", latitude);
    window.fill("Longitude", longitude);
    window.click("Use this point");
    let (x, y) = on_page(lon, lat);
    let name = format!("{latitude} {longitude}");
    if number < 2 {
        window.wait_for_text(&format!("Now click near {name} on the chart."));
        let view = window.view();
        window.click_at(view.min + egui::vec2(x as f32, y as f32) * (view.width() / 2863.0));
    }
    let detail = format!("Click exactly on the middle of the symbol of {name}.");
    window.wait("the detail", |harness| harness.query_by_role_and_label(Widget::Image, &detail).is_some());
    let image = window.harness.get_by_role_and_label(Widget::Image, &detail).rect();
    window.click_at(image.center() + egui::vec2((beside / 120.0) as f32 * image.width(), 0.0));
}

#[test]
fn an_unknown_chart_is_placed_by_clicking_on_four_points() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    window.drop_files(&[unknown_chart(&window)]);
    window.wait_for_chart();
    for number in 0..CROSSINGS.len() {
        assert!(!window.has("Use this chart"));
        show(&mut window, number, 0.0);
    }
    assert!(
        window.has("Scale found: 1:250\u{a0}0") || window.has("Scale found: 1:249\u{a0}9"),
        "{:?}",
        window.harness.root()
    );
    window.click("Use this chart");
    window.wait("the placed chart", |harness| harness.state().form().chart == "New_chart.pdf");
    window.wait_for_map();
    assert!(window.harness.state().is_ready(), "{:?}", window.harness.root());
}

#[test]
fn a_bad_click_is_shown_and_can_be_taken_back() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    window.answers.open.lock().unwrap().push(unknown_chart(&window));
    window.open("Files");
    window.click("Choose the chart (PDF)…");
    window.wait_for_chart();

    let view = window.view();
    window.click_at(view.center());
    assert!(window.has("Choose a site first"));
    window.fill("Latitude", "91");
    window.click("Use this point");
    assert!(!window.has("Now click near"));

    // A site by its name, and the wrong place at first.
    window.choose("Site to find on the chart", "plateau");
    assert!(window.has("Now click near Plateau on the chart."));
    let view = window.view();
    window.click_at(view.center());
    window.wait_for_text("Click exactly on the middle");
    window.click("It is not here");
    assert!(!window.has("Click exactly on the middle"));

    for (number, beside) in [0.0, 0.0, 0.0, 20.0].into_iter().enumerate() {
        show(&mut window, number, beside);
    }
    assert!(window.has(" mm off") && !window.has("Use this chart"), "{:?}", window.harness.root());
    window.click("Remove 43°10' 2°40'");
    show(&mut window, 3, 0.0);
    assert!(window.has("Use this chart"), "{:?}", window.harness.root());

    window.fill("Latitude", "50");
    window.fill("Longitude", "2");
    window.click("Use this point");
    assert!(window.has("50 2 should be outside this chart"));

    window.click("Cancel");
    assert_eq!(window.form().chart, "blank.pdf");
    assert!(!window.path("data/files/New_chart.pdf").exists());
}

#[test]
fn another_page_of_the_chart_starts_again() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    // The same chart, behind a small cover.
    let mut document = Document::load(made_up("blank.pdf")).unwrap();
    let page = document.get_pages()[&1];
    let mut cover = document.get_dictionary(page).unwrap().clone();
    cover.set("MediaBox", vec![0.into(), 0.into(), 400.into(), 300.into()]);
    let (parent, cover) = (cover.get(b"Parent").unwrap().as_reference().unwrap(), document.add_object(cover));
    let pages = document.get_dictionary_mut(parent).unwrap();
    pages.set("Kids", vec![cover.into(), page.into()]);
    pages.set("Count", 2);
    let path = window.path("two_pages.pdf");
    document.save(&path).unwrap();

    window.drop_files(&[path]);
    window.wait_for_chart();
    let proportions = |window: &Window| window.view().width() / window.view().height();
    assert!((proportions(&window) - 2863.0 / 1871.0).abs() < 0.01);
    show(&mut window, 0, 0.0);
    assert!(window.has("Remove 44°10' 0°35'"));
    window.click("Page 1");
    window.wait_for_chart();
    assert!((proportions(&window) - 4.0 / 3.0).abs() < 0.01);
    assert!(!window.has("Remove 44°10' 0°35'"));
}

#[test]
fn a_mistake_in_the_program_is_said_and_the_window_goes_on() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    window.answers.crash.store(true, Ordering::Relaxed);
    window.click("Save the PDF…");
    window.wait_for_text("something went wrong in this program");
    // What it says is there for whoever can help, and written down.
    window.click("Details");
    window.harness.get_by_role_and_label(Widget::Link, "Report a problem");
    let log = std::fs::read_to_string(window.path("data/log.txt")).unwrap();
    assert!(log.contains("something went wrong in this program") && log.contains("on purpose"), "{log}");
    assert!(window.has("Every problem is also written in"));
    window.click("Close the details");
    assert!(!window.has("Every problem is also written in"));
    window.click("A4");
    window.wait_for_map();
    assert!(window.harness.state().is_ready());
}

#[test]
fn one_section_is_open_and_the_others_say_what_is_set() {
    let mut window =
        Window::new(&Form { airspace: "made-up.txt".to_owned(), terrain: "made-up.xcm".to_owned(), ..centred() });
    window.wait_for_map();
    let is_open = |window: &Window, field: &str| window.harness.query_by_label(field).is_some();
    assert!(is_open(&window, "Paper") && !is_open(&window, "Glide ratios"));
    window.open("Circles");
    assert!(!is_open(&window, "Paper") && is_open(&window, "Glide ratios"));
    window.open("Circles");
    assert!(!is_open(&window, "Paper") && !is_open(&window, "Glide ratios"));

    assert_eq!(window.summary("Files"), "4 files");
    assert_eq!(window.summary("Centre and page"), "1:250\u{a0}000, A3 landscape, Montagne Noire");
    assert_eq!(window.summary("Circles"), "Margin 300 m, glide ratio 10 / 20");
    assert_eq!(window.summary("Airspace"), "Allowed: E, G, RMZ");

    // What is missing is said without opening anything.
    window.open("Circles");
    window.fill("Margin above the field (m)", "");
    assert_eq!(window.summary("Circles"), "A margin and a glide ratio are needed");
    window.open("Files");
    window.click("Remove made-up.txt");
    assert_eq!(window.summary("Airspace"), "Not taken into account");
}

// The words

/// The first string after each of these calls, in all the sources.
fn texts_for_the_user() -> Vec<String> {
    let calls = regex::Regex::new(
        r#"(?:\bhint\(ui,|(?:\bsay|\bsay_with|\.warn|Message::plain|Message::new|Error::plain|Error::new)\()\s*"((?:[^"\\]|\\.)*)""#,
    );
    let calls = calls.unwrap();
    let mut texts = Vec::new();
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let source = std::fs::read_to_string(&path).unwrap();
                texts.extend(calls.captures_iter(&source).map(|found| found[1].replace("\\\"", "\"")));
            }
        }
    }
    texts
}

/// Not in the window: the command line, and the program that is timed.
const UNSEEN: [&str; 3] =
    ["no site to put at the centre of the map", "{file}: no zone named {zones}", "this is not a request"];

#[test]
fn every_text_has_its_french_with_the_same_values() {
    let names = regex::Regex::new(r"\{(\w+)\}").unwrap();
    let values = |text: &str| {
        let mut values: Vec<String> = names.captures_iter(text).map(|found| found[1].to_owned()).collect();
        values.sort();
        values
    };
    let mut texts = texts_for_the_user();
    // Chosen from several, which the search above does not see.
    for failure in [Failure::NotFound, Failure::Unreachable(String::new()), Failure::Other(String::new())] {
        let error =
            copy(&Failing(Mutex::new(Some(failure))), "https://a.example/b", &mut Vec::new(), &Progress::default());
        texts.push(error.unwrap_err().message().template.to_owned());
    }
    for kind in [std::io::ErrorKind::NotFound, std::io::ErrorKind::StorageFull, std::io::ErrorKind::Other] {
        texts.push(Error::on(Path::new("a.pdf"))(kind.into()).message().template.to_owned());
    }
    texts.push("the download of {file} from {site} stopped before its end: try again".to_owned());
    texts.push("something went wrong in this program: open the details to report it".to_owned());
    assert!(texts.len() > 80, "{}", texts.len());
    let missing: Vec<&String> =
        texts.iter().filter(|text| !UNSEEN.contains(&text.as_str()) && french(text).is_none()).collect();
    assert!(missing.is_empty(), "{missing:#?}");
    for text in &texts {
        if let Some(french) = french(text) {
            assert_eq!(values(text), values(french), "{text}");
        }
    }
}

#[test]
fn a_message_inside_a_message_is_translated_too() {
    let mut window = Window::new(&Form { language: Language::French, ..centred() });
    window.wait_for_map();
    window.drop_files(&[PathBuf::from("notes.docx")]);
    assert!(window.has("notes.docx : ce type de fichier n'est pas utilisé ici"));
    assert_eq!(json!(window.form().language.code()), "fr");
}
