//! Where to get this program, for whoever sees a printed map: a QR code, with its link in letters.

use qrcodegen::{QrCode, QrCodeEcc};

use super::BLACK;
use crate::canvas::{Canvas, MM};
use crate::fonts::Font;
use crate::texts::Texts;

/// Maps are kept for years: this address is always that of the last version.
const PAGE: &str = "https://github.com/bnogaro/glide-range-map/releases/latest";
/// Of the code. Its squares are then 0.4 mm wide, which a phone reads and any printer can draw.
pub const SIDE: f64 = 14.0 * MM;
/// White that a phone needs around the code: four of its squares.
pub const QUIET: f64 = 1.8 * MM;
const SIZE: f64 = 8.0;
/// From line to line beside the code, in sizes of the letters.
const LINE: f64 = 1.3;

/// The address as people type it.
pub fn link() -> &'static str {
    PAGE.trim_start_matches("https://")
}

/// Draw the code with its lower left corner here.
pub fn draw_code(canvas: &mut Canvas, left: f64, bottom: f64) {
    let Ok(code) = QrCode::encode_text(PAGE, QrCodeEcc::Medium) else { return };
    let count = code.size();
    let square = SIDE / f64::from(count);
    let mut bars = Vec::new();
    for row in 0..count {
        let mut column = 0;
        while column < count {
            let dark = (column..count).take_while(|&x| code.get_module(x, row)).count() as i32;
            if dark > 0 {
                let y = bottom + f64::from(count - 1 - row) * square;
                bars.push((left + f64::from(column) * square, y, f64::from(dark) * square, square));
            }
            column += dark + 1;
        }
    }
    canvas.fill_colour(BLACK);
    canvas.rectangles(&bars);
}

/// Draw the code with the link beside it, at the foot of a page that has this much room from here to the right.
pub fn draw_with_link(canvas: &mut Canvas, left: f64, bottom: f64, width: f64, texts: &Texts) {
    draw_code(canvas, left, bottom);
    let x = left + SIDE + 2.0 * QUIET;
    let room = width - SIDE - 2.0 * QUIET;
    let widest = Font::Regular.width(texts.download, SIZE).max(Font::Bold.width(link(), SIZE));
    let size = SIZE * (room / widest).min(1.0);
    let y = bottom + SIDE / 2.0 + 0.3 * size;
    canvas.text(x, y, Font::Regular, size, texts.download);
    canvas.text(x, y - LINE * size, Font::Bold, size, link());
}
