use super::labels::{Label, LabelPlacer, Row};
use super::layout::Layout;
use super::ruler::Ruler;
use super::{BLACK, HALO, ratio_colour};
use crate::canvas::{Canvas, Colour, MM, Paint};
use crate::glide::{GlideSettings, Unit, printed_altitude};
use crate::messages::short;
use crate::territories::{Point, SharedLine, Territories, apart};

/// Along a line shared by two sites, from the lowest altitude to the highest. Each is darker than the one before,
/// so that the order also shows without colours.
const LINE_COLOURS: [Colour; 6] = [
    Colour::new(0xFF_F3_A0),
    Colour::new(0xFF_C9_28),
    Colour::new(0xF9_8A_1B),
    Colour::new(0xD1_4A_12),
    Colour::new(0x8C_22_07),
    Colour::new(0x3F_0D_02),
];
pub const LINE_WIDTH: f64 = 2.3;
const SCALE_STEPS: [i64; 12] = [10, 20, 50, 100, 200, 300, 400, 500, 1000, 2000, 3000, 5000];
/// Lines that meet do not end at the very same point, because each is measured in whole millimetres.
const SAME_PLACE_MM: f64 = 3.0;
/// Two points closer than this say nearly the same, and crowd the map.
const POINT_SPACING_MM: usize = 12;
/// The end of a line is written only when it says more than the lowest point does.
const LEAST_RISE_M: f64 = 30.0;
const POINT_RADIUS: f64 = 2.6;
const POINT_GAP: f64 = 5.0;

/// A part of a shared line that shows on the map, as one point per millimetre of paper.
#[derive(Clone, Debug)]
pub struct Stretch {
    pub line: SharedLine,
    pub points: Vec<Point>,
    /// At the glide ratio of the line, with the margin, in metres.
    pub altitudes: Vec<f64>,
}

/// One colour for each band of altitudes. A band is named by its top, which is enough in all of it.
#[derive(Clone, Debug, PartialEq)]
pub struct LineColours {
    tops: Vec<i64>,
}

impl LineColours {
    pub fn covering(altitudes_m: impl Iterator<Item = f64>, unit: Unit) -> Self {
        let (lowest, highest) = altitudes_m
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| (low.min(value), high.max(value)));
        if lowest > highest {
            return Self { tops: Vec::new() };
        }
        let band = |altitude: i64, step: i64| altitude.div_euclid(step) + i64::from(altitude.rem_euclid(step) > 0);
        let bands = |step| (band(printed_altitude(lowest, unit), step), band(printed_altitude(highest, unit), step));
        let step = SCALE_STEPS
            .into_iter()
            .find(|&step| {
                let (first, last) = bands(step);
                last - first < LINE_COLOURS.len() as i64
            })
            .unwrap_or(SCALE_STEPS[SCALE_STEPS.len() - 1]);
        let (first, last) = bands(step);
        Self { tops: (first..=last).map(|number| step * number).collect() }
    }

    pub fn shown(&self) -> impl Iterator<Item = (i64, Colour)> {
        // A short scale uses colours far apart.
        let last = (self.tops.len().max(2) - 1) as f64;
        self.tops.iter().enumerate().map(move |(number, top)| {
            let place = (number as f64 * (LINE_COLOURS.len() - 1) as f64 / last).round_ties_even() as usize;
            (*top, LINE_COLOURS[place.min(LINE_COLOURS.len() - 1)])
        })
    }

    fn colour_of(&self, altitude: i64) -> Colour {
        let found = self.shown().find(|(top, _)| altitude <= *top);
        found.map_or(LINE_COLOURS[LINE_COLOURS.len() - 1], |(_, colour)| colour)
    }
}

/// A place on shared lines where the altitudes are written.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkedPoint {
    pub place: (f64, f64),
    /// For each glide ratio that is clear there.
    pub altitudes_m: Vec<(f64, f64)>,
    /// The numbers of the stretches that it is on.
    pub stretches: Vec<usize>,
}

pub fn shared_stretches(layout: &Layout, territories: &Territories, settings: &GlideSettings) -> Vec<Stretch> {
    let mut stretches = Vec::new();
    for line in territories.lines() {
        for points in paths_on_map(layout, &line.points) {
            if points.len() < 2 {
                continue;
            }
            let needed = |&point| territories.line_needed_m(&line, point, territories.glide_ratio());
            let altitudes = points.iter().map(|point| settings.margin_m() + needed(point)).collect();
            stretches.push(Stretch { line: line.clone(), points, altitudes });
        }
    }
    stretches
}

/// The stretches of a line that the map shows, as one point per millimetre of paper.
fn paths_on_map(layout: &Layout, line: &[Point]) -> Vec<Vec<Point>> {
    let step_km = MM * layout.metres_per_point / 1000.0;
    let Some(&first) = line.first() else { return Vec::new() };
    let mut path = vec![first];
    for ends in line.windows(2) {
        let (start, end) = (ends[0], ends[1]);
        let count = (apart(start, end) / step_km).ceil();
        path.extend((1..=count as usize).map(|n| {
            let share = |from: f64, to: f64| from + (to - from) * n as f64 / count;
            (share(start.0, end.0), share(start.1, end.1))
        }));
    }
    // The first of these points are closer together than 1 mm where the line bends.
    let mut last = first;
    let mut even = vec![first];
    for point in path {
        if apart(last, point) >= step_km * (1.0 - 1e-6) {
            even.push(point);
            last = point;
        }
    }
    even.split(|&point| !layout.contains(layout.from_plane(point)))
        .filter(|stretch| !stretch.is_empty())
        .map(<[Point]>::to_vec)
        .collect()
}

/// Colour each line by the altitude needed along it, on a dark edge that keeps it apart from the chart.
pub fn draw_shared_lines(
    canvas: &mut Canvas,
    layout: &Layout,
    stretches: &[Stretch],
    colours: &LineColours,
    unit: Unit,
) {
    let paths: Vec<Vec<(f64, f64)>> = stretches
        .iter()
        .map(|stretch| stretch.points.iter().map(|&point| layout.from_plane(point)).collect())
        .collect();
    canvas.round_joins(true);
    for (colour, width) in [(HALO, LINE_WIDTH + 3.0), (BLACK, LINE_WIDTH + 1.2)] {
        canvas.line_colour(colour);
        canvas.line_width(width);
        for path in &paths {
            canvas.line(path, false);
        }
    }
    canvas.line_width(LINE_WIDTH);
    for (stretch, path) in stretches.iter().zip(&paths) {
        // Each piece has the colour of its higher end.
        let pieces: Vec<Colour> = stretch
            .altitudes
            .windows(2)
            .map(|ends| colours.colour_of(printed_altitude(ends[0].max(ends[1]), unit)))
            .collect();
        let mut start = 0;
        for same in pieces.chunk_by(|one, next| one == next) {
            canvas.line_colour(same[0]);
            canvas.line(&path[start..=start + same.len()], false);
            start += same.len();
        }
    }
    canvas.round_joins(false);
}

/// The lowest point of each line, and its ends, where it is highest. Lines that meet share one point.
///
/// On a ruler, the bars give the altitude at an end, unless there are too many of them to count.
pub fn marked_points(
    layout: &Layout,
    territories: &Territories,
    stretches: &[Stretch],
    settings: &GlideSettings,
    ruler: Option<Ruler>,
) -> Vec<MarkedPoint> {
    /// A stretch and one of its points.
    type Spot = (usize, usize);
    let millimetre = MM * layout.metres_per_point / 1000.0;
    let mut spots: Vec<Spot> = Vec::new();
    let mut ends: Vec<Spot> = Vec::new();
    // Not worth a point, but one that is there anyway must be high enough for these lines too.
    let mut quiet_ends: Vec<Spot> = Vec::new();
    for (number, stretch) in stretches.iter().enumerate() {
        let last = stretch.points.len() - 1;
        let low = (0..=last).min_by(|&a, &b| stretch.altitudes[a].total_cmp(&stretch.altitudes[b])).unwrap_or(0);
        if let Some(ruler) = ruler {
            spots.push((number, low));
            for end in [0, last].into_iter().filter(|&end| end != low) {
                let is_far = ruler.is_far(stretch.altitudes[low], stretch.altitudes[end]);
                if is_far { &mut ends } else { &mut quiet_ends }.push((number, end));
            }
            continue;
        }
        // A line that only rises has its lowest point at the place where it meets others: that one is an end.
        if POINT_SPACING_MM <= low && low + POINT_SPACING_MM <= last {
            spots.push((number, low));
            let rises = |&end: &usize| stretch.altitudes[end] - stretch.altitudes[low] >= LEAST_RISE_M;
            ends.extend([0, last].into_iter().filter(rises).map(|end| (number, end)));
        } else {
            ends.extend([(number, 0), (number, last)]);
        }
    }
    let altitude = |(number, index): Spot| stretches[number].altitudes[index];
    let place_of = |(number, index): Spot| stretches[number].points[index];
    ends.sort_by(|&a, &b| altitude(b).total_cmp(&altitude(a)));
    let quiet_from = spots.len() + ends.len();
    let mut groups: Vec<Vec<Spot>> = Vec::new();
    for (order, spot) in spots.into_iter().chain(ends).chain(quiet_ends).enumerate() {
        let place = place_of(spot);
        let nearest = groups
            .iter_mut()
            .map(|group| (apart(place_of(group[0]), place) / millimetre, group))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match nearest {
            Some((distance, group)) if distance < POINT_SPACING_MM as f64 => {
                if distance <= SAME_PLACE_MM {
                    group.push(spot);
                }
            }
            _ if order >= quiet_from => {}
            _ => groups.push(vec![spot]),
        }
    }
    groups
        .iter()
        .map(|group| {
            // One point for lines that meet, with altitudes good for all their sites and from all their ends.
            let places: Vec<Point> = group.iter().map(|&spot| place_of(spot)).collect();
            let everywhere =
                || group.iter().flat_map(|(number, _)| places.iter().map(|&place| (&stretches[*number].line, place)));
            let altitudes_m = settings
                .glide_ratios()
                .iter()
                // The line itself is only where the ground allows its own glide ratio.
                .filter(|&&ratio| {
                    ratio == territories.glide_ratio()
                        || everywhere().all(|(line, place)| territories.line_is_clear(line, place, ratio))
                })
                .map(|&ratio| {
                    let needed = everywhere().map(|(line, place)| territories.line_needed_m(line, place, ratio));
                    (ratio, settings.margin_m() + needed.fold(f64::NEG_INFINITY, f64::max))
                })
                .collect();
            let numbers = group.iter().map(|(number, _)| *number).collect();
            MarkedPoint { place: layout.from_plane(places[0]), altitudes_m, stretches: numbers }
        })
        .collect()
}

/// Returns the numbers of the stretches with an altitude written on them.
pub fn draw_marked_points(
    canvas: &mut Canvas,
    placer: &mut LabelPlacer<'_>,
    points: &[MarkedPoint],
    stretches: &[Stretch],
    settings: &GlideSettings,
) -> Vec<usize> {
    let mut written = Vec::new();
    let layout = placer.layout;
    let along: Vec<(f64, f64)> =
        stretches.iter().flat_map(|stretch| &stretch.points).map(|&point| layout.from_plane(point)).collect();
    for point in points {
        let rows: Vec<Row> = point
            .altitudes_m
            .iter()
            .map(|(ratio, altitude)| {
                let text = format!("{}: {}", short(*ratio), printed_altitude(*altitude, settings.unit()));
                vec![(text, ratio_colour(settings, *ratio))]
            })
            .collect();
        let label = Label::new(&rows, placer.lettering, point.place).framed();
        let best = label
            .beside(POINT_GAP)
            .into_iter()
            .filter(|place| placer.fits(place, Some(point.place)))
            .min_by_key(|place| along.iter().filter(|&&other| place.hides(other)).count());
        // Without its altitudes, the dot would mean nothing.
        let Some(best) = best else { continue };
        best.draw(canvas);
        placer.take(&best);
        draw_dot(canvas, point.place);
        written.extend(&point.stretches);
    }
    written
}

pub fn draw_dot(canvas: &mut Canvas, (x, y): (f64, f64)) {
    canvas.line_colour(Colour::WHITE);
    canvas.fill_colour(BLACK);
    canvas.line_width(0.8);
    canvas.disc(x, y, POINT_RADIUS, Paint::Both);
}

#[cfg(test)]
mod tests {
    use super::super::layout::tests::{page, sheet};
    use super::*;
    use crate::territories::Contender;

    #[test]
    fn the_colour_of_a_line_never_says_too_little() {
        for unit in [Unit::Metres, Unit::Feet] {
            for (lowest, highest) in
                [(580.0, 2430.0), (900.0, 900.0), (747.0, 1210.0), (300.0, 9000.0), (1000.0, 1200.0)]
            {
                let colours = LineColours::covering([highest, lowest].into_iter(), unit);
                let shown: Vec<(i64, Colour)> = colours.shown().collect();
                assert!((1..=LINE_COLOURS.len()).contains(&shown.len()));
                for (number, (_, colour)) in shown.iter().enumerate() {
                    assert!(shown[number + 1..].iter().all(|(_, other)| other != colour));
                }
                for part in 0..=10 {
                    let altitude = printed_altitude(lowest + (highest - lowest) * f64::from(part) / 10.0, unit);
                    let colour = colours.colour_of(altitude);
                    let (top, _) = *shown.iter().find(|(_, other)| *other == colour).unwrap();
                    assert!(top >= altitude, "{top} {altitude}");
                    // And it is the lowest band that is enough.
                    assert!(!shown.iter().any(|(other, _)| altitude <= *other && *other < top));
                }
            }
        }
        assert_eq!(LineColours::covering(std::iter::empty(), Unit::Metres).shown().count(), 0);
    }

    /// Three sites around a place where their lines meet.
    #[test]
    fn marked_altitudes_reach_all_the_sites_that_meet_there() {
        let site = |place, elevation_m| Contender { place, elevation_m, ground: None, north: 90.0 };
        let sites = [site((35.0, 25.0), 200.0), site((47.0, 25.0), 400.0), site((41.0, 35.0), 300.0)];
        let settings = GlideSettings::new(&[5.0, 10.0, 15.0, 20.0], &[10.0, 20.0], 300.0, Unit::Metres).unwrap();
        let layout = Layout::new(&page(), &sheet());
        let territories = Territories::new(sites.to_vec(), &settings.sharing_ratios(), 20.0);
        let stretches = shared_stretches(&layout, &territories, &settings);
        let points = marked_points(&layout, &territories, &stretches, &settings, None);
        assert!(points.len() >= 3, "{points:?}");
        for (number, marked) in points.iter().enumerate() {
            let place = layout.to_plane(marked.place);
            let written = |ratio: f64| marked.altitudes_m.iter().find(|(known, _)| *known == ratio).unwrap().1;
            let mut nearest = sites.each_ref();
            nearest.sort_by(|a, b| a.needed_m(place, 10.0).total_cmp(&b.needed_m(place, 10.0)));
            let needed = nearest[1].needed_m(place, 10.0) + 300.0;
            assert!(written(10.0) >= needed - 1e-6);
            // Rounding to whole millimetres of paper may add a little, never much.
            assert!(written(10.0) <= needed + 60.0);
            // At the other glide ratio, the site that is reached last decides.
            let last = nearest[0].needed_m(place, 20.0).max(nearest[1].needed_m(place, 20.0));
            assert!(written(20.0) >= last + 300.0 - 1e-6);
            for other in &points[number + 1..] {
                let apart = (marked.place.0 - other.place.0).hypot(marked.place.1 - other.place.1);
                assert!(apart >= 11.9 * MM, "two dots crowd each other");
            }
        }
    }
}
