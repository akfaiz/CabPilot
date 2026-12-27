//! Roundabouts that the game builds out of several junctions and road pieces
//! instead of one roundabout prefab. Nothing names them, so they are found by
//! their shape: a short loop of one-way pieces that is nearly a circle and has
//! at least three arms.
//!
//! Directions are in map coordinates (x east, z south), so a positive angle is
//! a turn to the right.

use std::collections::HashSet;
use std::f32::consts::TAU;

use crate::forks::{Line, sub};
use crate::graph::{EdgeKind, GraphBuilder};
use crate::turns::turn;

/// Longest and shortest way round, meters.
const MAX_AROUND_M: f32 = 800.0;
const MIN_AROUND_M: f32 = 30.0;
/// How much a single step may turn against the way round: lanes swerve a
/// little where they enter and leave.
const BACK_RAD: f32 = TAU / 12.0;
/// `4 pi area / length^2`: 1 for a circle, 0.79 for a square block of one-way
/// streets.
const MIN_ROUNDNESS: f32 = 0.85;
/// The nearest point of the loop to its middle, as a share of the farthest.
const MIN_EVENNESS: f32 = 0.6;
const MIN_ARMS: usize = 3;
/// A block of one-way streets with wide corners can be as round as that, but most of the
/// way round it is straight, in sides that are each this share of it or more.
const SIDE_SHARE: f32 = 0.12;
const MAX_STRAIGHT_SHARE: f32 = 0.6;
/// A side is straight as long as it bends no more than this.
const SIDE_BENDS_DEG: f32 = 10.0;
/// The way round is looked at in steps of this many meters, and its direction over some.
const LOOK_M: f32 = 2.0;
const LOOK_STEPS: usize = 4;
/// Vertices closer than this are one place on the loop.
const SAME_PLACE_M: f32 = 5.0;
/// The search from one edge gives up after this many steps.
const MAX_STEPS: usize = 2000;

/// Whether the closed line through `points` is a block with straight sides.
fn is_block(points: &[[f32; 2]]) -> bool {
    let closed: Vec<[f32; 2]> = points.iter().chain(points.first()).copied().collect();
    let line = Line::new(&closed);
    let count = (line.end() / LOOK_M) as usize;
    if count == 0 {
        return false;
    }
    let at = |step: usize| line.at((step % count) as f32 * LOOK_M);
    let heading = |step: usize| sub(at(step + LOOK_STEPS), at(step));
    // From the sharpest bend on, as the loop can begin in the middle of a side.
    let bend = |step: usize| turn(heading(step), heading(step + LOOK_STEPS)).abs();
    let corner = (0..count)
        .max_by(|&a, &b| bend(a).total_cmp(&bend(b)))
        .unwrap_or(0);
    let (mut straight, mut step) = (0, corner);
    while step < corner + count {
        let side = (step..corner + count)
            .take_while(|&on| turn(heading(step), heading(on)).abs() <= SIDE_BENDS_DEG)
            .count();
        if side as f32 >= SIDE_SHARE * count as f32 {
            straight += side;
            step += side;
        } else {
            step += 1;
        }
    }
    straight as f32 >= MAX_STRAIGHT_SHARE * count as f32
}

struct Piece {
    length: f32,
    /// Direction at the start and the end; none for a joint of no length.
    ends: Option<(f32, f32)>,
    /// The turning along the shape.
    turning: f32,
}

fn wrap(angle: f32) -> f32 {
    let a = angle.rem_euclid(TAU);
    if a > TAU / 2.0 { a - TAU } else { a }
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn piece(shape: &[[f32; 2]], length: f32) -> Piece {
    let headings: Vec<f32> = shape
        .windows(2)
        .filter(|w| distance(w[0], w[1]) >= 0.1)
        .map(|w| (w[1][1] - w[0][1]).atan2(w[1][0] - w[0][0]))
        .collect();
    let ends = headings
        .first()
        .zip(headings.last())
        .filter(|_| length >= 0.5)
        .map(|(&a, &b)| (a, b));
    let turning = if ends.is_some() {
        headings.windows(2).map(|w| wrap(w[1] - w[0])).sum()
    } else {
        0.0
    };
    Piece {
        length,
        ends,
        turning,
    }
}

/// Where a shape starts and ends and how long it is; the other way along the
/// same road has the same, the ends swapped.
fn ends_of(shape: &[[f32; 2]], length: f32) -> Option<([u32; 2], [u32; 2], u32)> {
    let bits = |p: &[f32; 2]| p.map(f32::to_bits);
    Some((
        bits(shape.first()?),
        bits(shape.last()?),
        length.round() as u32,
    ))
}

struct Search<'a> {
    builder: &'a GraphBuilder,
    pieces: Vec<Piece>,
    /// The edges leaving and arriving at each vertex that a loop may use.
    out: Vec<Vec<usize>>,
    arriving: Vec<u32>,
    leaving: Vec<u32>,
}

impl Search<'_> {
    /// A loop through `first` turning `way` (+1 right, -1 left) all the way.
    fn from(&self, first: usize, way: f32) -> Option<Vec<usize>> {
        let start = self.builder.edges[first].0.from;
        let mut path = vec![first];
        let mut seen = HashSet::from([self.builder.edges[first].0.to]);
        let mut steps = MAX_STEPS;
        let piece = &self.pieces[first];
        let heading = piece.ends?.1;
        self.walk(
            start,
            way,
            &mut path,
            &mut seen,
            (piece.length, piece.turning * way, heading),
            &mut steps,
        )
    }

    /// `state` is the length so far, the turning the way round, and the heading.
    fn walk(
        &self,
        start: u32,
        way: f32,
        path: &mut Vec<usize>,
        seen: &mut HashSet<u32>,
        state: (f32, f32, f32),
        steps: &mut usize,
    ) -> Option<Vec<usize>> {
        let (length, turned, heading) = state;
        let at = self.builder.edges[*path.last()?].0.to;
        if at == start {
            return self.judge(path, way).then(|| path.clone());
        }
        let home = self.builder.vertex_position(start);
        for &e in &self.out[at as usize] {
            *steps = steps.checked_sub(1)?;
            let edge = self.builder.edges[e].0;
            let piece = &self.pieces[e];
            let length = length + piece.length;
            if seen.contains(&edge.to)
                || length + distance(self.builder.vertex_position(edge.to), home) > MAX_AROUND_M
            {
                continue;
            }
            let (step, heading) = match piece.ends {
                Some((into, out)) => (wrap(into - heading) * way + piece.turning * way, out),
                None => (0.0, heading),
            };
            let turned = turned + step;
            if step < -BACK_RAD || turned < -BACK_RAD || turned > TAU + BACK_RAD {
                continue;
            }
            path.push(e);
            seen.insert(edge.to);
            let found = self.walk(start, way, path, seen, (length, turned, heading), steps);
            if found.is_some() {
                return found;
            }
            seen.remove(&edge.to);
            path.pop();
        }
        None
    }

    /// Whether the closed `path` is shaped like a roundabout.
    fn judge(&self, path: &[usize], way: f32) -> bool {
        let points: Vec<[f32; 2]> = path
            .iter()
            .flat_map(|&e| self.builder.edges[e].1.iter().copied())
            .collect();
        let Some(&origin) = points.first() else {
            return false;
        };
        let (mut around, mut twice_area, mut sum) = (0.0_f32, 0.0_f32, [0.0_f32; 2]);
        for (i, &p) in points.iter().enumerate() {
            let q = points[(i + 1) % points.len()];
            let step = distance(p, q);
            around += step;
            let (a, b) = (
                [p[0] - origin[0], p[1] - origin[1]],
                [q[0] - origin[0], q[1] - origin[1]],
            );
            twice_area += a[0] * b[1] - a[1] * b[0];
            sum[0] += (a[0] + b[0]) / 2.0 * step;
            sum[1] += (a[1] + b[1]) / 2.0 * step;
        }
        if !(MIN_AROUND_M..=MAX_AROUND_M).contains(&around) {
            return false;
        }
        // In these coordinates a loop that turns right has a positive area.
        let area = twice_area * way / 2.0;
        if 2.0 * TAU * area / (around * around) < MIN_ROUNDNESS {
            return false;
        }
        let middle = [origin[0] + sum[0] / around, origin[1] + sum[1] / around];
        let radii = points.iter().map(|&p| distance(p, middle));
        let (near, far) = radii.fold((f32::MAX, 0.0_f32), |(n, f), r| (n.min(r), f.max(r)));
        if near < far * MIN_EVENNESS || is_block(&points) {
            return false;
        }
        let mut arms: Vec<[f32; 2]> = Vec::new();
        for &e in path {
            let v = self.builder.edges[e].0.to as usize;
            let branches = self.leaving[v] > 1 || self.arriving[v] > 1;
            let at = self.builder.vertex_position(v as u32);
            if branches && arms.iter().all(|&a| distance(a, at) > SAME_PLACE_M) {
                arms.push(at);
            }
        }
        arms.len() >= MIN_ARMS
    }
}

impl GraphBuilder {
    /// Finds the roundabouts made of several items and marks their pieces
    /// [`EdgeKind::Ring`]. Returns how many there are.
    pub fn mark_rings(&mut self) -> usize {
        let driven: HashSet<_> = self
            .edges
            .iter()
            .filter_map(|(edge, shape)| ends_of(shape, edge.length_m))
            .collect();
        let n = self.vertex_count();
        let mut out = vec![Vec::new(); n];
        let (mut arriving, mut leaving) = (vec![0_u32; n], vec![0_u32; n]);
        let mut pieces = Vec::with_capacity(self.edges.len());
        for (e, (edge, shape)) in self.edges.iter().enumerate() {
            // A road driven both ways is no part of a roundabout.
            let two_way = edge.length_m >= 1.0
                && ends_of(shape, edge.length_m)
                    .is_some_and(|(a, b, length)| driven.contains(&(b, a, length)));
            if !two_way && matches!(edge.kind, EdgeKind::Road | EdgeKind::Junction) {
                out[edge.from as usize].push(e);
            }
            leaving[edge.from as usize] += 1;
            arriving[edge.to as usize] += 1;
            pieces.push(piece(shape, edge.length_m));
        }
        let search = Search {
            builder: self,
            pieces,
            out,
            arriving,
            leaving,
        };

        let mut count = 0;
        let mut taken: HashSet<usize> = HashSet::new();
        let usable = search.out.iter().flatten().copied();
        let mut starts: Vec<usize> = usable
            // Every composite roundabout has a junction in it.
            .filter(|&e| self.edges[e].0.kind == EdgeKind::Junction)
            .collect();
        starts.sort_unstable();
        for first in starts {
            if taken.contains(&first) {
                continue;
            }
            if let Some(ring) = [-1.0, 1.0].iter().find_map(|&way| search.from(first, way)) {
                taken.extend(ring);
                count += 1;
            }
        }
        for e in taken {
            self.edges[e].0.kind = EdgeKind::Ring;
        }
        count
    }
}
