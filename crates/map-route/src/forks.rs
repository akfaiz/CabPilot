//! Where a route takes one side of a split that could be mistaken: a motorway
//! exit taken, or a road parting in two. A turn at a junction is not one of
//! these, and neither is a way off that is merely passed, a lane that comes
//! back to the route, a dead end, or the way into a roundabout.

use std::collections::HashSet;

use crate::graph::{EdgeKind, RoadClass};
use crate::jogs::Step;
use crate::lanes::Lanes;
use crate::router::{Fork, Router, Side};

/// How far ahead the branches of a split are compared.
const AHEAD_M: f32 = 120.0;
/// Branches closer than this [`AHEAD_M`] on are lanes of one road.
pub(crate) const APART_M: f32 = 12.0;
/// The direction of travel is taken over this much road before the split.
const BEHIND_M: f32 = 40.0;
/// A branch at a greater angle than this is a turning, not a split.
const SPLIT_MAX_DEG: f32 = 35.0;
/// The route itself may bend more: a ramp that keeps curving is no turn at
/// its junction, and would otherwise be said by nobody.
const ROUTE_MAX_DEG: f32 = 50.0;
/// The route is "the straight way on" when the other branch bends this much more
/// than it does, and then there is nothing to say, but for a road that parts evenly.
const STRAIGHTER_DEG: f32 = 3.0;
/// A route bending this much is not straight on where the road parts both ways.
const STRAIGHT_ON_DEG: f32 = 8.0;
/// Splits closer than this to the last one named are part of it.
const AGAIN_M: f32 = 100.0;
/// After an exit only those closer than this are: the way off can part again soon, as
/// before the loop of a cloverleaf. So it is where the route went the straighter way of a
/// road that parts evenly, which must not hide an exit right after it.
const AGAIN_SOON_M: f32 = 40.0;
/// Two even halves of a road that meet again within this are one road, as around an island.
const MEETS_AGAIN_M: f32 = 600.0;
/// This far after an exit the driver still keeps to its side.
const AFTER_EXIT_M: f32 = 250.0;

/// An exit may curve this much, as a loop does: that it leaves the main road says what it is.
const EXIT_MAX_DEG: f32 = 150.0;
/// Where one lane leaves and one stays, the route leaves the main road when it bends
/// this much more than the other branch. Closer than that a road parts in two.
const EXIT_BENDS_MORE_DEG: f32 = 15.0;
/// Where the fewer lanes leave, that is enough, but for a route that is clearly the straighter way.
const EXIT_BENDS_LESS_DEG: f32 = 6.0;
/// An exit begins beside the main road. What is at an angle of [`SPLIT_MAX_DEG`] so soon
/// is a corner, and there a crossing.
const CORNER_WITHIN_M: f32 = 60.0;

pub(crate) type Point = [f32; 2];

/// So much of a way shows how it begins.
const BEGINNING_M: f32 = 10.0;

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
    pub(crate) fn distance(&self, p: Point, from: f32, to: f32) -> f32 {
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

    /// Whether a route that came by `before` and goes on by `taken`, bending `bend`
    /// degrees, leaves a large road that goes on as `main` (an edge, and how much it
    /// bends): the lanes tell, and where they do not, which of the two is the way
    /// straight on. The class of the ramp says nothing, as most have that of the road.
    fn leaves_main_road(
        &self,
        before: &[u32],
        taken: u32,
        bend: f32,
        (main, main_bend): (u32, f32),
    ) -> bool {
        let g = self.graph();
        if g.edge(taken).kind == EdgeKind::Line || g.edge(main).kind == EdgeKind::Line {
            return false;
        }
        let class = (before.iter().rev().take(64))
            .map(|&e| g.edge(e))
            .find(|e| e.kind == EdgeKind::Road && e.length_m > 1.0)
            .map(|e| e.class);
        let (off, on) = (g.lanes(taken), g.lanes(main));
        let is_large = matches!(class, Some(RoadClass::Divided | RoadClass::Highway))
            || off.is_some_and(|off| off.lanes.len() >= 2);
        let more = off.zip(on).map_or(0, |(off, on)| {
            i16::from(on.leaving) - i16::from(off.leaving)
        });
        is_large
            && match more {
                1.. => bend + EXIT_BENDS_LESS_DEG >= main_bend,
                // Of two and two lanes neither is the main road.
                0 => {
                    off.is_none_or(|off| off.leaving == 1)
                        && bend >= main_bend + EXIT_BENDS_MORE_DEG
                }
                _ => false,
            }
    }

    /// Whether the road parts in two where a route takes `taken` and not `other`, each an
    /// edge and how much it bends: as many lanes lead to either, none to both, and as many
    /// come out. A single lane that bends clearly more is an exit beside the route.
    fn parts_evenly(&self, (taken, bend): (u32, f32), (other, other_bend): (u32, f32)) -> bool {
        let g = self.graph();
        let Some((on, off)) = g.lanes(taken).zip(g.lanes(other)) else {
            return false;
        };
        let leading = |to: &Lanes| to.lanes.iter().filter(|lane| lane.leads_to != 0).count();
        let shared =
            (on.lanes.iter().zip(&off.lanes)).any(|(a, b)| a.leads_to != 0 && b.leads_to != 0);
        let each = leading(on);
        on.lanes.len() == off.lanes.len()
            && on.leaving == off.leaving
            && each > 0
            && each == leading(off)
            && !shared
            && (each > 1 || other_bend < bend + EXIT_BENDS_MORE_DEG)
    }

    /// Whether the road that starts with `edge` comes to one of the vertices `onward` of
    /// the route within [`MEETS_AGAIN_M`]. One that comes to a roundabout first does not.
    fn meets_again(&self, edge: u32, ahead: Point, onward: &HashSet<u32>) -> bool {
        let follow = |until: &HashSet<u32>| self.branch(edge, ahead, until, MEETS_AGAIN_M);
        follow(onward).is_none() && follow(&HashSet::new()).is_some()
    }

    /// The first meters of the other ways on where edge `k` of a route ends, which is
    /// reached in direction `ahead`.
    pub(crate) fn other_ways(&self, edges: &[u32], k: usize, ahead: Point) -> Vec<Vec<Point>> {
        let Some(&next) = edges.get(k + 1) else {
            return Vec::new();
        };
        (self.graph().edges_from(self.graph().edge(edges[k]).to))
            .filter(|&other| other != next && self.leads_somewhere(other))
            .filter_map(|other| self.branch(other, ahead, &HashSet::new(), BEGINNING_M))
            .collect()
    }

    /// The splits of a route made of `edges`, whose line is `points` and whose
    /// edge `k` ends at point `ends[k]`. `steps` are the sideways steps taken out of it.
    pub(crate) fn forks(
        &self,
        edges: &[u32],
        points: &[Point],
        ends: &[usize],
        steps: &[Step],
    ) -> Vec<Fork> {
        let g = self.graph();
        let route = Line::new(points);
        // Each with where the next one may be.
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
                || forks.last().is_some_and(|&(clear, _)| at < clear)
            {
                continue;
            }
            // In a step and right after it the line is at an angle to the road.
            let step = steps
                .iter()
                .find(|step| route.along[step.from] < at && at < route.along[step.to] + BEHIND_M);
            let mut here = route.at(at);
            let mut ahead = sub(here, route.at(at - BEHIND_M));
            if let Some(step) = step {
                ahead = step.way();
                if at < route.along[step.to] {
                    here = step.on_road(here);
                }
            }
            let mut on = route.at(at + AHEAD_M);
            // One farther on is not where the ways part.
            for step in steps {
                let (from, to) = (route.along[step.from], route.along[step.to]);
                if from >= at && from < at + AHEAD_M {
                    let share = (at + AHEAD_M - from) / (to - from).max(0.1);
                    on = step.undone(on, share.min(1.0));
                }
            }
            let bend = angle(ahead, sub(on, here));
            if length(ahead) < 1.0 || bend > EXIT_MAX_DEG {
                continue;
            }
            // The route's own way on, for as far as a branch is followed.
            let (mut onward, mut roundabout) = (HashSet::new(), false);
            // And for as far as two halves of a road can take to meet again.
            let mut far_onward = HashSet::new();
            for (j, &edge) in edges.iter().enumerate().skip(k + 1) {
                let from = route.along[ends[j - 1]];
                if from > at + MEETS_AGAIN_M {
                    break;
                }
                far_onward.insert(g.edge(edge).to);
                if from > at + 3.0 * AHEAD_M {
                    continue;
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
            // The exit just taken: the side the driver keeps to unless told otherwise.
            let exited = (forks.last())
                .filter(|(_, fork)| fork.exit && at - fork.at_m <= AFTER_EXIT_M)
                .map(|(_, fork)| fork.side);
            let (mut only_after_exit, mut only_evenly) = (true, true);
            // The straightest of the other branches, and how much it bends.
            let mut main: Option<(u32, f32)> = None;
            for &other in &others {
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
                let on_right = dot(right, sub(on, there)) > 0.0;
                // The way straight on, where the other one leaves to the side of the exit.
                // Where the road parts evenly there is none: either way can bend further on.
                let bends_less = !parts && bend + STRAIGHTER_DEG < other_bend;
                let is_straighter = bends_less
                    && !(self.parts_evenly((edges[k + 1], bend), (other, other_bend))
                        && !self.meets_again(other, ahead, &far_onward));
                let leaves_that_side = match exited {
                    Some(Side::Right) => !on_right,
                    Some(Side::Left) => on_right,
                    _ => false,
                };
                if other_bend > SPLIT_MAX_DEG
                    || (is_straighter && !leaves_that_side)
                    // Sideways: a branch that is merely longer is not apart.
                    || route.distance(there, at, at + 2.0 * AHEAD_M) < APART_M
                {
                    continue;
                }
                if main.is_none_or(|(_, least)| other_bend < least) {
                    main = Some((other, other_bend));
                }
                only_after_exit &= is_straighter;
                only_evenly &= bends_less && !is_straighter;
                if on_right {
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
            let corner = |p: Point| angle(ahead, sub(p, here)) > SPLIT_MAX_DEG;
            let exit = !only_after_exit
                && main.is_some_and(|main| {
                    self.leaves_main_road(&edges[..=k], edges[k + 1], bend, main)
                })
                && !corner(route.at(at + CORNER_WITHIN_M))
                && !others.iter().any(|&other| {
                    self.branch(other, ahead, &HashSet::new(), CORNER_WITHIN_M)
                        .is_some_and(|way| corner(Line::new(&way).at(CORNER_WITHIN_M)))
                });
            if bend > ROUTE_MAX_DEG && !exit {
                continue;
            }
            let again = if exit || only_evenly {
                AGAIN_SOON_M
            } else {
                AGAIN_M
            };
            let at_m = at;
            forks.push((at + again, Fork { at_m, side, exit }));
        }
        forks.into_iter().map(|(_, fork)| fork).collect()
    }
}
