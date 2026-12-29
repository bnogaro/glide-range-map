//! Writes the drawing of a page as PDF instructions. All positions are in points from the bottom left.

use std::fmt::Write as _;

pub const MM: f64 = 72.0 / 25.4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colour {
    red: u8,
    green: u8,
    blue: u8,
    pub opacity: Opacity,
}

/// The few opacities that a map uses. Each is a graphics state of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opacity {
    Full,
    /// Of labels.
    High,
    /// Of the edges that keep lines apart from the chart.
    Medium,
}

impl Opacity {
    pub const ALL: [Self; 3] = [Self::Full, Self::High, Self::Medium];

    pub fn name(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::High => "High",
            Self::Medium => "Medium",
        }
    }

    pub fn value(self) -> f64 {
        match self {
            Self::Full => 1.0,
            Self::High => 0.9,
            Self::Medium => 0.75,
        }
    }
}

impl Colour {
    pub const WHITE: Self = Self::new(0xFF_FF_FF);

    /// From its web code.
    pub const fn new(code: u32) -> Self {
        let [_, red, green, blue] = code.to_be_bytes();
        Self { red, green, blue, opacity: Opacity::Full }
    }

    #[must_use]
    pub const fn with(self, opacity: Opacity) -> Self {
        Self { opacity, ..self }
    }

    fn operands(self) -> String {
        [self.red, self.green, self.blue].map(|part| number(f64::from(part) / 255.0)).join(" ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Regular,
    Bold,
}

impl Font {
    pub const ALL: [Self; 2] = [Self::Regular, Self::Bold];

    /// One of the fonts that every PDF reader has.
    pub fn name(self) -> &'static str {
        match self {
            Self::Regular => "Helvetica",
            Self::Bold => "Helvetica-Bold",
        }
    }

    pub fn width(self, text: &str, size: f64) -> f64 {
        let widths = match self {
            Self::Regular => &REGULAR_WIDTHS,
            Self::Bold => &BOLD_WIDTHS,
        };
        let total: u32 = encode(text).iter().map(|&byte| u32::from(widths[usize::from(byte) - 32])).sum();
        f64::from(total) * 0.001 * size
    }
}

/// The text in the encoding of the page. These fonts have western European letters only: others become a question mark.
pub fn encode(text: &str) -> Vec<u8> {
    text.chars()
        .map(|letter| {
            let mut buffer = [0; 4];
            let (bytes, _, missing) = encoding_rs::WINDOWS_1252.encode(letter.encode_utf8(&mut buffer));
            match (missing, &bytes[..]) {
                (false, [byte]) if *byte >= b' ' => *byte,
                _ => b'?',
            }
        })
        .collect()
}

/// A number as PDF has it, to a ten-thousandth of a point.
pub fn number(value: f64) -> String {
    let mut text = String::new();
    push_number(&mut text, value);
    text
}

/// A map has hundreds of thousands of numbers, so this does without the general way to write them.
fn push_number(text: &mut String, value: f64) {
    const PARTS: u64 = 10_000;
    let parts = (value.abs() * PARTS as f64).round() as u64;
    if value < 0.0 && parts > 0 {
        text.push('-');
    }
    let _ = write!(text, "{}", parts / PARTS);
    let mut rest = parts % PARTS;
    if rest > 0 {
        text.push('.');
        let mut place = PARTS / 10;
        while rest > 0 {
            text.push(char::from(b'0' + (rest / place) as u8));
            rest %= place;
            place /= 10;
        }
    }
}

/// What to do with a closed shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Stroke,
    Fill,
    Both,
}

impl Paint {
    fn operator(self) -> &'static str {
        match self {
            Self::Stroke => "S",
            Self::Fill => "f",
            Self::Both => "B",
        }
    }
}

/// How far the handles of a curve are for a quarter of a circle of radius 1.
const QUARTER: f64 = 0.552_284_75;

#[derive(Default)]
pub struct Canvas {
    content: String,
}

impl Canvas {
    pub fn into_content(self) -> Vec<u8> {
        self.content.into_bytes()
    }

    fn write(&mut self, operands: &[f64], operator: &str) {
        for operand in operands {
            push_number(&mut self.content, *operand);
            self.content.push(' ');
        }
        self.content.push_str(operator);
        self.content.push('\n');
    }

    pub fn save(&mut self) {
        self.write(&[], "q");
    }

    pub fn restore(&mut self) {
        self.write(&[], "Q");
    }

    /// Everything until the state is restored shows only inside this rectangle.
    pub fn clip(&mut self, x: f64, y: f64, width: f64, height: f64) {
        self.write(&[x, y, width, height], "re W n");
    }

    /// Move to a point and turn by an angle in degrees, until the state is restored.
    pub fn go_to(&mut self, x: f64, y: f64, degrees: f64) {
        self.write(&[1.0, 0.0, 0.0, 1.0, x, y], "cm");
        if degrees != 0.0 {
            let (sin, cos) = degrees.to_radians().sin_cos();
            let _ = writeln!(self.content, "{cos:.7} {sin:.7} {:.7} {cos:.7} 0 0 cm", -sin);
        }
    }

    /// The opacity is for lines and shapes alike.
    fn set_opacity(&mut self, opacity: Opacity) {
        let _ = writeln!(self.content, "/{} gs", opacity.name());
    }

    pub fn line_colour(&mut self, colour: Colour) {
        self.set_opacity(colour.opacity);
        let _ = writeln!(self.content, "{} RG", colour.operands());
    }

    pub fn fill_colour(&mut self, colour: Colour) {
        self.set_opacity(colour.opacity);
        let _ = writeln!(self.content, "{} rg", colour.operands());
    }

    pub fn line_width(&mut self, width: f64) {
        self.write(&[width], "w");
    }

    pub fn round_joins(&mut self, on: bool) {
        self.write(&[f64::from(u8::from(on))], "j");
    }

    pub fn dashes(&mut self, dashes: &[f64]) {
        let dashes: Vec<String> = dashes.iter().copied().map(number).collect();
        let _ = writeln!(self.content, "[{}] 0 d", dashes.join(" "));
    }

    pub fn line(&mut self, points: &[(f64, f64)], closed: bool) {
        for (n, (x, y)) in points.iter().enumerate() {
            self.write(&[*x, *y], if n == 0 { "m" } else { "l" });
        }
        self.write(&[], if closed { "s" } else { "S" });
    }

    pub fn rectangle(&mut self, x: f64, y: f64, width: f64, height: f64, paint: Paint) {
        self.write(&[x, y, width, height], "re");
        self.write(&[], paint.operator());
    }

    pub fn rounded_rectangle(&mut self, x: f64, y: f64, width: f64, height: f64, radius: f64, paint: Paint) {
        let (right, top, handle) = (x + width, y + height, radius * (1.0 - QUARTER));
        self.write(&[x + radius, y], "m");
        self.write(&[right - radius, y], "l");
        self.write(&[right - handle, y, right, y + handle, right, y + radius], "c");
        self.write(&[right, top - radius], "l");
        self.write(&[right, top - handle, right - handle, top, right - radius, top], "c");
        self.write(&[x + radius, top], "l");
        self.write(&[x + handle, top, x, top - handle, x, top - radius], "c");
        self.write(&[x, y + radius], "l");
        self.write(&[x, y + handle, x + handle, y, x + radius, y], "c");
        self.write(&[], "h");
        self.write(&[], paint.operator());
    }

    pub fn disc(&mut self, x: f64, y: f64, radius: f64, paint: Paint) {
        self.rounded_rectangle(x - radius, y - radius, 2.0 * radius, 2.0 * radius, radius, paint);
    }

    pub fn text(&mut self, x: f64, y: f64, font: Font, size: f64, text: &str) {
        let _ = write!(self.content, "BT /{} {} Tf {} {} Td (", font.name(), number(size), number(x), number(y));
        for byte in encode(text) {
            match byte {
                b'(' | b')' | b'\\' => {
                    self.content.push('\\');
                    self.content.push(char::from(byte));
                }
                32..127 => self.content.push(char::from(byte)),
                _ => {
                    let _ = write!(self.content, "\\{byte:03o}");
                }
            }
        }
        self.content.push_str(") Tj ET\n");
    }
}

/// Adobe's widths of each letter of the encoding, from the space on, in thousandths of the size.
#[rustfmt::skip]
const REGULAR_WIDTHS: [u16; 224] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556,
    1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556,
    333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556,
    556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, 350,
    556, 350, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350,
    350, 222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 350, 500, 667,
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333,
    400, 584, 333, 333, 333, 556, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
];
#[rustfmt::skip]
const BOLD_WIDTHS: [u16; 224] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611,
    975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778,
    667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556,
    333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611,
    611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584, 350,
    556, 350, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 350, 611, 350,
    350, 278, 278, 500, 500, 350, 556, 1000, 333, 1000, 556, 333, 944, 350, 500, 667,
    278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 333,
    400, 584, 333, 333, 333, 611, 556, 278, 333, 333, 365, 556, 834, 834, 834, 611,
    722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278,
    611, 611, 611, 611, 611, 611, 611, 584, 611, 611, 611, 611, 611, 556, 611, 556,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_short() {
        for (value, text) in
            [(1.0, "1"), (0.5, "0.5"), (-0.000_01, "0"), (-0.05, "-0.05"), (12.345_67, "12.3457"), (100.0, "100")]
        {
            assert_eq!(number(value), text);
        }
    }

    #[test]
    fn widths_are_those_of_the_font() {
        assert!((Font::Bold.width("Aé", 10.0) - (7.22 + 5.56)).abs() < 1e-9);
        assert!((Font::Regular.width("i", 10.0) - 2.22).abs() < 1e-9);
    }

    #[test]
    fn text_is_escaped() {
        let mut canvas = Canvas::default();
        canvas.text(1.0, 2.0, Font::Bold, 8.0, "é (a) \\ Ω\n");
        let content = String::from_utf8(canvas.into_content()).unwrap();
        assert_eq!(content, "BT /Helvetica-Bold 8 Tf 1 2 Td (\\351 \\(a\\) \\\\ ??) Tj ET\n");
    }
}
