//! Which lanes to enter a roundabout of several pieces by, found by following
//! each lane over the junctions of the ring to the ways off it.

use std::collections::BTreeMap;

use crate::forks::{dot, length, sub};
use crate::graph::EdgeKind;
use crate::lanes::{LaneArrow, Way};
use crate::router::Router;

/// A lane that comes to a way off only by going round again takes at least
/// twice as long as the others; side by side they differ by a fifth at most.
pub const AGAIN: f32 = 1.75;
/// A shorter edge is a joint between two pieces.
const JOINT_M: f32 = 1.0;
/// The direction of the roads on and off is taken over this much of them: the
/// ways between them and the ring are bent.
const ROAD_M: f32 = 20.0;
/// The search from one lane gives up after this many steps.
const MAX_STEPS: usize = 5000;

type Point = [f32; 2];

/// A lane at a vertex: which one it is, counted from the left, and of how many.
type Place = (u32, u8, u8);

/// Where one lane leads.
#[derive(Default)]
struct Traced {
    /// The meters to each edge off the ring.
    exits: BTreeMap<u32, f32>,
    /// The meters to the nearest place where it is not known how the lanes go on.
    lost_m: Option<f32>,
}

impl Traced {
    fn exit(&mut self, edge: u32, at: f32) {
        let nearest = self.exits.entry(edge).or_insert(at);
        *nearest = nearest.min(at);
    }

    fn lost(&mut self, at: f32) {
        self.lost_m = Some(self.lost_m.map_or(at, |m| m.min(at)));
    }
}

/// The turn from direction `a` to `b` in degrees, positive to the right.
fn turn(a: Point, b: Point) -> f64 {
    let cross = a[0] * b[1] - a[1] * b[0];
    f64::from(cross.atan2(dot(a, b)).to_degrees())
}

/// The direction a line sets out in, or with `at_end` the one it ends in.
fn heading(shape: &[Point], at_end: bool) -> Option<Point> {
    let mut steps = shape.windows(2).map(|w| sub(w[1], w[0]));
    let long = |d: &Point| length(*d) >= 0.1;
    if at_end {
        steps.rfind(long)
    } else {
        steps.find(long)
    }
}

impl Router {
    /// Whether edge `e` is a piece of a ring.
    pub(crate) fn is_ring(&self, e: u32) -> bool {
        self.graph().edge(e).kind == EdgeKind::Ring
    }

    pub(crate) fn is_joint(&self, e: u32) -> bool {
        let edge = self.graph().edge(e);
        edge.kind == EdgeKind::Road && edge.length_m < JOINT_M
    }

    /// The lanes of `entry`, the way onto a ring, for the way off it by `exit`,
    /// with the directions each leads in for traffic that comes along `line`. `None` when there is one lane only,
    /// or it is not known where they lead.
    pub(crate) fn round_lanes(
        &self,
        line: &[Point],
        entry: u32,
        exit: u32,
    ) -> Option<Vec<LaneArrow>> {
        let g = self.graph();
        let count = g.lanes(entry)?.lanes.len();
        if count < 2 {
            return None;
        }
        let from = g.edge(entry).from;
        let traced: Vec<Traced> = (0..count as u8)
            .map(|lane| self.trace((from, lane, count as u8)))
            .collect::<Option<_>>()?;
        // By how far the nearest lane has to go to each way off, no lane goes round again.
        let mut reach: BTreeMap<u32, f32> = BTreeMap::new();
        for (&e, &m) in traced.iter().flat_map(|t| &t.exits) {
            let farthest = reach.entry(e).or_insert(f32::INFINITY);
            *farthest = farthest.min(m * AGAIN);
        }
        let farthest = *reach.get(&exit)?;
        if traced
            .iter()
            .any(|t| t.lost_m.is_some_and(|m| m < farthest))
        {
            return None;
        }

        // The way back is on no arrow but its own.
        let come = line
            .iter()
            .rev()
            .find(|&&p| length(sub(g.vertex(from), p)) >= ROAD_M);
        let ahead = come.map_or_else(
            || heading(g.shape(entry), false),
            |&p| Some(sub(g.vertex(from), p)),
        )?;
        let exits: Vec<(u32, (f64, f64))> = (reach.keys())
            .filter_map(|&e| {
                let turns = turn(ahead, self.road_after(e)?);
                let toward = sub(g.vertex(g.edge(e).to), g.vertex(from));
                Some((e, (turns, (turns + turn(ahead, toward)) / 2.0)))
            })
            .collect();
        let ways = Way::of_exits(&exits.iter().map(|&(_, turns)| turns).collect::<Vec<_>>());
        let leads = |lane: &Traced, e: u32| lane.exits.get(&e).is_some_and(|&m| m <= reach[&e]);
        Some(
            (traced.iter())
                .map(|lane| LaneArrow {
                    ways: (exits.iter().zip(&ways))
                        .filter(|((e, _), way)| {
                            (**way != Way::UTurn || *e == exit) && leads(lane, *e)
                        })
                        .fold(0, |bits, (_, way)| bits | way.bit()),
                    used: leads(lane, exit),
                })
                .collect(),
        )
    }

    /// The direction of the road that edge `e` leads to.
    fn road_after(&self, e: u32) -> Option<Point> {
        let g = self.graph();
        let start = g.vertex(g.edge(e).to);
        let (mut e, mut ahead) = (e, heading(g.shape(e), true)?);
        // Bounded by count, as joints of no length lead nowhere.
        for _ in 0..8 {
            let next = (g.edges_from(g.edge(e).to))
                .filter(|&o| g.edge(o).kind != EdgeKind::UTurn)
                .map(|o| (o, heading(g.shape(o), false).unwrap_or(ahead)))
                .min_by(|a, b| {
                    let bend = |way: Point| turn(ahead, way).abs();
                    bend(a.1).total_cmp(&bend(b.1))
                });
            let Some((next, _)) = next else {
                break;
            };
            let shape = g.shape(next);
            if let Some(&p) = shape.iter().find(|&&p| length(sub(p, start)) >= ROAD_M) {
                return Some(sub(p, start));
            }
            (e, ahead) = (next, heading(shape, true).unwrap_or(ahead));
        }
        Some(ahead)
    }

    /// Follows a lane from the vertex before a ring to every way off it. `None`
    /// when that takes too long.
    fn trace(&self, start: Place) -> Option<Traced> {
        let g = self.graph();
        let mut traced = Traced::default();
        let mut best: BTreeMap<Place, f32> = BTreeMap::from([(start, 0.0)]);
        let mut open = vec![start];
        let mut steps = MAX_STEPS;
        while let Some(place) = open.pop() {
            let (v, lane, of) = place;
            let at = best[&place];
            for e in g.edges_from(v) {
                steps = steps.checked_sub(1)?;
                let edge = g.edge(e);
                let onto_ring = || {
                    let next = |v: u32| g.edges_from(v);
                    next(edge.to).any(|o| {
                        self.is_ring(o)
                            || self.is_joint(o) && next(g.edge(o).to).any(|o| self.is_ring(o))
                    })
                };
                let stays = self.is_ring(e) || self.is_joint(e) || place == start && onto_ring();
                // The lanes it comes out in; a piece of road keeps them as they are.
                let (out, leaving) = match g.lanes(e) {
                    Some(lanes) if lanes.lanes.len() == usize::from(of) => {
                        (lanes.lanes[usize::from(lane)].leads_to, lanes.leaving)
                    }
                    None if edge.kind != EdgeKind::Junction || of == 1 && !stays => (1 << lane, of),
                    _ => {
                        traced.lost(at);
                        continue;
                    }
                };
                if out == 0 {
                    continue;
                }
                if !stays {
                    traced.exit(e, at);
                    continue;
                }
                let on = at + edge.length_m;
                for lane in (0..leaving).filter(|lane| out & 1 << lane != 0) {
                    let place = (edge.to, lane, leaving);
                    if best.get(&place).is_none_or(|&m| on < m) {
                        best.insert(place, on);
                        open.push(place);
                    }
                }
            }
        }
        Some(traced)
    }
}
