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
/// An arc shorter than this many labels may go without one.
const SHORT_ARC_LABELS: f64 = 2.0;
/// Terrain can leave crumbs of a circle that nobody could read.
const SHORTEST_ARC_MM: f64 = 2.0;

/// Circles are cut at one of their points, so these are close together: 0.35 mm for 20 km at 1:250 000.
const POINTS_PER_DEGREE: usize = 4;
pub const CIRCLE_POINTS: usize = 360 * POINTS_PER_DEGREE;

/// A circle on the page, with the arcs of it that are drawn.
#[derive(Clone, Debug)]
pub struct Ring {
    /// The number of its site.
    pub site: usize,
    pub circle: Circle,
    centre: (f64, f64),
    pub points: Vec<(f64, f64)>,
    pub arcs: Vec<Vec<usize>>,
    /// Whether the ground blocks some of the glide ratios here, so that only the others are written.
    pub partial: bool,
}

impl Ring {
    fn radius(&self) -> f64 {
        (self.points[0].0 - self.centre.0).hypot(self.points[0].1 - self.centre.1)
    }

    pub fn is_whole(&self, arc: &[usize]) -> bool {
        arc.len() == self.points.len()
    }

    fn points_shown(&self, layout: &Layout, arc: &[usize]) -> usize {
        arc.iter().filter(|&&index| layout.contains(self.points[index])).count()
    }

    pub fn shows_in(&self, layout: &Layout) -> bool {
        self.arcs.iter().any(|arc| self.points_shown(layout, arc) > 0)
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
        let whole = Ring { site: number, circle, centre, points, arcs: Vec::new(), partial: false };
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
    let mut arcs: Vec<(usize, &Vec<usize>)> =
        ring.arcs.iter().map(|arc| (ring.points_shown(placer.layout, arc), arc)).collect();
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
