//! Where a route goes straight on over a crossing: nothing turns there, and a
//! driver at the lights still wants to hear which way. A side road passed on
//! an open road is not one of these, and neither is a bend in the road that the
//! game builds as a junction.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

use crate::forks::{Line, dot, length, sub};
use crate::graph::{Edge, EdgeKind, HIDDEN_PENALTY, RouteGraph, SERVICE_PENALTY};
use crate::router::{CORNER_DEG, CROSSING_GAP_M, CROSSING_REACH_M, Fork, Router, Side};

/// The road is looked at over this much before a crossing and after it.
const APPROACH_M: f32 = 30.0;
/// A road shorter than this says nothing of its direction.
const MIN_APPROACH_M: f32 = 5.0;
/// A junction's own direction is taken over this much of its ends.
const TANGENT_M: f32 = 3.0;
/// A route that bends this much over a crossing turns there.
const TURN_DEG: f32 = 30.0;
/// From here on the app may find [`TURN_DEG`] on its line, which is thinned.
const NEARLY_TURN_DEG: f32 = 25.0;
/// A route that turns less than this from where a crossing begins to where it
/// ends goes straight through it.
const THROUGH_DEG: f32 = 15.0;
/// Where the route bends, a way off is a side road only when it leaves the
/// direction of travel by this much more than the route does. Otherwise the road
/// parts, and neither way is the way on.
const ASIDE_DEG: f32 = 30.0;
/// A way off at this angle or more leads to the side.
const SIDE_DEG: f32 = 45.0;
/// A crossing this close to the last one named is part of it.
const AGAIN_M: f32 = 100.0;
/// A light this far before the crossing is the crossing's.
const LIGHT_BEFORE_M: f32 = 30.0;
/// A way off that ends sooner is a drive or a yard, not a road.
const ROAD_M: f32 = 300.0;
/// A way through a junction that turns this much leads back.
const BACK_DEG: f32 = 150.0;

/// The turn from direction `a` to `b` in degrees, positive to the right (x east, z south).
fn turn(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] * b[1] - a[1] * b[0]).atan2(dot(a, b)).to_degrees()
}

/// The direction in which a junction from `from` to `to` meters along the route is entered.
fn entry(route: &Line, from: f32, to: f32) -> [f32; 2] {
    sub(route.at(to.min(from + TANGENT_M)), route.at(from))
}

/// The direction in which it is left.
fn exit(route: &Line, from: f32, to: f32) -> [f32; 2] {
    sub(route.at(to), route.at(from.max(to - TANGENT_M)))
}

/// The direction of the road before it.
fn approach(route: &Line, from: f32, to: f32) -> [f32; 2] {
    if from < MIN_APPROACH_M {
        entry(route, from, to)
    } else {
        sub(route.at(from), route.at(from - APPROACH_M))
    }
}

/// How much the road turns from [`APPROACH_M`] before `from` to as far after `to`,
/// meters along the route, in degrees, positive to the right. At an end of the
/// route there is no road to look at, only the junction's own.
pub(crate) fn bend_over(route: &Line, from: f32, to: f32) -> f32 {
    let after = if route.end() - to < MIN_APPROACH_M {
        exit(route, from, to)
    } else {
        sub(route.at(to + APPROACH_M), route.at(to))
    };
    turn(approach(route, from, to), after)
}

/// Whether a crossing that would be a turn by its angle is only a bend of the
/// road: `others` are nothing but dead ends, or the road bends before it and after
/// it and the route goes straight through the crossing itself, past side roads. A
/// corner is told of all the same.
pub(crate) fn only_passes(route: &Line, from: f32, to: f32, others: Others) -> bool {
    let bend = bend_over(route, from, to).abs();
    let within = turn(entry(route, from, to), exit(route, from, to));
    (NEARLY_TURN_DEG..CORNER_DEG).contains(&bend)
        && (others.dead_ends || (within.abs() < THROUGH_DEG && others.aside >= bend + ASIDE_DEG))
}

/// The direction at the start and at the end of a shape; `None` for a joint of no length.
fn ends(shape: &[[f32; 2]]) -> Option<([f32; 2], [f32; 2])> {
    let mut steps = shape
        .windows(2)
        .map(|w| sub(w[1], w[0]))
        .filter(|&step| length(step) >= 0.1);
    let first = steps.next()?;
    Some((first, steps.next_back().unwrap_or(first)))
}

/// How much edge `e` turns from its start to its end, in degrees either way.
fn turning(graph: &RouteGraph, e: u32) -> f32 {
    ends(graph.shape(e)).map_or(0.0, |(a, b)| turn(a, b).abs())
}

fn turns_back(graph: &RouteGraph, e: u32) -> bool {
    graph.edge(e).kind == EdgeKind::UTurn || turning(graph, e) >= BACK_DEG
}

/// The other ways that leave where a junction of a route begins, but for those that turn back.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Others {
    /// How far to the side of the road before it the nearest of those that
    /// [lead somewhere](Router::leads_somewhere) goes, in degrees: infinite when
    /// there is none, and 0 when one could be taken for the route's own.
    aside: f32,
    /// Whether there are only dead ends, or it is a junction in name only.
    dead_ends: bool,
}

impl Others {
    /// Before any junction is looked at.
    pub(crate) const NONE: Self = Self {
        aside: f32::INFINITY,
        dead_ends: true,
    };

    /// Those of two junctions of one crossing.
    #[must_use]
    pub(crate) fn and(self, other: Self) -> Self {
        Self {
            aside: self.aside.min(other.aside),
            dead_ends: self.dead_ends && other.dead_ends,
        }
    }
}

/// For every edge whether it is a junction in name only: no other way leaves
/// where it begins or arrives where it ends, but to turn back. The game builds
/// bends and widenings of the road like that. One that turns [`CORNER_DEG`] or
/// more by itself stays a junction: the driver has to be told.
pub(crate) fn plain_junctions(graph: &RouteGraph) -> Vec<bool> {
    let edges = 0..graph.edge_count() as u32;
    let mut leaving = vec![0_u32; graph.vertex_count()];
    let mut arriving = vec![0_u32; graph.vertex_count()];
    let back: Vec<bool> = edges.clone().map(|e| turns_back(graph, e)).collect();
    for e in edges.clone().filter(|&e| !back[e as usize]) {
        leaving[graph.edge(e).from as usize] += 1;
        arriving[graph.edge(e).to as usize] += 1;
    }
    edges
        .map(|e| {
            let edge = graph.edge(e);
            edge.kind == EdgeKind::Junction
                && turning(graph, e) < CORNER_DEG
                && leaving[edge.from as usize] == 1
                && arriving[edge.to as usize] == 1
        })
        .collect()
}

/// Junctions close together on the way.
struct Cluster {
    from: f32,
    to: f32,
    /// The ways off, each with its angle from the direction of travel.
    ways: Vec<(u32, f32)>,
    others: Others,
}

impl Router {
    /// The other ways where junction `e` begins, which goes from `from` to `to` meters along the route.
    pub(crate) fn others(&self, e: u32, route: &Line, (from, to): (f32, f32)) -> Others {
        let g = self.graph();
        let edge = g.edge(e);
        let before = approach(route, from, to);
        let ahead = ends(g.shape(e)).map(|(start, _)| start);
        let (mut any, mut aside) = (false, f32::INFINITY);
        for o in g.edges_from(edge.from) {
            if o == e || g.edge(o).to == edge.to || turns_back(g, o) {
                continue;
            }
            any = true;
            if !self.leads_somewhere(o) {
                continue;
            }
            let to_side = match (ahead, ends(g.shape(o))) {
                (Some(ahead), Some((_, end)))
                    if g.edge(o).kind == EdgeKind::Junction
                        && turn(ahead, end).abs() >= SIDE_DEG =>
                {
                    turn(before, end).abs()
                }
                _ => 0.0,
            };
            aside = aside.min(to_side);
        }
        let dead_ends = any && aside.is_infinite() && turning(g, e) < CORNER_DEG;
        Others {
            aside,
            dead_ends: dead_ends || self.is_plain(e),
        }
    }

    /// Whether `edge` is a way to go for a driver who sees the game's map: without
    /// turning round it gets [`ROAD_M`] on over roads shown there, or to a depot, a
    /// station, a parking or a ferry. No more than [`ROAD_M`] of hidden road may
    /// lie on the way. Any other is a dead end.
    pub(crate) fn leads_somewhere(&self, edge: u32) -> bool {
        let g = self.graph();
        // Whole centimeters, as a heap needs an order: those gone, and those of them on hidden roads.
        let far = (ROAD_M * 100.0) as u32;
        let mut seen = HashSet::new();
        let mut open = BinaryHeap::new();
        let step = |e: &Edge, gone: u32, hidden: u32| {
            let length = (e.length_m.min(ROAD_M) * 100.0) as u32;
            let on_hidden = if e.penalty == HIDDEN_PENALTY {
                length
            } else {
                0
            };
            (Reverse(gone + length), hidden + on_hidden, e.to)
        };
        let is_place = |e: &Edge| e.kind == EdgeKind::Line || e.penalty == SERVICE_PENALTY;
        if is_place(g.edge(edge)) {
            return true;
        }
        open.push(step(g.edge(edge), 0, 0));
        while let Some((Reverse(gone), hidden, vertex)) = open.pop() {
            if hidden >= far || !seen.insert(vertex) {
                continue;
            }
            if gone - hidden >= far || self.is_gate(vertex) {
                return true;
            }
            for next in g.edges_from(vertex).map(|e| g.edge(e)) {
                if is_place(next) {
                    return true;
                }
                if next.kind != EdgeKind::UTurn {
                    open.push(step(next, gone, hidden));
                }
            }
        }
        false
    }

    /// Whether a truck that takes `edge` gets [`ROAD_M`] on without turning round.
    fn leads_on(&self, edge: u32) -> bool {
        let g = self.graph();
        let mut seen = HashSet::new();
        // Whole centimeters, as a heap needs an order.
        let mut open = BinaryHeap::from([(Reverse(0_u32), g.edge(edge).to)]);
        while let Some((Reverse(gone), vertex)) = open.pop() {
            if gone as f32 >= ROAD_M * 100.0 {
                return true;
            }
            if !seen.insert(vertex) {
                continue;
            }
            for e in g.edges_from(vertex) {
                let next = g.edge(e);
                if next.kind != EdgeKind::UTurn {
                    let step = (next.length_m.min(ROAD_M) * 100.0) as u32;
                    open.push((Reverse(gone + step), next.to));
                }
            }
        }
        false
    }

    /// The crossings a route goes straight over: those with a traffic light and
    /// a way off, and without one those where a road leads off to both sides.
    /// The arguments are those of [`Router::forks`], and the lights of the route.
    pub(crate) fn straights(
        &self,
        edges: &[u32],
        points: &[[f32; 2]],
        ends_at: &[usize],
        lights_m: &[f32],
    ) -> Vec<Fork> {
        let g = self.graph();
        let route = Line::new(points);
        let mut clusters: Vec<Cluster> = Vec::new();
        for k in 1..edges.len().saturating_sub(1) {
            let edge = g.edge(edges[k]);
            if edge.kind != EdgeKind::Junction {
                continue;
            }
            let (from, to) = (route.along[ends_at[k - 1]], route.along[ends_at[k]]);
            let joins = clusters.last().is_some_and(|last| {
                from - last.to <= CROSSING_GAP_M && to - last.from <= CROSSING_REACH_M
            });
            if !joins {
                clusters.push(Cluster {
                    from,
                    to,
                    ways: Vec::new(),
                    others: Others::NONE,
                });
            }
            let Some(cluster) = clusters.last_mut() else {
                continue;
            };
            cluster.to = to;
            cluster.others = (cluster.others).and(self.others(edges[k], &route, (from, to)));
            let ahead = sub(route.at(from), route.at(from - APPROACH_M));
            let others = g.edges_from(edge.from).filter(|&o| {
                // A lane beside the route's own leads to where the route goes.
                o != edges[k] && g.edge(o).to != edge.to && !turns_back(g, o)
            });
            cluster.ways.extend(others.filter_map(|o| {
                let (_, end) = ends(g.shape(o))?;
                Some((o, turn(ahead, end)))
            }));
        }

        let mut straights: Vec<Fork> = Vec::new();
        for Cluster {
            from,
            to,
            ways,
            others,
        } in clusters
        {
            let turns = bend_over(&route, from, to).abs() >= TURN_DEG
                && !only_passes(&route, from, to, others);
            if turns || straights.last().is_some_and(|s| from - s.at_m < AGAIN_M) {
                continue;
            }
            let light = lights_m
                .iter()
                .find(|m| (from - LIGHT_BEFORE_M..=to).contains(m));
            let off = |right: bool, road: bool| {
                ways.iter().any(|&(way, angle)| {
                    angle.abs() >= SIDE_DEG
                        && (angle > 0.0) == right
                        && (!road || self.leads_on(way))
                })
            };
            let named = if light.is_some() {
                off(false, false) || off(true, false)
            } else {
                off(false, true) && off(true, true)
            };
            if named {
                straights.push(Fork {
                    // A junction can begin well before the line to stop at.
                    at_m: light.map_or(from, |m| m.max(from)),
                    side: Side::Straight,
                });
            }
        }
        straights
    }
}
