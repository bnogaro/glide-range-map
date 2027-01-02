//! Draws circles over a chart, on a PDF at exact scale.

mod contours;
mod download;
mod glide_ruler;
mod key;
mod labels;
mod layout;
mod legend;
mod lines;
mod map;
mod rings;
mod ruler;

pub use glide_ruler::{GlideRulers, MOST_RATIOS, Sheet};
pub use labels::{Badge, LETTER_SIZES, LetterWidth, Lettering};
pub use layout::{BINDING, CUT, Centre, Layout, PageSettings, Paper, SAFE, check_place, side_for};
pub use legend::{Contents, Entry, has_scales_apart, in_thousands};
pub use lines::{MarkedPoint, Stretch, marked_points, shared_stretches};
pub use map::{Drawn, Map, MapRequest, Plan, back_of, off_map_km, render_map};
pub use ruler::Ruler;

use crate::canvas::{Colour, Opacity};
use crate::glide::GlideSettings;

/// The chart already uses red, blue, green, orange and brown.
const CIRCLE_COLOUR: Colour = Colour::new(0xB0_00_9A);
const RATIO_COLOURS: [Colour; 3] = [Colour::new(0x7A_00_99), Colour::new(0x00_57_5C), Colour::new(0x8A_3B_00)];
/// Of the number of a chart, on the map and on its page.
pub const CHART_NUMBER: Colour = CIRCLE_COLOUR;
const BLACK: Colour = Colour::new(0x11_11_11);
const HALO: Colour = Colour::WHITE.with(Opacity::Medium);
const LABEL_BACKGROUND: Colour = Colour::WHITE.with(Opacity::High);

/// Each glide ratio keeps its colour, also where terrain blocks another one.
fn ratio_colour(settings: &GlideSettings, ratio: f64) -> Colour {
    let number = settings.glide_ratios().iter().position(|known| *known == ratio).unwrap_or(0);
    RATIO_COLOURS[number % RATIO_COLOURS.len()]
}
