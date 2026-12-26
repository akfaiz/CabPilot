//! Where a route takes one side of a split that could be mistaken: a motorway
//! exit taken, or a road parting in two. A turn at a junction is not one of
//! these, and neither is a way off that is merely passed, a lane that comes
//! back to the route, a dead end, or the way into a roundabout.

use std::collections::HashSet;

use crate::graph::EdgeKind;
use crate::router::{Fork, Router, Side};

/// How far ahead the branches of a split are compared.
const AHEAD_M: f32 = 120.0;
/// Branches closer than this [`AHEAD_M`] on are lanes of one road.
const APART_M: f32 = 12.0;
/// The direction of travel is taken over this much road before the split.
const BEHIND_M: f32 = 40.0;
/// A branch at a greater angle than this is a turning, not a split.
const SPLIT_MAX_DEG: f32 = 35.0;
/// The route itself may bend more: a ramp that keeps curving is no turn at
/// its junction, and would otherwise be said by nobody.
const ROUTE_MAX_DEG: f32 = 50.0;
/// The route is "the straight way on" when the other branch bends this much more
/// than it does, and then there is nothing to say.
const STRAIGHTER_DEG: f32 = 3.0;
/// A route bending this much is not straight on where the road parts both ways.
const STRAIGHT_ON_DEG: f32 = 8.0;
/// Splits closer than this to the last one named are part of it.
const AGAIN_M: f32 = 100.0;

type Point = [f32; 2];

pub(crate) fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

pub(crate) fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

pub(crate) fn length(a: Point) -> f32 {
    a[0].hypot(a[1])
}

/// The angle between two directions, 0 to 180 degrees.
fn angle(a: Point, b: Point) -> f32 {
    let cross = a[0] * b[1] - a[1] * b[0];
    let dot = a[0] * b[0] + a[1] * b[1];
    cross.abs().atan2(dot).to_degrees()
}

/// A line with the meters along it at each point.
pub(crate) struct Line<'a> {
    points: &'a [Point],
    pub(crate) along: Vec<f32>,
}

impl<'a> Line<'a> {
    pub(crate) fn new(points: &'a [Point]) -> Self {
        let mut along = Vec::with_capacity(points.len());
        let mut at = 0.0;
        for (i, p) in points.iter().enumerate() {
            if i > 0 {
                at += length(sub(*p, points[i - 1]));
            }
            along.push(at);
        }
        Self { points, along }
    }

    pub(crate) fn end(&self) -> f32 {
        self.along.last().copied().unwrap_or(0.0)
    }

    /// The point `s` meters along, held to the line's ends.
    pub(crate) fn at(&self, s: f32) -> Point {
        let next = self.along.partition_point(|&a| a < s);
        if next == 0 {
            return self.points[0];
        }
        if next >= self.points.len() {
            return self.points[self.points.len() - 1];
        }
        let (a, b) = (self.points[next - 1], self.points[next]);
        let span = self.along[next] - self.along[next - 1];
        let t = if span > 0.0 {
            (s - self.along[next - 1]) / span
        } else {
            0.0
        };
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
    }

    /// How far `p` is from the line between `from` and `to` meters along it.
    fn distance(&self, p: Point, from: f32, to: f32) -> f32 {
        let mut best = f32::INFINITY;
        for (i, pair) in self.points.windows(2).enumerate() {
            if self.along[i + 1] < from || self.along[i] > to {
                continue;
            }
            let (ab, ap) = (sub(pair[1], pair[0]), sub(p, pair[0]));
            let len2 = ab[0] * ab[0] + ab[1] * ab[1];
            let t = if len2 > 0.0 {
                ((ap[0] * ab[0] + ap[1] * ab[1]) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            best = best.min(length(sub(ap, [ab[0] * t, ab[1] * t])));
        }
        best
    }
}

fn round(kind: EdgeKind) -> bool {
    matches!(kind, EdgeKind::Roundabout | EdgeKind::Ring)
}

impl Router {
    /// The road that starts with `edge`, going the straightest way on, for `far`
    /// meters or more. `None` when it reaches a vertex of the
    /// route (`ahead_of_route`) or a roundabout: neither is a split.
    pub(crate) fn branch(
        &self,
        edge: u32,
        ahead: Point,
        ahead_of_route: &HashSet<u32>,
        far: f32,
    ) -> Option<Vec<Point>> {
        let g = self.graph();
        let mut points = vec![g.vertex(g.edge(edge).from)];
        let (mut edge, mut heading, mut gone) = (edge, ahead, 0.0_f32);
        // Bounded by count as well: joints of no length do not add distance.
        for _ in 0..64 {
            let e = g.edge(edge);
            if round(e.kind) || ahead_of_route.contains(&e.to) {
                return None;
            }
            for &p in g.shape(edge).iter().skip(1) {
                let last = points[points.len() - 1];
                let step = sub(p, last);
                if length(step) > 0.5 {
                    heading = step;
                    gone += length(step);
                    points.push(p);
                }
            }
            if gone >= far {
                break;
            }
            let onward = g
                .edges_from(g.edge(edge).to)
                .map(|o| {
                    let shape = g.shape(o);
                    let toward = sub(shape[shape.len() - 1], shape[0]);
                    let bend = if length(toward) > 0.5 {
                        angle(heading, toward)
                    } else {
                        0.0
                    };
                    (o, bend)
                })
                .filter(|&(_, bend)| bend < 90.0)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((next, _)) = onward else {
                break;
            };
            edge = next;
        }
        Some(points)
    }

    /// The splits of a route made of `edges`, whose line is `points` and whose
    /// edge `k` ends at point `ends[k]`.
    pub(crate) fn forks(&self, edges: &[u32], points: &[Point], ends: &[usize]) -> Vec<Fork> {
        let g = self.graph();
        let route = Line::new(points);
        let mut forks: Vec<(f32, Fork)> = Vec::new();
        for k in 0..edges.len().saturating_sub(1) {
            let vertex = g.edge(edges[k]).to;
            let others: Vec<u32> = g
                .edges_from(vertex)
                .filter(|&o| o != edges[k + 1] && self.leads_somewhere(o))
                .collect();
            if others.is_empty() {
                continue;
            }
            let at = route.along[ends[k]];
            if at < BEHIND_M
                || at + AHEAD_M > route.end()
                || forks.last().is_some_and(|(last, _)| at - last < AGAIN_M)
            {
                continue;
            }
            let here = g.vertex(vertex);
            let ahead = sub(here, route.at(at - BEHIND_M));
            let on = route.at(at + AHEAD_M);
            let bend = angle(ahead, sub(on, here));
            if length(ahead) < 1.0 || bend > ROUTE_MAX_DEG {
                continue;
            }
            // The route's own way on, for as far as a branch is followed.
            let (mut onward, mut roundabout) = (HashSet::new(), false);
            for (j, &edge) in edges.iter().enumerate().skip(k + 1) {
                let from = route.along[ends[j - 1]];
                if from > at + 3.0 * AHEAD_M {
                    break;
                }
                onward.insert(g.edge(edge).to);
                roundabout |= from < at + AHEAD_M && round(g.edge(edge).kind);
            }
            if roundabout {
                continue;
            }
            // To the right of the direction of travel, x east and z south.
            let right = [-ahead[1], ahead[0]];
            let (mut to_right, mut to_left) = (false, false);
            for other in others {
                let Some(branch) = self.branch(other, ahead, &onward, 2.0 * AHEAD_M) else {
                    continue;
                };
                let branch = Line::new(&branch);
                if branch.end() < AHEAD_M {
                    continue;
                }
                let there = branch.at(AHEAD_M);
                let other_bend = angle(ahead, sub(there, here));
                // A road that parts in two, each to its own side: the route
                // has to be named even when it bends a little less.
                let parts = bend >= STRAIGHT_ON_DEG
                    && dot(right, sub(on, here)) * dot(right, sub(there, here)) < 0.0;
                if other_bend > SPLIT_MAX_DEG
                    || (!parts && bend + STRAIGHTER_DEG < other_bend)
                    // Sideways: a branch that is merely longer is not apart.
                    || route.distance(there, at, at + 2.0 * AHEAD_M) < APART_M
                {
                    continue;
                }
                let side = sub(on, there);
                if dot(right, side) > 0.0 {
                    to_right = true;
                } else {
                    to_left = true;
                }
            }
            // Ways off on both sides leave the middle, which needs no side.
            let side = match (to_right, to_left) {
                (true, false) => Side::Right,
                (false, true) => Side::Left,
                _ => continue,
            };
            forks.push((at, Fork { at_m: at, side }));
        }
        forks.into_iter().map(|(_, fork)| fork).collect()
    }
}
