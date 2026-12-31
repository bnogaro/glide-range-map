use super::labels::{Label, LabelPlacer, Row};
use super::layout::Layout;
use super::ruler::Ruler;
use super::{BLACK, ratio_colour};
use crate::canvas::{Canvas, Colour, MM, Paint};
use crate::glide::{GlideSettings, printed_altitude};
use crate::messages::short;
use crate::territories::{Point, SharedLine, Territories, apart};

/// Lines that meet do not end at the very same point, because each is measured in whole millimetres.
const SAME_PLACE_MM: f64 = 3.0;
/// Two points closer than this say nearly the same, and crowd the map.
const POINT_SPACING_MM: usize = 12;
/// With detours, crumbs of lines are left between mountains.
const SHORTEST_WITH_DETOURS_MM: usize = 8;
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
    let detours = territories.has_detours();
    let shortest = if detours { SHORTEST_WITH_DETOURS_MM } else { 2 };
    let lost_m = Ruler::new(layout.scale(), settings).step_m() / 2.0;
    let mut stretches = Vec::new();
    for line in territories.lines() {
        for points in paths_on_map(layout, &line.points) {
            if points.len() < 2 {
                continue;
            }
            let needed = |&point| territories.line_needed_m(&line, point, territories.glide_ratio());
            let altitudes: Vec<f64> = points.iter().map(|point| settings.margin_m() + needed(point)).collect();
            // With detours, a point between two others can be out of reach.
            let mut start = 0;
            for end in 0..=points.len() {
                if altitudes.get(end).is_none_or(|altitude| altitude.is_infinite()) {
                    for (from, to) in valleys(&altitudes[start..end], if detours { lost_m } else { f64::INFINITY }) {
                        let (from, to) = (start + from, start + to);
                        if to - from >= shortest {
                            let (points, altitudes) = (points[from..to].to_vec(), altitudes[from..to].to_vec());
                            stretches.push(Stretch { line: line.clone(), points, altitudes });
                        }
                    }
                    start = end + 1;
                }
            }
        }
    }
    stretches
}

/// Cut a line at its high points, from where it goes down by more than this to both sides.
///
/// Each part then rises from one lowest point, which is how the bars are read.
fn valleys(altitudes: &[f64], lost_m: f64) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let (mut start, mut high, mut low) = (0, 0, 0);
    let mut rising = false;
    for (at, &altitude) in altitudes.iter().enumerate() {
        if rising {
            if altitude > altitudes[high] {
                high = at;
            } else if altitude < altitudes[high] - lost_m {
                // The high point belongs to both parts.
                found.push((start, high + 1));
                (start, low, rising) = (high, at, false);
            }
        } else if altitude < altitudes[low] {
            low = at;
        } else if altitude > altitudes[low] + lost_m {
            (high, rising) = (at, true);
        }
    }
    found.push((start, altitudes.len()));
    found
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

/// The lowest point of each line, and its ends when there are too many bars to count up to them.
///
/// Lines that meet share one point.
pub fn marked_points(
    layout: &Layout,
    territories: &Territories,
    stretches: &[Stretch],
    settings: &GlideSettings,
    ruler: Ruler,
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
        spots.push((number, low));
        for end in [0, last].into_iter().filter(|&end| end != low) {
            let is_far = ruler.is_far(stretch.altitudes[low], stretch.altitudes[end]);
            if is_far { &mut ends } else { &mut quiet_ends }.push((number, end));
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
    use super::super::layout::tests::{layout, page, sheet};
    use super::*;
    use crate::glide::Unit;
    use crate::territories::Contender;

    /// Three sites around a place where their lines meet.
    #[test]
    fn marked_altitudes_reach_all_the_sites_that_meet_there() {
        let site = |place, elevation_m| Contender { place, elevation_m, ground: None, north: 90.0 };
        let sites = [site((35.0, 25.0), 200.0), site((47.0, 25.0), 400.0), site((41.0, 35.0), 300.0)];
        let settings = GlideSettings::new(&[5.0, 10.0, 15.0, 20.0], &[10.0, 20.0], 300.0, Unit::Metres).unwrap();
        let layout = layout(&page(), &sheet());
        let territories = Territories::new(sites.to_vec(), &settings.sharing_ratios(), 20.0);
        let stretches = shared_stretches(&layout, &territories, &settings);
        let points = marked_points(&layout, &territories, &stretches, &settings, Ruler::new(page().scale, &settings));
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
