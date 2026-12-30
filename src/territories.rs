//! Shares the ground between neighbouring sites: each point goes to the site that needs the least altitude there.

use rayon::prelude::*;

use crate::terrain::Reach;

pub type Point = (f64, f64);

const BEARING_STEP_DEGREES: f64 = 0.5;
/// Finds the end of a line to a thousandth of a step.
const END_HALVINGS: usize = 10;
/// Grid used to find how far a site's ground goes.
const DISTANCE_STEP_KM: f64 = 0.5;
const GROUND_BEARINGS: usize = 180;
/// Absorbs floating point noise where two sites need the same altitude.
const TOLERANCE_M: f64 = 1e-6;

pub fn apart(one: Point, other: Point) -> f64 {
    let (x, y) = (one.0 - other.0, one.1 - other.1);
    (x * x + y * y).sqrt()
}

/// A site on a plane, in kilometres.
#[derive(Clone, Debug, PartialEq)]
pub struct Contender {
    pub place: Point,
    pub elevation_m: f64,
    /// What the ground allows, when it is taken into account.
    pub ground: Option<Reach>,
    /// Direction of true north on the plane, in degrees counterclockwise from x.
    pub north: f64,
}

impl Contender {
    pub fn distance(&self, point: Point) -> f64 {
        apart(point, self.place)
    }

    /// Altitude to reach the site from a point, before the margin.
    pub fn needed_m(&self, point: Point, glide_ratio: f64) -> f64 {
        self.elevation_m + 1000.0 * self.distance(point) / glide_ratio
    }

    /// Whether the ground lets a glider arrive from a point.
    pub fn is_clear(&self, point: Point, glide_ratio: f64) -> bool {
        let Some(ground) = &self.ground else {
            return true;
        };
        let (x, y) = (point.0 - self.place.0, point.1 - self.place.1);
        let bearing = self.north - y.atan2(x).to_degrees();
        self.distance(point) <= ground.limit_km(glide_ratio, bearing)
    }
}

/// A line where two sites need the same altitude, given by their numbers.
#[derive(Clone, Debug)]
pub struct SharedLine {
    pub sites: [usize; 2],
    pub points: Vec<Point>,
}

pub struct Territories {
    contenders: Vec<Contender>,
    /// The others that can compete with each site.
    rivals: Vec<Vec<usize>>,
    /// That of the lines first. The next ones are for places that no site can be reached from at the first:
    /// a lower path can meet the ground, and a higher one can enter airspace.
    ratios: Vec<f64>,
    /// Radius of the largest circle: a site does not compete further away, where its map says nothing.
    reach_km: f64,
}

impl Territories {
    /// The first glide ratio is the one that the lines are for.
    pub fn new(contenders: Vec<Contender>, glide_ratios: &[f64], reach_km: f64) -> Self {
        let ratios = glide_ratios.to_vec();
        // Points are looked at up to one reach from a site, and rivals compete up to one reach from the point.
        // One more leaves room for the plane, which is not exactly as long as the ground.
        let furthest_km = 3.0 * reach_km;
        let rivals = contenders
            .iter()
            .map(|one| {
                (0..contenders.len())
                    // A site listed twice does not compete with itself.
                    .filter(|&n| one.distance(contenders[n].place) <= furthest_km && contenders[n] != *one)
                    .collect()
            })
            .collect();
        Self { contenders, rivals, ratios, reach_km }
    }

    pub fn contender(&self, site: usize) -> &Contender {
        &self.contenders[site]
    }

    /// The glide ratio that the lines are for.
    pub fn glide_ratio(&self) -> f64 {
        self.ratios[0]
    }

    /// Whether this site can be reached, and no other one from a lower altitude.
    pub fn owns(&self, site: usize, point: Point) -> bool {
        let one = &self.contenders[site];
        for &ratio in &self.ratios {
            let clear = one.is_clear(point, ratio);
            let needed = if clear { one.needed_m(point, ratio) - TOLERANCE_M } else { f64::INFINITY };
            let beaten = self.rivals[site].iter().map(|&n| &self.contenders[n]).any(|other| {
                let distance = other.distance(point);
                distance <= self.reach_km
                    && other.elevation_m + 1000.0 * distance / ratio < needed
                    && other.is_clear(point, ratio)
            });
            if beaten {
                return false;
            }
            if clear {
                return true;
            }
        }
        false
    }

    /// Distance that all of a site's ground on the map is within, or None when it has none.
    ///
    /// The ground can start again behind a neighbour, so this looks from the outside in.
    pub fn extent_km(&self, site: usize, on_map: impl Fn(Point) -> bool) -> Option<f64> {
        let (x, y) = self.contenders[site].place;
        for step in (0..=(self.reach_km / DISTANCE_STEP_KM).ceil() as usize).rev() {
            let distance = step as f64 * DISTANCE_STEP_KM;
            let owned = (0..GROUND_BEARINGS).any(|bearing| {
                let (sin, cos) = (std::f64::consts::TAU * bearing as f64 / GROUND_BEARINGS as f64).sin_cos();
                let point = (x + distance * cos, y + distance * sin);
                on_map(point) && self.owns(site, point)
            });
            if owned {
                // The ground may end anywhere before the next step.
                return Some((distance + DISTANCE_STEP_KM).min(self.reach_km));
            }
        }
        None
    }

    /// Lines where two sites need the same altitude, and no other site needs less.
    pub fn lines(&self) -> Vec<SharedLine> {
        let count = self.contenders.len();
        let pairs: Vec<(usize, usize)> = (0..count).flat_map(|n| (n + 1..count).map(move |m| (n, m))).collect();
        pairs
            .into_par_iter()
            .flat_map_iter(|(one, other)| {
                let swapped = self.contenders[other].elevation_m < self.contenders[one].elevation_m;
                let (low, high) = if swapped { (other, one) } else { (one, other) };
                self.shared_points(low, high).into_iter().map(move |points| SharedLine { sites: [low, high], points })
            })
            .collect()
    }

    /// Altitude to reach either site of a line from a point, before the margin.
    ///
    /// At the glide ratio of the line both need the same. At another one, this is the higher of the two.
    pub fn line_needed_m(&self, line: &SharedLine, point: Point, glide_ratio: f64) -> f64 {
        let [one, other] = line.sites.map(|site| self.contenders[site].needed_m(point, glide_ratio));
        one.max(other)
    }

    pub fn line_is_clear(&self, line: &SharedLine, point: Point, glide_ratio: f64) -> bool {
        line.sites.iter().all(|&site| self.contenders[site].is_clear(point, glide_ratio))
    }

    /// Walk around the higher site. The line is a hyperbola, bent around that site.
    fn shared_points(&self, low: usize, high: usize) -> Vec<Vec<Point>> {
        let (low_site, high_site) = (&self.contenders[low], &self.contenders[high]);
        let apart = low_site.distance(high_site.place);
        // How much further the glider can be from the lower site at the same altitude.
        let lead = self.glide_ratio() * (high_site.elevation_m - low_site.elevation_m) / 1000.0;
        if lead >= apart || apart >= 2.0 * self.reach_km {
            return Vec::new();
        }
        let (x, y) = high_site.place;
        let towards_low = (low_site.place.1 - y).atan2(low_site.place.0 - x);

        // The point of the line in a direction, if it is there that the two sites meet.
        let point_at = |degrees: f64| -> Option<Point> {
            let angle = degrees.to_radians();
            let closing = apart * angle.cos() + lead;
            let distance = if closing > 0.0 { (apart * apart - lead * lead) / (2.0 * closing) } else { f64::INFINITY };
            if distance + lead > self.reach_km {
                return None;
            }
            let (sin, cos) = (towards_low + angle).sin_cos();
            let point = (x + distance * cos, y + distance * sin);
            (low_site.is_clear(point, self.glide_ratio()) && self.owns(high, point)).then_some(point)
        };

        let mut lines = Vec::new();
        let mut line: Vec<Point> = Vec::new();
        let steps = (180.0 / BEARING_STEP_DEGREES) as i32;
        for step in -steps..=steps {
            let degrees = f64::from(step) * BEARING_STEP_DEGREES;
            if let Some(point) = point_at(degrees) {
                if line.is_empty() {
                    line.extend(last_point(point_at, degrees, degrees - BEARING_STEP_DEGREES));
                }
                line.push(point);
            } else if !line.is_empty() {
                line.extend(last_point(point_at, degrees - BEARING_STEP_DEGREES, degrees));
                lines.push(std::mem::take(&mut line));
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }
}

/// Where a line stops between two directions: a whole step can be several millimetres on paper.
fn last_point(point_at: impl Fn(f64) -> Option<Point>, mut inside: f64, mut outside: f64) -> Option<Point> {
    let mut found = None;
    for _ in 0..END_HALVINGS {
        let middle = f64::midpoint(inside, outside);
        if let Some(point) = point_at(middle) {
            (inside, found) = (middle, Some(point));
        } else {
            outside = middle;
        }
    }
    found
}

/// Group the kept positions of a closed ring into unbroken stretches.
pub fn runs(kept: &[bool]) -> Vec<Vec<usize>> {
    let Some(start) = kept.iter().position(|on| !on) else {
        return vec![(0..kept.len()).collect()];
    };
    let mut found: Vec<Vec<usize>> = Vec::new();
    let mut previous_kept = false;
    for offset in 0..kept.len() {
        let index = (start + offset) % kept.len();
        if kept[index] {
            if !previous_kept {
                found.push(Vec::new());
            }
            if let Some(run) = found.last_mut() {
                run.push(index);
            }
        }
        previous_kept = kept[index];
    }
    found
}
