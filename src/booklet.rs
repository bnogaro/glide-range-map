//! A booklet of A5 or A6 pages for the flight: any number of maps, the charts of its airfields, then the user's own checklists.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rayon::prelude::*;

use crate::canvas::{Canvas, Colour, MM, number};
use crate::fonts::Font;
use crate::internet::Internet;
use crate::messages::{Error, Message, fill};
use crate::pdf::{Binding, Leaf, Pages, bind};
use crate::preview::{Paper as Preview, Picture};
use crate::render::{
    BINDING, Badge, CHART_NUMBER, CUT, Contents, Drawn, Entry, Layout, MapRequest, Paper, Plan, SAFE, back_of,
    has_scales_apart,
};
use crate::vac::{Atlas, Cycle, code_of};

/// White around a checklist: what most printers need. Its letter is under it.
const MARGIN: f64 = 5.0 * MM;
const FOOT: f64 = 12.5 * MM;
/// On an A5 page, as the two before it. Smaller pages have them smaller.
const MARK_SIZE: f64 = 17.0;
/// White on the outside of a chart, where its number is. The rest of its white is for the binding.
const OUTSIDE: f64 = 14.0 * MM;
/// Paper cut by hand and rounded sizes: no reason to make a chart smaller.
const TOLERANCE: f64 = 1.02;

/// What a booklet has besides its maps.
#[derive(Clone, Copy, Debug)]
pub struct Extras<'a> {
    pub vac: Vac,
    pub checklists: &'a [Checklist],
    /// Where the downloaded charts are kept, if they are.
    pub kept: Option<&'a Path>,
}

/// A PDF file of the user, and its name in the table of contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checklist {
    pub path: PathBuf,
    pub title: String,
}

impl Checklist {
    /// Without a name of its own, it has the one of its file.
    pub fn new(path: PathBuf, name: &str) -> Self {
        let name = name.trim();
        let title = if name.is_empty() { title_of(&path) } else { name.to_owned() };
        Self { path, title }
    }
}

/// The name of a file as a title.
pub fn title_of(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().replace('_', " ")
}

/// Which charts of the airfields are in a booklet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vac {
    None,
    /// Only the first landing chart of each airfield.
    Landing,
    AllPages,
}

impl Vac {
    pub const ALL: [Self; 3] = [Self::Landing, Self::AllPages, Self::None];

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|vac| vac.code() == code)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Landing => "landing",
            Self::AllPages => "all",
        }
    }
}

pub struct Booklet {
    pub pdf: Vec<u8>,
    /// What is on each page.
    pub pages: Vec<Page>,
    pub maps: Vec<PlacedMap>,
    /// For the user.
    pub warnings: Vec<Message>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// By its number among the maps, from 0.
    Map(usize),
    Explanations,
    /// With its number or letter, and its name.
    Added(String, String),
    /// At the end for a print shop, which folds sheets of four pages, or before a map over two pages.
    Blank,
}

/// A map in a booklet.
#[derive(Clone, Debug)]
pub struct PlacedMap {
    /// From 0.
    pub first_page: usize,
    pub layout: Layout,
}

impl PlacedMap {
    /// Where a point of its first page, or of two facing ones side by side as they are printed, is on the map. It can
    /// be beside the map. In points from the bottom left.
    pub fn on_map(&self, (x, y): (f64, f64)) -> (f64, f64) {
        if !self.layout.is_facing() {
            return (x, y);
        }
        // The two pages can have white between them, and the map has none.
        let (width, white) = (self.layout.one_page().0, self.layout.white_at_fold);
        let fold = width - white;
        let across = if x < width { x.min(fold) } else { (x - 2.0 * white).max(fold) };
        if self.layout.is_turned() { (y, self.layout.page_size.1 - across) } else { (across, y) }
    }
}

/// A page of another file.
struct Added {
    /// The number of a chart, or the letter of a checklist. All of its pages have it.
    mark: String,
    title: String,
    /// A file with this page only.
    file: Vec<u8>,
    size: (f64, f64),
    /// Where there is something on it.
    part: Part,
    kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    left: f64,
    bottom: f64,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Keeps its scale on an A5 page, the size it is made for, and only moves aside.
    Chart,
    /// Without its margins, and as large as the page allows.
    Checklist,
}

impl Kind {
    fn colour(self) -> Colour {
        match self {
            Self::Chart => CHART_NUMBER,
            Self::Checklist => Colour::new(0x11_11_11),
        }
    }
}

/// What is on each page, up to the explanations and the last map.
///
/// A map over two pages needs an even one on the left. Where a page is missing for that, the explanations take its
/// place, or it stays blank when they already have one.
fn arranged(papers: &[Paper]) -> Vec<Page> {
    let mut pages: Vec<Page> = Vec::new();
    for (n, paper) in papers.iter().enumerate() {
        if paper.is_facing() && pages.len().is_multiple_of(2) {
            let is_explained = pages.contains(&Page::Explanations);
            pages.push(if is_explained { Page::Blank } else { Page::Explanations });
        }
        pages.extend(vec![Page::Map(n); if paper.is_facing() { 2 } else { 1 }]);
    }
    if !pages.contains(&Page::Explanations) {
        pages.push(Page::Explanations);
    }
    pages
}

/// The maps with where they are explained, and how the explanations call them.
fn placed_in<'a>(requests: &[MapRequest<'a>], pages: &[Page]) -> Vec<MapRequest<'a>> {
    // The back of the only map needs no number to be found.
    let is_on_back = pages == [Page::Map(0), Page::Explanations];
    let explained_on = pages.iter().position(|page| *page == Page::Explanations).filter(|_| !is_on_back);
    let has_numbers = !has_scales_apart(requests.iter().map(|request| request.page.scale));
    let place = |(n, request): (usize, &MapRequest<'a>)| MapRequest {
        explained_on: explained_on.map(|page| page + 1),
        number: has_numbers.then_some(n + 1),
        ..*request
    };
    requests.iter().enumerate().map(place).collect()
}

fn papers_of(requests: &[MapRequest<'_>]) -> Vec<Paper> {
    requests.iter().map(|request| request.page.paper).collect()
}

/// Which map a problem is about, when there are several.
fn about_map(n: usize, count: usize, message: Message) -> Message {
    if count < 2 {
        return message;
    }
    Message::new("map {number}: {warning}", vec![("number", (n + 1).into()), ("warning", message.into())])
}

/// The same for what stops the booklet.
pub fn error_of_map(n: usize, count: usize, error: Error) -> Error {
    match error {
        Error::Refused(message) => Error::Refused(about_map(n, count, message)),
        other => other,
    }
}

fn place_maps(pages: &[Page], maps: &[Drawn]) -> Vec<PlacedMap> {
    let first_page = |n: usize| pages.iter().position(|page| *page == Page::Map(n)).unwrap_or(0);
    maps.iter()
        .enumerate()
        .map(|(n, drawn)| PlacedMap { first_page: first_page(n), layout: drawn.layout.clone() })
        .collect()
}

fn not_written() -> Error {
    Error::plain("a page of the booklet could not be written")
}

/// One of the maps as it will be in the booklet, without the numbers of the charts. Quick, to choose its settings.
pub fn make_map(requests: &[MapRequest<'_>], n: usize) -> Result<Booklet, Error> {
    let requests = placed_in(requests, &arranged(&papers_of(requests)));
    let request = requests.get(n).ok_or_else(not_written)?;
    let maps = [Plan::new(request)?.draw(&[])?];
    // On the left page and the right one, as it will be.
    let mut pages = if request.page.paper.is_facing() { vec![Page::Blank, Page::Map(0)] } else { Vec::new() };
    pages.push(Page::Map(0));
    let placed = place_maps(&pages, &maps);
    let size = request.page.paper.one_page().sides();
    let pdf = write(&maps, &pages, &[], &[], (size, request.page.to_the_edge)).ok_or_else(not_written)?;
    let [Drawn { warnings, .. }] = maps;
    Ok(Booklet { pdf, pages, maps: placed, warnings })
}

/// The whole booklet, or an error: never one that lacks a chart without a word.
///
/// All of its maps are of the same chart, with the same language and unit, on the same size of page.
pub fn make_booklet(
    requests: &[MapRequest<'_>],
    extras: Extras<'_>,
    internet: &dyn Internet,
) -> Result<Booklet, Error> {
    let count = requests.len();
    let papers = papers_of(requests);
    let mut pages = arranged(&papers);
    let requests = placed_in(requests, &pages);
    let first = requests.first().ok_or_else(not_written)?.page;
    // First, because they are the most likely to fail.
    let mut added = Vec::new();
    for (n, Checklist { path, title }) in extras.checklists.iter().enumerate() {
        let pages = &mut Pages::open(path)?;
        for page in 0..pages.sizes.len() {
            added.push(add(pages, page, (letter(n), title.clone()), Kind::Checklist)?);
        }
    }
    let of_map = |n| move |error| error_of_map(n, count, error);
    let plans: Vec<Plan<'_>> = requests
        .iter()
        .enumerate()
        .map(|(n, request)| Plan::new(request).map_err(of_map(n)))
        .collect::<Result<_, _>>()?;
    let Charts { pages: mut charts, numbers, note, warnings: chart_warnings } = charts(&plans, extras, internet)?;
    charts.append(&mut added);
    let added = charts;

    let maps: Vec<Drawn> = plans
        .into_iter()
        .enumerate()
        .map(|(n, plan)| plan.draw(&numbers).map_err(of_map(n)))
        .collect::<Result<_, _>>()?;
    let mut warnings = warnings_of(&maps);
    warnings.extend(blanks(&pages));
    warnings.extend(chart_warnings);
    let placed = place_maps(&pages, &maps);
    pages.extend(added.iter().map(|page| Page::Added(page.mark.clone(), page.title.clone())));
    if first.to_the_edge {
        pages.resize(pages.len().next_multiple_of(4), Page::Blank);
    }
    // Pages of the same thing follow each other.
    let entries = added
        .chunk_by(|one, other| one.mark == other.mark)
        .map(|pages| Entry {
            mark: pages[0].mark.clone(),
            name: pages[0].title.clone(),
            colour: pages[0].kind.colour(),
        })
        .collect();
    let back = back_of(&requests, &Contents { note, entries });
    let size = first.paper.one_page().sides();
    let pdf = write(&maps, &pages, &back, &added, (size, first.to_the_edge)).ok_or_else(not_written)?;
    Ok(Booklet { pdf, pages, maps: placed, warnings })
}

/// The pages left blank among the maps, which would look like a mistake.
fn blanks(pages: &[Page]) -> impl Iterator<Item = Message> {
    pages.windows(2).filter_map(|pair| match pair {
        [Page::Blank, Page::Map(n)] => Some(Message::new(
            "a page stays blank before map {number}, because a map over two pages starts on a left page",
            vec![("number", (n + 1).into())],
        )),
        _ => None,
    })
}

/// What each map has to say, once when all of them say it, and otherwise with the number of the map.
fn warnings_of(maps: &[Drawn]) -> Vec<Message> {
    let mut warnings: Vec<Message> = Vec::new();
    for (n, drawn) in maps.iter().enumerate() {
        for warning in &drawn.warnings {
            if maps.iter().all(|other| other.warnings.contains(warning)) {
                if n == 0 {
                    warnings.push(warning.clone());
                }
            } else {
                warnings.push(about_map(n, maps.len(), warning.clone()));
            }
        }
    }
    warnings
}

fn add(pages: &mut Pages, number: usize, (mark, title): (String, String), kind: Kind) -> Result<Added, Error> {
    let file = pages.extract(number, "").ok_or_else(|| Error::plain("a page of the booklet could not be read"))?;
    let size = pages.sizes[number];
    let part = shown_part(&file, size)?;
    Ok(Added { mark, title, file, size, part, kind })
}

/// A, B, C... Few people have more checklists than there are letters: then A2, B2...
pub fn letter(n: usize) -> String {
    let letter = char::from(b'A' + (n % 26) as u8);
    if n < 26 { letter.to_string() } else { format!("{letter}{}", n / 26 + 1) }
}

struct Charts {
    pages: Vec<Added>,
    /// The code of each airfield, and the number of its chart.
    numbers: Vec<(String, String)>,
    /// For the page with the explanations.
    note: Option<String>,
    warnings: Vec<Message>,
}

fn charts(maps: &[Plan<'_>], extras: Extras<'_>, internet: &dyn Internet) -> Result<Charts, Error> {
    let mut sites = Vec::new();
    for map in maps.iter().filter(|_| extras.vac != Vac::None) {
        sites.extend(map.sites());
    }
    sites.retain(|site| code_of(site).is_some());
    sites.sort_by(|one, other| one.code.cmp(&other.code));
    sites.dedup_by(|one, other| code_of(one) == code_of(other));
    let mut charts = Charts { pages: Vec::new(), numbers: Vec::new(), note: None, warnings: Vec::new() };
    let Some(page) = maps.first().map(|map| map.request.page).filter(|_| !sites.is_empty()) else {
        return Ok(charts);
    };
    let cycle = Cycle::on(page.created);
    let atlas = Atlas { internet, kept: extras.kept, cycle };
    let codes = atlas.read_codes()?;
    let (there, without): (Vec<_>, Vec<_>) =
        sites.into_iter().partition(|site| code_of(site).is_some_and(|code| codes.iter().any(|known| known == code)));
    let about = |template, site: &str| Message::new(template, vec![("site", site.into())]);
    charts.warnings.extend(without.iter().map(|site| about("{site}: the SIA has no VAC chart of it", &site.name)));
    let read: Vec<_> =
        there.par_iter().map(|site| atlas.read_chart(code_of(site).unwrap_or_default())).collect::<Result<_, _>>()?;
    for (n, (site, mut chart)) in there.iter().zip(read).enumerate() {
        let number = (n + 1).to_string();
        if chart.landing.is_none() && extras.vac == Vac::Landing {
            let template =
                "{site}: no page says that it is a landing chart, so the first page of its VAC chart is used";
            charts.warnings.push(about(template, &site.name));
        }
        let wanted = if extras.vac == Vac::AllPages {
            (0..chart.pages.sizes.len()).collect()
        } else {
            vec![chart.landing.unwrap_or(0)]
        };
        let name =
            if site.name.contains(&chart.code) { site.name.clone() } else { format!("{} {}", chart.code, site.name) };
        for page in wanted {
            charts.pages.push(add(&mut chart.pages, page, (number.clone(), name.clone()), Kind::Chart)?);
        }
        charts.numbers.push((site.code.clone(), number));
    }
    if !charts.pages.is_empty() {
        let texts = page.language.texts();
        let force = fill(texts.vac, &[("from", cycle.from.into()), ("until", cycle.until.into())]);
        let only = (extras.vac == Vac::Landing).then_some(texts.vac_first);
        charts.note = Some([Some(force.as_str()), only].into_iter().flatten().collect::<Vec<_>>().join(" "));
    }
    Ok(charts)
}

/// The file of these pages, which are of this size after any cut.
fn write(
    maps: &[Drawn],
    pages: &[Page],
    back: &[u8],
    added: &[Added],
    (size, to_the_edge): ((f64, f64), bool),
) -> Option<Vec<u8>> {
    let mut streams = vec![back.to_vec()];
    // The instructions of each page of a map.
    let mut of_maps = Vec::new();
    for drawn in maps {
        let map = streams.len();
        streams.extend([drawn.under.clone().into_bytes(), drawn.drawing.clone()]);
        if drawn.layout.is_facing() {
            // The map is written once, and each page shows its half.
            streams.extend(halves(&drawn.layout).map(String::into_bytes));
            of_maps.push(vec![vec![map + 2, map, map + 1], vec![map + 3, map, map + 1]]);
        } else {
            of_maps.push(vec![vec![map, map + 1]]);
        }
    }
    let mut leaves: Vec<Vec<usize>> = Vec::new();
    let mut next_added = added.iter().enumerate();
    for (at, page) in pages.iter().enumerate() {
        leaves.push(match page {
            Page::Map(n) => {
                let of_map = of_maps.get(*n)?;
                let is_second = at > 0 && pages[at - 1] == *page;
                of_map.get(usize::from(is_second))?.clone()
            }
            Page::Explanations => vec![0],
            Page::Added(..) => {
                let (n, page) = next_added.next()?;
                streams.push(place(page, n, at + 1, size, to_the_edge));
                vec![streams.len() - 1]
            }
            Page::Blank => Vec::new(),
        });
    }
    let drawn = maps.first()?;
    let cut = if to_the_edge { CUT } else { 0.0 };
    if to_the_edge {
        // Everything is placed from the corner of the page as it is after the cut.
        let inwards = format!("1 0 0 1 {} {} cm\n", number(cut), number(cut));
        for leaf in &mut leaves {
            leaf.insert(0, streams.len());
        }
        streams.push(inwards.into_bytes());
    }
    let size = (size.0 + 2.0 * cut, size.1 + 2.0 * cut);
    let leaves: Vec<Leaf> = leaves.into_iter().map(|streams| Leaf { size, cut, streams }).collect();
    let fonts: Vec<Font> = maps.iter().map(|drawn| drawn.font).collect();
    // They are all of the same chart.
    let files: Vec<&[u8]> = added.iter().map(|page| page.file.as_slice()).collect();
    let streams: Vec<&[u8]> = streams.iter().map(Vec::as_slice).collect();
    bind(
        &drawn.chart,
        &Binding { title: &drawn.title, fonts: &fonts, added: &files, streams: &streams, leaves: &leaves },
    )
}

/// Instructions that put the first half of a map on the left page and hide the rest, and those for the right page.
///
/// A map higher than wide is turned: its top is on the left, so the booklet is turned to the right to read it.
///
/// For a print shop, each half goes on over all the edges of its page.
fn halves(layout: &Layout) -> [String; 2] {
    let ((width, height), white) = (layout.page_size, layout.white_at_fold);
    let half = width.max(height) / 2.0;
    let over = if layout.around > 0.0 { CUT } else { 0.0 };
    let page = |matrix: String, left: f64, bottom: f64| {
        let (across, up) = if width > height { (half, height) } else { (width, half) };
        let (left, bottom, across, up) = (left - over, bottom - over, across + 2.0 * over, up + 2.0 * over);
        format!("{matrix} cm {} {} {} {} re W n\n", number(left), number(bottom), number(across), number(up))
    };
    if width > height {
        let right = format!("1 0 0 1 {} 0", number(white - half));
        [page("1 0 0 1 0 0".to_owned(), 0.0, 0.0), page(right, half, 0.0)]
    } else {
        let turned = |top: f64| format!("0 1 -1 0 {} 0", number(top));
        [page(turned(height), 0.0, half), page(turned(white + half), 0.0, 0.0)]
    }
}

/// Instructions that draw an added page, with its number or letter on the outside of the booklet.
fn place(page: &Added, n: usize, page_number: usize, size: (f64, f64), to_the_edge: bool) -> Vec<u8> {
    let smaller = size.0 / Paper::A5.sides().0;
    let (foot, outside) = (FOOT * smaller, OUTSIDE * smaller);
    let is_left = page_number.is_multiple_of(2);
    // Beside the binding.
    let inside = if to_the_edge { BINDING } else { MARGIN };
    let (shown, zoom, left, bottom) = match page.kind {
        Kind::Checklist => {
            let part = page.part;
            let room = (size.0 - MARGIN - inside, size.1 - MARGIN - foot);
            let zoom = (room.0 / part.width).min(room.1 / part.height);
            let from = if is_left { MARGIN } else { inside };
            let left = from + (room.0 - zoom * part.width) / 2.0 - zoom * part.left;
            (part, zoom, left, foot + (room.1 - zoom * part.height) / 2.0 - zoom * part.bottom)
        }
        Kind::Chart => {
            let (width, height) = page.size;
            let fitted = (size.0 / width).min(size.1 / height);
            let zoom = if (1.0 / TOLERANCE..=TOLERANCE).contains(&fitted) { 1.0 } else { fitted };
            let part = page.part;
            let whole = Part { left: 0.0, bottom: 0.0, width, height };
            if to_the_edge {
                // Its own white margins are smaller than what a print shop asks for.
                let room = (size.0 - outside - inside, size.1 - 2.0 * SAFE);
                let zoom = zoom.min(room.0 / part.width).min(room.1 / part.height);
                let from = if is_left { outside } else { size.0 - outside - zoom * part.width };
                let bottom = SAFE + (room.1 - zoom * part.height) / 2.0;
                (whole, zoom, from - zoom * part.left, bottom - zoom * part.bottom)
            } else {
                let left = if zoom * part.width + outside + MARGIN > size.0 {
                    (size.0 - zoom * width) / 2.0
                } else if is_left {
                    outside - zoom * part.left
                } else {
                    size.0 - outside - zoom * (part.left + part.width)
                };
                (whole, zoom, left, (size.1 - zoom * height) / 2.0)
            }
        }
    };
    let mut drawing = format!(
        "q {zoom:.6} 0 0 {zoom:.6} {} {} cm {} {} {} {} re W n /Page{n} Do Q\n",
        number(left),
        number(bottom),
        number(shown.left),
        number(shown.bottom),
        number(shown.width),
        number(shown.height),
    )
    .into_bytes();
    let badge = Badge { text: &page.mark, font: Font::Bold, size: MARK_SIZE * smaller, colour: page.kind.colour() };
    let mut canvas = Canvas::default();
    badge.draw(&mut canvas, if is_left { MARGIN } else { size.0 - MARGIN - badge.width() }, MARGIN);
    drawing.extend(canvas.into_content());
    drawing
}

/// A page without its white margins.
fn shown_part(file: &[u8], (width, height): (f64, f64)) -> Result<Part, Error> {
    let picture = Preview::open(Arc::new(file.to_vec()))?.overview(width.max(height))?;
    let whole = Part { left: 0.0, bottom: 0.0, width, height };
    let Some([left, top, right, bottom]) = inked(&picture) else { return Ok(whole) };
    let (across, up) = (width / picture.width as f64, height / picture.height as f64);
    Ok(Part {
        left: left as f64 * across,
        bottom: height - bottom as f64 * up,
        width: (right - left) as f64 * across,
        height: (bottom - top) as f64 * up,
    })
}

/// The pixels that are not white margin: left, top, right and bottom, the last two not included.
///
/// A coloured panel can have a tiny line beside it, such as a copyright: the panel is then what counts.
fn inked(picture: &Picture) -> Option<[usize; 4]> {
    /// Of a column or row of a panel, how much is not white.
    const PANEL: f64 = 0.25;
    /// Of everything drawn, how much may be beside the panel.
    const BESIDE: f64 = 0.005;
    const WHITE: u8 = 245;
    let (width, height) = (picture.width, picture.height);
    let is_ink = |x: usize, y: usize| picture.rgba[4 * (y * width + x)..][..3].iter().any(|part| *part < WHITE);
    let mut columns = vec![0_usize; width];
    let mut rows = vec![0_usize; height];
    for (y, row) in rows.iter_mut().enumerate() {
        for x in (0..width).filter(|&x| is_ink(x, y)) {
            columns[x] += 1;
            *row += 1;
        }
    }
    let ends = |counts: &[usize], least: usize| {
        let first = counts.iter().position(|count| *count >= least)?;
        Some((first, counts.iter().rposition(|count| *count >= least)? + 1))
    };
    let around = |least: [usize; 2]| {
        let ((left, right), (top, bottom)) = (ends(&columns, least[0])?, ends(&rows, least[1])?);
        Some([left, top, right, bottom])
    };
    let all: usize = rows.iter().sum();
    let panel =
        around([height, width].map(|length| (PANEL * length as f64) as usize)).filter(|[left, top, right, bottom]| {
            let inside: usize = (*top..*bottom).map(|y| (*left..*right).filter(|&x| is_ink(x, y)).count()).sum();
            (all - inside) as f64 <= BESIDE * all as f64
        });
    panel.or_else(|| around([1, 1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White, with black rectangles: left, top, right and bottom.
    fn picture(marks: &[[usize; 4]]) -> Picture {
        let (width, height) = (100, 150);
        let mut rgba = vec![255; 4 * width * height];
        for [left, top, right, bottom] in marks {
            for y in *top..*bottom {
                rgba[4 * (y * width + left)..4 * (y * width + right)].fill(0);
            }
        }
        Picture { width, height, rgba }
    }

    #[test]
    fn maps_over_two_pages_start_on_the_left() {
        let (one, two) = (Paper::A5, Paper::FacingA5);
        let [explained, blank] = [Page::Explanations, Page::Blank];
        let map = Page::Map;
        for (papers, pages) in [
            (&[one][..], vec![map(0), explained.clone()]),
            (&[two], vec![explained.clone(), map(0), map(0)]),
            (&[one, two], vec![map(0), map(1), map(1), explained.clone()]),
            (&[one, one, two], vec![map(0), map(1), explained.clone(), map(2), map(2)]),
            (&[two, one, two], vec![explained.clone(), map(0), map(0), map(1), blank.clone(), map(2), map(2)]),
        ] {
            let arranged = arranged(papers);
            assert_eq!(arranged, pages);
            assert_eq!(blanks(&arranged).count(), usize::from(pages.contains(&blank)));
        }
    }

    #[test]
    fn white_margins_are_cut_and_nothing_else() {
        let panel = [10, 15, 90, 140];
        // Alone, then with a tiny line beside it, then with something larger, which is not lost.
        assert_eq!(inked(&picture(&[panel])), Some(panel));
        assert_eq!(inked(&picture(&[panel, [4, 100, 6, 120]])), Some(panel));
        assert_eq!(inked(&picture(&[panel, [2, 20, 8, 60]])), Some([2, 15, 90, 140]));
        // Only text, without a panel.
        assert_eq!(inked(&picture(&[[20, 30, 60, 33], [20, 80, 70, 83]])), Some([20, 30, 70, 83]));
        assert_eq!(inked(&picture(&[])), None);
    }
}
