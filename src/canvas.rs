//! Writes the drawing of a page as PDF instructions. All positions are in points from the bottom left.

use std::fmt::Write as _;

use crate::fonts::{Font, encode};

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

    /// Draw another canvas over this one.
    pub fn append(&mut self, other: &Self) {
        self.content.push_str(&other.content);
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

    /// Everything until the state is restored leaves these shapes empty, which are inside this rectangle.
    pub fn clip_around(&mut self, (x, y, width, height): (f64, f64, f64, f64), shapes: &[[(f64, f64); 4]]) {
        self.write(&[x, y, width, height], "re");
        for shape in shapes {
            for (n, (x, y)) in shape.iter().enumerate() {
                self.write(&[*x, *y], if n == 0 { "m" } else { "l" });
            }
            self.write(&[], "h");
        }
        self.write(&[], "W* n");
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

    /// Fill these rectangles as one shape, without thin gaps between those that touch.
    pub fn rectangles(&mut self, rectangles: &[(f64, f64, f64, f64)]) {
        for &(x, y, width, height) in rectangles {
            self.write(&[x, y, width, height], "re");
        }
        self.write(&[], Paint::Fill.operator());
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

    pub fn polygon(&mut self, corners: &[(f64, f64)], paint: Paint) {
        for (n, (x, y)) in corners.iter().enumerate() {
            self.write(&[*x, *y], if n == 0 { "m" } else { "l" });
        }
        self.write(&[], "h");
        self.write(&[], paint.operator());
    }

    pub fn disc(&mut self, x: f64, y: f64, radius: f64, paint: Paint) {
        self.rounded_rectangle(x - radius, y - radius, 2.0 * radius, 2.0 * radius, radius, paint);
    }

    /// A thin edge around letters, to be drawn before them.
    pub fn text_edge(&mut self, x: f64, y: f64, font: Font, size: f64, text: &str) {
        self.round_joins(true);
        self.write(&[1.0], "Tr");
        self.text(x, y, font, size, text);
        self.write(&[0.0], "Tr");
        self.round_joins(false);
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
    fn text_is_escaped() {
        let mut canvas = Canvas::default();
        canvas.text(1.0, 2.0, Font::Bold, 8.0, "é (a) \\ Ω\n");
        let content = String::from_utf8(canvas.into_content()).unwrap();
        assert_eq!(content, "BT /LiberationSans-Bold 8 Tf 1 2 Td (\\351 \\(a\\) \\\\ ??) Tj ET\n");
    }
}
