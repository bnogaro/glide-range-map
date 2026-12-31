use super::layout::Layout;
use super::{BLACK, LABEL_BACKGROUND};
use crate::canvas::{Canvas, Colour, Paint};
use crate::fonts::Font;
use crate::messages::Error;

const LABEL_PADDING: f64 = 2.0;
/// Without a background, lines stop this close to the letters.
const LINE_GAP: f64 = 1.0;
/// Of the edge around letters without a background. Half of it is under the letter.
const EDGE_WIDTH: f64 = 2.0;
pub const MARK_RADIUS: f64 = 2.8;
/// From the number of a site to its name.
const BADGE_GAP: f64 = 2.0;

/// Texts of one row, each in its colour.
pub type Row = Vec<(String, Colour)>;

/// How wide the letters of the labels are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LetterWidth {
    Narrow,
    Medium,
    Wide,
}

impl LetterWidth {
    pub const ALL: [Self; 3] = [Self::Narrow, Self::Medium, Self::Wide];

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|width| width.code() == code)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Narrow => "narrow",
            Self::Medium => "medium",
            Self::Wide => "wide",
        }
    }
}

/// How names and altitudes are written on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lettering {
    pub width: LetterWidth,
    /// In points.
    pub size: f64,
    /// White, which hides the chart. Without it, letters only have a thin white edge.
    pub background: bool,
}

/// Smaller cannot be read in flight, and larger leaves no room for the chart.
pub const LETTER_SIZES: std::ops::RangeInclusive<f64> = 5.0..=12.0;

impl Default for Lettering {
    fn default() -> Self {
        Self { width: LetterWidth::Narrow, size: 7.5, background: false }
    }
}

impl Lettering {
    pub fn check(&self) -> Result<(), Error> {
        if LETTER_SIZES.contains(&self.size) {
            return Ok(());
        }
        let values = vec![("smallest", (*LETTER_SIZES.start()).into()), ("largest", (*LETTER_SIZES.end()).into())];
        Err(Error::new("the size of the letters must be between {smallest} and {largest} points", values))
    }

    pub fn font(&self) -> Font {
        match self.width {
            LetterWidth::Narrow => Font::Condensed,
            LetterWidth::Medium => Font::Narrow,
            LetterWidth::Wide => Font::Bold,
        }
    }

    pub fn row_width(&self, row: &[(String, Colour)]) -> f64 {
        let texts: f64 = row.iter().map(|(text, _)| self.font().width(text, self.size)).sum();
        texts + self.size * (row.len() as f64 - 1.0)
    }

    pub fn widest(&self, rows: &[Row]) -> f64 {
        rows.iter().map(|row| self.row_width(row)).fold(0.0, f64::max)
    }
}

/// A number or letter on a filled box: the same one is on the map, in the contents and on the page it names.
#[derive(Clone, Copy, Debug)]
pub struct Badge<'a> {
    pub text: &'a str,
    pub font: Font,
    pub size: f64,
    pub colour: Colour,
}

impl Badge<'_> {
    /// Never narrower than high, so that one digit is as easy to see as two.
    pub fn width(&self) -> f64 {
        (self.font.width(self.text, self.size) + 0.5 * self.size).max(self.height())
    }

    pub fn height(&self) -> f64 {
        1.1 * self.size
    }

    /// From its bottom left corner.
    pub fn draw(&self, canvas: &mut Canvas, x: f64, y: f64) {
        canvas.fill_colour(self.colour);
        canvas.rounded_rectangle(x, y, self.width(), self.height(), 0.15 * self.size, Paint::Fill);
        canvas.fill_colour(Colour::WHITE);
        let aside = (self.width() - self.font.width(self.text, self.size)) / 2.0;
        // Digits and capitals are about 0.7 of the size high.
        canvas.text(x + aside, y + 0.2 * self.size, self.font, self.size, self.text);
    }
}

/// Of a label that can be turned.
pub type Corners = [(f64, f64); 4];

/// Rows of coloured text, centred on a point.
#[derive(Clone, Debug)]
pub struct Label<'a> {
    rows: &'a [Row],
    lettering: Lettering,
    pub x: f64,
    pub y: f64,
    /// In degrees.
    angle: f64,
    framed: bool,
    width: f64,
    /// Before the first row.
    badge: Option<Badge<'a>>,
}

impl<'a> Label<'a> {
    pub fn new(rows: &'a [Row], lettering: Lettering, (x, y): (f64, f64)) -> Self {
        Self { rows, lettering, x, y, angle: 0.0, framed: false, width: lettering.widest(rows), badge: None }
    }

    /// With this number before the first row, a little larger than the letters.
    pub fn numbered(self, number: Option<&'a str>, colour: Colour) -> Self {
        let Some(text) = number else { return self };
        let badge = Badge { text, font: self.lettering.font(), size: 1.2 * self.lettering.size, colour };
        let first = self.rows.first().map_or(0.0, |row| self.lettering.row_width(row));
        Self { width: self.width.max(badge.width() + BADGE_GAP + first), badge: Some(badge), ..self }
    }

    pub fn turned(self, angle: f64) -> Self {
        Self { angle, ..self }
    }

    pub fn framed(self) -> Self {
        Self { framed: true, ..self }
    }

    fn height(&self) -> f64 {
        self.lettering.size * self.rows.len() as f64
    }

    /// The corners of the place that lines leave free.
    fn corners(&self) -> Corners {
        let padding = if self.framed { LABEL_PADDING } else { LINE_GAP };
        let (aside, above) = (self.width / 2.0 + padding, self.height() / 2.0 + padding / 2.0);
        let (sin, cos) = self.angle.to_radians().sin_cos();
        [(-aside, -above), (aside, -above), (aside, above), (-aside, above)]
            .map(|(right, up)| (self.x + right * cos - up * sin, self.y + right * sin + up * cos))
    }

    /// Cover the label with a row of discs, to compare its position with others.
    fn discs(&self) -> Vec<Disc> {
        let radius = self.height() / 2.0 + LABEL_PADDING;
        let count = ((self.width / radius).ceil() as usize).max(2);
        let (sin, cos) = self.angle.to_radians().sin_cos();
        (0..count)
            .map(|n| {
                let offset = self.width * (n as f64 / (count - 1) as f64 - 0.5);
                Disc { x: self.x + offset * cos, y: self.y + offset * sin, radius }
            })
            .collect()
    }

    /// Whether a level label covers a point.
    pub fn hides(&self, (x, y): (f64, f64)) -> bool {
        (x - self.x).abs() <= self.width / 2.0 + LABEL_PADDING
            && (y - self.y).abs() <= self.height() / 2.0 + LABEL_PADDING
    }

    pub fn draw(&self, canvas: &mut Canvas) {
        let (width, height) = (self.width, self.height());
        canvas.save();
        canvas.go_to(self.x, self.y, self.angle);
        let (left, bottom) = (-width / 2.0 - LABEL_PADDING, -height / 2.0 - LABEL_PADDING / 2.0);
        let (across, up) = (width + 2.0 * LABEL_PADDING, height + LABEL_PADDING);
        if self.lettering.background {
            canvas.fill_colour(LABEL_BACKGROUND);
            canvas.rounded_rectangle(left, bottom, across, up, 2.0, Paint::Fill);
        }
        if self.framed {
            canvas.line_width(0.8);
            canvas.line_colour(BLACK);
            canvas.rounded_rectangle(left, bottom, across, up, 2.0, Paint::Stroke);
        }
        let (font, size) = (self.lettering.font(), self.lettering.size);
        let mut texts = Vec::new();
        for (number, row) in self.rows.iter().enumerate() {
            let badge = self.badge.filter(|_| number == 0);
            let before = badge.map_or(0.0, |badge| badge.width() + BADGE_GAP);
            let mut x = -(before + self.lettering.row_width(row)) / 2.0;
            if let Some(badge) = badge {
                badge.draw(canvas, x, height / 2.0 - f64::midpoint(size, badge.height()));
                x += before;
            }
            let y = height / 2.0 - size * (number as f64 + 0.86);
            for (text, colour) in row {
                texts.push((x, y, text, *colour));
                x += font.width(text, size) + size;
            }
        }
        if !self.lettering.background {
            canvas.line_colour(Colour::WHITE);
            canvas.line_width(EDGE_WIDTH);
            for (x, y, text, _) in &texts {
                canvas.text_edge(*x, *y, font, size, text);
            }
        }
        for (x, y, text, colour) in texts {
            canvas.fill_colour(colour);
            canvas.text(x, y, font, size, text);
        }
        canvas.restore();
    }

    /// The label moved to each side of its point, best first.
    pub fn beside(&self, gap: f64) -> Vec<Self> {
        let (aside, above) = (gap + self.width / 2.0, gap + self.height() / 2.0);
        [
            (aside, 0.0),
            (-aside, 0.0),
            (0.0, above),
            (0.0, -above),
            (aside, above),
            (-aside, above),
            (aside, -above),
            (-aside, -above),
        ]
        .into_iter()
        .map(|(right, up)| Self { x: self.x + right, y: self.y + up, ..self.clone() })
        .collect()
    }
}

#[derive(Clone, Copy, Debug)]
struct Disc {
    x: f64,
    y: f64,
    radius: f64,
}

/// Keeps labels inside the map and off each other.
pub struct LabelPlacer<'a> {
    pub layout: &'a Layout,
    pub lettering: Lettering,
    taken: Vec<Disc>,
    /// The corners of each label.
    pub labels: Vec<Corners>,
}

impl<'a> LabelPlacer<'a> {
    pub fn new(layout: &'a Layout, lettering: Lettering) -> Self {
        Self { layout, lettering, taken: Vec::new(), labels: Vec::new() }
    }

    /// Whether there is room. The mark that the label belongs to, if any, is not in its way.
    pub fn fits(&self, label: &Label<'_>, own_mark: Option<(f64, f64)>) -> bool {
        let discs = label.discs();
        discs.iter().all(|disc| self.layout.contains_disc((disc.x, disc.y), disc.radius))
            && !self.taken.iter().filter(|taken| Some((taken.x, taken.y)) != own_mark).any(|taken| {
                discs.iter().any(|disc| (disc.x - taken.x).hypot(disc.y - taken.y) < disc.radius + taken.radius)
            })
    }

    /// Whether a part of the label would be on the next page.
    pub fn is_split(&self, label: &Label<'_>) -> bool {
        self.layout.splits(&label.corners())
    }

    pub fn take(&mut self, label: &Label<'_>) {
        self.taken.extend(label.discs());
        self.labels.push(label.corners());
    }

    pub fn take_mark(&mut self, place: (f64, f64)) {
        self.take_disc(place, MARK_RADIUS);
    }

    /// Whether nothing is there yet.
    pub fn is_free(&self, (x, y): (f64, f64), radius: f64) -> bool {
        self.taken.iter().all(|taken| (taken.x - x).hypot(taken.y - y) >= taken.radius + radius)
    }

    pub fn take_disc(&mut self, (x, y): (f64, f64), radius: f64) {
        self.taken.push(Disc { x, y, radius });
    }
}

#[cfg(test)]
mod tests {
    use super::super::BLACK;
    use super::super::layout::tests::{layout, page, sheet};
    use super::super::layout::{PageSettings, Paper};
    use super::*;

    #[test]
    fn labels_do_not_overlap_or_leave_the_map() {
        let layout = layout(&page(), &sheet());
        let lettering = Lettering::default();
        let mut placer = LabelPlacer::new(&layout, lettering);
        let rows = [vec![("10: 1750".to_owned(), BLACK)]];
        placer.take(&Label::new(&rows, lettering, (500.0, 400.0)));
        assert!(!placer.fits(&Label::new(&rows, lettering, (510.0, 400.0)).turned(90.0), None));
        assert!(placer.fits(&Label::new(&rows, lettering, (500.0, 430.0)), None));
        assert!(!placer.fits(&Label::new(&rows, lettering, (layout.left, 430.0)), None));
    }

    #[test]
    fn no_label_crosses_the_fold() {
        let lettering = Lettering::default();
        let rows = [vec![("10: 1750".to_owned(), BLACK)]];
        for (landscape, half) in [(true, lettering.widest(&rows) / 2.0), (false, lettering.size / 2.0)] {
            let page = PageSettings { paper: Paper::FacingA5, landscape, ..page() };
            let layout = Layout::new(&page, &sheet(), 0.0);
            let placer = LabelPlacer::new(&layout, lettering);
            let (x, y) = (layout.page_size.0 / 2.0, layout.page_size.1 / 2.0);
            for aside in 0..60 {
                for side in [-1.0, 1.0] {
                    let aside = side * f64::from(aside);
                    let place = if landscape { (x + aside, y) } else { (x, y + aside) };
                    let label = Label::new(&rows, lettering, place);
                    let crosses = aside.abs() < half;
                    assert!(!crosses || (placer.is_split(&label) && !placer.fits(&label, None)), "{aside}");
                    assert!(aside.abs() < half + 8.0 || placer.fits(&label, None), "{aside}");
                }
            }
        }
    }
}
