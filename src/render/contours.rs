//! Lines of equal altitude around a site, when glides make detours.

use std::collections::HashMap;

use super::layout::Layout;
use super::rings::{Ring, SHORTEST_ARC_MM, Style};
use crate::canvas::MM;
use crate::detours::{Contour, Edge, Field, chains};
use crate::glide::{Circle, GlideSettings, circles_for, required_altitude_m};
use crate::sites::LandingSite;
use crate::terrain::Reach;

/// Two lines closer than this are drawn as one, with the altitudes of both.
const SAME_LINE_MM: f64 = 0.3;
/// Lines that are together for less than this stay apart: a short piece would have no altitude.
const SHORTEST_TOGETHER_MM: f64 = 6.0;
/// A smaller loop is the top of a hill, higher than the line.
const SHORTEST_LOOP_MM: f64 = 5.0;
/// Shorter pieces beside a mountain are drawn like what is around them, and the other way round.
const SHORTEST_CHANGE_MM: f64 = 2.0;
const HALVINGS: usize = 6;

/// The line of one glide ratio, on the page.
struct Level {
    contour: Contour,
    places: HashMap<Edge, (f64, f64)>,
}

impl Level {
    fn new(layout: &Layout, field: &Field, altitude_m: f64) -> Self {
        let contour = field.contour(altitude_m);
        let place = |(edge, crossing): (&Edge, &crate::detours::Crossing)| {
            let (lon, lat) = field.place(crossing.spot);
            (*edge, layout.from_geographic(lon, lat))
        };
        let places = contour.crossings.iter().map(place).collect();
        Self { contour, places }
    }
}

/// The lines of a site, in place of its circles.
pub fn contours_of(
    layout: &Layout,
    number: usize,
    site: &LandingSite,
    settings: &GlideSettings,
    ground: &Reach,
    owns: impl Fn((f64, f64)) -> bool,
) -> Vec<Ring> {
    let ratios = settings.glide_ratios();
    let mut rings = Vec::new();
    for circle in circles_for(site, settings) {
        let levels: Vec<Option<Level>> = ratios
            .iter()
            .map(|&ratio| {
                let field = ground.field(ratio)?;
                Some(Level::new(layout, field, required_altitude_m(field.arrival_m, circle.radius_km, ratio)))
            })
            .collect();
        // One ring for each set of glide ratios.
        let mut found: Vec<(u32, Ring)> = Vec::new();
        for (index, level) in levels.iter().enumerate() {
            let Some(level) = level else { continue };
            for (edges, closed) in chains(&level.contour.links) {
                let line: Vec<(f64, f64)> = edges.iter().map(|edge| level.places[edge]).collect();
                if closed && length(&line) < SHORTEST_LOOP_MM * MM {
                    continue;
                }
                let sets = together(&levels, index, &edges, &line);
                let faint = beside_mountains(level, &edges, &line);
                let keys: Vec<(u32, bool)> = sets.into_iter().zip(faint).collect();
                for ((set, faint), part) in parts(&keys, closed) {
                    // Drawn once, with the first of its glide ratios.
                    if set.trailing_zeros() as usize != index {
                        continue;
                    }
                    let whole = closed && part.len() == edges.len();
                    let points: Vec<Option<(f64, f64)>> = part
                        .iter()
                        .map(|&at| {
                            let is_open = members(set, &levels).all(|level| {
                                level.contour.crossings.get(&edges[at]).is_none_or(|crossing| crossing.is_open)
                            });
                            is_open.then_some(line[at])
                        })
                        .collect();
                    let ring = ring_for(&mut found, set, number, &circle, layout, site);
                    for (points, whole) in owned_parts(&points, whole, &owns) {
                        if !whole && length(&points) < SHORTEST_ARC_MM * MM {
                            continue;
                        }
                        let start = ring.points.len();
                        ring.points.extend(&points);
                        ring.arcs.push((start..start + points.len()).collect());
                        ring.styles.push(Style { closed: whole, faint });
                    }
                }
            }
        }
        found.sort_by_key(|(set, _)| (std::cmp::Reverse(set.count_ones()), set.trailing_zeros()));
        rings.extend(found.into_iter().map(|(_, ring)| ring).filter(|ring| !ring.arcs.is_empty()));
    }
    rings
}

fn members(set: u32, levels: &[Option<Level>]) -> impl Iterator<Item = &Level> {
    levels.iter().enumerate().filter(move |(index, _)| set >> index & 1 == 1).filter_map(|(_, level)| level.as_ref())
}

fn length(line: &[(f64, f64)]) -> f64 {
    line.windows(2).map(|ends| apart(ends[0], ends[1])).sum()
}

fn apart(one: (f64, f64), other: (f64, f64)) -> f64 {
    (one.0 - other.0).hypot(one.1 - other.1)
}

/// For each point of a line, which glide ratios have their line at the same place, as one bit each.
fn together(levels: &[Option<Level>], index: usize, edges: &[Edge], line: &[(f64, f64)]) -> Vec<u32> {
    let own = 1 << index;
    let mut sets: Vec<u32> = edges
        .iter()
        .zip(line)
        .map(|(edge, &place)| {
            levels.iter().enumerate().fold(0, |set, (other, level)| {
                let there = level.as_ref().and_then(|level| level.places.get(edge));
                set | u32::from(there.is_some_and(|&there| apart(place, there) <= SAME_LINE_MM * MM)) << other
            })
        })
        .collect();
    let whole = parts(&sets, false);
    if whole.len() > 1 {
        for (_, part) in whole {
            if length(&line[part[0]..=part[part.len() - 1]]) < SHORTEST_TOGETHER_MM * MM {
                sets[part[0]..=part[part.len() - 1]].fill(own);
            }
        }
    }
    sets
}

/// Which points of a line only follow the side of a mountain.
fn beside_mountains(level: &Level, edges: &[Edge], line: &[(f64, f64)]) -> Vec<bool> {
    let mut faint: Vec<bool> = edges.iter().map(|edge| level.contour.crossings[edge].is_ground).collect();
    for value in [false, true] {
        for (is_faint, part) in parts(&faint, false) {
            let (first, last) = (part[0], part[part.len() - 1]);
            if is_faint == value && length(&line[first..=last]) < SHORTEST_CHANGE_MM * MM {
                // The last point already belongs to the next part.
                faint[first..last].fill(!value);
            }
        }
    }
    faint
}

/// Stretches with the same value. Each one goes on to the first point of the next, so that no gap is left.
fn parts<T: Copy + PartialEq>(sets: &[T], closed: bool) -> Vec<(T, Vec<usize>)> {
    let count = sets.len();
    // A closed line starts where a set does.
    let start = if closed { (0..count).find(|&n| sets[n] != sets[(n + count - 1) % count]) } else { None };
    let Some(start) = start.or((!closed && count > 0).then_some(0)) else {
        return if count > 0 { vec![(sets[0], (0..count).collect())] } else { Vec::new() };
    };
    let mut found: Vec<(T, Vec<usize>)> = Vec::new();
    for offset in 0..count {
        let at = (start + offset) % count;
        match found.last_mut() {
            Some((set, part)) if *set == sets[at] => part.push(at),
            last => {
                if let Some((_, part)) = last {
                    part.push(at);
                }
                found.push((sets[at], vec![at]));
            }
        }
    }
    if closed && let Some((_, part)) = found.last_mut() {
        part.push(start);
    }
    found
}

fn ring_for<'a>(
    found: &'a mut Vec<(u32, Ring)>,
    set: u32,
    number: usize,
    circle: &Circle,
    layout: &Layout,
    site: &LandingSite,
) -> &'a mut Ring {
    let at = found.iter().position(|(known, _)| *known == set).unwrap_or_else(|| {
        let altitudes: Vec<(f64, i64)> =
            circle.altitudes.iter().enumerate().filter(|(n, _)| set >> n & 1 == 1).map(|(_, one)| *one).collect();
        let ring = Ring {
            site: number,
            partial: altitudes.len() < circle.altitudes.len(),
            circle: Circle { radius_km: circle.radius_km, altitudes },
            centre: layout.from_geographic(site.lon, site.lat),
            points: Vec::new(),
            arcs: Vec::new(),
            styles: Vec::new(),
            is_round: false,
        };
        found.push((set, ring));
        found.len() - 1
    });
    &mut found[at].1
}

/// The parts of a line that a glider can be on, and that belong to the site. True for a whole closed line.
fn owned_parts(
    points: &[Option<(f64, f64)>],
    closed: bool,
    owns: impl Fn((f64, f64)) -> bool,
) -> Vec<(Vec<(f64, f64)>, bool)> {
    let kept: Vec<bool> = points.iter().map(|point| point.is_some_and(&owns)).collect();
    let count = points.len();
    if kept.iter().all(|&kept| kept) {
        return vec![(points.iter().copied().flatten().collect(), closed)];
    }
    // Up to where another site needs less, between a point of its own and the next one.
    let border = |inside: usize, outside: usize| {
        let (Some(mut near), Some(mut far)) = (points[inside], points[outside]) else { return None };
        for _ in 0..HALVINGS {
            let middle = (f64::midpoint(near.0, far.0), f64::midpoint(near.1, far.1));
            *(if owns(middle) { &mut near } else { &mut far }) = middle;
        }
        Some(near)
    };
    let start = if closed { kept.iter().position(|kept| !kept).unwrap_or(0) } else { 0 };
    let mut found = Vec::new();
    let mut part: Vec<(f64, f64)> = Vec::new();
    // A closed line comes back to its start, which is not kept.
    for offset in 0..count + usize::from(closed) {
        let at = (start + offset) % count;
        let before = (offset > 0).then(|| (at + count - 1) % count);
        if kept[at] {
            if part.is_empty() {
                part.extend(before.and_then(|before| border(at, before)));
            }
            part.extend(points[at]);
        } else if !part.is_empty() {
            part.extend(before.and_then(|before| border(before, at)));
            found.push((std::mem::take(&mut part), false));
        }
    }
    if !part.is_empty() {
        found.push((part, false));
    }
    found
}
