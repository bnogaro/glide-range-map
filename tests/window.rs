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
use glide_range_map::booklet::Vac;
use glide_range_map::form::{BookletForm, Form};
use glide_range_map::geo::Projection;
use glide_range_map::internet::Internet;
use glide_range_map::library::Library;
use glide_range_map::render::LetterWidth;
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
    fn open(&self, address: &str) -> Result<(Box<dyn Read>, Option<u64>), String> {
        while self.is_slow.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let content = self.sites.lock().unwrap().get(address).cloned().ok_or("not found")?;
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
        centre_site: "Montagne Noire (43.4064, 1.9892)".to_owned(),
        ..Form::default()
    }
}

impl Window {
    /// Opened with the made-up files kept, and these settings from last time.
    fn new(form: &Form) -> Self {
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
        Self { harness, answers, folder }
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
    assert!(window.has("Add a chart and a site file to see the map."));
    assert!(!window.harness.state().is_ready());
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
    assert_eq!((kept.margin_m, &kept), (Some(350.0), window.form()));
}

#[test]
fn a_click_on_the_map_centres_it_there() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    let view = window.view();
    window.click_at(view.min + view.size() * egui::vec2(0.75, 0.25));
    let [lon, lat] = window.form().centre_point.unwrap();
    assert_eq!(window.form().centre_site, "");
    // An A3 sheet is 105 km wide at 1:250 000: the click is a quarter of it to the east, and north of the middle.
    assert!((lon - 1.989 - 26.25 / 80.9).abs() < 0.02 && (lat - 43.56).abs() < 0.06, "{lon} {lat}");
    window.wait_for_map();
    assert!(window.harness.state().is_ready());

    window.choose("Centre on a site", "vallee");
    assert_eq!(
        (window.form().centre_site.as_str(), window.form().centre_point),
        ("Vallée Est (43.3050, 2.2967)", None)
    );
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
    assert_eq!(window.form().glide_ratios, [Some(12.5), None, None]);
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
    assert_eq!(window.form().line_ratio(), Some(10.0));
    window.click("20");
    window.wait_for_map();
    assert!(window.harness.state().is_ready());
    assert_eq!(window.form().line_ratio(), Some(20.0));
    // Without the lines, it still decides where the circles stop.
    window.click("Middle lines");
    assert!(!window.form().middle_lines && !window.has(title) && window.has("Glide ratio where the circles stop"));
    window.wait_for_map();
    assert!(window.harness.state().is_ready());
    window.click("Middle lines");
    // The choice follows its field.
    window.fill("Glide ratio 2", "25");
    assert_eq!(window.form().line_ratio(), Some(25.0));
    // One glide ratio leaves no choice.
    window.fill("Glide ratio 2", "");
    assert!(!window.has(title));
    assert_eq!(window.form().line_ratio(), Some(10.0));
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
    window.wait_for_text("no such folder");
}

// The booklet

/// The settings of a booklet, without what is downloaded.
fn in_a_booklet() -> Form {
    Form { booklet: BookletForm { is_on: true, vac: Vac::None, ..BookletForm::default() }, ..centred() }
}

/// Where the SIA has a file today.
fn at_the_sia(path: &str) -> String {
    let from = Cycle::on(jiff::ZonedDateTime::now().date()).from.strftime("%d_%b_%Y").to_string().to_uppercase();
    format!("https://www.sia.aviation-civile.gouv.fr/media/dvd/eAIP_{from}/Atlas-VAC/{path}")
}

#[test]
fn the_booklet_has_its_settings_only_when_it_is_chosen() {
    let mut window = Window::new(&centred());
    window.wait_for_map();
    let more = "Second map, VAC charts, checklists…";
    assert!(!window.has(more) && !window.has("Two facing pages") && !window.has("Page 1 of"));

    window.click("Booklet");
    window.click(more);
    window.click("None");
    window.wait_for_map();
    assert!(window.harness.state().is_ready(), "{:?}", window.harness.root());
    assert!(window.has("Page 1 of 2") && window.has("Map at 1:250 000") && window.has("Booklet up to date"));
    assert_eq!(window.summary("Map"), "1:250\u{a0}000, booklet A5, Montagne Noire");
    assert_eq!(window.summary("Booklet"), "One map");

    let target = window.path("booklet.pdf");
    *window.answers.save.lock().unwrap() = Some(target.clone());
    window.click("Save the PDF…");
    window.wait_for_text("Saved: ");
    assert_eq!(*window.answers.name.lock().unwrap(), "livret_Montagne-Noire_A5.pdf");
    assert_eq!(Document::load(target).unwrap().get_pages().len(), 2);

    window.open("Map");
    let before = window.view();
    window.click("A6 pages");
    window.wait_for_map();
    // Smaller, with nearly the same shape.
    assert!((window.view().aspect_ratio() - before.aspect_ratio()).abs() < 0.01);
    assert!(window.has("booklet on A5 paper"));
    *window.answers.save.lock().unwrap() = Some(window.path("small.pdf"));
    window.click("Save the PDF…");
    window.wait_for_text("small.pdf");
    assert_eq!(*window.answers.name.lock().unwrap(), "livret_Montagne-Noire_A6.pdf");

    window.open("Booklet");
    let before = window.view();
    window.click("For a print shop");
    window.wait_for_map();
    assert!(window.has("pages of 115 × 158 mm") && window.has("Page 1 of 4"), "{:?}", window.harness.root());
    // Shown as it is after the cut.
    assert!((window.view().aspect_ratio() - before.aspect_ratio()).abs() < 0.01);
    window.click("Next pages");
    assert!(window.has("Explanations and contents, Blank page"));
    *window.answers.save.lock().unwrap() = Some(window.path("shop.pdf"));
    window.click("Save the PDF…");
    window.wait_for_text("shop.pdf");
    assert_eq!(*window.answers.name.lock().unwrap(), "livret_Montagne-Noire_A6_115x158mm.pdf");
    window.open("Map");

    // The sheet it was on before comes back.
    window.click("A3");
    window.wait_for_map();
    assert!(!window.has(more) && !window.has("Page 1 of"));
    assert_eq!(window.summary("Map"), "1:250\u{a0}000, A3 landscape, Montagne Noire");
}

#[test]
fn the_pages_of_the_booklet_are_turned() {
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    let one = window.view();
    assert!(one.width() < one.height());
    window.click("Two facing pages");
    window.wait_for_map();
    // The map is shown at once, on two pages side by side.
    assert!(window.has("Pages 2 and 3 of 3"), "{:?}", window.harness.root());
    assert!(window.view().width() > window.view().height());
    window.click("Previous pages");
    window.wait("the page", |harness| harness.query_by_label("Pages of the booklet").is_some());
    assert!(window.has("Page 1 of 3") && window.has("Explanations and contents"));
    window.harness.key_press(Key::PageDown);
    window.harness.run_steps(3);
    // Already drawn.
    assert!(window.has("Pages 2 and 3 of 3") && window.view().width() > window.view().height());

    window.click("Portrait");
    window.click("A6 pages");
    window.wait_for_map();
    assert!(window.view().width() < window.view().height());
    // The top of the portrait map is the left page: a click there goes north.
    let view = window.view();
    window.click_at(view.min + view.size() * egui::vec2(0.5, 0.25));
    let [lon, lat] = window.form().centre_point.unwrap();
    assert!(lat > 43.45 && (lon - 1.989).abs() < 0.1, "{lon} {lat}");
}

#[test]
fn a_click_on_the_second_map_moves_it_away_from_the_first_one() {
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    window.open("Booklet");
    window.click("Add a map at another scale");
    window.wait_for_map();
    // It is shown as soon as it is added.
    assert!(window.has("Pages 2 and 3 of 4") && window.has("Map at 1:500 000"), "{:?}", window.harness.root());
    let before = window.form().clone();
    let view = window.view();
    window.click_at(view.min + view.size() * egui::vec2(0.75, 0.25));
    let second = window.form().booklet.second;
    let (north, east) = (second.north_km.unwrap(), second.east_km.unwrap());
    // Two pages are 148 km wide and 105 km high at 1:500 000. The bottom of the chart had pushed the map 6 km north.
    assert!((north - 32.0).abs() < 2.0 && (east - 27.0).abs() < 3.0, "{north} {east}");
    assert_eq!((window.form().centre_point, &window.form().centre_site), (None, &before.centre_site));
    window.wait_for_map();
    assert!(window.harness.state().is_ready());

    window.fill("Second map: kilometres to the north", "");
    window.wait_for_map();
    assert!(window.has("how far the second map moves is missing"), "{:?}", window.harness.root());
}

#[test]
fn checklists_are_added_moved_and_removed() {
    let mut window = Window::new(&in_a_booklet());
    window.wait_for_map();
    window.open("Booklet");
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
    assert!(window.has("Page 1 of 5"), "{:?}", window.harness.root());
    window.drop_files(&paths[2..]);
    window.wait_for_text("notes.pdf");
    assert_eq!(window.form().booklet.checklists, ["CRIS.pdf", "TVBCR.pdf"]);

    window.click("Move TVBCR.pdf up");
    window.wait_for_map();
    window.click("Next pages");
    assert!(window.has("A TVBCR"), "{:?}", window.harness.root());
    window.click("Remove TVBCR.pdf");
    window.wait_for_map();
    assert_eq!(window.form().booklet.checklists, ["CRIS.pdf"]);

    std::fs::remove_dir_all(window.path("data/checklists")).unwrap();
    window.open("Map");
    window.click("1:500\u{a0}000");
    window.wait_for_map();
    assert!(window.has("CRIS.pdf") && !window.harness.state().is_ready());
}

#[test]
fn the_charts_of_the_airfields_are_downloaded_once() {
    let mut form = in_a_booklet();
    form.booklet.vac = Vac::Landing;
    let mut window = Window::new(&form);
    window.wait_for_map();
    // No booklet is made without its charts.
    assert!(window.has("could not be downloaded") && !window.harness.state().is_ready());

    let list = br#"("LFMG")"#.to_vec();
    let chart = pdf((420, 595), &["ATTERRISSAGE A VUE"]);
    let files = [("Javascript/AeroArraysVac.js", list), ("PDF_AIPparSSection/VAC/AD/AD-2.LFMG.pdf", chart)];
    *window.answers.sites.lock().unwrap() =
        files.into_iter().map(|(path, content)| (at_the_sia(path), content)).collect();
    let old = window.path("data/vac/eAIP_01_JAN_2020");
    std::fs::create_dir_all(&old).unwrap();
    window.click("1:500\u{a0}000");
    window.wait_for_map();
    assert!(window.has("Page 1 of 3") && window.harness.state().is_ready(), "{:?}", window.harness.root());
    assert!(!old.exists());
    window.click("Next pages");
    assert!(window.has("1 LFMG"), "{:?}", window.harness.root());

    // The internet is not needed any more.
    window.answers.sites.lock().unwrap().clear();
    window.click("1:125\u{a0}000");
    window.wait_for_map();
    assert!(window.harness.state().is_ready());
}

// The files

#[test]
fn files_are_added_with_their_buttons() {
    let mut window = Window::new(&Form { site_files: Vec::new(), centre_site: String::new(), ..centred() });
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

    window.open("Map");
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
    let mut window = Window::new(&Form { site_files: Vec::new(), centre_site: String::new(), ..centred() });
    published(&window);
    window.click("Download the files of an area…");
    window.wait_for_text("Files of an area");
    window.choose("Files of an area", "made");
    window.wait_for_text("Files added: Made-up country");
    let form = window.form();
    assert_eq!(form.site_files, ["made-up.cup"]);
    assert_eq!((form.terrain.as_str(), form.airspace.as_str()), ("made-up.xcm", "airspace-XX-openAIP.txt"));
    window.open("Map");
    window.choose("Centre on a site", "montagne");
    window.wait_for_map();
    assert!(window.harness.state().is_ready(), "{:?}", window.harness.root());
}

#[test]
fn a_download_that_fails_or_is_cancelled_changes_nothing() {
    let mut window = Window::new(&centred());
    window.open("Files");
    window.click("Download the files of an area…");
    window.wait_for_text("https://download.xcsoar.org/repository could not be downloaded: not found");

    published(&window);
    window.answers.sites.lock().unwrap().remove("https://download.xcsoar.org/map/made-up.xcm");
    window.click("Download the files of an area…");
    window.wait_for_text("Files of an area");
    window.choose("Files of an area", "made");
    window.wait_for_text("made-up.xcm could not be downloaded");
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
    window.open("Sites");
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
    assert_eq!(window.summary("Map"), "1:125\u{a0}000, A5 landscape, Montagne Noire");
    window.click("1:500\u{a0}000");
    window.click("Wide");
    window.fill("Size of the letters (points)", "6,5");
    window.click("White background");
    let form = window.form();
    assert_eq!((form.letter_width, form.letter_size, form.label_background), (LetterWidth::Wide, Some(6.5), true));
    window.open("Circles");
    window.fill("Largest circle (km)", "12");
    window.click("Separate");
    window.click("Altitude for the whole area");
    let form = window.form();
    assert_eq!((form.largest_km, form.overlap, form.whole_area, form.scale), (Some(12.0), false, true, 500_000.0));

    window.click("Other");
    window.fill("Radii in km, separated by spaces", "2,5 7");
    assert_eq!((window.form().spacing_km, window.form().radii.join("|")), (0.0, "2,5|7".to_owned()));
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
    window.open("Sites");
    assert!(window.summary("Sites").starts_with("12 of 12 "), "{:?}", window.harness.root());
    window.click("Plateau");
    assert!(window.summary("Sites").starts_with("11 of 12 "));
    window.click("Select none");
    assert!(window.summary("Sites").starts_with("0 of 12 "));
    window.click("Nord");
    assert!(window.summary("Sites").starts_with("1 of 12 "));
    window.click("Select all");
    window.click("Outlanding fields");
    assert!(window.summary("Sites").starts_with("5 of 12 "));
    window.click("Outlanding fields");
    assert!(window.summary("Sites").starts_with("12 of 12 "));

    assert!(!window.has("Loin"));
    window.click("Also sites just outside the map");
    assert!(window.form().off_map);
    window.click("Also sites just outside the map");
    assert!(!window.form().off_map);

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
    window.open("Sites");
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
    assert!(window.form().detours);
    window.click("Cut the circles");
    assert!(!window.form().detours);
    window.wait_for_map();
    window.click("Go around it");
    assert!(window.form().detours);
    window.wait_for_map();
}

#[test]
fn airspace_is_allowed_by_class_and_zone_by_zone() {
    let form =
        Form { terrain: "made-up.xcm".to_owned(), airspace: "made-up.txt".to_owned(), overlap: false, ..centred() };
    let mut window = Window::new(&form);
    window.wait_for_map();
    window.open("Airspace");
    window.click("Class D");
    assert!(window.form().allowed.iter().any(|class| class == "D"));
    window.click("Class D");
    assert_eq!(window.form().allowed, form.allowed);
    let zone = glide_range_map::airspace::read_airspace(&made_up("made-up.txt")).unwrap().remove(0).name;
    window.choose("Zones allowed one by one", &zone);
    assert_eq!(window.form().allowed_zones, [zone.as_str()]);
    window.click(&format!("Remove {zone}"));
    assert_eq!(window.form().allowed_zones, Vec::<String>::new());
    window.fill("Pressure (QNH, hPa), for flight levels", "1000");
    window.wait_for_map();
    assert!(window.harness.state().is_ready(), "{:?}", window.harness.root());
    window.open("Circles");
    // One altitude for a whole area would be wrong next to a zone.
    window.click("Altitude for the whole area");
    assert!(!window.form().whole_area);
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
    window.wait_for_text("something went wrong with these files");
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
    assert_eq!(window.summary("Map"), "1:250\u{a0}000, A3 landscape, Montagne Noire");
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
        r#"(?:\bsay|\bsay_with|Message::plain|Message::new|Error::plain|Error::new)\(\s*"((?:[^"\\]|\\.)*)""#,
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

/// Not in the window: the system's own errors, the command line, and the program that is timed.
const UNSEEN: [&str; 3] = ["{reason}", "{file}: no zone named {zones}", "this is not a request"];

#[test]
fn every_text_has_its_french_with_the_same_values() {
    let names = regex::Regex::new(r"\{(\w+)\}").unwrap();
    let values = |text: &str| {
        let mut values: Vec<String> = names.captures_iter(text).map(|found| found[1].to_owned()).collect();
        values.sort();
        values
    };
    let texts = texts_for_the_user();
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
