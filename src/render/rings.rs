use super::contours::contours_of;
use super::labels::{Label, LabelPlacer, Lettering, Row};
use super::layout::Layout;
use super::ratio_colour;
use crate::canvas::{Canvas, MM};
use crate::geo::Ray;
use crate::glide::{Circle, GlideSettings, circles_for};
use crate::messages::short;
use crate::sites::LandingSite;
use crate::terrain::Reach;
use crate::territories::runs;

/// Where labels are tried: around a whole circle, or outwards from the middle of an arc.
const CIRCLE_LABEL_STEP_DEGREES: usize = 15;
const ARC_LABEL_STEP_DEGREES: usize = 5;
/// Between places tried along a line that is not a circle, in points.
const LINE_LABEL_STEP: f64 = 3.0;
/// An arc shorter than this many labels may go without one.
const SHORT_ARC_LABELS: f64 = 2.0;
/// Terrain can leave crumbs of a circle that nobody could read.
pub const SHORTEST_ARC_MM: f64 = 2.0;

/// Circles are cut at one of their points, so these are close together: 0.35 mm for 20 km at 1:250 000.
const POINTS_PER_DEGREE: usize = 4;
pub const CIRCLE_POINTS: usize = 360 * POINTS_PER_DEGREE;

/// How a line that is not a circle is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// Whether it comes back to its start.
    pub closed: bool,
    /// Whether it only follows the side of a mountain that is higher.
    pub faint: bool,
}

/// A circle on the page, with the arcs of it that are drawn.
#[derive(Clone, Debug)]
pub struct Ring {
    /// The number of its site.
    pub site: usize,
    pub circle: Circle,
    pub centre: (f64, f64),
    pub points: Vec<(f64, f64)>,
    pub arcs: Vec<Vec<usize>>,
    /// How to draw each arc, when it is not a true circle.
    pub styles: Vec<Style>,
    /// Whether it is a true circle. With detours, a line can have any shape.
    pub is_round: bool,
    /// Whether the ground blocks some of the glide ratios here, so that only the others are written.
    pub partial: bool,
}

impl Ring {
    fn radius(&self) -> f64 {
        (self.points[0].0 - self.centre.0).hypot(self.points[0].1 - self.centre.1)
    }

    pub fn is_whole(&self, arc: &[usize]) -> bool {
        self.is_round && arc.len() == self.points.len()
    }

    pub fn lines(&self) -> impl Iterator<Item = (&Vec<usize>, Style)> {
        self.arcs.iter().enumerate().map(|(number, arc)| {
            let round = Style { closed: self.is_whole(arc), faint: false };
            (arc, self.styles.get(number).copied().unwrap_or(round))
        })
    }

    fn points_shown(&self, layout: &Layout, arc: &[usize]) -> usize {
        arc.iter().filter(|&&index| layout.contains(self.points[index])).count()
    }

    pub fn shows_in(&self, layout: &Layout) -> bool {
        self.arcs.iter().any(|arc| self.points_shown(layout, arc) > 0)
    }

    /// Whether any of it is printed, also where it could have no label.
    pub fn is_seen_in(&self, layout: &Layout) -> bool {
        self.arcs.iter().flatten().any(|&index| layout.sees(self.points[index]))
    }

    /// The arcs that a label can be on. Around a site outside the map, only what is on the map: the rest is most of
    /// the circle, and the places tried on it would be too far apart.
    fn arcs_for_labels(&self, layout: &Layout) -> Vec<Vec<usize>> {
        if layout.contains(self.centre) {
            return self.arcs.clone();
        }
        let shown = |arc: &Vec<usize>| {
            let mut shown = vec![false; self.points.len()];
            for &index in arc {
                shown[index] = layout.contains(self.points[index]);
            }
            runs(&shown)
        };
        self.arcs.iter().flat_map(shown).collect()
    }
}

/// The circles of a site, in several parts where the ground does not allow the same glide ratios everywhere.
pub fn rings_of(
    layout: &Layout,
    number: usize,
    site: &LandingSite,
    settings: &GlideSettings,
    ground: Option<&Reach>,
    owns: impl Fn((f64, f64)) -> bool,
) -> Vec<Ring> {
    if let Some(ground) = ground.filter(|ground| !ground.detours.is_empty()) {
        return contours_of(layout, number, site, settings, ground, owns);
    }
    let circles = circles_for(site, settings);
    if circles.is_empty() {
        return Vec::new();
    }
    let rays: Vec<Ray> =
        (0..CIRCLE_POINTS).map(|n| Ray::new(site.lon, site.lat, 360.0 * n as f64 / CIRCLE_POINTS as f64)).collect();
    let centre = layout.from_geographic(site.lon, site.lat);
    let mut rings = Vec::new();
    for circle in circles {
        // At a true distance on the ground.
        let points: Vec<(f64, f64)> = rays
            .iter()
            .map(|ray| {
                let (lon, lat) = ray.at(circle.radius_km * 1000.0);
                layout.from_geographic(lon, lat)
            })
            .collect();
        let whole = Ring {
            site: number,
            circle,
            centre,
            points,
            arcs: Vec::new(),
            styles: Vec::new(),
            is_round: true,
            partial: false,
        };
        match ground {
            None => {
                let owned: Vec<bool> = whole.points.iter().map(|&point| owns(point)).collect();
                rings.push(Ring { arcs: runs(&owned), ..whole });
            }
            Some(ground) => rings.extend(cut(&whole, ground, &owns)),
        }
    }
    rings
}

fn cut(whole: &Ring, ground: &Reach, owns: impl Fn((f64, f64)) -> bool) -> Vec<Ring> {
    let circle = &whole.circle;
    let limits: Vec<&[f64]> = circle.altitudes.iter().map(|(ratio, _)| ground.limits_at(*ratio)).collect();
    // Which glide ratios are clear at each point, as one bit each.
    let clear: Vec<u32> = (0..whole.points.len())
        .map(|index| {
            limits.iter().enumerate().fold(0, |found, (n, limits)| {
                let is_clear = limits.get(index).is_some_and(|limit| *limit >= circle.radius_km - 1e-6);
                found | u32::from(is_clear) << n
            })
        })
        .collect();
    // Nobody asks who owns the ground where no glide is possible.
    let owned: Vec<bool> = whole.points.iter().zip(&clear).map(|(&point, &clear)| clear != 0 && owns(point)).collect();
    let mut found: Vec<u32> = Vec::new();
    for &ratios in &clear {
        if ratios != 0 && !found.contains(&ratios) {
            found.push(ratios);
        }
    }
    // The part with the most glide ratios first, and then the one with the first of them.
    found.sort_by_key(|ratios| (std::cmp::Reverse(ratios.count_ones()), ratios.trailing_zeros()));
    let shortest = SHORTEST_ARC_MM * MM * whole.points.len() as f64 / (std::f64::consts::TAU * whole.radius());
    let mut rings = Vec::new();
    for ratios in found {
        let kept: Vec<bool> = clear.iter().zip(&owned).map(|(&clear, &owned)| clear == ratios && owned).collect();
        let arcs: Vec<Vec<usize>> = runs(&kept).into_iter().filter(|arc| arc.len() as f64 >= shortest).collect();
        if arcs.is_empty() {
            continue;
        }
        let altitudes: Vec<(f64, i64)> =
            circle.altitudes.iter().enumerate().filter(|(n, _)| ratios >> n & 1 == 1).map(|(_, one)| *one).collect();
        rings.push(Ring {
            partial: altitudes.len() < circle.altitudes.len(),
            circle: Circle { radius_km: circle.radius_km, altitudes },
            arcs,
            ..whole.clone()
        });
    }
    rings
}

pub fn altitudes(circle: &Circle, settings: &GlideSettings) -> Row {
    circle
        .altitudes
        .iter()
        .map(|(ratio, altitude)| (format!("{}: {altitude}", short(*ratio)), ratio_colour(settings, *ratio)))
        .collect()
}

/// Write the altitudes once on the circle. False when a circle that needs them has no room.
pub fn draw_circle_labels(
    canvas: &mut Canvas,
    placer: &mut LabelPlacer<'_>,
    ring: &Ring,
    settings: &GlideSettings,
) -> bool {
    if !ring.is_round {
        return draw_line_label(canvas, placer, ring, settings);
    }
    let parts = altitudes(&ring.circle, settings);
    let radius = ring.radius();
    let lettering = placer.lettering;
    // A label longer than the radius would leave the circle at both ends:
    // put the altitudes above each other instead.
    let rows: Vec<Row> = if lettering.row_width(&parts) <= radius {
        vec![parts]
    } else {
        parts.into_iter().map(|part| vec![part]).collect()
    };
    let width = lettering.widest(&rows);

    // The longest arc is the easiest to find.
    let on_map = ring.arcs_for_labels(placer.layout);
    let mut arcs: Vec<(usize, &Vec<usize>)> =
        on_map.iter().map(|arc| (ring.points_shown(placer.layout, arc), arc)).collect();
    arcs.sort_by_key(|(shown, _)| std::cmp::Reverse(*shown));
    if width <= radius {
        let half_label = ((width / 2.0 / radius).asin().to_degrees() * POINTS_PER_DEGREE as f64).ceil() as usize;
        for (_, arc) in &arcs {
            for position in label_positions(ring, arc, half_label) {
                let label = label_on(ring, arc[position], &rows, lettering);
                if placer.fits(&label, None) {
                    label.draw(canvas);
                    placer.take(&label);
                    return true;
                }
            }
        }
    }
    let Some((longest, arc)) = arcs.first() else { return true };
    let length = *longest as f64 * std::f64::consts::TAU * radius / ring.points.len() as f64;
    let needed = *longest > 0 && (ring.is_whole(arc) || length > SHORT_ARC_LABELS * width);
    !needed
}

/// Whether a part of a line is faint, its length, and its points on the map.
type ShownPart = (bool, f64, Vec<(f64, f64)>);

/// The same on a line of any shape, where it is the straightest.
fn draw_line_label(canvas: &mut Canvas, placer: &mut LabelPlacer<'_>, ring: &Ring, settings: &GlideSettings) -> bool {
    let rows = [altitudes(&ring.circle, settings)];
    let lettering = placer.lettering;
    let width = lettering.widest(&rows);
    let mut arcs: Vec<ShownPart> = Vec::new();
    for (arc, Style { closed, faint }) in ring.lines() {
        let mut points: Vec<(f64, f64)> = arc.iter().map(|&index| ring.points[index]).collect();
        points.extend(closed.then(|| points[0]));
        for shown in points.split(|&point| !placer.layout.contains(point)).filter(|shown| shown.len() > 1) {
            let length: f64 = shown.windows(2).map(|ends| (ends[0].0 - ends[1].0).hypot(ends[0].1 - ends[1].1)).sum();
            // Rounded, or two that are as long would come in any order.
            arcs.push((faint, (length * 1000.0).round() / 1000.0, shown.to_vec()));
        }
    }
    // The lines beside a mountain only when there is no other.
    arcs.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    for (_, length, points) in arcs.iter().filter(|(_, length, _)| *length >= width) {
        let spaced = every_point(points, *length);
        let half = (width / 2.0 / LINE_LABEL_STEP).ceil() as usize;
        let mut places: Vec<(f64, usize)> = (half..spaced.len().saturating_sub(half))
            .map(|at| {
                // How far the line goes from the straight letters, and then how far these are from its middle.
                let (from, to) = (spaced[at - half], spaced[at + half]);
                let (x, y) = (to.0 - from.0, to.1 - from.1);
                let long = x.hypot(y).max(1e-9);
                let aside = |point: &(f64, f64)| ((point.0 - from.0) * y - (point.1 - from.1) * x).abs() / long;
                let bend = spaced[at - half..=at + half].iter().map(aside).fold(0.0, f64::max);
                // Rounding must not make a straight line a bent one.
                let bent =
                    (bend / lettering.size * 2.0 - 1e-6).ceil().max(0.0) + if long < width * 0.8 { 9.0 } else { 0.0 };
                (bent + at.abs_diff(spaced.len() / 2) as f64 / spaced.len() as f64, at)
            })
            .collect();
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, at) in places {
            let (from, to) = (spaced[at - half], spaced[at + half]);
            let angle = (to.1 - from.1).atan2(to.0 - from.0).to_degrees();
            let label = Label::new(&rows, lettering, spaced[at]).turned((angle + 90.0).rem_euclid(180.0) - 90.0);
            if placer.fits(&label, None) {
                label.draw(canvas);
                placer.take(&label);
                return true;
            }
        }
    }
    arcs.first().is_none_or(|(faint, longest, _)| *faint || *longest <= SHORT_ARC_LABELS * width)
}

/// Points of a line at regular distances along it.
fn every_point(points: &[(f64, f64)], length: f64) -> Vec<(f64, f64)> {
    let mut found = Vec::with_capacity((length / LINE_LABEL_STEP) as usize + 1);
    let mut next = 0.0;
    for ends in points.windows(2) {
        let (from, to) = (ends[0], ends[1]);
        let long = (to.0 - from.0).hypot(to.1 - from.1);
        while next < long {
            let share = next / long;
            found.push((from.0 + (to.0 - from.0) * share, from.1 + (to.1 - from.1) * share));
            next += LINE_LABEL_STEP;
        }
        next -= long;
    }
    found
}

/// Positions along an arc where a label can go, best first.
fn label_positions(ring: &Ring, arc: &[usize], half_label: usize) -> Vec<usize> {
    if ring.is_whole(arc) {
        return (0..arc.len()).step_by(CIRCLE_LABEL_STEP_DEGREES * POINTS_PER_DEGREE).collect();
    }
    let middle = arc.len() / 2;
    let room = half_label..arc.len().saturating_sub(half_label);
    (0..=middle)
        .step_by(ARC_LABEL_STEP_DEGREES * POINTS_PER_DEGREE)
        .flat_map(|offset| {
            let other = (offset > 0).then_some(middle + offset);
            [Some(middle - offset), other]
        })
        .flatten()
        .filter(|position| room.contains(position))
        .collect()
}

fn label_on<'a>(ring: &Ring, index: usize, rows: &'a [Row], lettering: Lettering) -> Label<'a> {
    let (x, y) = ring.points[index];
    // Along the circle, and never upside down.
    let angle = (y - ring.centre.1).atan2(x - ring.centre.0).to_degrees() - 90.0;
    Label::new(rows, lettering, (x, y)).turned((angle + 90.0).rem_euclid(180.0) - 90.0)
}
