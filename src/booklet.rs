//! A booklet of A5 pages for the flight: the map, the charts of its airfields, then the user's own checklists.

use std::path::PathBuf;
use std::sync::Arc;

use rayon::prelude::*;

use crate::canvas::{Canvas, Colour, MM, number};
use crate::fonts::Font;
use crate::internet::Internet;
use crate::messages::{Error, Message, fill};
use crate::pdf::{Binding, Leaf, Pages, bind};
use crate::preview::{Paper as Preview, Picture};
use crate::render::{
    Badge, CHART_NUMBER, Contents, Drawn, Entry, INNER_MARGIN, MapRequest, Paper, back_of, draw_map, sites_in_frame,
};
use crate::vac::{Cycle, code_of, read_chart, read_codes};

const PAGE: (f64, f64) = (148.0 * MM, 210.0 * MM);
/// White around a checklist: what most printers need. Its letter is under it.
const MARGIN: f64 = 5.0 * MM;
const FOOT: f64 = 12.5 * MM;
const MARK_SIZE: f64 = 17.0;
/// White on the outside of a chart, where its number is. The rest of its white is for the binding.
const OUTSIDE: f64 = 14.0 * MM;
/// Paper cut by hand and rounded sizes: no reason to make a chart smaller.
const TOLERANCE: f64 = 1.02;

/// What a booklet has besides its map.
#[derive(Clone, Copy, Debug)]
pub struct Extras<'a> {
    /// Every page of the charts of an airfield, instead of only its first landing chart.
    pub all_vac_pages: bool,
    pub checklists: &'a [PathBuf],
}

pub struct Booklet {
    pub pdf: Vec<u8>,
    pub pages: usize,
    /// For the user.
    pub warnings: Vec<Message>,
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
    /// Keeps its scale, and only moves aside.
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

/// The whole booklet, or an error: never one that lacks a chart without a word.
pub fn make_booklet(request: &MapRequest<'_>, extras: Extras<'_>, internet: &dyn Internet) -> Result<Booklet, Error> {
    // First, because they are the most likely to fail.
    let mut added = Vec::new();
    for (n, path) in extras.checklists.iter().enumerate() {
        let title = path.file_stem().unwrap_or_default().to_string_lossy().replace('_', " ");
        let pages = &mut Pages::open(path)?;
        for page in 0..pages.sizes.len() {
            added.push(add(pages, page, (letter(n), title.clone()), Kind::Checklist)?);
        }
    }
    let Charts { pages: mut charts, numbers, note, warnings: chart_warnings } = charts(request, extras, internet)?;
    charts.append(&mut added);
    let added = charts;

    let drawn = draw_map(request, &numbers)?;
    let mut warnings = drawn.warnings.clone();
    warnings.extend(chart_warnings);
    let first = if request.page.paper == Paper::FacingA5 { 4 } else { 3 };
    // Pages of the same thing follow each other.
    let entries = added
        .chunk_by(|one, other| one.mark == other.mark)
        .map(|pages| Entry {
            mark: pages[0].mark.clone(),
            name: pages[0].title.clone(),
            colour: pages[0].kind.colour(),
        })
        .collect();
    let back = back_of(request, &Contents { note, entries });
    let pdf = write(&drawn, request.page.paper, &back, &added, first)
        .ok_or_else(|| Error::plain("a page of the booklet could not be written"))?;
    Ok(Booklet { pdf, pages: first - 1 + added.len(), warnings })
}

fn add(pages: &mut Pages, number: usize, (mark, title): (String, String), kind: Kind) -> Result<Added, Error> {
    let file = pages.extract(number, "").ok_or_else(|| Error::plain("a page of the booklet could not be read"))?;
    let size = pages.sizes[number];
    let part = shown_part(&file, size)?;
    Ok(Added { mark, title, file, size, part, kind })
}

/// A, B, C... Few people have more checklists than there are letters: then A2, B2...
fn letter(n: usize) -> String {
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

fn charts(request: &MapRequest<'_>, extras: Extras<'_>, internet: &dyn Internet) -> Result<Charts, Error> {
    let mut sites = sites_in_frame(request)?;
    sites.retain(|site| code_of(site).is_some());
    sites.sort_by(|one, other| one.code.cmp(&other.code));
    sites.dedup_by(|one, other| code_of(one) == code_of(other));
    let mut charts = Charts { pages: Vec::new(), numbers: Vec::new(), note: None, warnings: Vec::new() };
    if sites.is_empty() {
        return Ok(charts);
    }
    let cycle = Cycle::on(request.page.created);
    let codes = read_codes(internet, cycle)?;
    let (there, without): (Vec<_>, Vec<_>) =
        sites.into_iter().partition(|site| code_of(site).is_some_and(|code| codes.iter().any(|known| known == code)));
    let about = |template, site: &str| Message::new(template, vec![("site", site.into())]);
    charts.warnings.extend(without.iter().map(|site| about("{site}: the SIA has no VAC chart of it", &site.name)));
    let read: Vec<_> = there
        .par_iter()
        .map(|site| read_chart(internet, cycle, code_of(site).unwrap_or_default()))
        .collect::<Result<_, _>>()?;
    for (n, (site, mut chart)) in there.iter().zip(read).enumerate() {
        let number = (n + 1).to_string();
        if chart.landing.is_none() && !extras.all_vac_pages {
            let template =
                "{site}: no page says that it is a landing chart, so the first page of its VAC chart is used";
            charts.warnings.push(about(template, &site.name));
        }
        let wanted = if extras.all_vac_pages {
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
        let texts = request.page.language.texts();
        let force = fill(texts.vac, &[("from", cycle.from.into()), ("until", cycle.until.into())]);
        let only = (!extras.all_vac_pages).then_some(texts.vac_first);
        charts.note = Some([Some(force.as_str()), only].into_iter().flatten().collect::<Vec<_>>().join(" "));
    }
    Ok(charts)
}

fn write(drawn: &Drawn, paper: Paper, back: &[u8], added: &[Added], first: usize) -> Option<Vec<u8>> {
    // A map over two pages is written once, and each page shows its half.
    let half = drawn.layout.page_size.0 / 2.0;
    let left = window(0.0, half);
    let right = format!("1 0 0 1 {} 0 cm {}", number(INNER_MARGIN - half), window(half, half));
    let pages: Vec<Vec<u8>> = added.iter().enumerate().map(|(n, page)| place(page, n, first + n)).collect();
    let mut streams: Vec<&[u8]> = vec![drawn.under.as_bytes(), &drawn.drawing, back, left.as_bytes(), right.as_bytes()];
    streams.extend(pages.iter().map(Vec::as_slice));
    let mut leaves =
        if paper == Paper::FacingA5 { vec![vec![2], vec![3, 0, 1], vec![4, 0, 1]] } else { vec![vec![0, 1], vec![2]] };
    leaves.extend((5..streams.len()).map(|stream| vec![stream]));
    let leaves: Vec<Leaf> = leaves.into_iter().map(|streams| Leaf { size: PAGE, streams }).collect();
    let files: Vec<&[u8]> = added.iter().map(|page| page.file.as_slice()).collect();
    bind(
        &drawn.chart,
        &Binding { title: &drawn.title, font: drawn.font, added: &files, streams: &streams, leaves: &leaves },
    )
}

/// Instructions that hide what is beside this part of the map.
fn window(left: f64, width: f64) -> String {
    format!("{} 0 {} {} re W n\n", number(left), number(width), number(PAGE.1))
}

/// Instructions that draw an added page, with its number or letter on the outside of the booklet.
fn place(page: &Added, n: usize, page_number: usize) -> Vec<u8> {
    let is_left = page_number.is_multiple_of(2);
    let (shown, zoom, left, bottom) = match page.kind {
        Kind::Checklist => {
            let part = page.part;
            let room = (PAGE.0 - 2.0 * MARGIN, PAGE.1 - MARGIN - FOOT);
            let zoom = (room.0 / part.width).min(room.1 / part.height);
            let left = (PAGE.0 - zoom * part.width) / 2.0 - zoom * part.left;
            (part, zoom, left, FOOT + (room.1 - zoom * part.height) / 2.0 - zoom * part.bottom)
        }
        Kind::Chart => {
            let (width, height) = page.size;
            let fitted = (PAGE.0 / width).min(PAGE.1 / height);
            let zoom = if (1.0 / TOLERANCE..=TOLERANCE).contains(&fitted) { 1.0 } else { fitted };
            let part = page.part;
            let left = if zoom * part.width + OUTSIDE + MARGIN > PAGE.0 {
                (PAGE.0 - zoom * width) / 2.0
            } else if is_left {
                OUTSIDE - zoom * part.left
            } else {
                PAGE.0 - OUTSIDE - zoom * (part.left + part.width)
            };
            (Part { left: 0.0, bottom: 0.0, width, height }, zoom, left, (PAGE.1 - zoom * height) / 2.0)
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
    let badge = Badge { text: &page.mark, font: Font::Bold, size: MARK_SIZE, colour: page.kind.colour() };
    let mut canvas = Canvas::default();
    badge.draw(&mut canvas, if is_left { MARGIN } else { PAGE.0 - MARGIN - badge.width() }, MARGIN);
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
