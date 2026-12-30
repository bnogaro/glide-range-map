//! The charts of airfields that the SIA publishes for visual flight, the "cartes VAC".

use std::path::Path;
use std::sync::Arc;

use hayro::hayro_interpret::font::GlyphRun;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache,
    InterpreterSettings, SoftMask, interpret_page,
};
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::{Affine, BezPath, Rect};
use jiff::ToSpan;
use jiff::civil::{Date, date};
use regex::Regex;

use crate::internet::{Internet, Progress, copy};
use crate::messages::Error;
use crate::pdf::Pages;
use crate::sites::{LandingSite, decode};

const SIA: &str = "https://www.sia.aviation-civile.gouv.fr/media/dvd";
/// A day on which charts changed. The whole world changes them on the same days, this many days apart.
const A_CHANGE: Date = date(2026, 12, 24);
const CYCLE_DAYS: i32 = 28;
/// In the title of the charts wanted here.
const LANDING: &[u8] = b"ATTERRISSAGE";

/// The time for which one version of the charts is in force.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cycle {
    pub from: Date,
    /// The last day.
    pub until: Date,
}

impl Cycle {
    pub fn on(day: Date) -> Self {
        let days = (day - A_CHANGE).get_days();
        let from = day.saturating_sub(days.rem_euclid(CYCLE_DAYS).days());
        Self { from, until: from.saturating_add((CYCLE_DAYS - 1).days()) }
    }

    fn folder(self) -> String {
        format!("{SIA}/eAIP_{}/Atlas-VAC", self.from.strftime("%d_%b_%Y").to_string().to_uppercase())
    }
}

/// The charts of one airfield.
pub struct Chart {
    pub code: String,
    pub pages: Pages,
    /// Of the first landing chart, from 0. None when no page says that it is one.
    pub landing: Option<usize>,
}

/// The codes of the airfields that have charts in a cycle.
pub fn read_codes(internet: &dyn Internet, cycle: Cycle) -> Result<Vec<String>, Error> {
    let list = decode(&download(internet, &format!("{}/Javascript/AeroArraysVac.js", cycle.folder()))?);
    let code = Regex::new(r#""(LF[A-Z]{2})""#).map_err(|_| no_list())?;
    let mut codes: Vec<String> = code.captures_iter(&list).map(|found| found[1].to_owned()).collect();
    codes.sort_unstable();
    codes.dedup();
    if codes.is_empty() { Err(no_list()) } else { Ok(codes) }
}

fn no_list() -> Error {
    Error::plain("the SIA's list of VAC charts cannot be read")
}

/// The code of an airfield, as the SIA has them. Other sites, such as ultralight fields, have longer ones or none.
pub fn code_of(site: &LandingSite) -> Option<&str> {
    let code = site.code.trim();
    (code.len() == 4 && code.starts_with("LF") && code.bytes().all(|letter| letter.is_ascii_uppercase()))
        .then_some(code)
}

/// The charts of an airfield, by its code from the list.
pub fn read_chart(internet: &dyn Internet, cycle: Cycle, code: &str) -> Result<Chart, Error> {
    let name = format!("AD-2.{code}.pdf");
    let data = download(internet, &format!("{}/PDF_AIPparSSection/VAC/AD/{name}", cycle.folder()))?;
    let pages = Pages::read(&data, Path::new(&name))?;
    Ok(Chart { code: code.to_owned(), pages, landing: landing_page(data) })
}

fn download(internet: &dyn Internet, address: &str) -> Result<Vec<u8>, Error> {
    let mut data = Vec::new();
    copy(internet, address, &mut data, &Progress::default())?;
    Ok(data)
}

fn landing_page(data: Vec<u8>) -> Option<usize> {
    let pdf = Pdf::new(Arc::new(data)).ok()?;
    // The text pages, which can have this word too, come after the charts.
    pdf.pages().iter().position(|page| has_word(&letters(page), LANDING))
}

/// Whether a word is there, when each letter has a number that nobody knows: only that word has the same letters at
/// the same places. The fonts of the charts number their letters in their own way, and don't say how.
fn has_word(numbers: &[u32], word: &[u8]) -> bool {
    let same = |part: &[u32]| (0..word.len()).all(|n| (0..n).all(|m| (part[n] == part[m]) == (word[n] == word[m])));
    numbers.windows(word.len()).any(same)
}

/// The numbers of the letters of a page, in the order they are drawn.
fn letters(page: &Page<'_>) -> Vec<u32> {
    let mut letters = Letters(Vec::new());
    let cache = InterpreterCache::new();
    let everywhere = Rect::new(-1e4, -1e4, 1e4, 1e4);
    let mut context = Context::new(Affine::IDENTITY, everywhere, &cache, page.xref(), InterpreterSettings::default());
    interpret_page(page, &mut context, &mut letters);
    letters.0
}

/// Takes the letters of a page, and draws nothing.
struct Letters(Vec<u32>);

impl<'a> Device<'a> for Letters {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, _: DrawProps<'a>, _: &DrawMode) {
        self.0.extend(run.glyphs().iter().map(|glyph| glyph.char_code()));
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charts_change_every_four_weeks() {
        for (day, from, until, folder) in [
            ("2026-12-24", "2026-12-24", "2027-01-20", "eAIP_24_DEC_2026"),
            ("2027-01-20", "2026-12-24", "2027-01-20", "eAIP_24_DEC_2026"),
            ("2027-01-21", "2027-01-21", "2027-02-17", "eAIP_21_JAN_2027"),
            ("2026-12-23", "2026-11-26", "2026-12-23", "eAIP_26_NOV_2026"),
            ("2025-08-10", "2025-08-07", "2025-09-03", "eAIP_07_AUG_2025"),
        ] {
            let cycle = Cycle::on(day.parse().unwrap());
            assert_eq!(cycle, Cycle { from: from.parse().unwrap(), until: until.parse().unwrap() });
            assert!(cycle.folder().contains(folder), "{}", cycle.folder());
        }
    }

    #[test]
    fn a_word_is_known_by_its_repeated_letters() {
        let numbers = |text: &str| text.bytes().map(|letter| u32::from(letter) * 7 % 251).collect::<Vec<_>>();
        assert!(has_word(&numbers("X1 ATTERRISSAGE A VUE"), LANDING));
        assert!(!has_word(&numbers("APPROCHE A VUE Visual approach"), LANDING));
        assert!(!has_word(&numbers("ATTER"), LANDING));
    }
}
