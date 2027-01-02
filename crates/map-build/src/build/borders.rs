//! The borders of the countries, and of the states of the USA.
//!
//! They are those drawn on the picture under the game's map, or of the real world where that
//! has none, put on the plane of the game. Every node of a map says which country it is in, and
//! the lines are moved to agree with that:
//! a line goes through where a road passes from one country to the next, and to the other
//! side of a road that lies wholly in one. What a road says fades with the distance from it,
//! so away from the roads the lines stay as they were.

use super::is_apart;
use map_tiles::{Border, Box2};
use scs_world::{Library, Sectors};
use std::collections::{HashMap, HashSet};

/// The cell, in game meters, in which or next to which a road of one of its countries has
/// to be for a line to be drawn: far from all roads a border would stand alone in bare land.
const ROADS_WITHIN_M: f64 = 10_000.0;
/// The farthest a line is moved, in game meters. In the base games nine of ten roads pass
/// a border within 1.3 km of the real line.
const REACH_M: f64 = 3000.0;
/// How far from a road what it says has faded to half, about.
const FADE_M: f64 = 4000.0;
/// The most two pulls may differ, for each meter they are apart. More would fold the line.
const STRETCH: f64 = 0.5;
/// The longest piece of a line: it can bend at the ends of each.
const PIECE_M: f64 = 150.0;
/// Roads that pass a border so near each other (the two sides of a motorway) are one.
const SAME_PASS_M: f64 = 300.0;
/// How far apart along a line the roads beside it are heard.
const BESIDE_EVERY_M: f64 = 500.0;
/// How far past a road beside it the line goes.
const CLEAR_M: f64 = 100.0;

/// A road as far as the borders need it: its ends, and the codes of the countries there.
pub(super) struct Course<'a> {
    ends: [[f64; 2]; 2],
    countries: [&'a str; 2],
}

impl<'a> Course<'a> {
    /// Its ends, each with the code of the country there.
    pub(super) fn places(&self) -> impl Iterator<Item = ([f64; 2], &'a str)> + use<'a> {
        self.ends.into_iter().zip(self.countries)
    }
}

/// The roads between places whose countries have a code, those of the maps `apart` left out.
pub(super) fn courses<'a>(
    library: &'a Library,
    sectors: &Sectors,
    apart: &[Box2],
) -> Vec<Course<'a>> {
    let codes: HashMap<u32, &str> = (library.countries.iter())
        .filter_map(|country| Some((country.id, country.iso_code.as_deref()?)))
        .collect();
    let end = |uid: u64| {
        let node = sectors.nodes.get(&uid)?;
        let at = [node.position[0], node.position[2]];
        if !at.iter().all(|v| v.is_finite()) || is_apart(apart, at) {
            return None;
        }
        Some((at, *codes.get(&node.country())?))
    };
    (sectors.roads.iter())
        .filter_map(|(road, ..)| {
            let (a, b) = (end(road.start_node)?, end(road.end_node)?);
            Some(Course {
                ends: [a.0, b.0],
                countries: [a.1, b.1],
            })
        })
        .collect()
}

/// The borders to draw: those with roads of their countries near them, moved to agree
/// with the roads.
pub(super) fn borders_by_roads(borders: &[Border], roads: &[Course<'_>]) -> Vec<Border> {
    let mut countries: HashMap<[i64; 2], HashSet<&str>> = HashMap::new();
    for road in roads {
        for (at, country) in road.ends.iter().zip(road.countries) {
            let there = countries.entry(cell(*at, ROADS_WITHIN_M)).or_default();
            there.insert(country);
        }
    }
    let has_roads = |border: &Border| {
        (border.points.iter())
            .flat_map(|at| round(cell(*at, ROADS_WITHIN_M)))
            .filter_map(|key| countries.get(&key))
            .flatten()
            .any(|country| border.side_of(country).is_some())
    };
    let real: Vec<Border> = borders
        .iter()
        .map(|border| Border {
            sides: border.sides.clone(),
            points: in_pieces(&border.points),
        })
        .filter(has_roads)
        .collect();

    let mut pulls = Vec::new();
    for pull in passes(&real, roads) {
        if pull.agrees_with(&pulls) {
            pulls.push(pull);
        }
    }
    let passed = pulls.len();
    let bent = bend(&real, &pulls);
    for pull in beside(&real, &bent, roads) {
        let heard = (pulls[passed..].iter()).any(|other| other.distance(&pull) < BESIDE_EVERY_M);
        if !heard && pull.agrees_with(&pulls) {
            pulls.push(pull);
        }
    }
    let moved = bend(&real, &pulls);
    let wrong = |lines: &[Border]| {
        beside(lines, lines, roads).len() as f64 / roads.len().max(1) as f64 * 100.0
    };
    println!(
        "borders: {} lines, moved where {passed} roads pass them and {} lie beside them; {:.2} percent of the roads on the wrong side of one, from {:.2}",
        real.len(),
        pulls.len() - passed,
        wrong(&moved),
        wrong(&real)
    );
    moved
}

/// Where a line has to go: the place on the real line, and how far it is moved.
#[derive(Clone, Copy, Debug)]
struct Pull {
    at: [f64; 2],
    by: [f64; 2],
}

impl Pull {
    fn distance(&self, other: &Self) -> f64 {
        (self.at[0] - other.at[0]).hypot(self.at[1] - other.at[1])
    }

    fn agrees_with(&self, others: &[Self]) -> bool {
        others.iter().all(|other| {
            (self.by[0] - other.by[0]).hypot(self.by[1] - other.by[1])
                <= STRETCH * self.distance(other)
        })
    }
}

/// What the roads that pass from one country to the next say, the least first.
fn passes(real: &[Border], roads: &[Course<'_>]) -> Vec<Pull> {
    let near = Near::new(real);
    let mut groups: Vec<Vec<Pull>> = Vec::new();
    for road in roads {
        let [from, to] = road.countries;
        if from == to {
            continue;
        }
        let middle = [0, 1].map(|k| f64::midpoint(road.ends[0][k], road.ends[1][k]));
        let between = |border: &Border| {
            let sides = [from, to].map(|code| border.side_of(code));
            sides[0].is_some() && sides[1].is_some() && sides[0] != sides[1]
        };
        let Some((line, point)) = near.point(middle, between) else {
            continue;
        };
        let at = real[line].points[point];
        let pull = Pull {
            at,
            by: [middle[0] - at[0], middle[1] - at[1]],
        };
        match (groups.iter_mut()).find(|group| group[0].distance(&pull) < SAME_PASS_M) {
            Some(group) => group.push(pull),
            None => groups.push(vec![pull]),
        }
    }
    let mean = |group: &Vec<Pull>, of: fn(&Pull) -> [f64; 2]| {
        [0, 1].map(|k| group.iter().map(|pull| of(pull)[k]).sum::<f64>() / group.len() as f64)
    };
    let mut pulls: Vec<Pull> = groups
        .iter()
        .map(|group| Pull {
            at: mean(group, |pull| pull.at),
            by: mean(group, |pull| pull.by),
        })
        .collect();
    let size = |pull: &Pull| pull.by[0].hypot(pull.by[1]);
    pulls.sort_by(|a, b| size(a).total_cmp(&size(b)));
    pulls
}

/// What the roads say that lie on the wrong side of a line of their own country, the
/// farthest from it first. `bent` are the `real` lines as they are moved so far.
fn beside(real: &[Border], bent: &[Border], roads: &[Course<'_>]) -> Vec<Pull> {
    let near = Near::new(bent);
    let mut pulls: Vec<(f64, Pull)> = Vec::new();
    for road in roads {
        let [country, other] = road.countries;
        if country != other {
            continue;
        }
        let middle = [0, 1].map(|k| f64::midpoint(road.ends[0][k], road.ends[1][k]));
        let Some((line, point)) = near.point(middle, |b| b.side_of(country).is_some()) else {
            continue;
        };
        let points = &bent[line].points;
        // Past the end of a line there is no side.
        if point == 0 || point + 1 == points.len() {
            continue;
        }
        let (before, at, after) = (points[point - 1], points[point], points[point + 1]);
        let to_road = [middle[0] - at[0], middle[1] - at[1]];
        // z goes south: what is left of the line has a negative product.
        let turn = (after[0] - before[0]) * to_road[1] - (after[1] - before[1]) * to_road[0];
        let distance = to_road[0].hypot(to_road[1]);
        if bent[line].side_of(country) == Some(usize::from(turn > 0.0)) || distance < 1.0 {
            continue;
        }
        let from = real[line].points[point];
        let past = 1.0 + CLEAR_M / distance;
        pulls.push((
            distance,
            Pull {
                at: from,
                by: [0, 1].map(|k| at[k] - from[k] + to_road[k] * past),
            },
        ));
    }
    pulls.sort_by(|a, b| b.0.total_cmp(&a.0));
    pulls.into_iter().map(|(_, pull)| pull).collect()
}

/// The lines moved by the pulls: each point by the mean of them, a nearer one counting more,
/// with nothing in it that pulls it back as `FADE_M` away.
fn bend(lines: &[Border], pulls: &[Pull]) -> Vec<Border> {
    let moved = |p: &[f64; 2]| {
        let mut by = [0.0; 2];
        let mut all = 1.0 / (FADE_M * FADE_M);
        for pull in pulls {
            let (dx, dz) = (p[0] - pull.at[0], p[1] - pull.at[1]);
            let weight = 1.0 / (dx * dx + dz * dz).max(1.0);
            by[0] += pull.by[0] * weight;
            by[1] += pull.by[1] * weight;
            all += weight;
        }
        [p[0] + by[0] / all, p[1] + by[1] / all]
    };
    lines
        .iter()
        .map(|line| Border {
            sides: line.sides.clone(),
            points: line.points.iter().map(moved).collect(),
        })
        .collect()
}

/// A line with points added, so that no piece is longer than `PIECE_M`.
fn in_pieces(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for pair in points.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let pieces = ((b[0] - a[0]).hypot(b[1] - a[1]) / PIECE_M).ceil().max(1.0);
        for k in 0..pieces as usize {
            let t = k as f64 / pieces;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out.extend(points.last());
    out
}

/// The points of the lines by where they are, to find the nearest.
struct Near<'a> {
    lines: &'a [Border],
    cells: HashMap<[i64; 2], Vec<(usize, usize)>>,
}

impl<'a> Near<'a> {
    fn new(lines: &'a [Border]) -> Self {
        let mut cells: HashMap<[i64; 2], Vec<(usize, usize)>> = HashMap::new();
        for (line, border) in lines.iter().enumerate() {
            for (point, at) in border.points.iter().enumerate() {
                cells
                    .entry(cell(*at, REACH_M))
                    .or_default()
                    .push((line, point));
            }
        }
        Self { lines, cells }
    }

    /// The nearest point within `REACH_M` of the lines asked for: its line, and its place in it.
    fn point(&self, at: [f64; 2], of: impl Fn(&Border) -> bool) -> Option<(usize, usize)> {
        let mut best = None;
        let mut least = REACH_M;
        for key in round(cell(at, REACH_M)) {
            for &(line, point) in self.cells.get(&key).into_iter().flatten() {
                let border = &self.lines[line];
                let p = border.points[point];
                let distance = (p[0] - at[0]).hypot(p[1] - at[1]);
                if distance < least && of(border) {
                    (least, best) = (distance, Some((line, point)));
                }
            }
        }
        best
    }
}

fn cell(at: [f64; 2], size: f64) -> [i64; 2] {
    at.map(|v| (v / size).floor() as i64)
}

/// A cell and the eight round it.
fn round([x, z]: [i64; 2]) -> impl Iterator<Item = [i64; 2]> {
    (-1..=1).flat_map(move |i| (-1..=1).map(move |j| [x + i, z + j]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A border from north to south at x 0, `lef` on its east: left of the way it goes.
    fn border() -> Border {
        Border {
            sides: ["lef".to_owned(), "rig".to_owned()],
            points: vec![[0.0, -40_000.0], [0.0, 40_000.0]],
        }
    }

    fn road(a: [f64; 2], b: [f64; 2], countries: [&str; 2]) -> Course<'_> {
        Course {
            ends: [a, b],
            countries,
        }
    }

    /// How far east the line is at a z.
    fn east_at(border: &Border, z: f64) -> f64 {
        let nearer = |a: &&[f64; 2], b: &&[f64; 2]| (a[1] - z).abs().total_cmp(&(b[1] - z).abs());
        border.points.iter().min_by(nearer).unwrap()[0]
    }

    #[test]
    fn a_border_goes_through_where_a_road_passes_it_and_is_the_real_one_far_away() {
        let roads = [
            road([700.0, 0.0], [900.0, 0.0], ["rig", "lef"]),
            // The other side of the motorway.
            road([900.0, 60.0], [700.0, 60.0], ["lef", "rig"]),
        ];
        let [line] = &borders_by_roads(&[border()], &roads)[..] else {
            panic!("one line")
        };
        assert!((east_at(line, 0.0) - 800.0).abs() < 20.0);
        assert!((200.0..600.0).contains(&east_at(line, 4000.0)));
        assert!(east_at(line, 39_000.0) < 20.0);
    }

    #[test]
    fn a_border_keeps_to_the_right_side_of_a_road_beside_it() {
        let right: Vec<Course<'_>> = (0..10)
            .map(|k| f64::from(k) * 100.0)
            .map(|z| road([400.0, z], [400.0, z + 100.0], ["rig", "rig"]))
            .collect();
        let line = &borders_by_roads(&[border()], &right)[0];
        for z in [0.0, 500.0, 1000.0] {
            assert!(east_at(line, z) > 400.0, "{} at {z}", east_at(line, z));
        }
        // On its own side it says nothing.
        let left = [road([400.0, 0.0], [400.0, 100.0], ["lef", "lef"])];
        let line = &borders_by_roads(&[border()], &left)[0];
        assert!(line.points.iter().all(|p| p[0] == 0.0));
    }

    #[test]
    fn roads_that_contradict_each_other_do_not_fold_the_border() {
        let roads = [
            road([900.0, 0.0], [1100.0, 0.0], ["rig", "lef"]),
            road([-1100.0, 400.0], [-900.0, 400.0], ["rig", "lef"]),
        ];
        let line = &borders_by_roads(&[border()], &roads)[0];
        for pair in line.points.windows(2) {
            assert!(pair[1][1] > pair[0][1], "{pair:?}");
            assert!((pair[1][0] - pair[0][0]).abs() < 2.0 * PIECE_M, "{pair:?}");
        }
    }

    #[test]
    fn only_borders_with_roads_of_their_countries_near_are_drawn() {
        let far = Border {
            sides: ["abc".to_owned(), "xyz".to_owned()],
            points: border().points,
        };
        let states = Border {
            sides: ["usa".to_owned(), "mex".to_owned()],
            points: border().points,
        };
        let roads = [
            road([5000.0, 0.0], [5100.0, 0.0], ["lef", "lef"]),
            road([5000.0, 0.0], [5100.0, 0.0], ["ustx", "ustx"]),
        ];
        let lonely = Border {
            sides: border().sides,
            points: vec![[0.0, 90_000.0], [0.0, 95_000.0]],
        };
        let drawn = borders_by_roads(&[border(), far, states, lonely], &roads);
        let sides: Vec<&str> = drawn.iter().map(|b| b.sides[0].as_str()).collect();
        assert_eq!(sides, ["lef", "usa"]);
        // A road too far from a line, or into a country it is not a border of, moves nothing.
        let elsewhere = [
            road([3400.0, 0.0], [3600.0, 0.0], ["rig", "lef"]),
            road([500.0, 0.0], [700.0, 0.0], ["abc", "lef"]),
        ];
        let line = &borders_by_roads(&[border()], &elsewhere)[0];
        assert!(line.points.iter().all(|p| p[0] == 0.0));
    }
}
