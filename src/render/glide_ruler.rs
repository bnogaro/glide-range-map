//! Glide ratio rulers to cut out: laid on a map, they give a distance and the altitude that a glide loses over it.
//!
//! Positions are in millimetres from the top left of a ruler.

use super::legend::{LINE, in_thousands, kilometre, wrapped};
use super::{BLACK, RATIO_COLOURS};
use crate::canvas::{Canvas, Colour, MM, Paint};
use crate::fonts::Font;
use crate::glide::Unit;
use crate::messages::{Error, fill};
use crate::pdf::write_drawing;
use crate::sites::METRES_PER_FOOT;
use crate::texts::{Language, Texts};

/// More would not fit on the sheet at every scale.
pub const MOST_RATIOS: usize = 6;
/// Outside these, the numbers are too close to each other or do not fit on the ruler.
const LEAST_RATIO: f64 = 5.0;
const LARGEST_RATIO: f64 = 100.0;

/// A4, landscape.
const SHEET: (f64, f64) = (297.0, 210.0);
const ABOVE: f64 = 13.0;
const BETWEEN: f64 = 8.0;
const TEXT_SIZE: f64 = 9.0;

const WIDTH: f64 = 200.0;
/// The notes at the ends need this much.
const LEAST_HEIGHT: f64 = 24.0;
/// Where the distances start, and how long they can be.
const ZERO: f64 = 27.5;
const LENGTH: f64 = 160.0;
const SCALE_PLATE: (f64, f64) = (4.0, 5.4);
const NOTE_PLATE: (f64, f64) = (193.0, 5.6);
/// Of the names of the lines.
const NAMES: f64 = 10.5;
const NAME_ROOM: f64 = 16.3;
/// Around a text in its label.
const ASIDE: f64 = 0.65;

/// From the top edge, or from a line, to the foot of the numbers that it has.
const KM_FOOT: f64 = 6.6;
const LINE_FOOT: f64 = 4.7;
const NM_FOOT: f64 = 2.8;
const KM_ROOM: f64 = 8.2;
/// For each glide ratio that shares the bars of the kilometres, for each other one, and for the nautical miles.
const SHARED_ROW: f64 = 4.1;
const OWN_ROW: f64 = 5.7;
const NM_ROOM: f64 = 5.9;

/// Bars closer than this cannot be counted, and numbers closer than this touch.
const LEAST_BLOCK: f64 = 1.9;
const LEAST_BETWEEN_NUMBERS: f64 = 12.0;
const ROUNDING: f64 = 1e-9;
const KM_PER_NM: f64 = 1.852;

/// What the ruler is printed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    /// The map is seen through it, and thin lines would be lost on it: they are thick, in solid and clear blocks.
    Clear,
    /// With thin lines.
    Paper,
}

impl Sheet {
    pub const ALL: [Self; 2] = [Self::Clear, Self::Paper];

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sheet| sheet.code() == code)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Paper => "paper",
        }
    }
}

/// Which rulers to make, all on one sheet.
#[derive(Clone, Debug, PartialEq)]
pub struct GlideRulers {
    scales: Vec<f64>,
    ratios: Vec<f64>,
    sheet: Sheet,
    unit: Unit,
    language: Language,
}

/// A graduated line: blocks of the same length, with a number at the end of some of them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Axis {
    /// How long a block is.
    block: f64,
    /// What a block is worth.
    worth: i64,
    /// One number for this many blocks.
    every: i64,
}

impl Axis {
    /// With the smallest blocks and the most numbers that can be read. `length` is that of one unit.
    fn new(length: f64, blocks: &[i64], numbers: &[i64]) -> Self {
        let first = |choices: &mut dyn Iterator<Item = i64>, least: f64| {
            let mut last = 1;
            for choice in choices {
                last = choice;
                if choice as f64 * length >= least - ROUNDING {
                    break;
                }
            }
            last
        };
        let worth = first(&mut blocks.iter().copied(), LEAST_BLOCK);
        let between = numbers.iter().copied().filter(|number| number % worth == 0);
        let number = first(&mut between.into_iter(), LEAST_BETWEEN_NUMBERS);
        Self { block: worth as f64 * length, worth, every: number / worth }
    }

    fn of_distance(length: f64) -> Self {
        Self::new(length, &[1], &[1, 2, 5, 10])
    }

    /// Of the altitude lost at a glide ratio, in the printed unit.
    fn of_altitude(km: f64, ratio: f64, unit: Unit) -> Self {
        let metres = if unit == Unit::Feet { METRES_PER_FOOT } else { 1.0 };
        let length = metres * ratio / 1000.0 * km;
        Self::new(length, &[100, 200, 500, 1000], &[100, 500, 1000, 2000, 5000, 10_000])
    }

    /// Where each block ends, from the 0, and its number if it has one.
    fn marks(self) -> impl Iterator<Item = (f64, Option<i64>)> {
        let count = (LENGTH / self.block + ROUNDING) as i64;
        (0..=count).map(move |n| (n as f64 * self.block, (n % self.every == 0).then_some(n * self.worth)))
    }
}

/// A glide ratio on a ruler.
struct Row {
    ratio: f64,
    /// See `lost_in_a_km`.
    lost: Option<f64>,
    colour: Colour,
}

/// What a glide loses in a kilometre, when that is round enough for the bars of the kilometres to count it.
fn lost_in_a_km(ratio: f64, unit: Unit) -> Option<f64> {
    let lost = 1000.0 / ratio;
    let tens = lost / 10.0;
    (unit == Unit::Metres && (tens - tens.round()).abs() < ROUNDING).then_some(lost.round())
}

impl GlideRulers {
    pub fn new(scales: &[f64], ratios: &[f64], sheet: Sheet, unit: Unit, language: Language) -> Result<Self, Error> {
        let sorted = |values: &[f64]| {
            let mut values = values.to_vec();
            values.sort_by(f64::total_cmp);
            values.dedup();
            values
        };
        let (scales, ratios) = (sorted(scales), sorted(ratios));
        if scales.is_empty() {
            return Err(Error::plain("the ruler needs at least one scale"));
        }
        if ratios.is_empty() {
            return Err(Error::plain("the ruler needs at least one glide ratio"));
        }
        if ratios.len() > MOST_RATIOS {
            return Err(Error::new(
                "the ruler has room for {count} glide ratios at most",
                vec![("count", MOST_RATIOS.into())],
            ));
        }
        if !ratios.iter().all(|ratio| (LEAST_RATIO..=LARGEST_RATIO).contains(ratio)) {
            let values = vec![("least", LEAST_RATIO.into()), ("largest", LARGEST_RATIO.into())];
            return Err(Error::new("a glide ratio of the ruler must be between {least} and {largest}", values));
        }
        Ok(Self { scales, ratios, sheet, unit, language })
    }

    /// The file to print.
    pub fn pdf(&self) -> Vec<u8> {
        write_drawing(self.language.texts().ruler, (SHEET.0 * MM, SHEET.1 * MM), &self.draw().into_content())
    }

    fn draw(&self) -> Canvas {
        let mut pen = Pen { canvas: Canvas::default(), left: (SHEET.0 - WIDTH) / 2.0, top: ABOVE };
        for &scale in &self.scales {
            let height = self.draw_ruler(&mut pen, scale);
            pen.top += height + BETWEEN;
        }
        self.explain(&mut pen);
        pen.canvas
    }

    /// Those that share the bars of the kilometres, then the others.
    fn rows(&self) -> (Vec<Row>, Vec<Row>) {
        let row = |ratio: &f64| Row { ratio: *ratio, lost: lost_in_a_km(*ratio, self.unit), colour: BLACK };
        let (mut shared, mut own): (Vec<Row>, Vec<Row>) =
            self.ratios.iter().map(row).partition(|row| row.lost.is_some());
        let colours = RATIO_COLOURS.into_iter().chain(MORE_COLOURS);
        for (row, colour) in shared.iter_mut().chain(&mut own).zip(colours) {
            row.colour = colour;
        }
        (shared, own)
    }

    /// Draw the ruler of a scale. How high it is.
    fn draw_ruler(&self, pen: &mut Pen, scale: f64) -> f64 {
        let texts = self.language.texts();
        let km = kilometre(scale) / MM;
        let (shared, own) = self.rows();
        let used = KM_ROOM + SHARED_ROW * shared.len() as f64 + OWN_ROW * own.len() as f64 + NM_ROOM;
        let height = used.max(LEAST_HEIGHT);
        let shared_foot = |n: usize| KM_FOOT + 3.7 + SHARED_ROW * n as f64;
        pen.cut_line(height);

        let axis = Axis::of_distance(km);
        self.draw_axis(pen, axis, (0.0, 1.0), 3.5, BLACK);
        pen.label(NAMES, KM_FOOT, 3.4, "km", BLACK);
        for (x, number) in axis.marks() {
            let Some(number) = number else { continue };
            pen.number(ZERO + x, KM_FOOT, 3.4, &number.to_string(), BLACK);
            for (n, row) in shared.iter().enumerate().filter(|_| number > 0) {
                let lost = number as f64 * row.lost.unwrap_or_default();
                pen.number(ZERO + x, shared_foot(n), 3.1, &format!("{lost:.0}"), row.colour);
            }
        }
        for (n, row) in shared.iter().enumerate() {
            pen.label(NAMES, shared_foot(n), 2.9, &ratio_name(texts, row.ratio), row.colour);
        }
        for (n, row) in own.iter().enumerate() {
            let y = KM_ROOM + SHARED_ROW * shared.len() as f64 + OWN_ROW * n as f64;
            let axis = Axis::of_altitude(km, row.ratio, self.unit);
            self.draw_axis(pen, axis, (y, 1.0), 2.2, row.colour);
            pen.label(NAMES, y + LINE_FOOT - 0.2, 2.9, &ratio_name(texts, row.ratio), row.colour);
            for (x, number) in axis.marks().filter_map(|(x, number)| Some((x, number.filter(|number| *number > 0)?))) {
                pen.number(ZERO + x, y + LINE_FOOT, 3.1, &number.to_string(), row.colour);
            }
        }
        let axis = Axis::of_distance(KM_PER_NM * km);
        self.draw_axis(pen, axis, (height, -1.0), 2.4, BLACK);
        pen.label(NAMES, height - NM_FOOT, 2.9, "NM", BLACK);
        for (x, number) in axis.marks().filter_map(|(x, number)| Some((x, number?))) {
            pen.number(ZERO + x, height - NM_FOOT, 2.9, &number.to_string(), BLACK);
        }

        pen.plate(SCALE_PLATE, height, 3.9, &[format!("1:{}", in_thousands(scale))]);
        let unit = [("unit", self.unit.symbol().into())];
        pen.plate(NOTE_PLATE, height, 2.2, &[fill(texts.ruler_lost, &unit), texts.ruler_ignores.to_owned()]);
        height
    }

    /// A graduated line on this height. Its marks go down from it, or up. Those at numbers are `long`.
    fn draw_axis(&self, pen: &mut Pen, axis: Axis, (y, down): (f64, f64), long: f64, colour: Colour) {
        /// Of a line of blocks, and of the lines around it.
        const THICK: f64 = 1.5;
        const AROUND: f64 = 0.4;
        let (right, thick) = (ZERO + LENGTH, THICK * down);
        if self.sheet == Sheet::Clear {
            for (x, _) in axis.marks().step_by(2) {
                let (from, to) = (ZERO + x, (ZERO + x + axis.block).min(right));
                pen.canvas.fill_colour(colour);
                pen.rectangle((from, y), (to, y + thick), Paint::Fill);
            }
            let inside = AROUND / 2.0;
            pen.stroke(colour, AROUND);
            pen.rectangle((ZERO, y + inside * down), (right, y + thick - inside * down), Paint::Stroke);
        } else {
            pen.line((ZERO, y), (right, y), 0.25, colour);
        }
        for (x, number) in axis.marks().map(|(x, number)| (ZERO + x, number)) {
            match (self.sheet, number) {
                (Sheet::Clear, Some(_)) => pen.line((x, y), (x, y + long * down), 0.7, colour),
                // The ends of the blocks are its marks.
                (Sheet::Clear, None) => {}
                (Sheet::Paper, Some(_)) => pen.line((x, y), (x, y + long * down), 0.35, colour),
                (Sheet::Paper, None) => pen.line((x, y), (x, y + 0.62 * long * down), 0.22, colour),
            }
        }
    }

    /// Under the rulers: how to print them, to check their size and to read them.
    fn explain(&self, pen: &mut Pen) {
        let texts = self.language.texts();
        let scale = self.scales[0];
        let length = 10.0 * kilometre(scale) / MM;
        let values = [("scale", in_thousands(scale).into()), ("length", length.into())];
        let mut foot = 0.0;
        pen.canvas.fill_colour(BLACK);
        for text in [fill(texts.ruler_print, &values), texts.ruler_use.to_owned()] {
            for line in wrapped(Font::Regular, &text, TEXT_SIZE, WIDTH * MM) {
                foot += LINE * TEXT_SIZE / MM;
                let (x, y) = pen.at((0.0, foot));
                pen.canvas.text(x, y, Font::Regular, TEXT_SIZE, &line);
            }
            foot += 1.0;
        }
    }
}

/// After those of the map.
const MORE_COLOURS: [Colour; 3] = [Colour::new(0x0B_4F_A0), Colour::new(0x8C_00_20), Colour::new(0x4A_4A_00)];

fn ratio_name(texts: &Texts, ratio: f64) -> String {
    fill(texts.ruler_ratio, &[("ratio", ratio.into())])
}

/// Draws in millimetres from the top left of a ruler.
struct Pen {
    canvas: Canvas,
    /// Of the ruler on the sheet.
    left: f64,
    top: f64,
}

impl Pen {
    /// A place on the sheet, in points from the bottom left.
    fn at(&self, (x, y): (f64, f64)) -> (f64, f64) {
        ((self.left + x) * MM, (SHEET.1 - self.top - y) * MM)
    }

    fn stroke(&mut self, colour: Colour, width: f64) {
        self.canvas.line_colour(colour);
        self.canvas.line_width(width * MM);
    }

    fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, colour: Colour) {
        self.stroke(colour, width);
        let ends = [self.at(from), self.at(to)];
        self.canvas.line(&ends, false);
    }

    fn rectangle(&mut self, one: (f64, f64), other: (f64, f64), paint: Paint) {
        let (one, other) = (self.at(one), self.at(other));
        let (left, bottom) = (one.0.min(other.0), one.1.min(other.1));
        self.canvas.rectangle(left, bottom, (one.0 - other.0).abs(), (one.1 - other.1).abs(), paint);
    }

    fn cut_line(&mut self, height: f64) {
        self.stroke(Colour::new(0x77_77_77), 0.15);
        self.canvas.dashes(&[1.5 * MM, MM]);
        self.rectangle((0.0, 0.0), (WIDTH, height), Paint::Stroke);
        self.canvas.dashes(&[]);
    }

    /// Dark, with the letters left without ink: over a map, dark letters would be lost. From its left and the foot of
    /// its letters, whose size is in millimetres too.
    fn filled(&mut self, left: f64, foot: f64, size: f64, text: &str, colour: Colour) {
        /// Of digits and capitals, in sizes of the letters.
        const HIGH: f64 = 0.72;
        let width = Font::Bold.width(text, size) + 2.0 * ASIDE;
        let (x, y) = self.at((left, foot + 0.5));
        self.canvas.fill_colour(colour);
        self.canvas.rounded_rectangle(x, y, width * MM, (HIGH * size + 1.0) * MM, 0.7 * MM, Paint::Fill);
        self.canvas.fill_colour(Colour::WHITE);
        let (x, y) = self.at((left + ASIDE, foot));
        self.canvas.text(x, y, Font::Bold, size * MM, text);
    }

    fn number(&mut self, middle: f64, foot: f64, size: f64, text: &str, colour: Colour) {
        let width = Font::Bold.width(text, size) + 2.0 * ASIDE;
        self.filled(middle - width / 2.0, foot, size, text, colour);
    }

    /// The name of a line, smaller when it has no room.
    fn label(&mut self, left: f64, foot: f64, size: f64, text: &str, colour: Colour) {
        let fitted = size * ((NAME_ROOM - 2.0 * ASIDE) / Font::Bold.width(text, size)).min(1.0);
        self.filled(left, foot, fitted, text, colour);
    }

    /// Lines that go up at an end of the ruler, on a dark plate: its left and its width.
    fn plate(&mut self, (left, width): (f64, f64), height: f64, size: f64, lines: &[String]) {
        let room = height - 2.0;
        let widest = lines.iter().map(|line| Font::Bold.width(line, size)).fold(0.0, f64::max);
        let size = size * ((room - 2.0 * ASIDE) / widest).min(1.0);
        let (x, y) = self.at((left, height - 1.0));
        self.canvas.fill_colour(BLACK);
        self.canvas.rounded_rectangle(x, y, width * MM, room * MM, 0.8 * MM, Paint::Fill);
        self.canvas.fill_colour(Colour::WHITE);
        let each = width / lines.len() as f64;
        for (n, line) in lines.iter().enumerate() {
            let foot = left + each * (n as f64 + 0.5) + 0.36 * size;
            let (x, y) = self.at((foot, height / 2.0));
            self.canvas.save();
            self.canvas.go_to(x, y, 90.0);
            self.canvas.text(-Font::Bold.width(line, size) / 2.0 * MM, 0.0, Font::Bold, size * MM, line);
            self.canvas.restore();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALES: [f64; 3] = [125_000.0, 250_000.0, 500_000.0];

    fn rulers(ratios: &[f64], sheet: Sheet, unit: Unit) -> GlideRulers {
        GlideRulers::new(&SCALES, ratios, sheet, unit, Language::French).unwrap()
    }

    /// A number printed too low, or too far along the line, would promise a glide that is not there.
    #[test]
    fn each_number_is_the_altitude_lost_there() {
        for unit in [Unit::Metres, Unit::Feet] {
            for scale in SCALES {
                let km = kilometre(scale) / MM;
                assert!((km - 1e6 / scale).abs() < 1e-9);
                for ratio in [5.0, 7.5, 12.0, 15.0, 27.5, 40.0, 100.0] {
                    let axis = Axis::of_altitude(km, ratio, unit);
                    assert!(axis.block >= 1.9 && axis.every as f64 * axis.block >= 11.99, "{axis:?}");
                    let numbers: Vec<(f64, i64)> = axis.marks().filter_map(|(x, number)| Some((x, number?))).collect();
                    assert!(numbers.len() > 1, "{ratio} at {scale}");
                    for (x, number) in numbers {
                        let lost = unit.convert(x * scale / 1e3 / ratio);
                        assert!((lost - number as f64).abs() < 1e-6, "{lost} is not {number}");
                        assert!(x <= LENGTH + 1e-6);
                    }
                }
            }
        }
    }

    #[test]
    fn round_glide_ratios_share_the_bars_of_the_kilometres() {
        for (ratio, lost) in [(10.0, 100.0), (12.5, 80.0), (20.0, 50.0), (25.0, 40.0), (50.0, 20.0)] {
            assert_eq!(lost_in_a_km(ratio, Unit::Metres), Some(lost));
            assert_eq!(lost_in_a_km(ratio, Unit::Feet), None);
        }
        for ratio in [15.0, 30.0, 40.0] {
            assert_eq!(lost_in_a_km(ratio, Unit::Metres), None);
        }
    }

    #[test]
    fn distances_have_round_numbers() {
        for (scale, km, miles) in [(125_000.0, 2, 1), (250_000.0, 5, 2), (500_000.0, 10, 5)] {
            let length = 1e6 / scale;
            assert_eq!(Axis::of_distance(length).every, km);
            assert_eq!(Axis::of_distance(KM_PER_NM * length).every, miles);
        }
    }

    #[test]
    fn a_ruler_has_what_was_agreed() {
        let content =
            String::from_utf8(rulers(&[20.0, 10.0, 15.0, 10.0], Sheet::Clear, Unit::Metres).draw().into_content());
        let content = content.unwrap();
        for text in ["(1:125 000)", "(1:250 000)", "(1:500 000)", "(finesse 15)", "(8000)", "(NM)", "10 km font 80 mm"]
        {
            assert!(content.contains(text), "{text}");
        }
        // Once for each scale.
        assert_eq!(content.matches("(finesse 10)").count(), 3);
        let paper = String::from_utf8(rulers(&[10.0, 15.0, 20.0], Sheet::Paper, Unit::Metres).draw().into_content());
        assert_ne!(paper.unwrap(), content);
    }

    #[test]
    fn the_fullest_sheet_still_fits() {
        let rulers = rulers(&[11.0, 13.0, 15.0, 30.0, 35.0, 45.0], Sheet::Clear, Unit::Feet);
        let mut pen = Pen { canvas: Canvas::default(), left: 0.0, top: 0.0 };
        let high: f64 = SCALES.iter().map(|&scale| rulers.draw_ruler(&mut pen, scale) + BETWEEN).sum();
        // With five lines of text, and the white that printers leave.
        assert!(ABOVE + high + 5.0 * (LINE * TEXT_SIZE / MM + 0.5) < SHEET.1 - 5.0, "{high}");
    }

    #[test]
    fn what_cannot_be_read_is_refused() {
        let new = |scales: &[f64], ratios: &[f64]| {
            GlideRulers::new(scales, ratios, Sheet::Clear, Unit::Metres, Language::French).map_err(|e| e.to_string())
        };
        assert_eq!(new(&[], &[10.0]).unwrap_err(), "the ruler needs at least one scale");
        assert_eq!(new(&SCALES, &[]).unwrap_err(), "the ruler needs at least one glide ratio");
        for ratio in [0.0, -10.0, 4.9, 101.0, f64::NAN, f64::INFINITY] {
            let reason = "a glide ratio of the ruler must be between 5 and 100";
            assert_eq!(new(&SCALES, &[10.0, ratio]).unwrap_err(), reason);
        }
        let many: Vec<f64> = (10..17).map(f64::from).collect();
        assert_eq!(new(&SCALES, &many).unwrap_err(), "the ruler has room for 6 glide ratios at most");
    }
}
