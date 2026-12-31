//! Shares the ground between neighbouring sites: each point goes to the site that needs the least altitude there.

use std::collections::{BTreeMap, HashMap};

use rayon::prelude::*;

use crate::detours::{chains, square};
use crate::terrain::Reach;

pub type Point = (f64, f64);

const BEARING_STEP_DEGREES: f64 = 0.5;
/// Finds the end of a line to a thousandth of a step.
const END_HALVINGS: usize = 10;
/// Finds a point of a line with detours to less than a metre.
const CROSSING_HALVINGS: usize = 10;
/// Grid used to find how far a site's ground goes.
const DISTANCE_STEP_KM: f64 = 0.5;
const GROUND_BEARINGS: usize = 180;
/// Absorbs floating point noise where two sites need the same altitude.
const TOLERANCE_M: f64 = 1e-6;

pub fn apart(one: Point, other: Point) -> f64 {
    let (x, y) = (one.0 - other.0, one.1 - other.1);
    (x * x + y * y).sqrt()
}

/// On a line between two sites, their altitudes differ by less than this. Elsewhere one of them jumps: a glide passes a
/// ridge, or does not.
const SAME_NEED_M: f64 = 0.5;

/// Finds the longitude and latitude of a point of the plane.
pub type Locate = Box<dyn Fn(Point) -> (f64, f64) + Send + Sync>;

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

    /// With detours, from a longitude and latitude.
    fn altitude_m(&self, (lon, lat): (f64, f64), glide_ratio: f64) -> Option<f64> {
        let field = self.ground.as_ref()?.field(glide_ratio)?;
        Some(field.altitude_at(lon, lat)? - field.arrival_m + self.elevation_m)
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
    /// Only for glides with detours.
    raster: Option<Raster>,
}

/// Which site needs the least at regular points. With detours, nothing simpler says how the ground is shared.
struct Raster {
    locate: Locate,
    step_km: f64,
    first: Point,
    columns: usize,
    /// At the glide ratio of the lines.
    owners: Vec<Option<usize>>,
    /// Where nobody can be reached at that glide ratio, at the next ones.
    others: Vec<Option<usize>>,
}

impl Raster {
    fn point(&self, node: usize) -> Point {
        let (column, row) = (node % self.columns, node / self.columns);
        (self.first.0 + column as f64 * self.step_km, self.first.1 + row as f64 * self.step_km)
    }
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
        Self { contenders, rivals, ratios, reach_km, raster: None }
    }

    /// Share the ground by the altitudes with detours, looking at a point every so many kilometres.
    #[must_use]
    pub fn with_detours(mut self, locate: Locate, step_km: f64) -> Self {
        let bounds = |of: &dyn Fn(&Contender) -> f64| {
            let places = self.contenders.iter().map(of);
            places.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| (low.min(value), high.max(value)))
        };
        let ((left, right), (bottom, top)) = (bounds(&|one| one.place.0), bounds(&|one| one.place.1));
        let room = self.reach_km + step_km;
        let count = |low: f64, high: f64| (((high - low).max(0.0) + 2.0 * room) / step_km).ceil() as usize + 1;
        let (columns, rows) = (count(left, right), count(bottom, top));
        let mut raster = Raster {
            locate,
            step_km,
            first: (left - room, bottom - room),
            columns,
            owners: Vec::new(),
            others: Vec::new(),
        };
        let nodes = if self.contenders.is_empty() { 0 } else { columns * rows };
        let found: Vec<(Option<usize>, Option<usize>)> = (0..nodes)
            .into_par_iter()
            .map(|node| {
                let point = raster.point(node);
                let near: Vec<usize> = (0..self.contenders.len())
                    .filter(|&n| self.contenders[n].distance(point) <= self.reach_km)
                    .collect();
                if near.is_empty() {
                    return (None, None);
                }
                let place = (raster.locate)(point);
                let least = |ratio: f64| {
                    let needed = near.iter().filter_map(|&n| Some((n, self.contenders[n].altitude_m(place, ratio)?)));
                    needed.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(n, _)| n)
                };
                let owner = least(self.ratios[0]);
                (owner, owner.or_else(|| self.ratios[1..].iter().find_map(|&ratio| least(ratio))))
            })
            .collect();
        (raster.owners, raster.others) = found.into_iter().unzip();
        self.raster = Some(raster);
        self
    }

    /// Altitude to reach a site from a point, before the margin. None when it cannot be reached.
    fn needed(&self, site: usize, point: Point, place: Option<(f64, f64)>, ratio: f64) -> Option<f64> {
        let one = &self.contenders[site];
        match place {
            Some(place) => one.altitude_m(place, ratio),
            None => one.is_clear(point, ratio).then(|| one.needed_m(point, ratio)),
        }
    }

    fn locate(&self, point: Point) -> Option<(f64, f64)> {
        self.raster.as_ref().map(|raster| (raster.locate)(point))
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
        let place = self.locate(point);
        for &ratio in &self.ratios {
            let own = self.needed(site, point, place, ratio);
            let needed = own.map_or(f64::INFINITY, |needed| needed - TOLERANCE_M);
            let beaten = self.rivals[site].iter().any(|&n| {
                let other = &self.contenders[n];
                // No glide is shorter than the straight one, so most of them need no closer look.
                other.distance(point) <= self.reach_km
                    && other.needed_m(point, ratio) < needed
                    && self.needed(n, point, place, ratio).is_some_and(|other| other < needed)
            });
            if beaten {
                return false;
            }
            if own.is_some() {
                return true;
            }
        }
        false
    }

    /// Distance that all of a site's ground on the map is within, or None when it has none.
    ///
    /// The ground can start again behind a neighbour, so this looks from the outside in.
    pub fn extent_km(&self, site: usize, on_map: impl Fn(Point) -> bool + Sync) -> Option<f64> {
        if let Some(raster) = &self.raster {
            // How long the longest glide is, at the glide ratio with the shortest ones.
            let ratio = self.ratios.iter().copied().fold(f64::INFINITY, f64::min);
            let owned = (0..raster.others.len()).into_par_iter().filter(|&node| raster.others[node] == Some(site));
            let glides = owned.map(|node| raster.point(node)).filter(|&point| on_map(point)).map(|point| {
                let needed = self.contenders[site].altitude_m((raster.locate)(point), ratio);
                needed.map_or(self.reach_km, |needed| (needed - self.contenders[site].elevation_m) * ratio / 1000.0)
            });
            // The ground may end anywhere before the next point.
            return glides.max_by(f64::total_cmp).map(|longest| (longest + 2.0 * raster.step_km).min(self.reach_km));
        }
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
        if let Some(raster) = &self.raster {
            return self.lines_on(raster);
        }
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
        if self.raster.is_none() {
            let [one, other] = line.sites.map(|site| self.contenders[site].needed_m(point, glide_ratio));
            return one.max(other);
        }
        let place = self.locate(point);
        let [one, other] = line.sites.map(|site| self.needed(site, point, place, glide_ratio).unwrap_or(f64::INFINITY));
        one.max(other)
    }

    pub fn line_is_clear(&self, line: &SharedLine, point: Point, glide_ratio: f64) -> bool {
        let place = self.locate(point);
        line.sites.iter().all(|&site| self.needed(site, point, place, glide_ratio).is_some())
    }

    /// Whether the ground of a place decides alone what is needed there. All sites then need the same, on whole
    /// mountains, and a line would say nothing.
    fn is_on_ground(&self, site: usize, (lon, lat): (f64, f64), needed_m: f64) -> bool {
        let one = &self.contenders[site];
        let field = one.ground.as_ref().and_then(|ground| ground.field(self.glide_ratio()));
        field.is_some_and(|field| field.is_on_ground(lon, lat, needed_m - one.elevation_m + field.arrival_m))
    }

    /// Whether the same obstacle decides what both sites need at a place. A line there would say nothing either.
    fn share_pinch(&self, sites: [usize; 2], (lon, lat): (f64, f64)) -> bool {
        let field = |site: usize| self.contenders[site].ground.as_ref()?.field(self.glide_ratio());
        let [one, other] = sites.map(field);
        one.zip(other).is_some_and(|(one, other)| one.shares_pinch(other, lon, lat))
    }

    pub fn has_detours(&self) -> bool {
        self.raster.is_some()
    }

    /// Between the points of the raster that belong to different sites.
    fn lines_on(&self, raster: &Raster) -> Vec<SharedLine> {
        let columns = raster.columns;
        let mut squares: BTreeMap<[usize; 2], Vec<usize>> = BTreeMap::new();
        for node in (0..raster.owners.len().saturating_sub(columns)).filter(|node| node % columns + 1 < columns) {
            let mut owners: Vec<usize> = [node, node + 1, node + columns, node + columns + 1]
                .iter()
                .filter_map(|&at| raster.owners[at])
                .collect();
            owners.sort_unstable();
            owners.dedup();
            for (number, &one) in owners.iter().enumerate() {
                for &other in &owners[number + 1..] {
                    squares.entry([one, other]).or_default().push(node);
                }
            }
        }
        squares.into_par_iter().flat_map_iter(|(sites, nodes)| self.lines_between(raster, sites, &nodes)).collect()
    }

    fn lines_between(&self, raster: &Raster, [one, other]: [usize; 2], squares: &[usize]) -> Vec<SharedLine> {
        let ratio = self.glide_ratio();
        // How much less the first one needs.
        let lead = |point: Point| {
            let place = (raster.locate)(point);
            let [one, other] = [one, other].map(|site| self.contenders[site].altitude_m(place, ratio));
            Some((other? - one?, one?.max(other?), place))
        };
        let mut leads: HashMap<usize, Option<f64>> = HashMap::new();
        for &node in squares {
            for at in [node, node + 1, node + raster.columns, node + raster.columns + 1] {
                leads.entry(at).or_insert_with(|| Some(lead(raster.point(at))?.0));
            }
        }
        let crossing = |(from, to): (usize, usize)| -> Option<Point> {
            (leads[&from].is_some() && leads[&to].is_some()).then_some(())?;
            let (mut near, mut far) = (raster.point(from), raster.point(to));
            for _ in 0..CROSSING_HALVINGS {
                let middle = (f64::midpoint(near.0, far.0), f64::midpoint(near.1, far.1));
                *(if lead(middle)?.0 >= 0.0 { &mut near } else { &mut far }) = middle;
            }
            let (left_m, needed_m, place) = lead(near)?;
            let is_least = || {
                let rivals = self.rivals[one].iter().filter(|&&n| n != other);
                rivals.filter(|&&n| self.contenders[n].needed_m(near, ratio) < needed_m - SAME_NEED_M).all(|&n| {
                    self.contenders[n].altitude_m(place, ratio).is_none_or(|third| third >= needed_m - SAME_NEED_M)
                })
            };
            let is_line = left_m.abs() <= SAME_NEED_M && !self.is_on_ground(one, place, needed_m) && is_least();
            (is_line && !self.share_pinch([one, other], place)).then_some(near)
        };
        let mut crossings: HashMap<(usize, usize), Option<Point>> = HashMap::new();
        let mut links = Vec::new();
        for &node in squares {
            for link in square(node, raster.columns, |at| leads[&at].is_some_and(|lead| lead >= 0.0)) {
                let is_there = link.map(|edge| crossings.entry(edge).or_insert_with(|| crossing(edge)).is_some());
                if is_there == [true, true] {
                    links.push(link);
                }
            }
        }
        let swapped = self.contenders[other].elevation_m < self.contenders[one].elevation_m;
        let sites = if swapped { [other, one] } else { [one, other] };
        chains(&links)
            .into_iter()
            .map(|(edges, closed)| {
                let mut points: Vec<Point> = edges.iter().filter_map(|edge| crossings[edge]).collect();
                points.extend(closed.then(|| points[0]));
                SharedLine { sites, points }
            })
            .collect()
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
