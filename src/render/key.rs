//! The key of a small page: what the colours and lines mean, in a box over a corner of the map.

use super::layout::{Area, PageSettings};
use super::legend::{
    LINE, altitude_title, bar_km, draw_bar, kilometre, line_title, ratio_text, scale_text, title, warning, wrapped,
};
use super::map::ExplainedOn;
use super::ruler::{Ruler, SAMPLE_WIDTH};
use super::{BLACK, ratio_colour};
use crate::canvas::{Canvas, Colour, MM, Paint};
use crate::fonts::Font;
use crate::glide::GlideSettings;
use crate::messages::fill;

const WIDTH: f64 = 66.0 * MM;
const PADDING: f64 = 2.0 * MM;
const TITLE_SIZE: f64 = 8.0;
const SIZE: f64 = 6.5;
/// Between two parts, and between two things on a row.
const GAP: f64 = 2.0;
const ASIDE: f64 = 6.0;
/// The long bars of the sample are higher than letters.
const SAMPLE_HEIGHT: f64 = 9.5;
const LONGEST_BAR: f64 = 42.0 * MM;

pub struct Key {
    rows: Vec<Row>,
    /// Width and height in points.
    pub size: (f64, f64),
}

struct Row {
    /// From the row above.
    height: f64,
    font: Font,
    size: f64,
    words: Vec<(String, Colour)>,
    /// Also has a piece of the ruler.
    sample: bool,
    /// Also has the scale bar.
    bar: bool,
}

impl Row {
    fn new(font: Font, size: f64, words: Vec<(String, Colour)>) -> Self {
        Self { height: LINE * size, font, size, words, sample: false, bar: false }
    }

    fn width(&self) -> f64 {
        self.words.iter().map(|(text, _)| self.font.width(text, self.size) + ASIDE).sum()
    }
}

const ROOM: f64 = WIDTH - 2.0 * PADDING;

/// A text over as many rows as it needs. Only a word longer than a row makes the letters smaller.
fn rows_of(font: Font, text: &str, size: f64) -> Vec<Row> {
    let longest = text.split(' ').map(|word| font.width(word, size)).fold(0.0, f64::max);
    let size = size * (ROOM / longest).min(1.0);
    wrapped(font, text, size, ROOM).into_iter().map(|line| Row::new(font, size, vec![(line, BLACK)])).collect()
}

impl Key {
    pub fn new(settings: &GlideSettings, page: &PageSettings, ruler: Ruler, explained_on: ExplainedOn) -> Self {
        let mut parts = vec![rows_of(Font::Bold, &title(page), TITLE_SIZE)];
        let scale = Row::new(Font::Bold, SIZE, vec![(scale_text(page.scale, LONGEST_BAR), BLACK)]);
        parts.push(vec![Row { bar: true, ..scale }]);

        let mut altitudes = rows_of(Font::Bold, &altitude_title(settings, page), SIZE);
        let mut ratios = Row::new(Font::Bold, SIZE, Vec::new());
        for &ratio in settings.glide_ratios() {
            let text = ratio_text(page, ratio);
            if !ratios.words.is_empty() && ratios.width() + Font::Bold.width(&text, SIZE) > ROOM {
                altitudes.push(std::mem::replace(&mut ratios, Row::new(Font::Bold, SIZE, Vec::new())));
            }
            ratios.words.push((text, ratio_colour(settings, ratio)));
        }
        altitudes.push(ratios);
        parts.push(altitudes);

        let is_alone = explained_on == ExplainedOn::Back;
        if page.draws_lines() && is_alone {
            let mut lines = rows_of(Font::Bold, &line_title(settings, page, ruler), SIZE);
            if lines.last().is_none_or(|last| last.width() + SAMPLE_WIDTH > ROOM) {
                lines.push(Row::new(Font::Bold, SIZE, Vec::new()));
            }
            if let Some(last) = lines.last_mut() {
                (last.sample, last.height) = (true, SAMPLE_HEIGHT);
            }
            parts.push(lines);
        }
        if is_alone {
            parts.push(rows_of(Font::Bold, warning(page), SIZE));
        }
        let texts = page.language.texts();
        let explained = match explained_on {
            ExplainedOn::Page(number) => fill(texts.before, &[("page", number.to_string().into())]),
            ExplainedOn::Back | ExplainedOn::BackInBooklet => texts.back.to_owned(),
        };
        parts.push(rows_of(Font::Regular, &explained, SIZE));
        for part in parts.iter_mut().skip(1) {
            part[0].height += GAP;
        }
        let rows: Vec<Row> = parts.into_iter().flatten().collect();
        let height = rows.iter().map(|row| row.height).sum::<f64>() + 2.0 * PADDING;
        Self { rows, size: (WIDTH, height) }
    }

    pub fn draw(&self, canvas: &mut Canvas, area: Area, page: &PageSettings, ruler: Ruler) {
        canvas.fill_colour(Colour::WHITE);
        canvas.line_colour(BLACK);
        canvas.line_width(0.8);
        canvas.rectangle(area.left, area.bottom, area.width, area.height, Paint::Both);
        let left = area.left + PADDING;
        // Letters stand on their row, with a little of them under it.
        let mut y = area.bottom + area.height - PADDING + 0.2 * SIZE;
        for row in &self.rows {
            y -= row.height;
            let mut x = left;
            if row.bar {
                draw_bar(canvas, left, y, page.scale, LONGEST_BAR);
                x += bar_km(page.scale, LONGEST_BAR) * kilometre(page.scale) + ASIDE;
            }
            for (text, colour) in &row.words {
                canvas.fill_colour(*colour);
                canvas.text(x, y, row.font, row.size, text);
                x += row.font.width(text, row.size) + ASIDE;
            }
            if row.sample {
                ruler.draw_sample(canvas, x, y + 0.35 * SIZE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::tests::page;
    use super::*;
    use crate::glide::Unit;
    use crate::texts::Language;

    #[test]
    fn everything_stays_in_the_box() {
        let settings = GlideSettings::new(&[20.0], &[12.5, 22.5, 32.5], 300.0, Unit::Feet).unwrap();
        for (language, scale, name) in [
            (Language::French, 125_000.0, "Montagne Noire"),
            (Language::English, 250_000.0, ""),
            (Language::English, 500_000.0, "A site with a very long name, much longer than the box is wide"),
            (Language::French, 60_000.0, &"x".repeat(90)),
        ] {
            let mut page = PageSettings { scale, language, ..page() };
            name.clone_into(&mut page.centre.name);
            let key = Key::new(&settings, &page, Ruler::new(scale, &settings), ExplainedOn::Back);
            for row in &key.rows {
                let bar = if row.bar { bar_km(scale, LONGEST_BAR) * kilometre(scale) + ASIDE } else { 0.0 };
                let sample = if row.sample { SAMPLE_WIDTH + ASIDE } else { 0.0 };
                // Each thing counts the space after it, also the last.
                assert!(row.width() + bar + sample - ASIDE <= ROOM + 1e-6, "{scale} {:?}", row.words);
            }
            assert!(key.size.1 < 60.0 * MM);
        }
    }
}
