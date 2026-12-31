//! The fonts of the page, and how wide their letters are.

/// They all go inside the file: a print shop refuses one that is not there, or puts another in its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Regular,
    Bold,
    Condensed,
    Narrow,
}

/// A font that goes inside the file, with its measures in thousandths of the size.
pub struct Embedded {
    pub data: &'static [u8],
    pub bounds: [i32; 4],
    pub ascent: i32,
    pub descent: i32,
    pub capitals: i32,
}

static REGULAR: Embedded = Embedded {
    data: include_bytes!("../assets/LiberationSans-Regular.ttf"),
    bounds: [-544, -303, 1302, 980],
    ascent: 905,
    descent: -212,
    capitals: 688,
};
static BOLD: Embedded = Embedded {
    data: include_bytes!("../assets/LiberationSans-Bold.ttf"),
    bounds: [-482, -376, 1304, 1033],
    ascent: 905,
    descent: -212,
    capitals: 688,
};
static CONDENSED: Embedded = Embedded {
    data: include_bytes!("../assets/BarlowCondensed-SemiBold.ttf"),
    bounds: [-603, -223, 995, 1072],
    ascent: 1000,
    descent: -200,
    capitals: 700,
};
static NARROW: Embedded = Embedded {
    data: include_bytes!("../assets/ArchivoNarrow-SemiBold.ttf"),
    bounds: [-169, -257, 1072, 1050],
    ascent: 1035,
    descent: -312,
    capitals: 686,
};

impl Font {
    /// The fonts of the legend, which every page has.
    pub const LEGEND: [Self; 2] = [Self::Regular, Self::Bold];

    pub fn name(self) -> &'static str {
        match self {
            Self::Regular => "LiberationSans",
            Self::Bold => "LiberationSans-Bold",
            Self::Condensed => "BarlowCondensed-SemiBold",
            Self::Narrow => "ArchivoNarrow-SemiBold",
        }
    }

    pub fn embedded(self) -> &'static Embedded {
        match self {
            Self::Regular => &REGULAR,
            Self::Bold => &BOLD,
            Self::Condensed => &CONDENSED,
            Self::Narrow => &NARROW,
        }
    }

    /// Of each letter of the encoding, from the space on, in thousandths of the size.
    pub fn widths(self) -> &'static [u16; 224] {
        match self {
            Self::Regular => &REGULAR_WIDTHS,
            Self::Bold => &BOLD_WIDTHS,
            Self::Condensed => &CONDENSED_WIDTHS,
            Self::Narrow => &NARROW_WIDTHS,
        }
    }

    pub fn width(self, text: &str, size: f64) -> f64 {
        let widths = self.widths();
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

/// The widths of each letter of the encoding, from the space on, in thousandths of the size.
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
    278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 552,
    400, 549, 333, 333, 333, 576, 537, 333, 333, 333, 365, 556, 834, 834, 834, 611,
    667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278,
    556, 556, 556, 556, 556, 556, 556, 549, 611, 556, 556, 556, 556, 500, 556, 500,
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
    278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 552,
    400, 549, 333, 333, 333, 576, 556, 333, 333, 333, 365, 556, 834, 834, 834, 611,
    722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
    722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
    556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278,
    611, 611, 611, 611, 611, 611, 611, 549, 611, 611, 611, 611, 611, 556, 611, 556,
];

#[rustfmt::skip]
const CONDENSED_WIDTHS: [u16; 224] = [
    200, 269, 306, 606, 434, 772, 581, 152, 279, 279, 361, 439, 199, 325, 211, 386,
    450, 274, 425, 426, 459, 428, 429, 392, 434, 423, 252, 218, 439, 439, 439, 413,
    759, 456, 462, 457, 472, 435, 415, 462, 477, 224, 443, 477, 415, 538, 507, 467,
    457, 455, 461, 434, 452, 478, 471, 665, 460, 456, 406, 330, 386, 330, 413, 405,
    206, 434, 437, 422, 437, 426, 291, 431, 439, 215, 211, 433, 199, 665, 439, 432,
    441, 441, 313, 398, 282, 438, 415, 592, 417, 403, 368, 319, 171, 319, 480, 381,
    495, 381, 600, 475, 309, 679, 356, 356, 277, 1015, 434, 298, 690, 381, 406, 381,
    381, 165, 165, 316, 316, 302, 377, 593, 320, 532, 399, 311, 679, 381, 368, 456,
    200, 269, 422, 512, 547, 528, 171, 419, 346, 807, 286, 463, 439, 325, 435, 391,
    359, 439, 258, 275, 206, 443, 498, 215, 140, 153, 290, 463, 697, 682, 771, 413,
    456, 456, 456, 456, 456, 456, 735, 457, 435, 435, 435, 435, 224, 224, 224, 224,
    507, 507, 467, 467, 467, 467, 467, 389, 597, 478, 478, 478, 478, 456, 457, 450,
    433, 433, 433, 433, 433, 433, 674, 422, 426, 426, 426, 426, 182, 182, 182, 182,
    443, 439, 432, 432, 432, 432, 432, 439, 462, 439, 439, 439, 439, 403, 433, 403,
];

#[rustfmt::skip]
const NARROW_WIDTHS: [u16; 224] = [
    228, 258, 355, 456, 456, 729, 577, 182, 273, 273, 319, 479, 228, 273, 228, 228,
    456, 456, 456, 456, 456, 456, 456, 456, 456, 456, 258, 258, 479, 479, 479, 486,
    811, 577, 577, 592, 592, 547, 501, 638, 592, 228, 440, 577, 486, 683, 592, 638,
    547, 638, 592, 547, 501, 592, 547, 774, 547, 547, 501, 258, 228, 258, 447, 456,
    0, 456, 486, 440, 486, 456, 258, 486, 486, 228, 212, 440, 212, 713, 486, 486,
    486, 486, 303, 440, 258, 486, 440, 622, 440, 440, 410, 304, 224, 304, 479, 500,
    456, 500, 212, 456, 363, 820, 456, 456, 0, 820, 547, 273, 820, 500, 501, 500,
    500, 212, 212, 363, 363, 287, 456, 820, 0, 820, 440, 273, 774, 500, 410, 547,
    228, 273, 456, 456, 456, 456, 224, 456, 0, 604, 303, 456, 479, 273, 604, 440,
    400, 549, 273, 273, 0, 486, 451, 228, 0, 273, 299, 456, 683, 683, 683, 501,
    577, 577, 577, 577, 577, 577, 820, 592, 547, 547, 547, 547, 228, 228, 228, 228,
    592, 592, 638, 638, 638, 638, 638, 479, 638, 592, 592, 592, 592, 547, 547, 501,
    456, 456, 456, 456, 456, 456, 729, 440, 456, 456, 456, 456, 228, 228, 228, 228,
    486, 486, 486, 486, 486, 486, 486, 549, 486, 486, 486, 486, 486, 440, 486, 440,
];

#[cfg(test)]
mod tests {
    use skrifa::instance::{LocationRef, Size};
    use skrifa::{FontRef, MetadataProvider};

    use super::*;

    #[test]
    fn widths_are_those_of_the_font() {
        assert!((Font::Bold.width("Aé", 10.0) - (7.22 + 5.56)).abs() < 1e-9);
        assert!((Font::Regular.width("i", 10.0) - 2.22).abs() < 1e-9);
    }

    /// Labels would hide each other if the letters were wider than the tables say.
    #[test]
    fn the_embedded_fonts_measure_what_the_tables_say() {
        for font in [Font::Regular, Font::Bold, Font::Condensed, Font::Narrow] {
            let embedded = font.embedded();
            let file = FontRef::new(embedded.data).unwrap();
            let measures = file.metrics(Size::new(1000.0), LocationRef::default());
            let bounds = measures.bounds.unwrap();
            let found = [bounds.x_min, bounds.y_min, bounds.x_max, bounds.y_max, measures.ascent, measures.descent];
            let [left, bottom, right, top] = embedded.bounds;
            let written = [left, bottom, right, top, embedded.ascent, embedded.descent];
            assert_eq!(found.map(|side| side.round() as i32), written);
            assert_eq!(measures.cap_height.unwrap().round() as i32, embedded.capitals);
            let widths = file.glyph_metrics(Size::new(1000.0), LocationRef::default());
            for byte in 32..=255_u8 {
                let letter = encoding_rs::WINDOWS_1252.decode_without_bom_handling(&[byte]).0.chars().next().unwrap();
                // A few bytes have no letter, and no text has them.
                let Some(glyph) = file.charmap().map(letter) else {
                    assert!(letter.is_control(), "{font:?} has no {letter}");
                    continue;
                };
                let width = widths.advance_width(glyph).unwrap().round() as u16;
                assert_eq!(width, font.widths()[usize::from(byte) - 32], "{letter}");
            }
        }
    }
}
