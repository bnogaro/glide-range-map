use super::labels::Badge;
use super::layout::{Layout, PageSettings};
use super::ruler::{Ruler, SAMPLE_WIDTH};
use super::{BLACK, ratio_colour};
use crate::airspace::{Airspace, GROUPS};
use crate::canvas::{Canvas, Colour, MM, Paint};
use crate::charts::{ChartSheet, METRES_PER_POINT};
use crate::fonts::Font;
use crate::glide::GlideSettings;
use crate::messages::{Value, fill, short};
use crate::sites::LandingSite;

const TITLE_SIZE: f64 = 11.0;
const SIZE: f64 = 8.0;
/// Smaller letters are hard to read in flight: the text takes more lines instead.
const SMALLEST: f64 = 5.5;
const MOST_LINES: usize = 4;
const ROW: f64 = 3.6 * MM;
/// From the map to the foot of the title, and under the last row.
const ABOVE: f64 = 5.0 * MM;
const BELOW: f64 = 0.4 * MM;
const LEAST_HEIGHT: f64 = 27.0 * MM;
/// Of the letters on the back, where there is room.
const BACK_SIZE: f64 = 9.0;
/// Between two paragraphs of the back, and from line to line, in sizes of the letters.
const BACK_GAP: f64 = 0.6;
pub const LINE: f64 = 1.15;
/// From row to row of the contents, in sizes of the letters.
const ENTRY: f64 = 1.5;
/// For the number of an entry, in sizes of the letters.
const MARK_ROOM: f64 = 2.2;
const COLUMN_GAP: f64 = 6.0 * MM;
const GAP: f64 = 6.0;
const LONGEST_BAR: f64 = 60.0 * MM;

pub fn title(page: &PageSettings) -> String {
    let title = page.language.texts().title;
    if page.centre.name.is_empty() { title.to_owned() } else { format!("{title} - {}", page.centre.name) }
}

/// The legend explains everything on the map. Its height decides the room left for the map, so it is made first.
pub struct Legend {
    title_size: f64,
    paragraphs: Vec<Paragraph>,
    /// In points.
    pub height: f64,
}

struct Paragraph {
    font: Font,
    size: f64,
    lines: Vec<String>,
}

impl Legend {
    pub fn new(sheet: &ChartSheet, sites: &[LandingSite], settings: &GlideSettings, page: &PageSettings) -> Self {
        let width = page.legend_width();
        let title_room = width - bar_km(page.scale, LONGEST_BAR) * kilometre(page.scale) - GAP;
        let paragraphs: Vec<Paragraph> = explanations(sheet, sites, (settings, page), &[])
            .into_iter()
            .map(|(font, text)| Paragraph::fitted(font, &text, width))
            .collect();
        let rows = 1 + usize::from(page.draws_lines());
        let text: f64 = paragraphs.iter().map(Paragraph::height).sum();
        Self {
            title_size: TITLE_SIZE.min(TITLE_SIZE * title_room / Font::Bold.width(&title(page), TITLE_SIZE)),
            paragraphs,
            height: (ABOVE + rows as f64 * ROW + text + BELOW).max(LEAST_HEIGHT),
        }
    }

    pub fn draw(
        &self,
        canvas: &mut Canvas,
        layout: &Layout,
        settings: &GlideSettings,
        page: &PageSettings,
        ruler: Ruler,
    ) {
        let (left, right) = (layout.left, layout.left + page.legend_width());
        let mut y = layout.bottom - ABOVE;
        canvas.fill_colour(BLACK);
        canvas.text(left, y, Font::Bold, self.title_size, &title(page));
        draw_bar(canvas, right - bar_km(page.scale, LONGEST_BAR) * kilometre(page.scale), y, page.scale, LONGEST_BAR);
        let scale = scale_text(page.scale, LONGEST_BAR);
        canvas.text(right - Font::Bold.width(&scale, SIZE), y - 3.5 * MM, Font::Bold, SIZE, &scale);

        y -= ROW;
        let altitude = altitude_title(settings, page);
        canvas.text(left, y, Font::Bold, SIZE, &altitude);
        let mut x = left + Font::Bold.width(&altitude, SIZE) + GAP;
        for &ratio in settings.glide_ratios() {
            let text = ratio_text(page, ratio);
            canvas.fill_colour(ratio_colour(settings, ratio));
            canvas.text(x, y, Font::Bold, SIZE, &text);
            x += Font::Bold.width(&text, SIZE) + 10.0;
        }

        canvas.fill_colour(BLACK);
        y -= ROW;
        if page.draws_lines() {
            let title = line_title(settings, page, ruler);
            let room = page.legend_width() - SAMPLE_WIDTH - GAP;
            let size = SIZE * (room / Font::Bold.width(&title, SIZE)).min(1.0);
            canvas.text(left, y, Font::Bold, size, &title);
            ruler.draw_sample(canvas, left + Font::Bold.width(&title, size) + GAP, y + 0.35 * SIZE);
            canvas.fill_colour(BLACK);
            y -= ROW;
        }
        for paragraph in &self.paragraphs {
            for (number, line) in paragraph.lines.iter().enumerate() {
                canvas.text(left, y - number as f64 * paragraph.line_height(), paragraph.font, paragraph.size, line);
            }
            y -= paragraph.height();
        }
    }
}

impl Paragraph {
    /// On as few lines as letters that can still be read allow, and then as large as they can be.
    fn fitted(font: Font, text: &str, width: f64) -> Self {
        let size = SIZE * (width / font.width(text, SIZE)).min(1.0);
        if size >= SMALLEST {
            return Self { font, size, lines: vec![text.to_owned()] };
        }
        let sizes = || (0..).map(|step| SIZE - 0.25 * f64::from(step)).take_while(|&size| size >= SMALLEST);
        let fits = |lines: &[String], size| lines.iter().all(|line| font.width(line, size) <= width);
        for most in 2..=MOST_LINES {
            for size in sizes() {
                let lines = wrapped(font, text, size, width);
                if lines.len() <= most && fits(&lines, size) {
                    return Self { font, size, lines };
                }
            }
        }
        // A list of many files or zones: it must not take the place of the map.
        let mut size = SMALLEST;
        loop {
            let lines = wrapped(font, text, size, width);
            if lines.len() <= MOST_LINES && fits(&lines, size) {
                return Self { font, size, lines };
            }
            size *= 0.95;
        }
    }

    fn line_height(&self) -> f64 {
        LINE * self.size
    }

    fn height(&self) -> f64 {
        ROW + (self.lines.len() - 1) as f64 * self.line_height()
    }
}

pub fn wrapped(font: Font, text: &str, size: f64, width: f64) -> Vec<String> {
    // French has a space before a colon, which still stays with its word.
    let mut words: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match words.last_mut() {
            Some(last) if word == ":" => last.push_str(" :"),
            _ => words.push(word.to_owned()),
        }
    }
    let mut lines: Vec<String> = Vec::new();
    for word in words {
        if let Some(line) = lines.last_mut() {
            let longer = format!("{line} {word}");
            if font.width(&longer, size) <= width {
                *line = longer;
                continue;
            }
        }
        lines.push(word);
    }
    lines
}

pub fn altitude_title(settings: &GlideSettings, page: &PageSettings) -> String {
    let texts = page.language.texts();
    let text = if page.has_detours() { texts.detours.altitude } else { texts.altitude };
    fill(text, &[("unit", settings.unit().symbol().into())])
}

pub fn line_title(settings: &GlideSettings, page: &PageSettings, ruler: Ruler) -> String {
    let (step, long) = (ruler.step.to_string().into(), ruler.long_step().to_string().into());
    let unit = settings.unit().symbol().into();
    let values = [("unit", unit), ("ratio", settings.line_ratio().into()), ("step", step), ("long", long)];
    fill(page.language.texts().line, &values)
}

pub fn ratio_text(page: &PageSettings, ratio: f64) -> String {
    format!("{} = {} {}", short(ratio), page.language.texts().ratio, short(ratio))
}

/// The other pages of a booklet, for its explanations.
#[derive(Default)]
pub struct Contents {
    /// About the charts of the airfields.
    pub note: Option<String>,
    /// Whether the lines between sites are explained here, because the keys of the maps do not.
    pub has_line_titles: bool,
    /// What there is, in its order.
    pub entries: Vec<Entry>,
}

/// One thing in a booklet, with the number or letter that is on its pages.
pub struct Entry {
    pub mark: String,
    pub name: String,
    pub colour: Colour,
}

impl Entry {
    fn badge(&self, size: f64) -> Badge<'_> {
        Badge { text: &self.mark, font: Font::Bold, size, colour: self.colour }
    }
}

/// How one of the maps of a booklet is drawn.
pub type Drawing<'a> = (&'a GlideSettings, &'a PageSettings);

/// The instructions of the page with all the explanations of a map, and of the others in its booklet.
pub fn draw_back(
    sheet: &ChartSheet,
    sites: &[LandingSite],
    (settings, page): Drawing<'_>,
    others: &[Drawing<'_>],
    contents: &Contents,
) -> Vec<u8> {
    let page_size = page.back_size();
    let margin = page.text_margin();
    let (width, height) = (page_size.0 - 2.0 * margin, page_size.1 - 2.0 * margin);
    let title = title(page);
    let title_size = TITLE_SIZE.min(TITLE_SIZE * width / Font::Bold.width(&title, TITLE_SIZE));
    let mut texts = explanations(sheet, sites, (settings, page), others);
    // Right before what is said about these lines.
    let lines = if contents.has_line_titles { line_titles((settings, page), others) } else { Vec::new() };
    let sample_after = lines.len();
    texts.splice(1..1, lines.into_iter().map(|title| (Font::Bold, title)));
    texts.extend(contents.note.iter().map(|note| (Font::Bold, note.clone())));
    let entries = &contents.entries;
    // In two columns, under their title and an empty row.
    let rows = if entries.is_empty() { 0 } else { 2 + entries.len().div_ceil(2) };
    let column = (width - COLUMN_GAP) / 2.0;
    let mut size = BACK_SIZE;
    // A list of many files or zones needs smaller letters to stay on the page.
    let paragraphs = loop {
        let mut paragraphs: Vec<(Font, Vec<String>)> =
            texts.iter().map(|(font, text)| (*font, wrapped(*font, text, size, width))).collect();
        if sample_after > 0 {
            let (font, lines) = &mut paragraphs[sample_after];
            if lines.last().is_none_or(|last| font.width(last, size) + GAP + SAMPLE_WIDTH > width) {
                lines.push(String::new());
            }
        }
        let lines: usize = paragraphs.iter().map(|(_, lines)| lines.len()).sum();
        let used = TITLE_SIZE + (LINE * lines as f64 + BACK_GAP * paragraphs.len() as f64 + ENTRY * rows as f64) * size;
        let fits = |(font, lines): &(Font, Vec<String>)| lines.iter().all(|line| font.width(line, size) <= width);
        let is_short = |entry: &Entry| MARK_ROOM * size + Font::Regular.width(&entry.name, size) <= column;
        if used <= height && paragraphs.iter().all(fits) && entries.iter().all(is_short) {
            break paragraphs;
        }
        size *= 0.95;
    };
    let mut canvas = Canvas::default();
    canvas.fill_colour(BLACK);
    let mut y = page_size.1 - margin - TITLE_SIZE;
    canvas.text(margin, y, Font::Bold, title_size, &title);
    for (n, (font, lines)) in paragraphs.iter().enumerate() {
        y -= BACK_GAP * size;
        for line in lines {
            y -= LINE * size;
            canvas.text(margin, y, *font, size, line);
        }
        if let Some(last) = lines.last().filter(|_| n > 0 && n == sample_after) {
            // Alone on its row, it goes a little lower: the long bars are higher than letters.
            let (after, up) = if last.is_empty() { (0.0, 0.0) } else { (font.width(last, size) + GAP, 0.35) };
            Ruler::new(page.scale, settings).draw_sample(&mut canvas, margin + after, y + up * size);
            canvas.fill_colour(BLACK);
        }
    }
    if rows > 0 {
        y -= 2.0 * ENTRY * size;
        canvas.text(margin, y, Font::Bold, size, page.language.texts().contents);
    }
    for (n, entry) in entries.iter().enumerate() {
        let (side, row) = (n / (rows - 2), n % (rows - 2));
        let left = margin + side as f64 * (column + COLUMN_GAP);
        let y = y - ENTRY * size * (row + 1) as f64;
        entry.badge(size).draw(&mut canvas, left, y - 0.2 * size);
        canvas.fill_colour(BLACK);
        canvas.text(left + MARK_ROOM * size, y, Font::Regular, size, &entry.name);
    }
    canvas.into_content()
}

/// What the bars of the lines between sites mean, for each map where they mean something else.
fn line_titles((settings, page): Drawing<'_>, others: &[Drawing<'_>]) -> Vec<String> {
    if !page.draws_lines() {
        return Vec::new();
    }
    let title = |(settings, page): &Drawing<'_>| line_title(settings, page, Ruler::new(page.scale, settings));
    let first = title(&(settings, page));
    if others.iter().all(|other| title(other) == first) {
        return vec![first];
    }
    let of_map = |map: &Drawing<'_>| format!("{} (1:{})", title(map), in_thousands(map.1.scale));
    std::iter::once(&(settings, page)).chain(others).map(of_map).collect()
}

pub fn warning(page: &PageSettings) -> &'static str {
    let texts = page.language.texts();
    match (&page.ground, page.airspace()) {
        (_, Some(_)) if page.has_detours() => texts.detours.warning_with_airspace,
        (Some(_), None) if page.has_detours() => texts.detours.warning_with_ground,
        (_, Some(_)) => texts.warning_with_airspace,
        (Some(_), None) => texts.warning_with_ground,
        (None, None) => texts.warning,
    }
}

fn explanations(
    sheet: &ChartSheet,
    sites: &[LandingSite],
    (settings, page): Drawing<'_>,
    others: &[Drawing<'_>],
) -> Vec<(Font, String)> {
    let texts = page.language.texts();
    let (ground, airspace) = (page.ground.as_ref(), page.airspace());
    let detours = page.has_detours().then_some(&texts.detours);

    let radii_of = |settings: &GlideSettings| {
        let radii: Vec<String> = settings.radii_km().iter().map(|&radius| short(radius)).collect();
        format!("{} km", radii.join(", "))
    };
    let radii = if others.iter().all(|(other, _)| other.radii_km() == settings.radii_km()) {
        radii_of(settings)
    } else {
        let of_map =
            |(settings, page): &Drawing<'_>| format!("{} (1:{})", radii_of(settings), in_thousands(page.scale));
        std::iter::once(&(settings, page)).chain(others).map(of_map).collect::<Vec<_>>().join(" / ")
    };
    let margin = fill(
        detours.map_or(texts.margin, |detours| detours.margin),
        &[("margin", settings.margin_m().into()), ("radii", radii.into())],
    );
    let mut reading = vec![margin.as_str(), detours.map_or(texts.between, |detours| detours.between)];
    // Ground can be left outside the last circle that shows, and its altitude is too low there.
    if !page.overlap && !page.writes_whole_area() {
        reading.push(detours.map_or(texts.beyond, |detours| detours.beyond));
    }
    if page.off_map {
        reading.push(texts.off_map);
    }
    let mut rows = vec![(Font::Regular, reading.join(" "))];
    if page.draws_lines() {
        rows.push((Font::Regular, texts.switch.to_owned()));
    }
    if let Some(ground) = ground {
        let values = [("clearance", ground.clearance_m.into()), ("file", ground.name().into())];
        rows.push((Font::Regular, fill(detours.map_or(texts.ground, |detours| detours.ground), &values)));
    }
    if let Some(airspace) = airspace {
        rows.push((Font::Regular, airspace_text(airspace, detours.map_or(texts.airspace, |detours| detours.airspace))));
    }
    rows.push((Font::Bold, warning(page).to_owned()));
    let mut values = vec![("title", Value::from(sheet.title.as_str())), ("credit", sheet.credit.as_str().into())];
    let chart = sheet.valid_from.map_or(texts.placed, |date| {
        values.push(("date", date.into()));
        texts.chart
    });
    rows.push((Font::Regular, fill(chart, &values)));
    let mut sources: Vec<&str> =
        sites.iter().map(|site| site.source.as_str()).filter(|name| !name.is_empty()).collect();
    sources.sort_unstable();
    sources.dedup();
    let values = [("sources", sources.join(", ").into()), ("date", page.created.into())];
    rows.push((Font::Regular, fill(texts.sites, &values)));
    rows
}

fn airspace_text(airspace: &Airspace, text: &str) -> String {
    let mut zones: Vec<&str> = airspace.allowed_zones.iter().map(String::as_str).collect();
    zones.sort_unstable();
    zones.dedup();
    let groups = GROUPS.into_iter().filter(|group| airspace.allowed.iter().any(|allowed| allowed == group));
    let allowed: Vec<&str> = groups.chain(zones).collect();
    let allowed = if allowed.is_empty() { "-".to_owned() } else { allowed.join(", ") };
    fill(text, &[("allowed", allowed.into()), ("file", airspace.name().into()), ("qnh", airspace.qnh_hpa.into())])
}

/// One kilometre on the page.
pub fn kilometre(scale: f64) -> f64 {
    1000.0 / (scale * METRES_PER_POINT)
}

/// How long the bar is on the ground: 10 km, or less where that would be longer than this on the page.
pub fn bar_km(scale: f64, longest: f64) -> f64 {
    [10.0, 5.0, 2.0].into_iter().find(|km| km * kilometre(scale) <= longest).unwrap_or(1.0)
}

pub fn scale_text(scale: f64, longest: f64) -> String {
    format!("{} km   1:{}", short(bar_km(scale, longest)), in_thousands(scale))
}

pub fn draw_bar(canvas: &mut Canvas, left: f64, y: f64, scale: f64, longest: f64) {
    let part = bar_km(scale, longest) / 5.0 * kilometre(scale);
    canvas.line_width(0.6);
    canvas.line_colour(BLACK);
    for number in 0..5 {
        canvas.fill_colour(if number % 2 == 0 { BLACK } else { Colour::WHITE });
        canvas.rectangle(left + f64::from(number) * part, y, part, 1.5 * MM, Paint::Both);
    }
    canvas.fill_colour(BLACK);
}

/// A whole number with a space between thousands.
pub fn in_thousands(value: f64) -> String {
    let digits = format!("{value:.0}");
    let groups: Vec<&str> =
        digits.as_bytes().rchunks(3).rev().map(|group| std::str::from_utf8(group).unwrap_or("")).collect();
    groups.join(" ")
}

#[cfg(test)]
mod tests {
    use super::super::layout::Paper;
    use super::super::layout::tests::{page, sheet};
    use super::*;
    use crate::glide::Unit;
    use crate::sites::SiteKind;

    fn settings() -> GlideSettings {
        GlideSettings::new(&[5.0, 10.0, 20.0], &[10.0, 20.0, 30.0], 300.0, Unit::Feet).unwrap()
    }

    #[test]
    fn a_long_text_takes_more_lines_and_loses_no_word() {
        let zones = |count: usize| vec!["LF-R46N1 CORBIERES"; count].join(", ");
        let mut most = 0;
        for text in ["short".to_owned(), zones(8), zones(16), zones(100), "x".repeat(400)] {
            let Paragraph { font, size, lines } = Paragraph::fitted(Font::Regular, &text, 374.0);
            assert_eq!(lines.join(" "), text);
            assert!(lines.iter().all(|line| font.width(line, size) <= 374.0 + 1e-6));
            assert!(lines.len() <= MOST_LINES);
            // Only a text too long for the page is smaller.
            assert!(size >= SMALLEST || text.len() >= 400, "{size}");
            most = most.max(lines.len());
        }
        assert_eq!(most, MOST_LINES);
    }

    #[test]
    fn no_line_starts_with_a_colon() {
        let text = "Sur la ligne : une barre";
        for width in 20..100 {
            let lines = wrapped(Font::Regular, text, SIZE, f64::from(width));
            assert_eq!(lines.join(" "), text);
            assert!(lines.iter().all(|line| !line.starts_with(':')), "{lines:?}");
        }
    }

    #[test]
    fn the_back_holds_any_number_of_files() {
        let page = PageSettings { paper: Paper::A5, ..page() };
        let lowest = |count: usize| {
            let site = |number: usize| LandingSite {
                name: "Nord".to_owned(),
                code: String::new(),
                lat: 43.5,
                lon: 2.0,
                elevation_m: None,
                kind: SiteKind::Outlanding,
                description: String::new(),
                source: format!("sites number {number}.cup"),
            };
            let sites: Vec<LandingSite> = (0..count).map(site).collect();
            let back = String::from_utf8(draw_back(&sheet(), &sites, (&settings(), &page), &[], &Contents::default()))
                .unwrap();
            assert!((0..count).all(|number| back.contains(&format!("{number}.cup"))));
            let heights = back.lines().filter_map(|line| line.split_once(" Td")?.0.rsplit(' ').next()?.parse().ok());
            heights.fold(f64::INFINITY, f64::min)
        };
        assert!(lowest(1) >= page.paper.margin() && lowest(300) >= page.paper.margin());
    }

    #[test]
    fn the_scale_bar_leaves_room_for_the_title() {
        for (scale, km) in [(500_000.0, 10.0), (250_000.0, 10.0), (125_000.0, 5.0), (50_000.0, 2.0), (10_000.0, 1.0)] {
            assert_eq!(bar_km(scale, LONGEST_BAR), km);
        }
        let mut page = PageSettings { paper: Paper::A4, landscape: false, scale: 125_000.0, ..page() };
        page.centre.name = "A site with a name that is much longer than the page is wide".to_owned();
        let legend = Legend::new(&sheet(), &[], &settings(), &page);
        let right = Font::Bold.width(&title(&page), legend.title_size);
        assert!(right + 5.0 * kilometre(page.scale) < page.legend_width());
    }

    #[test]
    fn thousands_are_apart() {
        for (value, text) in [(250_000.0, "250 000"), (1_000_000.0, "1 000 000"), (500.0, "500")] {
            assert_eq!(in_thousands(value), text);
        }
    }
}
