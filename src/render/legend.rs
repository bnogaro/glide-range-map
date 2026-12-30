use super::layout::{Layout, PAGE_MARGIN, PageSettings};
use super::lines::{LINE_WIDTH, LineColours};
use super::{BLACK, ratio_colour};
use crate::airspace::{Airspace, GROUPS};
use crate::canvas::{Canvas, Colour, MM, Paint};
use crate::charts::{ChartSheet, METRES_PER_POINT};
use crate::fonts::Font;
use crate::glide::{GlideSettings, printed_altitude};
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
const LINE: f64 = 1.15;
const GAP: f64 = 6.0;
const COLOUR_BOX: f64 = 16.0;
const LONGEST_BAR: f64 = 60.0 * MM;

pub fn title(page: &PageSettings) -> String {
    let title = page.language.texts().title;
    if page.centre.name.is_empty() { title.to_owned() } else { format!("{title} - {}", page.centre.name) }
}

/// The legend explains everything on the map. Its height decides the room left for the map, so it is made first.
pub struct Legend {
    title_size: f64,
    /// Whether the glide ratios, and the colours of the lines, are under their title instead of beside it.
    ratios_under: bool,
    colours_under: bool,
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
        let title_room = width - bar_km(page.scale) * kilometre(page.scale) - GAP;
        let ratios: f64 = settings.glide_ratios().iter().map(|&ratio| ratio_width(&ratio_text(page, ratio))).sum();
        let ratios_under =
            Font::Bold.width(&altitude_title(settings, page), SIZE) + GAP + ratios + scale_width(page.scale) > width;
        let colours_under = !page.overlap
            && Font::Bold.width(&line_title(settings, page), SIZE) + most_colours(sites, settings) > width;
        let on_back = page.paper.explains_on_back();
        // What nobody may miss stays beside the map.
        let texts = if on_back {
            let back = page.language.texts().back.to_owned();
            vec![(Font::Bold, warning(page).to_owned()), (Font::Regular, back)]
        } else {
            explanations(sheet, sites, settings, page)
        };
        let paragraphs: Vec<Paragraph> =
            texts.into_iter().map(|(font, text)| Paragraph::fitted(font, &text, width)).collect();
        let rows = 1 + usize::from(ratios_under) + usize::from(!page.overlap) + usize::from(colours_under);
        let text: f64 = paragraphs.iter().map(Paragraph::height).sum();
        Self {
            title_size: TITLE_SIZE.min(TITLE_SIZE * title_room / Font::Bold.width(&title(page), TITLE_SIZE)),
            ratios_under,
            colours_under,
            paragraphs,
            height: (ABOVE + rows as f64 * ROW + text + BELOW).max(if on_back { 0.0 } else { LEAST_HEIGHT }),
        }
    }

    pub fn draw(
        &self,
        canvas: &mut Canvas,
        layout: &Layout,
        settings: &GlideSettings,
        page: &PageSettings,
        colours: &LineColours,
    ) {
        let left = layout.left;
        let mut y = layout.bottom - ABOVE;
        canvas.fill_colour(BLACK);
        canvas.text(left, y, Font::Bold, self.title_size, &title(page));
        draw_scale_bar(canvas, left + page.legend_width(), y, page.scale);

        y -= ROW;
        let mut x = left;
        let altitude = altitude_title(settings, page);
        canvas.text(x, y, Font::Bold, SIZE, &altitude);
        if self.ratios_under {
            y -= ROW;
        } else {
            x += Font::Bold.width(&altitude, SIZE) + GAP;
        }
        for &ratio in settings.glide_ratios() {
            let text = ratio_text(page, ratio);
            canvas.fill_colour(ratio_colour(settings, ratio));
            canvas.text(x, y, Font::Bold, SIZE, &text);
            x += ratio_width(&text);
        }

        canvas.fill_colour(BLACK);
        y -= ROW;
        if !page.overlap {
            let title = line_title(settings, page);
            canvas.text(left, y, Font::Bold, SIZE, &title);
            let mut x = left;
            if self.colours_under {
                y -= ROW;
            } else {
                x += Font::Bold.width(&title, SIZE) + GAP;
            }
            draw_line_colours(canvas, x, y, colours);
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

fn wrapped(font: Font, text: &str, size: f64, width: f64) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        if let Some(line) = lines.last_mut() {
            let longer = format!("{line} {word}");
            if font.width(&longer, size) <= width {
                *line = longer;
                continue;
            }
        }
        lines.push(word.to_owned());
    }
    lines
}

fn altitude_title(settings: &GlideSettings, page: &PageSettings) -> String {
    fill(page.language.texts().altitude, &[("unit", settings.unit().symbol().into())])
}

fn line_title(settings: &GlideSettings, page: &PageSettings) -> String {
    let values = [("unit", settings.unit().symbol().into()), ("ratio", settings.lowest_ratio().into())];
    fill(page.language.texts().line, &values)
}

fn ratio_text(page: &PageSettings, ratio: f64) -> String {
    format!("{} = {} {}", short(ratio), page.language.texts().ratio, short(ratio))
}

fn ratio_width(text: &str) -> f64 {
    Font::Bold.width(text, SIZE) + 10.0
}

/// The width of the colours of the lines, at most: the lines themselves are only known once the map has its size.
fn most_colours(sites: &[LandingSite], settings: &GlideSettings) -> f64 {
    let highest = sites.iter().filter_map(|site| site.elevation_m).fold(0.0, f64::max)
        + settings.margin_m()
        + settings.largest_km() * 1000.0 / settings.lowest_ratio();
    // Twice, because the top of a band is above the altitudes in it.
    let digits = (2 * printed_altitude(highest, settings.unit())).to_string().len();
    GAP + LineColours::MOST as f64 * colour_width(&"0".repeat(digits))
}

fn colour_width(text: &str) -> f64 {
    COLOUR_BOX + 3.0 + Font::Bold.width(text, SIZE) + 8.0
}

/// The instructions of the page on the back, with all the explanations.
pub fn draw_back(sheet: &ChartSheet, sites: &[LandingSite], settings: &GlideSettings, page: &PageSettings) -> Vec<u8> {
    let (width, height) = (page.legend_width(), page.page_size().1 - 2.0 * PAGE_MARGIN);
    let title = title(page);
    let title_size = TITLE_SIZE.min(TITLE_SIZE * width / Font::Bold.width(&title, TITLE_SIZE));
    let texts = explanations(sheet, sites, settings, page);
    let mut size = BACK_SIZE;
    // A list of many files or zones needs smaller letters to stay on the page.
    let paragraphs = loop {
        let paragraphs: Vec<(Font, Vec<String>)> =
            texts.iter().map(|(font, text)| (*font, wrapped(*font, text, size, width))).collect();
        let lines: usize = paragraphs.iter().map(|(_, lines)| lines.len()).sum();
        let used = TITLE_SIZE + (LINE * lines as f64 + BACK_GAP * paragraphs.len() as f64) * size;
        let fits = |(font, lines): &(Font, Vec<String>)| lines.iter().all(|line| font.width(line, size) <= width);
        if used <= height && paragraphs.iter().all(fits) {
            break paragraphs;
        }
        size *= 0.95;
    };
    let mut canvas = Canvas::default();
    canvas.fill_colour(BLACK);
    let mut y = page.page_size().1 - PAGE_MARGIN - TITLE_SIZE;
    canvas.text(PAGE_MARGIN, y, Font::Bold, title_size, &title);
    for (font, lines) in paragraphs {
        y -= BACK_GAP * size;
        for line in lines {
            y -= LINE * size;
            canvas.text(PAGE_MARGIN, y, font, size, &line);
        }
    }
    canvas.into_content()
}

fn warning(page: &PageSettings) -> &'static str {
    let texts = page.language.texts();
    match (&page.ground, page.airspace()) {
        (_, Some(_)) => texts.warning_with_airspace,
        (Some(_), None) => texts.warning_with_ground,
        (None, None) => texts.warning,
    }
}

fn explanations(
    sheet: &ChartSheet,
    sites: &[LandingSite],
    settings: &GlideSettings,
    page: &PageSettings,
) -> Vec<(Font, String)> {
    let texts = page.language.texts();
    let (ground, airspace) = (page.ground.as_ref(), page.airspace());

    let radii: Vec<String> = settings.radii_km().iter().map(|&radius| short(radius)).collect();
    let margin = fill(texts.margin, &[("margin", settings.margin_m().into()), ("radii", radii.join(", ").into())]);
    let mut reading = vec![margin.as_str(), texts.between];
    // Ground can be left outside the last circle that shows, and its altitude is too low there.
    if !page.overlap && !page.writes_whole_area() {
        reading.push(texts.beyond);
    }
    let mut rows = vec![(Font::Regular, reading.join(" "))];
    if !page.overlap {
        rows.push((Font::Regular, texts.switch.to_owned()));
    }
    if let Some(ground) = ground {
        let values = [("clearance", ground.clearance_m.into()), ("file", ground.name().into())];
        rows.push((Font::Regular, fill(texts.ground, &values)));
    }
    if let Some(airspace) = airspace {
        rows.push((Font::Regular, airspace_text(airspace, texts.airspace)));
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

fn draw_line_colours(canvas: &mut Canvas, mut x: f64, y: f64, colours: &LineColours) {
    canvas.line_colour(BLACK);
    canvas.line_width(0.6);
    for (top, colour) in colours.shown() {
        canvas.fill_colour(colour);
        canvas.rectangle(x, y - 0.5, COLOUR_BOX, LINE_WIDTH * 2.4, Paint::Both);
        canvas.fill_colour(BLACK);
        let text = top.to_string();
        canvas.text(x + COLOUR_BOX + 3.0, y, Font::Bold, SIZE, &text);
        x += colour_width(&text);
    }
}

/// One kilometre on the page.
fn kilometre(scale: f64) -> f64 {
    1000.0 / (scale * METRES_PER_POINT)
}

/// How long the bar is on the ground: 10 km, or less where that would take the place of the title.
fn bar_km(scale: f64) -> f64 {
    [10.0, 5.0, 2.0].into_iter().find(|km| km * kilometre(scale) <= LONGEST_BAR).unwrap_or(1.0)
}

fn scale_text(scale: f64) -> String {
    format!("{} km   1:{}", short(bar_km(scale)), in_thousands(scale))
}

fn scale_width(scale: f64) -> f64 {
    Font::Bold.width(&scale_text(scale), SIZE)
}

fn draw_scale_bar(canvas: &mut Canvas, right: f64, y: f64, scale: f64) {
    let part = bar_km(scale) / 5.0 * kilometre(scale);
    canvas.line_width(0.6);
    canvas.line_colour(BLACK);
    for number in 0..5 {
        canvas.fill_colour(if number % 2 == 0 { BLACK } else { Colour::WHITE });
        canvas.rectangle(right - f64::from(5 - number) * part, y, part, 1.5 * MM, Paint::Both);
    }
    canvas.fill_colour(BLACK);
    canvas.text(right - scale_width(scale), y - 3.5 * MM, Font::Bold, SIZE, &scale_text(scale));
}

/// A whole number with a space between thousands.
fn in_thousands(value: f64) -> String {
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
            let back = String::from_utf8(draw_back(&sheet(), &sites, &settings(), &page)).unwrap();
            assert!((0..count).all(|number| back.contains(&format!("{number}.cup"))));
            let heights = back.lines().filter_map(|line| line.split_once(" Td")?.0.rsplit(' ').next()?.parse().ok());
            heights.fold(f64::INFINITY, f64::min)
        };
        assert!(lowest(1) >= PAGE_MARGIN && lowest(300) >= PAGE_MARGIN);
    }

    #[test]
    fn the_scale_bar_leaves_room_for_the_title() {
        for (scale, km) in [(500_000.0, 10.0), (250_000.0, 10.0), (125_000.0, 5.0), (50_000.0, 2.0), (10_000.0, 1.0)] {
            assert_eq!(bar_km(scale), km);
        }
        let mut page = PageSettings { paper: Paper::A5, landscape: false, scale: 125_000.0, ..page() };
        page.centre.name = "A site with a name that is much longer than the page is wide".to_owned();
        let legend = Legend::new(&sheet(), &[], &settings(), &page);
        let right = Font::Bold.width(&title(&page), legend.title_size);
        assert!(right + 5.0 * kilometre(page.scale) < page.legend_width());
    }

    #[test]
    fn a_narrow_page_has_its_colours_and_ratios_on_rows_of_their_own() {
        let legend = |paper| {
            let legend = Legend::new(&sheet(), &[], &settings(), &PageSettings { paper, landscape: false, ..page() });
            (legend.ratios_under, legend.colours_under, legend.height)
        };
        let (small, large) = (legend(Paper::A5), legend(Paper::A3));
        assert_eq!((small.0, small.1, large.0, large.1), (true, true, false, false));
        // Its explanations are on the back.
        assert!(small.2 < large.2);
    }

    #[test]
    fn thousands_are_apart() {
        for (value, text) in [(250_000.0, "250 000"), (1_000_000.0, "1 000 000"), (500.0, "500")] {
            assert_eq!(in_thousands(value), text);
        }
    }
}
