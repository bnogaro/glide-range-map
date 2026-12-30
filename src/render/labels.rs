use super::layout::Layout;
use super::{BLACK, LABEL_BACKGROUND};
use crate::canvas::{Canvas, Colour, Font, Paint};

pub const LABEL_SIZE: f64 = 7.5;
const LABEL_PADDING: f64 = 2.0;
pub const MARK_RADIUS: f64 = 2.8;

/// Texts of one row, each in its colour.
pub type Row = Vec<(String, Colour)>;

pub fn row_width(row: &[(String, Colour)]) -> f64 {
    let texts: f64 = row.iter().map(|(text, _)| Font::Bold.width(text, LABEL_SIZE)).sum();
    texts + LABEL_SIZE * (row.len() as f64 - 1.0)
}

pub fn widest(rows: &[Row]) -> f64 {
    rows.iter().map(|row| row_width(row)).fold(0.0, f64::max)
}

/// Rows of coloured text on a white background, centred on a point.
#[derive(Clone, Debug)]
pub struct Label<'a> {
    rows: &'a [Row],
    pub x: f64,
    pub y: f64,
    /// In degrees.
    angle: f64,
    framed: bool,
    width: f64,
}

impl<'a> Label<'a> {
    pub fn new(rows: &'a [Row], (x, y): (f64, f64)) -> Self {
        Self { rows, x, y, angle: 0.0, framed: false, width: widest(rows) }
    }

    pub fn turned(self, angle: f64) -> Self {
        Self { angle, ..self }
    }

    pub fn framed(self) -> Self {
        Self { framed: true, ..self }
    }

    fn height(&self) -> f64 {
        LABEL_SIZE * self.rows.len() as f64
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
        canvas.fill_colour(LABEL_BACKGROUND);
        if self.framed {
            canvas.line_width(0.8);
        }
        let (left, bottom) = (-width / 2.0 - LABEL_PADDING, -height / 2.0 - LABEL_PADDING / 2.0);
        let (across, up) = (width + 2.0 * LABEL_PADDING, height + LABEL_PADDING);
        canvas.rounded_rectangle(left, bottom, across, up, 2.0, Paint::Fill);
        if self.framed {
            canvas.line_colour(BLACK);
            canvas.rounded_rectangle(left, bottom, across, up, 2.0, Paint::Stroke);
        }
        for (number, row) in self.rows.iter().enumerate() {
            let mut x = -row_width(row) / 2.0;
            let y = height / 2.0 - LABEL_SIZE * (number as f64 + 0.86);
            for (text, colour) in row {
                canvas.fill_colour(*colour);
                canvas.text(x, y, Font::Bold, LABEL_SIZE, text);
                x += Font::Bold.width(text, LABEL_SIZE) + LABEL_SIZE;
            }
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
    taken: Vec<Disc>,
}

impl<'a> LabelPlacer<'a> {
    pub fn new(layout: &'a Layout) -> Self {
        Self { layout, taken: Vec::new() }
    }

    /// Whether there is room. The mark that the label belongs to, if any, is not in its way.
    pub fn fits(&self, label: &Label<'_>, own_mark: Option<(f64, f64)>) -> bool {
        let discs = label.discs();
        discs.iter().all(|disc| self.layout.contains_disc((disc.x, disc.y), disc.radius))
            && !self.taken.iter().filter(|taken| Some((taken.x, taken.y)) != own_mark).any(|taken| {
                discs.iter().any(|disc| (disc.x - taken.x).hypot(disc.y - taken.y) < disc.radius + taken.radius)
            })
    }

    pub fn take(&mut self, label: &Label<'_>) {
        self.taken.extend(label.discs());
    }

    pub fn take_mark(&mut self, (x, y): (f64, f64)) {
        self.taken.push(Disc { x, y, radius: MARK_RADIUS });
    }
}

#[cfg(test)]
mod tests {
    use super::super::BLACK;
    use super::super::layout::tests::{page, sheet};
    use super::*;

    #[test]
    fn labels_do_not_overlap_or_leave_the_map() {
        let layout = Layout::new(&page(), &sheet());
        let mut placer = LabelPlacer::new(&layout);
        let rows = [vec![("10: 1750".to_owned(), BLACK)]];
        placer.take(&Label::new(&rows, (500.0, 400.0)));
        assert!(!placer.fits(&Label::new(&rows, (510.0, 400.0)).turned(90.0), None));
        assert!(placer.fits(&Label::new(&rows, (500.0, 430.0)), None));
        assert!(!placer.fits(&Label::new(&rows, (layout.left, 430.0)), None));
    }
}
