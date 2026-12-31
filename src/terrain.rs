//! Reads the ground from an `XCSoar` map file, and finds how far it lets a glider reach a site.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hayro_jpeg2000::{DecodeSettings, DecoderContext, Image};
use rayon::prelude::*;

use crate::airspace::{Airspace, Barrier, Glide, Grid, Surface};
use crate::detours::{Field, Obstacles};
use crate::geo::{METRES_PER_DEGREE, Ray};
use crate::glide::{GlideSettings, arrival_altitude_m};
use crate::messages::Error;
use crate::sites::{LandingSite, file_name};

/// As in `XCSoar`'s Terrain/Height.hpp: these values are not heights.
const UNKNOWN: i32 = -32768;
const WATER_BELOW: i32 = -30000;
/// JPEG 2000 markers.
const START_AND_SIZE: [u8; 4] = [0xFF, 0x4F, 0xFF, 0x51];
const TILE_LENGTHS: [u8; 2] = [0xFF, 0x55];
const TILE_PART: [u8; 2] = [0xFF, 0x90];
const END: [u8; 2] = [0xFF, 0xD9];
/// Above any ground: a glide over unknown ground must not look possible.
pub const TOO_HIGH: i16 = i16::MAX;
const RAY_STEP_KM: f64 = 2.5;
pub const CLEARANCE_M: f64 = 50.0;

#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub west: f64,
    pub south: f64,
    pub east: f64,
    pub north: f64,
}

/// Heights on a grid of longitudes and latitudes.
#[derive(Clone, Debug)]
pub struct Terrain {
    pub heights_m: Vec<i16>,
    pub grid: Grid,
}

impl Terrain {
    /// The lowest and highest of the four cells around a point, `TOO_HIGH` where the file does not say.
    ///
    /// Between cells the ground may be as high as any of them: the average would hide a ridge.
    pub fn around(&self, lon: f64, lat: f64) -> (i16, i16) {
        let grid = &self.grid;
        let left = ((lon - grid.west) / grid.step_lon).floor();
        let top = ((grid.north - lat) / grid.step_lat).floor();
        if !(left >= 0.0 && top >= 0.0 && left + 1.0 < grid.columns as f64 && top + 1.0 < grid.rows as f64) {
            return (TOO_HIGH, TOO_HIGH);
        }
        let first = top as usize * grid.columns + left as usize;
        let second = first + grid.columns;
        let [a, b, c, d] = [first, first + 1, second, second + 1].map(|cell| self.heights_m[cell]);
        (a.min(b).min(c.min(d)), a.max(b).max(c.max(d)))
    }
}

/// How far the ground and airspace let a glider start from, in kilometres, at regular bearings from north.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    /// For each glide ratio.
    pub limits_km: Vec<(f64, Vec<f64>)>,
    /// False when the terrain file leaves out some of the ground that was needed.
    pub known: bool,
    /// Blocked zones that a glide meets inside the smallest circle.
    pub zones: Vec<String>,
    /// For each glide ratio, the altitudes with detours. When there are any, they count instead of the limits.
    pub detours: Vec<Field>,
}

impl Reach {
    /// The altitudes with detours at a glide ratio.
    pub fn field(&self, glide_ratio: f64) -> Option<&Field> {
        self.detours.iter().find(|field| field.ratio == glide_ratio)
    }

    /// The limit at each bearing. Nothing is known at another glide ratio, so nothing can be reached.
    pub fn limits_at(&self, glide_ratio: f64) -> &[f64] {
        self.limits_km.iter().find(|(ratio, _)| *ratio == glide_ratio).map_or(&[], |(_, limits)| limits)
    }

    /// The shorter limit of the two bearings around this one.
    pub fn limit_km(&self, glide_ratio: f64, bearing: f64) -> f64 {
        let limits = self.limits_at(glide_ratio);
        if limits.is_empty() {
            return -1.0;
        }
        let position = bearing.rem_euclid(360.0) * limits.len() as f64 / 360.0;
        let at = |position: f64| limits[position as usize % limits.len()];
        at(position.floor()).min(at(position.ceil()))
    }
}

/// Follow the glide outwards in each direction, until the ground comes too close or a blocked zone begins.
///
/// None without an elevation.
///
/// The glide to a site is the same line for all of its circles, so once it is blocked, it is for every circle beyond.
pub fn find_reach(
    site: &LandingSite,
    terrain: &Terrain,
    settings: &GlideSettings,
    clearance_m: f64,
    bearings: usize,
    barrier: Option<&Barrier>,
) -> Option<Reach> {
    let (arrival_m, elevation_m) = (arrival_altitude_m(site, settings)?, site.elevation_m?);
    let grid = &terrain.grid;
    // No cell can hide between two points.
    let cell_m = METRES_PER_DEGREE * grid.step_lat.min(grid.step_lon * site.lat.to_radians().cos());
    let distances_km = evenly(settings.largest_km(), (settings.largest_km() * 1000.0 / cell_m).ceil() as usize + 1);
    let near = distances_km.partition_point(|distance| *distance < settings.smallest_km()) + 1;
    // Printed altitudes are rounded up, and the last part of the flight goes down to the field.
    let rounding_m = settings.unit().step() as f64 / settings.unit().convert(1.0);
    let glides: Vec<Vec<Glide>> = settings
        .glide_ratios()
        .iter()
        .map(|ratio| {
            let along = distances_km.iter().map(|&distance| {
                let altitude_m = arrival_m + 1000.0 * distance / ratio;
                Glide { low_m: if distance > 0.0 { altitude_m } else { elevation_m }, high_m: altitude_m + rounding_m }
            });
            along.collect()
        })
        .collect();
    let steps = Steps::new(&distances_km);

    let found: Vec<RayReach> = (0..bearings)
        .into_par_iter()
        .map(|number| {
            let ray = Ray::new(site.lon, site.lat, number as f64 * 360.0 / bearings as f64);
            let places = steps.along(&ray);
            let ground: Vec<(i16, i16)> = places.iter().map(|(lon, lat)| terrain.around(*lon, *lat)).collect();
            let mut first: Vec<usize> = settings
                .glide_ratios()
                .iter()
                .map(|ratio| {
                    distances_km
                        .iter()
                        .zip(&ground)
                        .position(|(distance, (_, high))| {
                            f64::from(*high) + clearance_m > arrival_m + 1000.0 * distance / ratio
                        })
                        .unwrap_or(places.len())
                })
                .collect();
            let zones =
                barrier.map_or(Vec::new(), |barrier| meet(barrier, &places, &ground, &glides, near, &mut first));
            RayReach { first, zones, known: ground.iter().all(|(_, high)| *high < TOO_HIGH) }
        })
        .collect();

    // Up to the last point that is clear. Below zero when even the site is not.
    let limit = |first: usize| if first > 0 { distances_km[first - 1] } else { -1.0 };
    let limits_km = settings
        .glide_ratios()
        .iter()
        .enumerate()
        .map(|(n, ratio)| (*ratio, found.iter().map(|ray| limit(ray.first[n])).collect()))
        .collect();
    let mut zones: Vec<usize> = found.iter().flat_map(|ray| ray.zones.iter().copied()).collect();
    zones.sort_unstable();
    zones.dedup();
    let mut names: Vec<String> = Vec::new();
    for name in zones.into_iter().filter_map(|zone| barrier.map(|barrier| barrier.name(zone))) {
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    Some(Reach { limits_km, known: found.iter().all(|ray| ray.known), zones: names, detours: Vec::new() })
}

/// What was found along one bearing.
struct RayReach {
    /// The first blocked point for each glide ratio, or the number of points when there is none.
    first: Vec<usize>,
    /// Numbers of the zones met near the site.
    zones: Vec<usize>,
    known: bool,
}

/// Shorten what the ground allows where a glide enters a blocked zone. Returns the zones met near the site.
fn meet(
    barrier: &Barrier,
    places: &[(f64, f64)],
    ground: &[(i16, i16)],
    glides: &[Vec<Glide>],
    near: usize,
    first: &mut [usize],
) -> Vec<usize> {
    let cells: Vec<usize> = places.iter().map(|(lon, lat)| barrier.cell(*lon, *lat)).collect();
    let mut zones = Vec::new();
    for zone in barrier.zones_over(&cells) {
        let mut met = false;
        for (at, &cell) in cells.iter().enumerate() {
            // Beyond this, the zone changes nothing: the glides are blocked, or its name is not needed.
            if first.iter().all(|&first| at >= first) && (met || at >= near) {
                break;
            }
            if !barrier.is_over(zone, cell) {
                continue;
            }
            let surface = Surface { low_m: f64::from(ground[at].0), high_m: f64::from(ground[at].1) };
            for (glide, first) in glides.iter().zip(first.iter_mut()) {
                let needed = at < *first || (at < near && !met);
                if needed && barrier.blocks(zone, cell, glide[at], surface) {
                    *first = at.min(*first);
                    met |= at < near;
                }
            }
        }
        if met {
            zones.push(zone);
        }
    }
    zones
}

/// Numbers from zero to a last one, all as far apart.
fn evenly(last: f64, count: usize) -> Vec<f64> {
    let count = count.max(2);
    let step = last / (count - 1) as f64;
    (0..count).map(|n| if n + 1 == count { last } else { n as f64 * step }).collect()
}

/// Places at each distance along a bearing. They are exact every few kilometres, and straight in between:
/// less than a metre off, and much faster.
struct Steps {
    exact_m: Vec<f64>,
    /// For each distance, the exact place before it, and how far it is towards the next one.
    between: Vec<(usize, f64)>,
}

impl Steps {
    fn new(distances_km: &[f64]) -> Self {
        let last = distances_km[distances_km.len() - 1];
        let exact_km = evenly(last, (last / RAY_STEP_KM).ceil() as usize + 1);
        let between = distances_km.iter().map(|distance| {
            let position = distance / exact_km[1];
            let before = (position as usize).min(exact_km.len() - 2);
            (before, position - before as f64)
        });
        Self { between: between.collect(), exact_m: exact_km.iter().map(|km| km * 1000.0).collect() }
    }

    fn along(&self, ray: &Ray) -> Vec<(f64, f64)> {
        let exact: Vec<(f64, f64)> = self.exact_m.iter().map(|&distance| ray.at(distance)).collect();
        self.between
            .iter()
            .map(|&(before, share)| {
                let (one, next) = (exact[before], exact[before + 1]);
                (one.0 * (1.0 - share) + next.0 * share, one.1 * (1.0 - share) + next.1 * share)
            })
            .collect()
    }
}

/// Read the terrain of an `XCSoar` map file (.xcm), or only the part of it around an area.
pub fn read_terrain(path: &Path, area: Option<Area>) -> Result<Terrain, Error> {
    // A file that is not there deserves the system's own words.
    let file = File::open(path).map_err(Error::on(path))?;
    read_open(file, area).ok_or_else(|| {
        Error::new("{file}: no terrain found, choose an XCSoar map file (.xcm)", vec![("file", file_name(path).into())])
    })
}

/// Refuse a file without terrain, and decode next to nothing.
pub fn check_terrain(path: &Path) -> Result<(), Error> {
    read_terrain(path, Some(Area { west: 0.0, south: 0.0, east: 0.0, north: 0.0 })).map(|_| ())
}

fn read_open(mut file: File, area: Option<Area>) -> Option<Terrain> {
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file.try_clone().ok()?)).ok()?;
    let mut world = String::new();
    archive.by_name("terrain.j2w").ok()?.read_to_string(&mut world).ok()?;
    let numbers: Vec<f64> = world.split_whitespace().map(|line| line.parse().ok()).collect::<Option<_>>()?;
    let [step_lon, turn, other_turn, down, west, north] = numbers[..] else { return None };
    if turn != 0.0 || other_turn != 0.0 || !(step_lon > 0.0 && down < 0.0) {
        return None;
    }
    let mut picture = archive.by_name("terrain.jp2").ok()?;
    let whole = Grid { west, north, step_lon, step_lat: -down, rows: 0, columns: 0 };
    if picture.compression() == zip::CompressionMethod::Stored {
        // The usual case. All of France is 56 MB, and a map needs a few hundred kilobytes of it.
        let (start, size) = (picture.data_start()?, picture.size());
        drop(picture);
        file.seek(SeekFrom::Start(start)).ok()?;
        return decode(&mut Part { file, start, size }, &whole, area);
    }
    let mut data = Vec::new();
    picture.read_to_end(&mut data).ok()?;
    decode(&mut std::io::Cursor::new(data), &whole, area)
}

/// A file inside an archive that is stored as it is.
struct Part {
    file: File,
    start: u64,
    size: u64,
}

trait Source {
    /// The bytes at a position, fewer at the end.
    fn bytes(&mut self, position: u64, count: usize) -> Option<Vec<u8>>;
}

impl Source for Part {
    fn bytes(&mut self, position: u64, count: usize) -> Option<Vec<u8>> {
        let count = self.size.saturating_sub(position).min(count as u64);
        self.file.seek(SeekFrom::Start(self.start + position)).ok()?;
        let mut data = Vec::with_capacity(count as usize);
        (&mut self.file).take(count).read_to_end(&mut data).ok()?;
        Some(data)
    }
}

impl Source for std::io::Cursor<Vec<u8>> {
    fn bytes(&mut self, position: u64, count: usize) -> Option<Vec<u8>> {
        let start = (position as usize).min(self.get_ref().len());
        let end = start.saturating_add(count).min(self.get_ref().len());
        Some(self.get_ref()[start..end].to_vec())
    }
}

fn number_at(data: &[u8], position: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(position..position + 4)?.try_into().ok()?) as usize)
}

fn short_at(data: &[u8], position: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes(data.get(position..position + 2)?.try_into().ok()?)))
}

/// Room for everything that comes before the first tile.
const HEADERS: usize = 1 << 16;
/// No terrain has more cells: a broken file must not ask for all of the memory.
const MOST_CELLS: usize = 1 << 31;

/// Decode the tiles of the picture that an area needs. All of France would take much time and memory.
fn decode(source: &mut impl Source, whole: &Grid, area: Option<Area>) -> Option<Terrain> {
    let head = source.bytes(0, HEADERS)?;
    let start = head.windows(4).position(|bytes| bytes == START_AND_SIZE)?;
    let head = source.bytes(start as u64, HEADERS)?;
    // From the SIZ marker of ISO 15444-1, after its length and capabilities.
    let sizes: Vec<usize> = (0..8).map(|n| number_at(&head, 8 + 4 * n)).collect::<Option<_>>()?;
    let [width, height, left, top, tile_w, tile_h, tiles_left, tiles_top] = sizes[..] else { return None };
    let signed_16_bits = 0x8F;
    if [left, top, tiles_left, tiles_top] != [0; 4]
        || short_at(&head, 40)? != 1
        || *head.get(42)? != signed_16_bits
        || [width, height, tile_w, tile_h].contains(&0)
    {
        return None;
    }
    let (columns, rows) = (width.div_ceil(tile_w), height.div_ceil(tile_h));
    let (mut first_column, mut last_column, mut first_row, mut last_row) = (0, columns as i64 - 1, 0, rows as i64 - 1);
    if let Some(area) = area {
        let tile = |cells: f64, size: usize| (cells / size as f64).floor() as i64;
        first_column = first_column.max(tile((area.west - whole.west) / whole.step_lon, tile_w));
        last_column = last_column.min(tile((area.east - whole.west) / whole.step_lon + 1.0, tile_w));
        first_row = first_row.max(tile((whole.north - area.north) / whole.step_lat, tile_h));
        last_row = last_row.min(tile((whole.north - area.south) / whole.step_lat + 1.0, tile_h));
    }
    let west = whole.west + first_column as f64 * tile_w as f64 * whole.step_lon;
    let north = whole.north - first_row as f64 * tile_h as f64 * whole.step_lat;
    if first_column > last_column || first_row > last_row {
        let grid = Grid { west, north, rows: 2, columns: 2, ..*whole };
        return Some(Terrain { heights_m: vec![TOO_HIGH; 4], grid });
    }

    let (first_column, last_column) = (first_column as usize, last_column as usize);
    let (first_row, last_row) = (first_row as usize, last_row as usize);
    let wanted = |tile: usize| {
        (first_row..=last_row).contains(&(tile / columns)) && (first_column..=last_column).contains(&(tile % columns))
    };
    let tiles = find_tiles(source, &head, start as u64, wanted)?;
    let grid = Grid {
        west,
        north,
        columns: width.min((last_column + 1) * tile_w) - first_column * tile_w,
        rows: height.min((last_row + 1) * tile_h) - first_row * tile_h,
        ..*whole
    };
    if tiles.found.len() != (last_column - first_column + 1) * (last_row - first_row + 1)
        || grid.columns.checked_mul(grid.rows)? > MOST_CELLS
    {
        return None;
    }
    // Tiles do not depend on each other, so each becomes a picture of its own.
    let decoded: Vec<(usize, Vec<i16>)> = tiles
        .found
        .par_iter()
        .map(|(&tile, parts)| {
            let corner = (tile % columns * tile_w, tile / columns * tile_h);
            let end = (width.min(corner.0 + tile_w), height.min(corner.1 + tile_h));
            let mut data = head[..8].to_vec();
            for number in [end.0, end.1, corner.0, corner.1, tile_w, tile_h, corner.0, corner.1] {
                data.extend(u32::try_from(number).ok()?.to_be_bytes());
            }
            data.extend(&tiles.headers);
            data.extend(parts);
            data.extend(END);
            Some((tile, decode_tile(&data, (end.0 - corner.0) * (end.1 - corner.1))?))
        })
        .collect::<Option<_>>()?;
    let mut heights_m = vec![TOO_HIGH; grid.columns * grid.rows];
    for (tile, heights) in decoded {
        let (column, row) = ((tile % columns - first_column) * tile_w, (tile / columns - first_row) * tile_h);
        let across = tile_w.min(grid.columns - column);
        for (down, line) in heights.chunks_exact(across).enumerate() {
            let at = (row + down) * grid.columns + column;
            heights_m[at..at + across].copy_from_slice(line);
        }
    }
    Some(Terrain { heights_m, grid })
}

struct Tiles {
    /// What comes after the size and before the first tile, and is the same for all of them.
    headers: Vec<u8>,
    /// All the parts of each tile that was wanted, as if it were tile 0 of its picture.
    found: BTreeMap<usize, Vec<u8>>,
}

fn find_tiles(source: &mut impl Source, head: &[u8], start: u64, wanted: impl Fn(usize) -> bool) -> Option<Tiles> {
    let mut headers = Vec::new();
    let mut position = 2;
    while head.get(position..position + 2)? != TILE_PART {
        let length = 2 + short_at(head, position + 2)?;
        let part = head.get(position..position + length)?;
        if position == 2 {
            // The size is written again for each tile, up to the number of channels.
            headers.extend(part.get(38..)?);
        } else if part[..2] != TILE_LENGTHS {
            // The list of tile lengths is optional, and would now be wrong.
            headers.extend(part);
        }
        position += length;
    }
    let mut found: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let mut position = start + position as u64;
    loop {
        let part = source.bytes(position, 12)?;
        if part.len() < 12 || part[..2] != TILE_PART {
            break;
        }
        let (tile, length) = (short_at(&part, 4)?, number_at(&part, 6)?);
        if wanted(tile) {
            // Zero means up to the end marker.
            let count = if length == 0 { usize::MAX } else { length };
            let mut data = source.bytes(position, count)?;
            if length == 0 {
                data.truncate(data.len().checked_sub(2)?);
            }
            data.get_mut(4..6)?.fill(0);
            found.entry(tile).or_default().extend(data);
        }
        if length == 0 {
            break;
        }
        position += length as u64;
    }
    Some(Tiles { headers, found })
}

fn decode_tile(data: &[u8], cells: usize) -> Option<Vec<i16>> {
    let settings = DecodeSettings { strict: true, ..DecodeSettings::default() };
    let image = Image::from_codestream(data, 1, &settings).ok()?;
    let mut context = DecoderContext::default();
    let decoded = image.decode(&mut context).ok()?;
    let samples = decoded.components().first()?.samples();
    let height = |sample: &f32| {
        // Signed heights come out as unsigned ones, moved up by half of the range.
        let height = sample.round() as i32 - (1 << 15);
        match height {
            UNKNOWN => TOO_HIGH,
            _ if height < WATER_BELOW => 0,
            _ => i16::try_from(height).unwrap_or(TOO_HIGH),
        }
    };
    (samples.len() == cells).then(|| samples.iter().map(height).collect())
}

/// What a glide with detours allows. The straight ones still tell which zones are close, and if ground is missing.
fn with_detours(site: &LandingSite, obstacles: &Arc<Obstacles>, settings: &GlideSettings) -> Option<Reach> {
    const BEARINGS: usize = 72;
    let straight =
        find_reach(site, obstacles.terrain(), settings, obstacles.clearance_m(), BEARINGS, obstacles.barrier())?;
    let field = |ratio: &f64| Field::new(site, obstacles, settings, *ratio);
    let detours = settings.glide_ratios().par_iter().filter_map(field).collect();
    Some(Reach { limits_km: Vec::new(), detours, ..straight })
}

/// The terrain file to take into account, and how far a glide must stay above the ground.
#[derive(Clone, Debug)]
pub struct Ground {
    pub path: PathBuf,
    pub clearance_m: f64,
    /// Some of its limits are heights above the ground, so airspace needs the terrain.
    pub airspace: Option<Airspace>,
    /// Whether a glide may turn around an obstacle, or pass over it from higher. Otherwise it is straight.
    pub detours: bool,
}

impl Ground {
    pub fn name(&self) -> String {
        file_name(&self.path)
    }

    /// What the ground allows for each site, or None without an elevation.
    pub fn limits(
        &self,
        sites: &[&LandingSite],
        settings: &GlideSettings,
        bearings: usize,
    ) -> Result<Vec<Option<Reach>>, Error> {
        if !(0.0..=settings.margin_m()).contains(&self.clearance_m) {
            return Err(Error::plain("the clearance above the ground must be between zero and the margin"));
        }
        if sites.is_empty() {
            return Ok(Vec::new());
        }
        let bounds = |of: &dyn Fn(&LandingSite) -> f64| {
            sites
                .iter()
                .map(|site| of(site))
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| (low.min(value), high.max(value)))
        };
        let north_south = settings.largest_km() * 1000.0 / METRES_PER_DEGREE;
        let ((south, north), (west, east)) = (bounds(&|site| site.lat), bounds(&|site| site.lon));
        let east_west = north_south / (south.abs().max(north.abs()) + north_south).to_radians().cos();
        let area = Area {
            west: west - east_west,
            south: south - north_south,
            east: east + east_west,
            north: north + north_south,
        };
        let terrain = read_terrain(&self.path, Some(area))?;
        let barrier = self.airspace.as_ref().map(|airspace| airspace.on(terrain.grid)).transpose()?;
        if self.detours {
            let obstacles = Arc::new(Obstacles::new(terrain, barrier, self.clearance_m, settings));
            return Ok(sites.par_iter().map(|site| with_detours(site, &obstacles, settings)).collect());
        }
        let reach =
            |site: &&LandingSite| find_reach(site, &terrain, settings, self.clearance_m, bearings, barrier.as_ref());
        Ok(sites.par_iter().map(reach).collect())
    }
}
