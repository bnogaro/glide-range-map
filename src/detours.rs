//! Finds the lowest altitude from which a glider reaches a site, going around or over the terrain and the airspace.
//!
//! From the site outwards, each place gets the lowest altitude of a glide made of straight parts. A place keeps where
//! its glide turns next (its corner), so that a glide without obstacles stays one straight line, and its lines circles.
//! Whatever altitude is kept is that of a glide checked all along, so it can be a little too high, never too low.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::Arc;

use crate::airspace::{Barrier, Glide, Grid, Surface};
use crate::glide::{GlideSettings, arrival_altitude_m};
use crate::sites::LandingSite;
use crate::terrain::{TOO_HIGH, Terrain};

/// Distance between the places that get an altitude: less than a millimetre at 1:250 000.
const NODE_M: f64 = 200.0;
/// Larger circles have wider steps, or they would take minutes.
const NODES_PER_REACH: f64 = 100.0;
/// A glide is moved above a zone, then above the next one, at most this many times.
const MOST_LIFTS: usize = 6;
/// Just above the top of a zone.
const ABOVE_ZONE_M: f64 = 0.5;
/// A glide this close to the straight one over its corner was not lifted.
const NOT_LIFTED_M: f64 = 0.01;
/// Two altitudes closer than this are the same.
const SAME_M: f64 = 5e-6;
/// Altitudes are compared in whole micrometres, or rounding would choose between two glides that are as good.
fn even(altitude_m: f64) -> f64 {
    (altitude_m * 1e6).round() / 1e6
}

/// Finds a point of a line to less than a metre.
const HALVINGS: usize = 10;

/// Places are rounded to this part of a cell: millimetres. A power of two keeps the points of lines exact.
const SNAPS_PER_CELL: f64 = 65536.0;

/// A place as a column and row of the terrain file, with decimals.
pub type Spot = (f64, f64);

/// The ground and airspace of a map, ready to be asked about many glides.
pub struct Obstacles {
    terrain: Terrain,
    barrier: Option<Barrier>,
    /// The highest of the four cells from this one to the south-east, which are around any point between them.
    tops: Vec<i16>,
    /// Under this, no zone is met near a cell. Empty without airspace.
    floors: Vec<i16>,
    /// The highest top, and the lowest floor, within a block of cells and the blocks around it.
    high_blocks: Blocks,
    low_blocks: Blocks,
    clearance_m: f64,
    /// Printed altitudes are rounded up, so a glide can be this much higher.
    rounding_m: f64,
    /// For each row, metres from one column to the next, and from this row to the next.
    metres: Vec<(f64, f64)>,
}

impl Obstacles {
    pub fn new(terrain: Terrain, barrier: Option<Barrier>, clearance_m: f64, settings: &GlideSettings) -> Self {
        let Grid { rows, columns, north, step_lat, step_lon, .. } = terrain.grid;
        let heights = &terrain.heights_m;
        let mut tops = vec![TOO_HIGH; rows * columns];
        for row in 0..rows.saturating_sub(1) {
            let (from, next) = (row * columns, (row + 1) * columns);
            for column in 0..columns.saturating_sub(1) {
                let four = [from, from + 1, next, next + 1].map(|start| heights[start + column]);
                tops[from + column] = four.into_iter().fold(i16::MIN, i16::max);
            }
        }
        let floors = barrier.as_ref().map_or(Vec::new(), |barrier| barrier.lowest_floors(heights));
        let high_blocks = Blocks::new(&tops, columns, i16::max, TOO_HIGH);
        let low_blocks = Blocks::new(&floors, columns, i16::min, i16::MIN);
        let metres = (0..rows).map(|row| metres_per_degree(north - row as f64 * step_lat));
        let metres = metres.map(|(east, north)| (east * step_lon, north * step_lat)).collect();
        let rounding_m = settings.unit().step() as f64 / settings.unit().convert(1.0);
        Self { terrain, barrier, tops, floors, high_blocks, low_blocks, clearance_m, rounding_m, metres }
    }

    pub fn terrain(&self) -> &Terrain {
        &self.terrain
    }

    pub fn clearance_m(&self) -> f64 {
        self.clearance_m
    }

    pub fn barrier(&self) -> Option<&Barrier> {
        self.barrier.as_ref()
    }

    /// The points of lines are often right on the edge of a cell. Without the rounding, one that comes back from the
    /// page could be in the next cell, which may be blocked.
    pub fn spot(&self, lon: f64, lat: f64) -> Spot {
        let grid = &self.terrain.grid;
        let snapped = |cells: f64| (cells * SNAPS_PER_CELL).round() / SNAPS_PER_CELL;
        (snapped((lon - grid.west) / grid.step_lon), snapped((grid.north - lat) / grid.step_lat))
    }

    /// Longitude and latitude.
    pub fn place(&self, (column, row): Spot) -> (f64, f64) {
        let grid = &self.terrain.grid;
        (grid.west + column * grid.step_lon, grid.north - row * grid.step_lat)
    }

    /// On the ground, in metres. The size of a degree halfway is good to a metre for the largest circles.
    pub fn distance_m(&self, one: Spot, other: Spot) -> f64 {
        let row = f64::midpoint(one.1, other.1).clamp(0.0, self.metres.len() as f64 - 1.0);
        let (before, share) = (row as usize, row.fract());
        let (a, b) = (self.metres[before], self.metres[(before + 1).min(self.metres.len() - 1)]);
        let (east, north) = (a.0 + (b.0 - a.0) * share, a.1 + (b.1 - a.1) * share);
        ((one.0 - other.0) * east).hypot((one.1 - other.1) * north)
    }

    /// The highest ground around a place.
    fn top(&self, (column, row): Spot) -> i16 {
        let grid = &self.terrain.grid;
        if column >= 0.0 && row >= 0.0 && column < grid.columns as f64 && row < grid.rows as f64 {
            self.tops[row as usize * grid.columns + column as usize]
        } else {
            TOO_HIGH
        }
    }

    fn glide(&self, from: Spot, to: Spot, ratio: f64) -> Path {
        let (across, down) = (to.0 - from.0, to.1 - from.1);
        // No cell can hide between two points.
        let count = across.abs().max(down.abs()).ceil().max(1.0);
        // The shortest way bends towards the pole: 7 m for 20 km, and 700 m for 200 km.
        let grid = &self.terrain.grid;
        let lat = (grid.north - f64::midpoint(from.1, to.1) * grid.step_lat).to_radians();
        let turn = (across * grid.step_lon).to_radians();
        let bend = -(turn * turn * lat.sin() * lat.cos() / 2.0).to_degrees() / grid.step_lat;
        Path {
            from,
            across,
            down,
            bend,
            count: count as usize,
            part: 1.0 / count,
            rise: self.distance_m(from, to) / ratio,
        }
    }

    /// Lowest altitude to leave a place, fly straight to the next corner, and be there at its altitude or higher.
    ///
    /// None when airspace is in the way, or ground that the file does not have.
    fn straight(&self, corner: Spot, corner_m: f64, place: Spot, ratio: f64, most_m: f64) -> Option<f64> {
        let path = self.glide(corner, place, ratio);
        let mut start_m = corner_m + path.rise;
        if start_m > most_m {
            return None;
        }
        // Higher where the ground asks for it: the glide passes over a ridge, and has height to lose behind it.
        let mut from = 0;
        while from <= path.count {
            // Most of a glide is far above the ground: look at a whole block first.
            let highest = self.high_blocks.around(path.point(from));
            let next = from + BLOCK;
            if highest.is_none_or(|top| f64::from(top) + self.clearance_m + path.lost_m(from) > start_m) {
                for number in from..next.min(path.count + 1) {
                    let top = self.top(path.point(number));
                    let above = f64::from(top) + self.clearance_m + path.lost_m(number);
                    if above > start_m {
                        if top == TOO_HIGH {
                            return None;
                        }
                        start_m = above;
                    }
                }
            }
            from = next;
        }
        if start_m > most_m {
            return None;
        }
        if self.barrier.is_none() {
            return Some(start_m);
        }
        for _ in 0..MOST_LIFTS {
            let Some(lifted_m) = self.lifted(&path, start_m)? else {
                // The height that is left must be lost over the corner.
                let extra_m = start_m - path.rise - corner_m;
                return (extra_m <= SAME_M || self.is_free(corner, corner_m, corner_m + extra_m)).then_some(start_m);
            };
            if lifted_m > most_m {
                return None;
            }
            start_m = lifted_m;
        }
        None
    }

    /// A higher start for a glide that enters a zone, from which it passes above it. `Some(None)` when it enters none,
    /// and None when a zone has no top.
    #[expect(clippy::option_option, reason = "the outer one ends the search")]
    fn lifted(&self, path: &Path, start_m: f64) -> Option<Option<f64>> {
        let mut from = 0;
        while from <= path.count {
            let next = (from + BLOCK).min(path.count + 1);
            // The highest altitude in the block is that of its last point.
            let high_m = start_m - path.rise * (1.0 - path.share(next - 1)) + self.rounding_m;
            if self.low_blocks.around(path.point(from)).is_none_or(|floor| high_m >= f64::from(floor)) {
                for number in from..next {
                    let high_m = start_m - path.rise * (1.0 - path.share(number));
                    let low_m = start_m - path.lost_m(number);
                    if let Some(top_m) = self.zone_top(path.point(number), low_m, high_m) {
                        let lifted_m = top_m + ABOVE_ZONE_M + path.lost_m(number);
                        return lifted_m.is_finite().then_some(Some(lifted_m));
                    }
                }
            }
            from = next;
        }
        Some(None)
    }

    /// The top of the highest zone that a glider meets over a place, between two altitudes.
    fn zone_top(&self, at: Spot, low_m: f64, high_m: f64) -> Option<f64> {
        let barrier = self.barrier.as_ref()?;
        let grid = &self.terrain.grid;
        let cell = barrier.cell_at(at);
        let high_m = high_m + self.rounding_m;
        if high_m < f64::from(self.floors[cell]) {
            return None;
        }
        let (lon, lat) = self.place(at);
        let (low, high) = self.terrain.around(lon, lat);
        debug_assert!(cell < grid.rows * grid.columns);
        barrier.top_met(cell, Glide { low_m, high_m }, Surface { low_m: low.into(), high_m: high.into() })
    }

    /// Whether a glider can be anywhere between two altitudes over a place.
    fn is_free(&self, at: Spot, low_m: f64, high_m: f64) -> bool {
        self.zone_top(at, low_m, high_m).is_none()
    }
}

/// Metres for one degree of longitude and of latitude, on WGS84.
fn metres_per_degree(lat: f64) -> (f64, f64) {
    const AXIS_M: f64 = 6_378_137.0;
    const ECCENTRICITY_2: f64 = 0.006_694_379_990_14;
    let (sin, cos) = lat.to_radians().sin_cos();
    let root = (1.0 - ECCENTRICITY_2 * sin * sin).sqrt();
    let north = AXIS_M * (1.0 - ECCENTRICITY_2) / (root * root * root);
    ((AXIS_M / root * cos).to_radians(), north.to_radians())
}

/// Side of a block, in cells.
const BLOCK: usize = 8;

/// The most extreme value of the cells in and around each block: a glide that starts in a block cannot go further
/// in as many steps as a block has cells.
struct Blocks {
    columns: usize,
    values: Vec<i16>,
}

impl Blocks {
    fn new(cells: &[i16], columns: usize, extreme: fn(i16, i16) -> i16, outside: i16) -> Self {
        let across = columns.div_ceil(BLOCK).max(1);
        let rows = cells.len().div_ceil(columns.max(1)).div_ceil(BLOCK);
        let mut own: Vec<Option<i16>> = vec![None; across * rows];
        for (number, &value) in cells.iter().enumerate() {
            let block = &mut own[number / columns / BLOCK * across + number % columns / BLOCK];
            *block = Some(block.map_or(value, |known| extreme(known, value)));
        }
        let around = |block: usize| {
            let (row, column) = (block / across, block % across);
            if row == 0 || column == 0 || row + 1 == rows || column + 1 == across {
                // A glide can leave the file from here.
                return outside;
            }
            let near = (row - 1..=row + 1).flat_map(|row| (column - 1..=column + 1).map(move |c| row * across + c));
            near.filter_map(|near| own[near]).reduce(extreme).unwrap_or(outside)
        };
        Self { columns: across, values: (0..own.len()).map(around).collect() }
    }

    /// None outside of the grid.
    fn around(&self, (column, row): Spot) -> Option<i16> {
        // Below zero, a number would become zero.
        let inside = column >= 0.0 && row >= 0.0 && (column as usize) < self.columns * BLOCK;
        inside.then(|| self.values.get(row as usize / BLOCK * self.columns + column as usize / BLOCK).copied())?
    }
}

/// A straight glide, seen from its end.
struct Path {
    from: Spot,
    across: f64,
    down: f64,
    bend: f64,
    count: usize,
    /// Of the whole, from one point to the next.
    part: f64,
    /// How much higher its start is than its end.
    rise: f64,
}

impl Path {
    /// How far a point is from the end of the glide, as a share of the whole.
    fn share(&self, number: usize) -> f64 {
        number as f64 * self.part
    }

    fn point(&self, number: usize) -> Spot {
        let share = self.share(number);
        let row = self.from.1 + self.down * share + self.bend * share * (1.0 - share);
        (self.from.0 + self.across * share, row)
    }

    /// Height lost from the start until halfway to the next point: up to there, the cells of this point count.
    fn lost_m(&self, number: usize) -> f64 {
        self.rise * (1.0 - (self.share(number) - self.part / 2.0).max(0.0))
    }
}

const NOWHERE: u32 = u32::MAX;
const SITE: u32 = u32::MAX - 1;

/// The lowest altitudes around a site, at one glide ratio.
#[derive(Clone)]
pub struct Field {
    obstacles: Arc<Obstacles>,
    pub ratio: f64,
    /// Over the site, with the margin.
    pub arrival_m: f64,
    /// Nothing is known above the altitude of the largest circle.
    most_m: f64,
    site: Spot,
    /// The nodes: one in so many columns and rows of the terrain.
    first: (i64, i64),
    step: (i64, i64),
    size: (usize, usize),
    altitudes_m: Vec<f64>,
    corners: Vec<u32>,
}

impl std::fmt::Debug for Field {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Field at {:?}, glide ratio {}, arrival {}", self.site, self.ratio, self.arrival_m)
    }
}

impl PartialEq for Field {
    /// The rest is worked out from these.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.obstacles, &other.obstacles)
            && (self.site, self.ratio, self.arrival_m, self.most_m)
                == (other.site, other.ratio, other.arrival_m, other.most_m)
    }
}

/// A node to look at, the lowest first.
struct Next {
    altitude_m: f64,
    node: usize,
    corner: u32,
    /// The altitude of the corner. Of two glides that are as good, the one with fewer corners goes on the straightest.
    corner_m: f64,
    /// Whether the altitude is that of a glide that was checked, or only the best that it can be.
    checked: bool,
}

impl Ord for Next {
    fn cmp(&self, other: &Self) -> Ordering {
        let by_corner = || other.corner_m.total_cmp(&self.corner_m);
        other.altitude_m.total_cmp(&self.altitude_m).then(other.node.cmp(&self.node)).then_with(by_corner)
    }
}

impl PartialOrd for Next {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Next {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Next {}

impl Field {
    /// None without an elevation, or when nobody can arrive over the site itself.
    pub fn new(site: &LandingSite, obstacles: &Arc<Obstacles>, settings: &GlideSettings, ratio: f64) -> Option<Self> {
        let (arrival_m, elevation_m) = (arrival_altitude_m(site, settings)?, site.elevation_m?);
        let reach_m = 1000.0 * settings.largest_km();
        let place = obstacles.spot(site.lon, site.lat);
        let top = obstacles.top(place);
        // The last part of the flight goes down to the field.
        if top == TOO_HIGH
            || f64::from(top) + obstacles.clearance_m > arrival_m
            || !obstacles.is_free(place, elevation_m, arrival_m)
        {
            return None;
        }
        let cell = obstacles.metres[(place.1 as usize).min(obstacles.metres.len() - 1)];
        let node_m = NODE_M.max(reach_m / NODES_PER_REACH);
        let step = [cell.0, cell.1].map(|metres| ((node_m / metres).round() as i64).max(1));
        // One more on each side, so that the lines of the largest circle close.
        let around = [(cell.0, step[0]), (cell.1, step[1])]
            .map(|(metres, step)| (reach_m * 1.02 / metres / step as f64).ceil() as i64 + 1);
        let first = (place.0 as i64 - around[0] * step[0], place.1 as i64 - around[1] * step[1]);
        let size = (2 * around[0] as usize + 2, 2 * around[1] as usize + 2);
        let mut field = Self {
            obstacles: Arc::clone(obstacles),
            ratio,
            arrival_m,
            most_m: arrival_m + reach_m / ratio,
            site: place,
            first,
            step: (step[0], step[1]),
            size,
            altitudes_m: vec![f64::INFINITY; size.0 * size.1],
            corners: vec![NOWHERE; size.0 * size.1],
        };
        field.search();
        Some(field)
    }

    fn node_spot(&self, node: usize) -> Spot {
        let (column, row) = ((node % self.size.0) as i64, (node / self.size.0) as i64);
        ((self.first.0 + column * self.step.0) as f64, (self.first.1 + row * self.step.1) as f64)
    }

    /// Where a corner is, and the altitude to be there with.
    fn corner(&self, corner: u32) -> (Spot, f64) {
        if corner == SITE {
            (self.site, self.arrival_m)
        } else {
            (self.node_spot(corner as usize), self.altitudes_m[corner as usize])
        }
    }

    fn neighbours(&self, node: usize) -> impl Iterator<Item = usize> + use<> {
        let (columns, rows) = (self.size.0 as i64, self.size.1 as i64);
        let (column, row) = (node as i64 % columns, node as i64 / columns);
        (-1..=1)
            .flat_map(|down| (-1..=1).map(move |right| (right, down)))
            .filter(|&aside| aside != (0, 0))
            .map(move |(right, down)| (column + right, row + down))
            .filter(move |(column, row)| (0..columns).contains(column) && (0..rows).contains(row))
            .map(move |(column, row)| (row * columns + column) as usize)
    }

    fn straight(&self, corner: u32, place: Spot, most_m: f64) -> Option<f64> {
        let (from, altitude_m) = self.corner(corner);
        self.obstacles.straight(from, altitude_m, place, self.ratio, most_m).map(even)
    }

    /// From the lowest altitude upwards. Distances to corners are looked at first, and a glide is only checked when its
    /// turn comes: most of them never have to be.
    fn search(&mut self) {
        // The best checked altitude of the nodes that are not finished, and that of its corner.
        let mut best = vec![(f64::INFINITY, f64::INFINITY); self.altitudes_m.len()];
        // Whether a straight glide to a neighbour's corner had to be higher, so that turning over a neighbour may help.
        let mut hindered = vec![false; best.len()];
        let mut tried = vec![NOWHERE; best.len()];
        let mut queue = BinaryHeap::new();
        let middle = [self.site.0 as i64 - self.first.0, self.site.1 as i64 - self.first.1];
        for (right, down) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let node = (middle[1] / self.step.1 + down) * self.size.0 as i64 + middle[0] / self.step.0 + right;
            self.propose(&mut queue, node as usize, SITE, (f64::INFINITY, f64::INFINITY));
        }
        while let Some(Next { altitude_m, node, corner, corner_m, checked }) = queue.pop() {
            if self.corners[node] != NOWHERE {
                continue;
            }
            if !checked {
                if tried[node] == corner || (altitude_m, corner_m) >= best[node] {
                    continue;
                }
                tried[node] = corner;
                let place = self.node_spot(node);
                let mut found = self.straight(corner, place, self.most_m).map(|altitude_m| (altitude_m, corner));
                let is_direct = found.is_some_and(|(found_m, _)| found_m <= altitude_m + SAME_M);
                if !is_direct && !hindered[node] {
                    hindered[node] = true;
                    for near in self.neighbours(node).filter(|&near| self.corners[near] != NOWHERE) {
                        let limit_m = found.map_or(self.most_m, |(found_m, _)| found_m);
                        let turned = self.straight(near as u32, place, limit_m);
                        if let Some(turned_m) = turned.filter(|&turned_m| turned_m < limit_m) {
                            found = Some((turned_m, near as u32));
                        }
                    }
                }
                if let Some((found_m, corner)) = found {
                    let corner_m = self.corner(corner).1;
                    if (found_m, corner_m) < best[node] {
                        best[node] = (found_m, corner_m);
                        queue.push(Next { altitude_m: found_m, node, corner, corner_m, checked: true });
                    }
                }
                continue;
            }
            if (altitude_m, corner_m) > best[node] {
                continue;
            }
            (self.altitudes_m[node], self.corners[node]) = (altitude_m, corner);
            for near in self.neighbours(node) {
                if self.corners[near] != NOWHERE {
                    continue;
                }
                self.propose(&mut queue, near, corner, best[near]);
                if hindered[near] {
                    let turned = self.straight(node as u32, self.node_spot(near), self.most_m.min(best[near].0));
                    if let Some(turned_m) = turned.filter(|&turned_m| turned_m < best[near].0) {
                        best[near] = (turned_m, altitude_m);
                        let corner = node as u32;
                        queue.push(Next {
                            altitude_m: turned_m,
                            node: near,
                            corner,
                            corner_m: altitude_m,
                            checked: true,
                        });
                    }
                }
            }
        }
    }

    fn propose(&self, queue: &mut BinaryHeap<Next>, node: usize, corner: u32, best: (f64, f64)) {
        let (from, corner_m) = self.corner(corner);
        let altitude_m = even(corner_m + self.obstacles.distance_m(from, self.node_spot(node)) / self.ratio);
        if (altitude_m, corner_m) < best && altitude_m <= self.most_m {
            queue.push(Next { altitude_m, node, corner, corner_m, checked: false });
        }
    }

    /// The altitude of the best glide from a place through the corners of these nodes, or over the nodes themselves.
    fn through(&self, nodes: &[usize], place: Spot, most_m: f64) -> Option<(f64, u32)> {
        let mut found = None;
        let mut most_m = most_m;
        let known = || nodes.iter().copied().filter(|&node| self.corners[node] != NOWHERE);
        for (number, node) in known().enumerate() {
            let corner = self.corners[node];
            if known().take(number).all(|before| self.corners[before] != corner)
                && let Some(altitude_m) = self.straight(corner, place, most_m)
            {
                (found, most_m) = (Some((altitude_m, corner)), altitude_m);
            }
        }
        for node in known() {
            if let Some(altitude_m) = self.straight(node as u32, place, most_m) {
                (found, most_m) = (Some((altitude_m, node as u32)), altitude_m);
            }
        }
        found
    }

    /// Lowest altitude to reach the site from a place, with the margin. None when it is above that of the largest
    /// circle, or when there is no way.
    pub fn altitude_m(&self, place: Spot) -> Option<f64> {
        Some(self.best(place)?.0)
    }

    /// The way of the best glide from a place: where each straight part starts, and the lowest altitude there.
    pub fn way(&self, lon: f64, lat: f64) -> Option<Vec<((f64, f64), f64)>> {
        let (altitude_m, mut corner) = self.best(self.obstacles.spot(lon, lat))?;
        let mut way = vec![((lon, lat), altitude_m)];
        loop {
            let (spot, altitude_m) = self.corner(corner);
            way.push((self.place(spot), altitude_m));
            if corner == SITE {
                return Some(way);
            }
            corner = self.corners[corner as usize];
        }
    }

    fn best(&self, place: Spot) -> Option<(f64, u32)> {
        let column = (place.0 - self.first.0 as f64) / self.step.0 as f64;
        let row = (place.1 - self.first.1 as f64) / self.step.1 as f64;
        if !(column >= 0.0 && row >= 0.0 && column < self.size.0 as f64 - 1.0 && row < self.size.1 as f64 - 1.0) {
            return None;
        }
        let node = row as usize * self.size.0 + column as usize;
        self.through(&[node, node + 1, node + self.size.0, node + self.size.0 + 1], place, self.most_m)
    }

    pub fn altitude_at(&self, lon: f64, lat: f64) -> Option<f64> {
        self.altitude_m(self.obstacles.spot(lon, lat))
    }

    /// Whether an altitude only is what the ground of the place itself asks for, and not the way to the site.
    pub fn is_on_ground(&self, lon: f64, lat: f64, altitude_m: f64) -> bool {
        let top = self.obstacles.top(self.obstacles.spot(lon, lat));
        // A glide starts up to half a cell's loss above that.
        let cell = self.obstacles.metres[0];
        altitude_m <= f64::from(top) + self.obstacles.clearance_m + 1.0 + cell.0.max(cell.1) / 2.0 / self.ratio
    }

    /// The last place where the ground or a zone lifts the best glide from here, and its altitude there. None when
    /// nothing does, so that only the distance to the site counts.
    fn pinch(&self, place: Spot) -> Option<(Spot, f64)> {
        let obstacles = &self.obstacles;
        let (mut altitude_m, mut corner) = self.best(place)?;
        let mut from = place;
        loop {
            let (to, corner_m) = self.corner(corner);
            let path = obstacles.glide(to, from, self.ratio);
            if altitude_m > corner_m + path.rise + NOT_LIFTED_M {
                return (0..=path.count).find_map(|number| {
                    let (spot, low_m) = (path.point(number), altitude_m - path.lost_m(number));
                    let on_ground = f64::from(obstacles.top(spot)) + obstacles.clearance_m >= low_m - NOT_LIFTED_M;
                    // A little lower, it would be inside the zone.
                    let under_m = low_m - ABOVE_ZONE_M - NOT_LIFTED_M;
                    let over_zone = || obstacles.zone_top(spot, under_m, under_m - obstacles.rounding_m).is_some();
                    (on_ground || over_zone()).then_some((spot, low_m))
                });
            }
            if corner == SITE {
                return None;
            }
            (from, altitude_m) = (to, corner_m);
            corner = self.corners[corner as usize];
        }
    }

    /// Whether the same ridge or zone decides the altitude to two sites from a place, because a glider that passes it
    /// on the way to one is high enough for the other. They then need the same from everywhere behind it, and which
    /// one needs a little less is only a matter of rounding.
    pub fn shares_pinch(&self, other: &Self, lon: f64, lat: f64) -> bool {
        let place = self.obstacles.spot(lon, lat);
        // From one cell to the next.
        let cell = self.obstacles.metres[0];
        let near_m = 1.0 + cell.0.max(cell.1) / self.ratio;
        let reaches = |one: &Self, other: &Self| {
            let passed = one.pinch(place).and_then(|(spot, low_m)| Some((other.altitude_m(spot)?, low_m)));
            passed.is_some_and(|(needed_m, low_m)| needed_m <= low_m + near_m)
        };
        reaches(self, other) && reaches(other, self)
    }

    /// The lines around all places from where this altitude is enough.
    pub fn contour(&self, altitude_m: f64) -> Contour {
        let columns = self.size.0;
        // Nodes that are the altitude itself count as inside: rounding must not decide.
        let inside: Vec<bool> = self.altitudes_m.iter().map(|&needed_m| needed_m <= altitude_m + SAME_M).collect();
        let mut links = Vec::new();
        for node in (0..inside.len() - columns).filter(|node| node % columns + 1 < columns) {
            links.extend(square(node, columns, |node| inside[node]));
        }
        let mut edges: Vec<Edge> = links.iter().flatten().copied().collect();
        edges.sort_unstable();
        edges.dedup();
        let crossings = edges.into_iter().map(|edge| (edge, self.crossing(edge, altitude_m))).collect();
        Contour { links, crossings }
    }

    /// Where a line crosses the edge from a place that is low enough to one that is not.
    fn crossing(&self, (from, to): Edge, altitude_m: f64) -> Crossing {
        let (start, end) = (self.node_spot(from), self.node_spot(to));
        let at = |share: f64| (start.0 + (end.0 - start.0) * share, start.1 + (end.1 - start.1) * share);
        let needed = |share: f64| self.through(&[from, to], at(share), altitude_m + SAME_M);
        let (mut near, mut far) = (0.0, 1.0);
        let mut needed_m = self.altitudes_m[from];
        for _ in 0..HALVINGS {
            let middle = f64::midpoint(near, far);
            if let Some((found_m, _)) = needed(middle) {
                (near, needed_m) = (middle, found_m);
            } else {
                far = middle;
            }
        }
        let spot = at(near);
        // Beside a wall or a zone the lines of several altitudes are at the same place. A glider at this one must also
        // be out of any zone there, and able to come down to where its glide starts.
        let is_open = altitude_m - needed_m <= SAME_M || self.obstacles.is_free(spot, needed_m, altitude_m);
        // One cell further, as heights are those of whole cells.
        let cells = (end.0 - start.0).abs().max((end.1 - start.1).abs());
        let is_ground = [far, far + 1.0 / cells]
            .iter()
            .any(|&share| f64::from(self.obstacles.top(at(share))) + self.obstacles.clearance_m > altitude_m);
        Crossing { spot, is_open, is_ground }
    }

    pub fn place(&self, spot: Spot) -> (f64, f64) {
        self.obstacles.place(spot)
    }

    /// The longest side between two nodes, in metres.
    pub fn node_m(&self) -> f64 {
        let (one, other) = (self.site, (self.site.0 + self.step.0 as f64, self.site.1 + self.step.1 as f64));
        self.obstacles.distance_m(one, other)
    }
}

/// From a node inside a line to one outside it.
pub type Edge = (usize, usize);

/// Where a line crosses an edge.
#[derive(Clone, Copy, Debug)]
pub struct Crossing {
    pub spot: Spot,
    /// Whether a glider can be there at the altitude of the line.
    pub is_open: bool,
    /// Whether the line stops there because the ground is as high.
    pub is_ground: bool,
}

/// The lines around an area, as pieces from edge to edge.
#[derive(Debug)]
pub struct Contour {
    pub links: Vec<[Edge; 2]>,
    pub crossings: std::collections::HashMap<Edge, Crossing>,
}

/// The pieces of a line in the square to the south-east of a node, with the inside always on the same hand.
pub fn square(node: usize, columns: usize, inside: impl Fn(usize) -> bool) -> impl Iterator<Item = [Edge; 2]> {
    let corners = [node, node + 1, node + columns + 1, node + columns];
    let is_in = corners.map(inside);
    let mut found = [None, None];
    let mut count = 0;
    for start in 0..4 {
        // A side that goes in, and the next one that goes out: between them the corners are all inside.
        if !is_in[start] && is_in[(start + 1) % 4] {
            let mut last = (start + 1) % 4;
            while is_in[(last + 1) % 4] {
                last = (last + 1) % 4;
            }
            found[count] = Some([(corners[(start + 1) % 4], corners[start]), (corners[last], corners[(last + 1) % 4])]);
            count += 1;
        }
    }
    found.into_iter().flatten()
}

/// Join pieces that share an end into lines, and say which ones are closed.
pub fn chains<T: Copy + Eq + std::hash::Hash>(links: &[[T; 2]]) -> Vec<(Vec<T>, bool)> {
    use std::collections::HashMap;
    let after: HashMap<T, usize> = links.iter().enumerate().map(|(number, link)| (link[0], number)).collect();
    let ends: std::collections::HashSet<T> = links.iter().map(|link| link[1]).collect();
    let mut used = vec![false; links.len()];
    let mut found = Vec::new();
    // Lines with a start come first, and what is left is closed.
    let open = (0..links.len()).filter(|&number| !ends.contains(&links[number][0]));
    for start in open.chain(0..links.len()).collect::<Vec<_>>() {
        if used[start] {
            continue;
        }
        let mut line = vec![links[start][0]];
        let mut next = Some(start);
        while let Some(number) = next.filter(|&number| !used[number]) {
            used[number] = true;
            line.push(links[number][1]);
            next = after.get(&links[number][1]).copied();
        }
        let closed = line.len() > 2 && line[0] == line[line.len() - 1];
        if closed {
            line.pop();
        }
        found.push((line, closed));
    }
    found
}
