//! Lines between sites drawn like a ruler: bars across them at round altitudes, instead of colours.

use super::labels::{Label, LabelPlacer, Lettering, Row};
use super::layout::Layout;
use super::lines::{Stretch, draw_dot};
use super::{BLACK, HALO, ratio_colour};
use crate::canvas::{Canvas, MM};
use crate::glide::{GlideSettings, Unit};
use crate::messages::short;

/// How the lines between sites show the altitude along them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineStyle {
    Colours,
    Ruler,
}

impl LineStyle {
    pub const ALL: [Self; 2] = [Self::Colours, Self::Ruler];

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.code() == code)
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Colours => "colours",
            Self::Ruler => "ruler",
        }
    }
}

const STEPS: [i64; 4] = [100, 200, 500, 1000];
/// Bars closer than this cannot be counted.
const LEAST_SPACING_MM: f64 = 3.0;
/// One bar in this many is longer.
const LONG_EVERY: i64 = 5;
pub const RULER_WIDTH: f64 = 1.5;
/// To each side of the line.
const SHORT_BAR: f64 = 2.8;
const LONG_BAR: f64 = 5.2;
const LABEL_GAP: f64 = 7.0;
/// Of the altitudes at the long bars, compared with the other letters.
const SMALL: f64 = 0.65;
const NUMBER_GAP: f64 = 1.0;

/// The altitude between two bars, in the printed unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ruler {
    pub step: i64,
    unit: Unit,
}

/// A bar across a line, at the place where a round altitude starts to be too low.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub altitude: i64,
    pub place: (f64, f64),
    /// Along the line, with length 1.
    along: (f64, f64),
}

impl Ruler {
    /// The same step for the whole map, wide enough where the altitude rises fastest: straight away from both sites.
    pub fn new(layout: &Layout, settings: &GlideSettings) -> Self {
        let unit = settings.unit();
        let millimetre_km = MM * layout.metres_per_point / 1000.0;
        let rise = unit.convert(1000.0 * LEAST_SPACING_MM * millimetre_km / settings.line_ratio());
        let step = STEPS.into_iter().find(|&step| step as f64 >= rise).unwrap_or(STEPS[STEPS.len() - 1]);
        Self { step, unit }
    }

    pub fn long_step(self) -> i64 {
        self.step * LONG_EVERY
    }

    pub fn bars(self, layout: &Layout, stretch: &Stretch) -> Vec<Bar> {
        let mut bars = Vec::new();
        let steps = |altitude: f64| self.unit.convert(altitude) / self.step as f64;
        for (altitudes, points) in stretch.altitudes.windows(2).zip(stretch.points.windows(2)) {
            let (start, end) = (steps(altitudes[0]), steps(altitudes[1]));
            let [from, to] = [points[0], points[1]].map(|point| layout.from_plane(point));
            let length = (to.0 - from.0).hypot(to.1 - from.1);
            // Half open, so that a bar at a point of the line is not drawn twice.
            for number in start.min(end).ceil() as i64..start.max(end).ceil() as i64 {
                let share = (number as f64 - start) / (end - start);
                bars.push(Bar {
                    altitude: number * self.step,
                    place: (from.0 + share * (to.0 - from.0), from.1 + share * (to.1 - from.1)),
                    along: ((to.0 - from.0) / length, (to.1 - from.1) / length),
                });
            }
        }
        bars
    }

    /// Whether counting the bars between two altitudes would be tedious.
    pub fn is_far(self, low_m: f64, high_m: f64) -> bool {
        self.unit.convert(high_m - low_m) > self.long_step() as f64
    }

    pub fn draw(self, canvas: &mut Canvas, layout: &Layout, stretches: &[Stretch]) {
        let mut paths: Vec<Vec<(f64, f64)>> = Vec::new();
        for stretch in stretches {
            paths.push(stretch.points.iter().map(|&point| layout.from_plane(point)).collect());
            paths.extend(self.bars(layout, stretch).iter().map(|bar| self.across(bar)));
        }
        draw_paths(canvas, &paths);
    }

    fn is_long(self, bar: &Bar) -> bool {
        bar.altitude % self.long_step() == 0
    }

    fn across(self, bar: &Bar) -> Vec<(f64, f64)> {
        let half = if self.is_long(bar) { LONG_BAR } else { SHORT_BAR };
        let (x, y) = (-bar.along.1 * half, bar.along.0 * half);
        vec![(bar.place.0 - x, bar.place.1 - y), (bar.place.0 + x, bar.place.1 + y)]
    }

    /// A piece of ruler for the legend, with its middle on this height.
    pub fn draw_sample(self, canvas: &mut Canvas, x: f64, y: f64) {
        const SPACING: f64 = 9.0;
        let mut paths = vec![vec![(x, y), (x + 7.0 * SPACING, y)]];
        paths.extend((1..=6).map(|number| {
            let place = (x + f64::from(number) * SPACING, y);
            self.across(&Bar { altitude: i64::from(number) * self.step, place, along: (1.0, 0.0) })
        }));
        draw_paths(canvas, &paths);
    }

    /// Write the altitude at a bar of each line that has none, or its bars would mean nothing.
    ///
    /// Returns the lines without room for it. A line without bars needs nothing.
    pub fn label_the_others(
        self,
        canvas: &mut Canvas,
        placer: &mut LabelPlacer<'_>,
        stretches: &[Stretch],
        written: &[usize],
        settings: &GlideSettings,
    ) -> Vec<usize> {
        let mut without = Vec::new();
        for (number, stretch) in stretches.iter().enumerate().filter(|(number, _)| !written.contains(number)) {
            let mut bars = self.bars(placer.layout, stretch);
            bars.sort_by_key(|bar| bar.altitude);
            let is_labelled = bars.iter().any(|bar| {
                let ratio = settings.line_ratio();
                let text = format!("{}: {}", short(ratio), bar.altitude);
                let rows: [Row; 1] = [vec![(text, ratio_colour(settings, ratio))]];
                let places = Label::new(&rows, placer.lettering, bar.place).framed().beside(LABEL_GAP);
                let Some(label) = places.iter().find(|label| placer.fits(label, None)) else { return false };
                label.draw(canvas);
                placer.take(label);
                draw_dot(canvas, bar.place);
                true
            });
            if !is_labelled && !bars.is_empty() {
                without.push(number);
            }
        }
        without
    }

    /// Write the altitude in small at one end of each long bar. Without room, the bar can still be counted.
    pub fn number_long_bars(
        self,
        canvas: &mut Canvas,
        placer: &mut LabelPlacer<'_>,
        stretches: &[Stretch],
        settings: &GlideSettings,
    ) {
        let lettering = Lettering { size: SMALL * placer.lettering.size, ..placer.lettering };
        let colour = ratio_colour(settings, settings.line_ratio());
        let lines: Vec<(f64, f64)> = stretches
            .iter()
            .flat_map(|stretch| &stretch.points)
            .map(|&point| placer.layout.from_plane(point))
            .collect();
        for stretch in stretches {
            for bar in self.bars(placer.layout, stretch).iter().filter(|bar| self.is_long(bar)) {
                let rows: [Row; 1] = [vec![(bar.altitude.to_string(), colour)]];
                let (across, up) = (-bar.along.1, bar.along.0);
                // From the bar to the middle of the text, which stays level.
                let half = lettering.widest(&rows) / 2.0 * across.abs() + lettering.size / 2.0 * up.abs();
                let away = LONG_BAR + NUMBER_GAP + half;
                let found = [away, -away].into_iter().find_map(|away| {
                    let place = (bar.place.0 + away * across, bar.place.1 + away * up);
                    let label = Label::new(&rows, lettering, place);
                    // Lines stop at a label, and this one must not cut a ruler.
                    let is_free = placer.fits(&label, None) && !lines.iter().any(|&point| label.hides(point));
                    is_free.then_some(label)
                });
                if let Some(label) = found {
                    label.draw(canvas);
                    placer.take(&label);
                }
            }
        }
    }
}

/// Black, on a light edge that keeps them apart from the chart.
fn draw_paths(canvas: &mut Canvas, paths: &[Vec<(f64, f64)>]) {
    canvas.round_joins(true);
    for (colour, width) in [(HALO, RULER_WIDTH + 2.4), (BLACK, RULER_WIDTH)] {
        canvas.line_colour(colour);
        canvas.line_width(width);
        for path in paths {
            canvas.line(path, false);
        }
    }
    canvas.round_joins(false);
}

#[cfg(test)]
mod tests {
    use super::super::layout::tests::{page, sheet};
    use super::super::lines::{marked_points, shared_stretches};
    use super::*;
    use crate::territories::{Contender, Territories};

    fn settings(unit: Unit) -> GlideSettings {
        GlideSettings::new(&[5.0, 10.0, 15.0, 20.0], &[10.0, 20.0], 300.0, unit).unwrap()
    }

    fn territories(settings: &GlideSettings) -> Territories {
        let site = |place, elevation_m| Contender { place, elevation_m, ground: None, north: 90.0 };
        let sites = vec![site((35.0, 25.0), 200.0), site((47.0, 25.0), 400.0), site((41.0, 35.0), 300.0)];
        Territories::new(sites, &settings.sharing_ratios(), 20.0)
    }

    /// Between two bars, a pilot reads the higher one.
    #[test]
    fn the_bars_never_say_too_little() {
        let layout = Layout::new(&page(), &sheet());
        for (unit, step) in [(Unit::Metres, 100), (Unit::Feet, 500)] {
            let settings = settings(unit);
            let ruler = Ruler::new(&layout, &settings);
            assert_eq!(ruler.step, step);
            let territories = territories(&settings);
            for stretch in shared_stretches(&layout, &territories, &settings) {
                let bars = ruler.bars(&layout, &stretch);
                assert!(bars.len() > 3);
                for bar in &bars {
                    let needed = territories.line_needed_m(&stretch.line, layout.to_plane(bar.place), 10.0) + 300.0;
                    let spare = bar.altitude as f64 - unit.convert(needed);
                    // A bar is a little early, never late.
                    assert!((-1e-6..2.0).contains(&spare), "{spare}");
                }
                // Each round altitude that the line goes through has its bar, as many times.
                let steps = |altitude: f64| (unit.convert(altitude) / step as f64).ceil() as i64;
                let crossed: i64 =
                    stretch.altitudes.windows(2).map(|ends| (steps(ends[0]) - steps(ends[1])).abs()).sum();
                assert_eq!(bars.len() as i64, crossed);
            }
        }
    }

    #[test]
    fn long_bars_have_their_altitude_where_there_is_room() {
        let layout = Layout::new(&page(), &sheet());
        let settings = settings(Unit::Metres);
        let ruler = Ruler::new(&layout, &settings);
        let stretches = shared_stretches(&layout, &territories(&settings), &settings);
        let long: usize = stretches
            .iter()
            .map(|stretch| ruler.bars(&layout, stretch).iter().filter(|bar| bar.altitude % 500 == 0).count())
            .sum();
        assert!(long > 3);
        let mut placer = LabelPlacer::new(&layout, Lettering::default());
        ruler.number_long_bars(&mut Canvas::default(), &mut placer, &stretches, &settings);
        assert_eq!(placer.labels.len(), long);
    }

    #[test]
    fn every_line_with_bars_has_an_altitude_or_is_named() {
        let layout = Layout::new(&page(), &sheet());
        let settings = settings(Unit::Metres);
        let ruler = Ruler::new(&layout, &settings);
        let territories = territories(&settings);
        let stretches = shared_stretches(&layout, &territories, &settings);
        let marked = marked_points(&layout, &territories, &stretches, &settings, Some(ruler));
        let all: Vec<usize> = (0..stretches.len()).collect();
        assert!(all.iter().all(|number| marked.iter().any(|point| point.stretches.contains(number))));

        let mut canvas = Canvas::default();
        let mut placer = LabelPlacer::new(&layout, Lettering::default());
        assert_eq!(ruler.label_the_others(&mut canvas, &mut placer, &stretches, &[], &settings).len(), 0);
        assert_eq!(placer.labels.len(), stretches.len());
        // No room anywhere.
        for x in 0..240 {
            for y in 0..180 {
                placer.take_mark((f64::from(x) * 5.0, f64::from(y) * 5.0));
            }
        }
        assert_eq!(ruler.label_the_others(&mut canvas, &mut placer, &stretches, &[], &settings), all);
        assert_eq!(ruler.label_the_others(&mut canvas, &mut placer, &stretches, &all, &settings).len(), 0);
    }
}
