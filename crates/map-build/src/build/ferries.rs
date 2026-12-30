//! The water that ferries go over near their terminals, where the game has none.
//!
//! The game lays water as far as one sees it from the road. Past that there is often
//! land on the map between a harbor and the sea, and the ferry would have no way out. So
//! from each terminal the easiest way to the sea is looked for: over the water there is,
//! near the line of the ferry, over low ground, not through hills or buildings, and
//! over a road only if there is no better way. A channel is opened along it.

use super::flood::{Doubtful, FAR_CELLS};
use super::relief::Relief;
use super::shore::{CELL_M, Mask, center};
use super::water::{Ground, cell_of};
use map_tiles::{LandField, Route};
use rayon::prelude::*;
use scs_map::SurfaceGrid;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// How far from its terminal a ferry has to be at sea, in meters. It is up to 3.6 km in ETS2.
const REACH_M: f64 = 4000.0;
/// The way out is at most this far beside the line of the ferry, in meters.
const BESIDE_M: f64 = 1000.0;
/// The steps in which the line is followed and the way is looked for, in meters.
const STEP_M: f64 = 30.0;
/// The water of a terminal is at most this far from it, in meters.
const LEVEL_NEAR_M: f64 = 500.0;
/// No surface of the game is larger, in meters.
const SURFACE_MOST_M: f64 = 5000.0;
/// A channel is at most this wide to each side of the way, in meters.
const HALF_WIDTH_M: f64 = 120.0;
/// This near to the way there is water also where the ground is known to be higher.
const CORE_M: f64 = 45.0;
/// Its banks keep so far from what stands there, in meters.
const BANK_M: f64 = 20.0;
/// Ground so far above the water is a hill, in meters: no way goes through it.
const HILL_M: f64 = 20.0;
/// The way keeps so far from buildings, in meters, but near the terminal.
const CLEAR_M: f64 = 60.0;
/// A road so near is crossed, in meters.
const ROAD_NEAR_M: f64 = 30.0;
const TERMINAL_M: f64 = 200.0;
/// What a step costs over water, over ground that is not known, and over known ground,
/// with what each meter of its height adds.
const COST_WATER: f64 = 0.1;
const COST_UNKNOWN: f64 = 1.5;
const COST_GROUND: f64 = 1.0;
const COST_HEIGHT: f64 = 0.5;
/// What a step over a low road costs more. The game also has roads that nobody sees.
const COST_ROAD: f64 = 5.0;
/// A step farther than this from the line costs so many times as much.
const NEAR_LINE_M: f64 = 150.0;
const COST_BESIDE: f64 = 1.5;

/// The first part of a ferry line, from a terminal on.
#[derive(Debug)]
pub(super) struct Channel {
    /// Points a step apart.
    line: Vec<[f64; 2]>,
    /// Whether the line ends at the other terminal: then there need not be a sea.
    is_whole: bool,
    /// The height of the water.
    level: f64,
    /// Where the way out may be, for the ground there to be read.
    pub(super) around: SurfaceGrid,
}

/// The channels at both ends of the ferry lines of `routes`, as high as the `water` at
/// the terminal or, without any, as the sea.
pub(super) fn channels(routes: &[Route], water: &[SurfaceGrid]) -> Vec<Channel> {
    let lines = routes.iter().filter(|route| route.kind == "ferry");
    let ends: Vec<Vec<[f64; 2]>> = lines
        .flat_map(|route| {
            let back = route.points.iter().rev().copied().collect();
            [route.points.clone(), back]
        })
        .collect();
    ends.par_iter()
        .filter_map(|line| {
            let (line, is_whole) = start_of(line);
            let level = level_at(*line.first()?, water);
            let around = strip(&line, level)?;
            Some(Channel {
                line,
                is_whole,
                level,
                around,
            })
        })
        .collect()
}

impl Channel {
    /// The water of the channel from the terminal to the sea past the `coast`, where `known` has none of
    /// it; `None` if there is no way.
    pub(super) fn lay(
        &self,
        known: &Mask,
        coast: &LandField,
        ground: &Ground,
        relief: &Relief,
    ) -> Option<Mask> {
        let way = self.way_out(known, coast, ground, relief)?;
        // How far each cell round the way is from it.
        let mut far: HashMap<(i32, i32), f64> = HashMap::new();
        let reach = (HALF_WIDTH_M / CELL_M) as i32;
        for at in &way {
            let (i, j) = cell_of(*at);
            for (di, dj) in (-reach..=reach).flat_map(|di| (-reach..=reach).map(move |dj| (di, dj)))
            {
                let away = f64::from(di).hypot(f64::from(dj)) * CELL_M;
                if away <= HALF_WIDTH_M {
                    let least = far.entry((i + di, j + dj)).or_insert(f64::MAX);
                    *least = least.min(away);
                }
            }
        }
        let mut wet = Mask::default();
        let mut doubtful = Doubtful::default();
        for ((i, j), away) in far {
            let at = center(i, j, CELL_M);
            let top = relief.top(i, j);
            let is_core = away <= CORE_M;
            if ground.has_building(at, BANK_M)
                || !is_core && ground.has_low_road(at, self.level, BANK_M)
            {
                doubtful.dry.push((i, j));
            } else if is_core || top.is_some_and(|top| top < self.level) {
                wet.add(i, j);
                doubtful.wet.push((i, j));
            } else if top.is_some() {
                doubtful.dry.push((i, j));
            } else {
                doubtful.unknown.push((i, j));
            }
        }
        for (i, j) in doubtful.water(FAR_CELLS) {
            wet.add(i, j);
        }
        Some(wet)
    }

    /// The easiest way from the terminal to the sea or to the other terminal, as points a
    /// step apart or, across, half as far again.
    fn way_out(
        &self,
        known: &Mask,
        coast: &LandField,
        ground: &Ground,
        relief: &Relief,
    ) -> Option<Vec<[f64; 2]>> {
        let start = *self.line.first()?;
        let other = self.line.last().filter(|_| self.is_whole);
        let place = |(i, j): (i32, i32)| {
            [
                start[0] + f64::from(i) * STEP_M,
                start[1] + f64::from(j) * STEP_M,
            ]
        };
        // What it costs to be at a place, if one can be.
        let cost = |at: [f64; 2]| {
            let beside = self.line.iter().map(|p| distance(*p, at));
            let beside = beside.fold(f64::MAX, f64::min);
            let is_terminal = distance(at, start) <= TERMINAL_M
                || other.is_some_and(|other| distance(at, *other) <= TERMINAL_M);
            if beside > BESIDE_M {
                return None;
            }
            let (i, j) = cell_of(at);
            let cost = if known.holds(at) {
                COST_WATER
            } else if !is_terminal && ground.has_building(at, CLEAR_M) {
                return None;
            } else {
                let road = !is_terminal && ground.has_low_road(at, self.level, ROAD_NEAR_M);
                let road = if road { COST_ROAD } else { 0.0 };
                match relief.top(i, j).map(|top| top - self.level) {
                    Some(height) if height > HILL_M && !is_terminal => return None,
                    Some(height) => road + COST_GROUND + COST_HEIGHT * height.max(0.0),
                    None => road + COST_UNKNOWN,
                }
            };
            let times = if beside > NEAR_LINE_M {
                COST_BESIDE
            } else {
                1.0
            };
            Some(cost * times)
        };
        // The cheapest first; the costs are whole numbers, to be put in order.
        let mut open = BinaryHeap::from([(Reverse(0_u64), (0, 0), (0, 0))]);
        let mut from: HashMap<(i32, i32), (i32, i32)> = HashMap::new();
        while let Some((Reverse(spent), at, before)) = open.pop() {
            if from.contains_key(&at) {
                continue;
            }
            from.insert(at, before);
            let here = place(at);
            let is_sea = !coast.holds(here[0], here[1]);
            if is_sea || other.is_some_and(|other| distance(here, *other) <= STEP_M) {
                let mut way = vec![here];
                let mut at = at;
                while at != (0, 0) {
                    at = from[&at];
                    way.push(place(at));
                }
                return Some(way);
            }
            for (di, dj) in (-1..=1).flat_map(|di| (-1..=1).map(move |dj| (di, dj))) {
                let next = (at.0 + di, at.1 + dj);
                if from.contains_key(&next) {
                    continue;
                }
                if let Some(cost) = cost(place(next)) {
                    let step = (cost * f64::from(di).hypot(f64::from(dj)) * 1000.0) as u64;
                    open.push((Reverse(spent + step), next, at));
                }
            }
        }
        None
    }
}

/// The points a step apart on the first part of a line, and whether that is all of it.
fn start_of(line: &[[f64; 2]]) -> (Vec<[f64; 2]>, bool) {
    let mut points: Vec<[f64; 2]> = line.first().copied().into_iter().collect();
    // How far the next point is from the start of the piece.
    let mut next = STEP_M;
    for piece in line.windows(2) {
        let [a, b] = [piece[0], piece[1]];
        let length = distance(a, b);
        while next <= length {
            points.push([0, 1].map(|k| a[k] + (b[k] - a[k]) * next / length));
            if points.len() as f64 * STEP_M > REACH_M {
                return (points, false);
            }
            next += STEP_M;
        }
        next -= length;
    }
    (points, true)
}

/// The strip on both sides of a line of points a step apart.
fn strip(line: &[[f64; 2]], level: f64) -> Option<SurfaceGrid> {
    let rows = line.len().checked_sub(1).filter(|rows| *rows > 0)?;
    let corners = (0..=rows).flat_map(|row| {
        let (a, b) = (line[row.saturating_sub(1)], line[(row + 1).min(rows)]);
        let length = distance(a, b).max(1e-6);
        let side = [(a[1] - b[1]) / length, (b[0] - a[0]) / length];
        [-BESIDE_M, 0.0, BESIDE_M].map(|far| [0, 1].map(|k| line[row][k] + side[k] * far))
    });
    Some(SurfaceGrid {
        cols: 2,
        rows,
        corners: corners.collect(),
        heights: vec![level; (rows + 1) * 3],
        wanted: vec![true; rows * 2],
    })
}

/// The height of the water nearest to a terminal.
fn level_at(terminal: [f64; 2], water: &[SurfaceGrid]) -> f64 {
    let near = water.iter().filter(|grid| {
        let first = grid.corners.first();
        first.is_some_and(|corner| distance(*corner, terminal) < SURFACE_MOST_M)
    });
    near.flat_map(|grid| grid.corners.iter().zip(&grid.heights))
        .map(|(corner, height)| (distance(*corner, terminal), *height))
        .filter(|(far, _)| *far <= LEVEL_NEAR_M)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(0.0, |(_, height)| height)
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(kind: &str, points: Vec<[f64; 2]>) -> Route {
        Route {
            points,
            kind: kind.into(),
            name: String::new(),
        }
    }

    #[test]
    fn a_ferry_has_a_channel_at_each_end_and_a_train_has_none() {
        let line = vec![[0.0, 0.0], [90.0, 0.0], [20_000.0, 0.0]];
        let water = SurfaceGrid {
            cols: 1,
            rows: 1,
            corners: vec![[0.0, 100.0], [50.0, 100.0], [0.0, 150.0], [50.0, 150.0]],
            heights: vec![7.0; 4],
            wanted: vec![true],
        };
        let found = channels(
            &[route("ferry", line.clone()), route("train", line)],
            &[water],
        );
        assert_eq!(found.len(), 2);
        let [here, there] = [&found[0], &found[1]];
        // The one end has water by it, the other lies at the sea.
        assert_eq!((here.level, there.level), (7.0, 0.0));
        assert_eq!(
            (here.line[5], there.line[5]),
            ([150.0, 0.0], [19_850.0, 0.0])
        );
        assert!(!here.is_whole && here.line.last().unwrap()[0] <= REACH_M);
        let across = distance(here.around.corner(5, 0), here.around.corner(5, 2));
        assert_eq!(across, 2.0 * BESIDE_M);
    }

    #[test]
    fn a_short_line_is_one_channel_from_end_to_end() {
        let found = channels(&[route("ferry", vec![[0.0, 0.0], [0.0, 640.0]])], &[]);
        assert!(found.iter().all(|c| c.is_whole && c.around.rows == 21));
        // Of a line without length there is nothing to draw.
        assert!(channels(&[route("ferry", vec![[1.0, 1.0]; 2])], &[]).is_empty());
    }
}
