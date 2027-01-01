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
use crate::texts::Texts;

const TITLE_SIZE: f64 = 11.0;
const SIZE: f64 = 8.0;
/// Under a map that the chart does not let be taller, the letters grow into the room that is left, up to this.
const LARGEST: f64 = 13.0;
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
/// After each glide ratio.
const RATIO_GAP: f64 = 10.0;
const LONGEST_BAR: f64 = 60.0 * MM;

pub fn title(page: &PageSettings) -> String {
    let title = page.language.texts().title;
    if page.centre.name.is_empty() { title.to_owned() } else { format!("{title} - {}", page.centre.name) }
}

/// The legend explains everything on the map. Its height decides the room left for the map, so it is made first.
pub struct Legend {
    title_size: f64,
    /// Of the other texts, when they are not too long for it.
    size: f64,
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
    pub fn new(sheet: &ChartSheet, sites: &[&LandingSite], settings: &GlideSettings, page: &PageSettings) -> Self {
        let width = page.legend_width();
        let paragraphs = explanations(sheet, sites, &[(settings, page)]);
        let paragraphs = paragraphs.into_iter().map(|(font, text)| Paragraph::fitted(font, &text, width)).collect();
        Self::with(SIZE, paragraphs, page)
    }

    /// The same with larger letters, if there are some that keep it within this height.
    pub fn enlarged(
        self,
        most_height: f64,
        sheet: &ChartSheet,
        sites: &[&LandingSite],
        settings: &GlideSettings,
        page: &PageSettings,
    ) -> Self {
        let width = page.legend_width();
        let texts = explanations(sheet, sites, &[(settings, page)]);
        let sizes = (0..).map(|step| LARGEST - 0.25 * f64::from(step)).take_while(|&size| size > SIZE);
        sizes
            // The glide ratios are on one row with the scale.
            .filter(|&size| ratios_width(settings, page, size) + Font::Bold.width(&scale_of(page), size) <= width)
            .map(|size| {
                let paragraph = |(font, text): &(Font, String)| Paragraph {
                    font: *font,
                    size,
                    lines: wrapped(*font, text, size, width),
                };
                Self::with(size, texts.iter().map(paragraph).collect(), page)
            })
            .find(|larger| larger.height <= most_height && larger.paragraphs.iter().all(|text| text.fits(width)))
            .unwrap_or(self)
    }

    fn with(size: f64, paragraphs: Vec<Paragraph>, page: &PageSettings) -> Self {
        let zoom = size / SIZE;
        let title_room = page.legend_width() - bar_km(page.scale, LONGEST_BAR) * kilometre(page.scale) - GAP;
        let title_size = TITLE_SIZE * zoom;
        let rows = 1 + usize::from(page.draws_lines());
        let text: f64 = paragraphs.iter().map(|paragraph| paragraph.height(zoom)).sum();
        Self {
            title_size: title_size.min(title_size * title_room / Font::Bold.width(&title(page), title_size)),
            size,
            paragraphs,
            height: ((ABOVE + rows as f64 * ROW + BELOW) * zoom + text).max(LEAST_HEIGHT),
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
        let (size, zoom) = (self.size, self.size / SIZE);
        let row = ROW * zoom;
        let mut y = layout.bottom - ABOVE * zoom;
        canvas.fill_colour(BLACK);
        canvas.text(left, y, Font::Bold, self.title_size, &title(page));
        draw_bar(canvas, right - bar_km(page.scale, LONGEST_BAR) * kilometre(page.scale), y, page.scale, LONGEST_BAR);
        let scale = scale_of(page);
        canvas.text(right - Font::Bold.width(&scale, size), y - 3.5 * MM * zoom, Font::Bold, size, &scale);

        y -= row;
        let altitude = altitude_title(settings, page);
        canvas.text(left, y, Font::Bold, size, &altitude);
        let mut x = left + Font::Bold.width(&altitude, size) + GAP;
        for &ratio in settings.glide_ratios() {
            let text = ratio_text(page, ratio);
            canvas.fill_colour(ratio_colour(settings, ratio));
            canvas.text(x, y, Font::Bold, size, &text);
            x += Font::Bold.width(&text, size) + RATIO_GAP;
        }

        canvas.fill_colour(BLACK);
        y -= row;
        if page.draws_lines() {
            let title = line_title(settings, page, ruler);
            let room = page.legend_width() - SAMPLE_WIDTH - GAP;
            let size = size * (room / Font::Bold.width(&title, size)).min(1.0);
            canvas.text(left, y, Font::Bold, size, &title);
            ruler.draw_sample(canvas, left + Font::Bold.width(&title, size) + GAP, y + 0.35 * size);
            canvas.fill_colour(BLACK);
            y -= row;
        }
        for paragraph in &self.paragraphs {
            for (number, line) in paragraph.lines.iter().enumerate() {
                canvas.text(left, y - number as f64 * paragraph.line_height(), paragraph.font, paragraph.size, line);
            }
            y -= paragraph.height(zoom);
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

    fn fits(&self, width: f64) -> bool {
        self.lines.iter().all(|line| self.font.width(line, self.size) <= width)
    }

    /// With the other rows so many times as far apart as usual.
    fn height(&self, zoom: f64) -> f64 {
        ROW * zoom + (self.lines.len() - 1) as f64 * self.line_height()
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

/// Of the row with the glide ratios, and the space after each.
fn ratios_width(settings: &GlideSettings, page: &PageSettings, size: f64) -> f64 {
    let ratios =
        settings.glide_ratios().iter().map(|&ratio| Font::Bold.width(&ratio_text(page, ratio), size) + RATIO_GAP);
    Font::Bold.width(&altitude_title(settings, page), size) + GAP + ratios.sum::<f64>()
}

fn scale_of(page: &PageSettings) -> String {
    scale_text(page.scale, LONGEST_BAR)
}

pub fn altitude_title(settings: &GlideSettings, page: &PageSettings) -> String {
    let texts = page.language.texts();
    let text = if page.has_detours() { texts.detours.altitude } else { texts.altitude };
    fill(text, &[("unit", settings.unit().symbol().into())])
}

fn line_title(settings: &GlideSettings, page: &PageSettings, ruler: Ruler) -> String {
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

/// What the explanations call each of these maps: its scale, or its number when another one has that scale too.
struct Names {
    texts: &'static Texts,
    /// In the order of the maps.
    called: Vec<String>,
    are_scales: bool,
}

impl Names {
    fn new(maps: &[Drawing<'_>], texts: &'static Texts) -> Self {
        let are_scales = has_scales_apart(maps.iter().map(|(_, page)| page.scale));
        let name = |(n, (_, page)): (usize, &Drawing<'_>)| {
            if are_scales { format!("1:{}", in_thousands(page.scale)) } else { (n + 1).to_string() }
        };
        Self { texts, called: maps.iter().enumerate().map(name).collect(), are_scales }
    }

    /// Each text once, with the maps that it is about when it is not about all of them.
    fn grouped<T: PartialEq>(&self, texts: Vec<Option<T>>) -> Vec<(T, Option<Vec<&str>>)> {
        let mut groups: Vec<(T, Option<Vec<&str>>)> = Vec::new();
        for (text, name) in texts.into_iter().zip(&self.called) {
            let Some(text) = text else { continue };
            match groups.iter_mut().find(|(known, _)| *known == text) {
                Some((_, Some(names))) => names.push(name),
                _ => groups.push((text, Some(vec![name]))),
            }
        }
        if let [(_, names)] = &mut groups[..]
            && names.as_ref().is_some_and(|names| names.len() == self.called.len())
        {
            *names = None;
        }
        groups
    }

    /// With the maps in front.
    fn before(&self, text: String, names: Option<Vec<&str>>) -> String {
        let Some(names) = names else { return text };
        let template = match (names.len(), self.are_scales) {
            (1, true) => self.texts.of_scale,
            (1, false) => self.texts.of_map,
            _ => self.texts.of_maps,
        };
        fill(template, &[("names", names.join(", ").into()), ("text", text.into())])
    }

    /// With the maps behind.
    fn after(&self, text: String, names: Option<Vec<&str>>) -> String {
        let Some(names) = names else { return text };
        let name = |name: &&str| {
            if self.are_scales {
                (*name).to_owned()
            } else {
                fill(self.texts.map_number, &[("number", (*name).into())])
            }
        };
        format!("{text} ({})", names.iter().map(name).collect::<Vec<_>>().join(", "))
    }
}

/// Whether a scale is enough to know which of the maps of a booklet is meant.
pub fn has_scales_apart(scales: impl Iterator<Item = f64>) -> bool {
    let mut scales: Vec<f64> = scales.collect();
    scales.sort_by(f64::total_cmp);
    scales.windows(2).all(|pair| pair[0] < pair[1])
}

/// The instructions of the page with all the explanations of these maps.
pub fn draw_back(sheet: &ChartSheet, sites: &[&LandingSite], maps: &[Drawing<'_>], contents: &Contents) -> Vec<u8> {
    let Some(&(_, page)) = maps.first() else { return Vec::new() };
    let page_size = page.back_size();
    let margin = page.text_margin();
    let (width, height) = (page_size.0 - 2.0 * margin, page_size.1 - 2.0 * margin);
    let is_about_one_place = maps.iter().all(|(_, other)| other.centre.name == page.centre.name);
    let title = if is_about_one_place { title(page) } else { page.language.texts().title.to_owned() };
    let title_size = TITLE_SIZE.min(TITLE_SIZE * width / Font::Bold.width(&title, TITLE_SIZE));
    let mut texts = explanations(sheet, sites, maps);
    // Right before what is said about these lines.
    let lines = line_titles(maps);
    let sample = maps.iter().find(|(_, page)| page.draws_lines());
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
        if let (Some(last), Some((settings, page))) = (lines.last().filter(|_| n > 0 && n == sample_after), sample) {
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
fn line_titles(maps: &[Drawing<'_>]) -> Vec<String> {
    let Some((_, page)) = maps.first() else { return Vec::new() };
    let names = Names::new(maps, page.language.texts());
    let title = |(settings, page): &Drawing<'_>| {
        page.draws_lines().then(|| line_title(settings, page, Ruler::new(page.scale, settings)))
    };
    let titles = names.grouped(maps.iter().map(title).collect());
    titles.into_iter().map(|(title, of)| names.after(title, of)).collect()
}

fn warning(page: &PageSettings) -> &'static str {
    let texts = page.language.texts();
    match (&page.ground, page.airspace()) {
        (_, Some(_)) if page.has_detours() => texts.detours.warning_with_airspace,
        (Some(_), None) if page.has_detours() => texts.detours.warning_with_ground,
        (_, Some(_)) => texts.warning_with_airspace,
        (Some(_), None) => texts.warning_with_ground,
        (None, None) => texts.warning,
    }
}

/// All that must be known to read these maps, once for those that need the same words.
fn explanations(sheet: &ChartSheet, sites: &[&LandingSite], maps: &[Drawing<'_>]) -> Vec<(Font, String)> {
    let Some((_, first)) = maps.first() else { return Vec::new() };
    let texts = first.language.texts();
    let names = Names::new(maps, texts);
    // A list of what is said of each map, or not said of it.
    let each = |say: &dyn Fn(&Drawing<'_>) -> Option<String>| {
        let said = names.grouped(maps.iter().map(say).collect());
        said.into_iter().map(|(text, of)| (of.is_none(), names.before(text, of))).collect::<Vec<_>>()
    };
    let detours = |page: &PageSettings| page.has_detours().then_some(&texts.detours);

    let mut reading = margins(maps, &names);
    reading.extend(each(&|(_, page)| Some(detours(page).map_or(texts.between, |detours| detours.between).to_owned())));
    // Ground can be left outside the last circle that shows, and its altitude is too low there.
    reading.extend(each(&|(_, page)| {
        let is_cut = !page.overlap && !page.writes_whole_area();
        is_cut.then(|| detours(page).map_or(texts.beyond, |detours| detours.beyond).to_owned())
    }));
    reading.extend(each(&|(_, page)| page.off_map.then(|| texts.off_map.to_owned())));
    // What is only about some maps stands apart, or the sentences after it would seem to be about them too.
    let (of_all, of_some): (Vec<_>, Vec<_>) = reading.into_iter().partition(|(is_of_all, _)| *is_of_all);
    let of_all: Vec<String> = of_all.into_iter().map(|(_, text)| text).collect();
    let mut rows = Vec::new();
    if !of_all.is_empty() {
        rows.push((Font::Regular, of_all.join(" ")));
    }
    let mut add = |font, said: Vec<(bool, String)>| rows.extend(said.into_iter().map(|(_, text)| (font, text)));
    add(Font::Regular, of_some);
    add(Font::Regular, each(&|(_, page)| page.draws_lines().then(|| texts.switch.to_owned())));
    add(
        Font::Regular,
        each(&|(_, page)| {
            let ground = page.ground.as_ref()?;
            let values = [("clearance", ground.clearance_m.into()), ("file", ground.name().into())];
            Some(fill(detours(page).map_or(texts.ground, |detours| detours.ground), &values))
        }),
    );
    add(
        Font::Regular,
        each(&|(_, page)| {
            let text = detours(page).map_or(texts.airspace, |detours| detours.airspace);
            page.airspace().map(|airspace| airspace_text(airspace, text))
        }),
    );
    add(Font::Bold, each(&|(_, page)| Some(warning(page).to_owned())));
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
    let values = [("sources", sources.join(", ").into()), ("date", first.created.into())];
    rows.push((Font::Regular, fill(texts.sites, &values)));
    rows
}

/// The margin above the field and the circles, and whether it is about all maps. Maps that differ only by their circles
/// share one sentence.
fn margins(maps: &[Drawing<'_>], names: &Names) -> Vec<(bool, String)> {
    let radii_of = |settings: &GlideSettings| {
        let radii: Vec<String> = settings.radii_km().iter().map(|&radius| short(radius)).collect();
        format!("{} km", radii.join(", "))
    };
    let margin = |(settings, page): &Drawing<'_>, radii: String| {
        let texts = page.language.texts();
        let text = if page.has_detours() { texts.detours.margin } else { texts.margin };
        fill(text, &[("margin", settings.margin_m().into()), ("radii", radii.into())])
    };
    let Some(first) = maps.first() else { return Vec::new() };
    let is_like_first = |(settings, page): &Drawing<'_>| {
        settings.margin_m() == first.0.margin_m() && page.has_detours() == first.1.has_detours()
    };
    if maps.iter().all(is_like_first) {
        let radii = names.grouped(maps.iter().map(|(settings, _)| Some(radii_of(settings))).collect());
        let radii: Vec<String> = radii.into_iter().map(|(radii, of)| names.after(radii, of)).collect();
        return vec![(true, margin(first, radii.join(" / ")))];
    }
    let said = names.grouped(maps.iter().map(|map| Some(margin(map, radii_of(map.0)))).collect());
    said.into_iter().map(|(text, of)| (of.is_none(), names.before(text, of))).collect()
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
    use crate::texts::Language;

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
            let back = String::from_utf8(draw_back(
                &sheet(),
                &sites.iter().collect::<Vec<_>>(),
                &[(&settings(), &page)],
                &Contents::default(),
            ))
            .unwrap();
            assert!((0..count).all(|number| back.contains(&format!("{number}.cup"))));
            let heights = back.lines().filter_map(|line| line.split_once(" Td")?.0.rsplit(' ').next()?.parse().ok());
            heights.fold(f64::INFINITY, f64::min)
        };
        assert!(lowest(1) >= page.paper.margin() && lowest(300) >= page.paper.margin());
    }

    #[test]
    fn what_differs_between_maps_says_which_ones_it_is_about() {
        let with_margin = |margin| GlideSettings::new(&[5.0, 10.0], &[10.0], margin, Unit::Metres).unwrap();
        let (low, high) = (with_margin(300.0), with_margin(500.0));
        let page = PageSettings {
            language: Language::French,
            paper: Paper::A5,
            overlap: false,
            middle_lines: false,
            ..page()
        };
        let texts_of = |maps: &[Drawing<'_>]| -> Vec<String> {
            explanations(&sheet(), &[], maps).into_iter().map(|(_, text)| text).collect()
        };
        let alone = texts_of(&[(&low, &page)]);
        // Several maps that need the same words have them once.
        assert_eq!(texts_of(&[(&low, &page), (&low, &page), (&low, &page)]), alone);

        let off_map = PageSettings { off_map: true, ..page.clone() };
        let larger = PageSettings { scale: 2.0 * page.scale, ..page.clone() };
        for (last, [one, two]) in [
            // The scale is not enough to know which map is meant.
            (&off_map, ["Cartes 1, 3 : Marge de 300 m", "Carte 2 : Marge de 500 m"]),
            (&larger, ["Marge de 300 m", "Marge de 500 m"]),
        ] {
            let maps = [(&low, &page), (&high, last), (&low, &page)];
            let maps = if last.off_map { &maps[..] } else { &maps[..2] };
            let texts = texts_of(maps);
            // Each apart from what is about all maps.
            assert!(texts[0].starts_with("Entre deux cercles") && !texts[0].contains("Marge"), "{texts:?}");
            for text in [one, two] {
                assert_eq!(texts.iter().filter(|line| line.contains(text)).count(), 1, "{text}: {texts:?}");
            }
            assert_eq!(texts.iter().any(|line| line.starts_with("Carte 2 : Flèche")), last.off_map);
            assert_eq!(
                texts.iter().filter(|line| line.starts_with("Carte au 1:")).count(),
                if last.off_map { 0 } else { 2 }
            );
        }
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
    fn larger_letters_take_the_room_under_a_small_chart() {
        for (scale, grows) in [(250_000.0, false), (500_000.0, true)] {
            let page = PageSettings { landscape: false, scale, ..page() };
            let usual = Legend::new(&sheet(), &[], &settings(), &page);
            let usual_height = usual.height;
            let room = Layout::new(&page, &sheet(), usual_height).room_under(&page);
            assert_eq!(room > usual_height + 1.0, grows);
            let legend = usual.enlarged(room, &sheet(), &[], &settings(), &page);
            assert_eq!(legend.size > SIZE, grows, "{}", legend.size);
            assert!(legend.height <= room.max(usual_height));
            // The map keeps its size.
            let height = |legend_height| Layout::new(&page, &sheet(), legend_height).height;
            assert!((height(legend.height) - height(usual_height)).abs() < 1e-6);
        }
    }

    #[test]
    fn thousands_are_apart() {
        for (value, text) in [(250_000.0, "250 000"), (1_000_000.0, "1 000 000"), (500.0, "500")] {
            assert_eq!(in_thousands(value), text);
        }
    }
}
