//! The search over the graph: the way that counts least to one place, and how far many are.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use super::route::{MOUTH_M, on_train};
use super::{Drive, Route, Router, Snap, dist};
use crate::graph::EdgeKind;

/// A leg that cannot begin where the last one ended begins on a road this near.
const LEAVE_REACH_M: f32 = 150.0;
/// Ferry and train lines this close to one another are at one pier.
const SAME_PIER_M: f32 = 10.0;

/// No edge leads to a vertex, or none is known yet.
const NONE: u32 = u32::MAX;

/// How far a place is by the cheapest way to it, in meters on the map: what is driven, and apart
/// from it what is on ferry and train lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    pub road_m: f32,
    pub ferry_m: f32,
    /// How much of `ferry_m` is on trains; `None` when it is not known of a line which of the two it is.
    pub train_m: Option<f32>,
    /// As [`Route::time_s`], lines included.
    pub time_s: f32,
}

impl Reach {
    pub fn length_m(&self) -> f32 {
        self.road_m + self.ferry_m
    }
}

/// The way a search found.
enum Found {
    /// Ahead on the vehicle's own edge.
    Ahead { last: Snap },
    /// Over the edges of `chain`, from where on them the vehicle begins.
    Around {
        from: Snap,
        chain: Vec<u32>,
        last: Snap,
    },
}

/// The cheapest ways from a vehicle to the vertices around it.
struct Ways {
    /// What the way to each vertex counts for.
    cost: Vec<f32>,
    /// The edge it comes by; `NONE` where the search begins.
    via: Vec<u32>,
    /// Where it begins, at each vertex it can begin at.
    begins: HashMap<u32, Snap>,
}

impl Router {
    /// The route from `from` to a destination point: to the nearest road within `reach_m` of it that can be driven
    /// to, and every such road within `slack_m` of that one. The road nearest to a place can be a piece that nothing
    /// connects to, or the place can be far from any road.
    pub fn route_near(
        &self,
        from: Snap,
        target: [f32; 2],
        reach_m: f32,
        slack_m: f32,
        drive: impl Into<Drive>,
    ) -> Option<Route> {
        let drive = drive.into();
        self.way_near(from, target, reach_m, slack_m, drive)
            .map(|(route, _)| route)
    }

    /// The route from `from` to each of `targets` in turn, one leg for each: a leg begins on the road where the last
    /// one ended, going on the way it came. Where that leads nowhere, it begins on the nearest road that leads out.
    /// `None` when any of them cannot be reached.
    pub fn route_through(
        &self,
        from: Snap,
        targets: &[[f32; 2]],
        reach_m: f32,
        slack_m: f32,
        drive: impl Into<Drive>,
    ) -> Option<Vec<Route>> {
        let drive = drive.into();
        let mut legs = Vec::with_capacity(targets.len());
        let mut from = from;
        for (i, target) in targets.iter().enumerate() {
            let near = |from| self.way_near(from, *target, reach_m, slack_m, drive);
            let (leg, end) = near(from).or_else(|| {
                (i > 0)
                    .then(|| self.snap_leading_out(from.point, LEAVE_REACH_M))
                    .flatten()
                    .and_then(near)
            })?;
            legs.push(leg);
            from = end;
        }
        Some(legs)
    }

    /// How far each of `targets` is by the route [`route_near`](Self::route_near) finds to it; `None` for one that
    /// cannot be reached. One search answers for all of them.
    pub fn reach_near(
        &self,
        from: Snap,
        targets: &[[f32; 2]],
        reach_m: f32,
        slack_m: f32,
        drive: impl Into<Drive>,
    ) -> Vec<Option<Reach>> {
        let drive = drive.into();
        let g = &self.graph;
        let reached = self.reached_from(from);
        let ends: Vec<Vec<Snap>> = targets
            .iter()
            .map(|&target| self.ends_near(&reached, from, target, reach_m, slack_m))
            .collect();
        // The vertices still to be reached, all of which can be.
        let wanted: HashSet<u32> = ends
            .iter()
            .flatten()
            .map(|end| g.edge(end.edge).from)
            .filter(|&v| reached[v as usize])
            .collect();
        let ways = self.ways_to(wanted, from, drive);
        ends.iter()
            .map(|ends| self.reach(&ways, from, ends, drive))
            .collect()
    }

    /// The cheapest way to each of `wanted`, all of which can be reached.
    fn ways_to(&self, mut wanted: HashSet<u32>, from: Snap, drive: Drive) -> Ways {
        let g = &self.graph;
        let mut cost = vec![f32::INFINITY; g.vertex_count()];
        let mut via = vec![NONE; g.vertex_count()];
        let mut heap = BinaryHeap::new();
        let mut begins: HashMap<u32, Snap> = HashMap::new();
        for start in self.starts(from) {
            let vertex = g.edge(start.edge).to;
            let f = self.weight(start.edge, drive) * self.after(&start);
            if f < cost[vertex as usize] {
                cost[vertex as usize] = f;
                begins.insert(vertex, start);
                heap.push(Open { f, vertex });
            }
        }
        while let Some(Open { f, vertex }) = heap.pop() {
            if f > cost[vertex as usize] {
                continue; // an out-of-date entry
            }
            wanted.remove(&vertex);
            if wanted.is_empty() {
                break;
            }
            for e in g.edges_from(vertex) {
                let edge = g.edge(e);
                let next = f + self.weight(e, drive);
                if next < cost[edge.to as usize] {
                    cost[edge.to as usize] = next;
                    via[edge.to as usize] = e;
                    heap.push(Open {
                        f: next,
                        vertex: edge.to,
                    });
                }
            }
        }
        Ways { cost, via, begins }
    }

    /// How far the nearest of `ends` is, all of them ends of a way to the same place.
    fn reach(&self, ways: &Ways, from: Snap, ends: &[Snap], drive: Drive) -> Option<Reach> {
        let g = &self.graph;
        // On the vehicle's own edge, ahead of it.
        let direct = ends
            .iter()
            .filter(|end| end.edge == from.edge && end.offset_m >= from.offset_m)
            .map(|end| (self.before(end) - self.before(&from), end))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(share, end)| {
                let way = Reach {
                    road_m: end.offset_m - from.offset_m,
                    ferry_m: 0.0,
                    train_m: Some(0.0),
                    time_s: g.edge(from.edge).cost_s * share,
                };
                (self.weight(from.edge, drive) * share, way)
            });
        let around = ends
            .iter()
            .map(|end| {
                let last = self.weight(end.edge, drive) * self.before(end);
                let total = ways.cost[g.edge(end.edge).from as usize] + last;
                (total, end)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(total, _)| total.is_finite());
        let Some((total, end)) = around else {
            return direct.map(|(_, way)| way);
        };
        if let Some((weight, way)) = direct
            && weight <= total
        {
            return Some(way);
        }
        let mut way = Reach {
            road_m: end.offset_m,
            ferry_m: 0.0,
            train_m: Some(0.0),
            time_s: g.edge(end.edge).cost_s * self.before(end),
        };
        let take_line = |way: &mut Reach, e: u32, length_m: f32| {
            way.ferry_m += length_m;
            way.train_m =
                (way.train_m.zip(g.line_kind(e))).map(|(sum, kind)| sum + on_train(kind, length_m));
        };
        let mut v = g.edge(end.edge).from;
        while ways.via[v as usize] != NONE {
            let edge = g.edge(ways.via[v as usize]);
            way.time_s += edge.cost_s;
            if edge.kind == EdgeKind::Line {
                take_line(&mut way, ways.via[v as usize], edge.length_m);
            } else {
                way.road_m += edge.length_m;
            }
            v = edge.from;
        }
        let start = ways.begins.get(&v)?;
        way.time_s += g.edge(start.edge).cost_s * self.after(start);
        let ahead_m = (g.edge(start.edge).length_m - start.offset_m).max(0.0);
        if self.boards(start) {
            take_line(&mut way, start.edge, ahead_m);
        } else {
            way.road_m += ahead_m;
        }
        Some(way)
    }

    /// The route of [`route_near`](Self::route_near), and where on the road it ends.
    fn way_near(
        &self,
        from: Snap,
        target: [f32; 2],
        reach_m: f32,
        slack_m: f32,
        drive: Drive,
    ) -> Option<(Route, Snap)> {
        let reached = self.reached_from(from);
        self.way(
            from,
            &self.ends_near(&reached, from, target, reach_m, slack_m),
            drive,
        )
    }

    /// Which vertices can be driven to by a vehicle at `from`.
    fn reached_from(&self, from: Snap) -> Vec<bool> {
        let starts = self.starts(from);
        self.reachable(starts.iter().map(|s| self.graph.edge(s.edge).to))
    }

    /// Where a route to `target` may end: on the nearest road that is among the `reached` or ahead on the vehicle's
    /// own, and every such road within `slack_m` of that one. Empty when there is none within `reach_m`.
    fn ends_near(
        &self,
        reached: &[bool],
        from: Snap,
        target: [f32; 2],
        reach_m: f32,
        slack_m: f32,
    ) -> Vec<Snap> {
        let mut open = self
            .candidates(target, reach_m)
            .into_iter()
            .map(|(snap, _)| snap)
            .filter(|snap| {
                reached[self.graph.edge(snap.edge).from as usize]
                    || (snap.edge == from.edge && snap.offset_m >= from.offset_m)
            })
            .peekable();
        let Some(nearest) = open.peek().map(|snap| snap.distance_m) else {
            return Vec::new();
        };
        open.take_while(|snap| snap.distance_m <= nearest + slack_m)
            .collect()
    }

    /// Whether a vehicle that starts at `snap` has a ferry or train ahead on its own edge: at the terminal it is on
    /// the line itself. On the far half it has come off it.
    pub(super) fn boards(&self, snap: &Snap) -> bool {
        let edge = self.graph.edge(snap.edge);
        edge.kind == EdgeKind::Line && snap.offset_m < edge.length_m / 2.0
    }

    /// Which vertices can be driven to from any of `starts`.
    fn reachable(&self, starts: impl Iterator<Item = u32>) -> Vec<bool> {
        let mut seen = vec![false; self.graph.vertex_count()];
        let mut open: Vec<u32> = starts.collect();
        for &start in &open {
            seen[start as usize] = true;
        }
        while let Some(vertex) = open.pop() {
            for e in self.graph.edges_from(vertex) {
                let to = self.graph.edge(e).to;
                if !seen[to as usize] {
                    seen[to as usize] = true;
                    open.push(to);
                }
            }
        }
        seen
    }

    /// The edges a route from `from` may begin on: its own, and at a terminal every ferry and train line there. They
    /// lie on one another along the pier, those that come in too, so which one is nearest says nothing of where the
    /// truck is going: on one that leaves it takes the ship, on one that comes in it drives off the pier. At the
    /// mouth of a junction, such as the gate of a company, it is every way through: the truck has taken none yet, and
    /// how it stands there says nothing of where it should turn. So too at the gate of a yard beside a road that goes on
    /// both ways: it is either of them.
    fn starts(&self, from: Snap) -> Vec<Snap> {
        let own = *self.graph.edge(from.edge);
        let at_gate = from.offset_m == 0.0 && self.is_gate(own.from);
        let radius_m = match own.kind {
            EdgeKind::Line => SAME_PIER_M,
            EdgeKind::Junction if from.offset_m <= MOUTH_M => MOUTH_M,
            _ if at_gate => MOUTH_M,
            _ => return vec![from],
        };
        let others = self.candidates(from.point, radius_m).into_iter();
        let others = others.map(|(snap, _)| snap).filter(|snap| {
            let edge = self.graph.edge(snap.edge);
            let alike =
                edge.kind == own.kind && (own.kind == EdgeKind::Line || edge.from == own.from);
            let of_gate = at_gate
                && snap.offset_m == 0.0
                && edge.kind != EdgeKind::UTurn
                && self.is_gate(edge.from);
            snap.edge != from.edge && (alike || of_gate)
        });
        std::iter::once(from).chain(others).collect()
    }

    /// The best route for `drive` from `from` to any of `to`. `None` when there is no
    /// way (the graph has no connection, or `to` is empty).
    pub fn route(&self, from: Snap, to: &[Snap], drive: impl Into<Drive>) -> Option<Route> {
        let drive = drive.into();
        self.way(from, to, drive).map(|(route, _)| route)
    }

    /// [`route`](Self::route), and which of `to` it ends at.
    fn way(&self, from: Snap, to: &[Snap], drive: Drive) -> Option<(Route, Snap)> {
        Some(match self.find(from, to, drive)? {
            Found::Ahead { last } => (self.route_ahead(from, last), last),
            Found::Around { from, chain, last } => (self.route_over(from, &chain, last), last),
        })
    }

    /// The way from `from` to any of `to` that counts least for `drive`: A*, with the straight line to the first of
    /// them for what is left.
    fn find(&self, from: Snap, to: &[Snap], drive: Drive) -> Option<Found> {
        if to.is_empty() {
            return None;
        }
        let g = &self.graph;
        let goal = to[0].point;

        // Targets by the vertex their edge starts at.
        let mut targets: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, snap) in to.iter().enumerate() {
            targets.entry(g.edge(snap.edge).from).or_default().push(i);
        }

        const START: u32 = u32::MAX - 1;
        let n = g.vertex_count();
        let mut cost = vec![f32::INFINITY; n];
        let mut via = vec![NONE; n];
        let mut heap = BinaryHeap::new();
        let per_meter = drive.mode.least_per_meter();
        let heuristic = |v: u32| dist(g.vertex(v), goal) * per_meter;
        // Where the search begins at each vertex it begins at.
        let mut begins: HashMap<u32, Snap> = HashMap::new();
        for start in self.starts(from) {
            let vertex = g.edge(start.edge).to;
            let start_cost = self.weight(start.edge, drive) * self.after(&start);
            if start_cost < cost[vertex as usize] {
                cost[vertex as usize] = start_cost;
                via[vertex as usize] = START;
                begins.insert(vertex, start);
                heap.push(Open {
                    f: start_cost + heuristic(vertex),
                    vertex,
                });
            }
        }

        // Best answer so far: (total weight, target vertex, which target).
        let mut best: Option<(f32, u32, usize)> = None;
        // On the same edge, ahead of the vehicle: no graph needed. The share of the edge, and which target.
        let mut direct: Option<(f32, usize)> = None;
        for (i, snap) in to.iter().enumerate() {
            if snap.edge == from.edge && snap.offset_m >= from.offset_m {
                let c = self.before(snap) - self.before(&from);
                if direct.is_none_or(|(d, _)| c < d) {
                    direct = Some((c, i));
                }
            }
        }

        while let Some(Open { f, vertex }) = heap.pop() {
            if best.is_some_and(|(b, _, _)| f >= b) {
                break;
            }
            let here = cost[vertex as usize];
            if f > here + heuristic(vertex) + 1e-3 {
                continue; // an out-of-date entry
            }
            if let Some(list) = targets.get(&vertex) {
                for &i in list {
                    let total = here + self.weight(to[i].edge, drive) * self.before(&to[i]);
                    if best.is_none_or(|(b, _, _)| total < b) {
                        best = Some((total, vertex, i));
                    }
                }
            }
            for e in g.edges_from(vertex) {
                let edge = g.edge(e);
                let next = here + self.weight(e, drive);
                if next < cost[edge.to as usize] {
                    cost[edge.to as usize] = next;
                    via[edge.to as usize] = e;
                    heap.push(Open {
                        f: next + heuristic(edge.to),
                        vertex: edge.to,
                    });
                }
            }
        }

        if let Some((share, i)) = direct
            && best.is_none_or(|(b, _, _)| self.weight(from.edge, drive) * share <= b)
        {
            return Some(Found::Ahead { last: to[i] });
        }
        let (_, vertex, i) = best?;

        // Walk back to the vehicle's own edge.
        let mut chain = Vec::new();
        let mut v = vertex;
        while via[v as usize] != START {
            let e = via[v as usize];
            if e == NONE {
                return None;
            }
            chain.push(e);
            v = g.edge(e).from;
        }
        chain.reverse();
        Some(Found::Around {
            from: begins[&v],
            chain,
            last: to[i],
        })
    }
}

/// A vertex to go on from, by what the way over it counts for at least.
#[derive(Clone, Copy, Debug)]
struct Open {
    f: f32,
    vertex: u32,
}

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.f == other.f
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Open {
    /// Reversed: `BinaryHeap` pops the greatest, we want the smallest `f`.
    fn cmp(&self, other: &Self) -> Ordering {
        other.f.total_cmp(&self.f)
    }
}
