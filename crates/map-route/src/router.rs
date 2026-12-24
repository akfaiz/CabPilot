//! Snapping a position to a road, and A* over the graph.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::forks::Line;
use crate::graph::{Crossing, Edge, EdgeKind, LineKind, RoadClass, RouteGraph, TURN_ROUND_S};
use crate::lanes::LaneHint;
use crate::straight::{bend_over, plain_junctions};

/// Side of a cell of the index in meters.
/// How many vertices a road must lead to for a vehicle on it to get anywhere.
const OPEN_VERTICES: usize = 1000;
const CELL_M: f32 = 128.0;
/// The fastest the cost model allows (meters per second): the A* heuristic
/// divides straight-line distance by it, so no edge may be cheaper per meter.
pub const FASTEST_MPS: f32 = 33.4;

/// What the way to a place should be, as the game's own "Navigation mode" has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RouteMode {
    /// Quick without being much longer for it, and with few traffic lights.
    #[default]
    Best,
    /// The fewest meters.
    Shortest,
    /// Off the highways, wherever there is another way.
    SmallRoads,
}

// ASSUMPTION: the game does not tell what its modes weigh, only what they are for. These
// were chosen over a few hundred routes of a whole map with `map-check route-sim`.

/// What a meter more is worth to [`RouteMode::Best`], in seconds.
const BEST_METER_S: f32 = 0.01;
/// What it goes out of its way for to miss a traffic light, in seconds.
const BEST_LIGHT_S: f32 = 15.0;
/// What turning round is worth to [`RouteMode::Shortest`], in meters: it is no way at all, and would be free.
const SHORTEST_TURN_ROUND_M: f32 = 1000.0;
/// How many times over [`RouteMode::SmallRoads`] counts the time on a highway or a ferry, and on a divided road.
/// With much more a route leaves a highway only to come back to it.
const SMALL_ROADS_HIGHWAY: f32 = 4.0;
const SMALL_ROADS_DIVIDED: f32 = 2.0;

impl RouteMode {
    /// The least a meter can weigh, on any edge: the A* heuristic is the straight line times this.
    fn least_per_meter(self) -> f32 {
        match self {
            Self::Best => 1.0 / FASTEST_MPS + BEST_METER_S,
            Self::Shortest => 1.0,
            Self::SmallRoads => 1.0 / FASTEST_MPS,
        }
    }
}

/// A position on an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub edge: u32,
    /// Meters along the edge's shape from its start.
    pub offset_m: f32,
    /// The point on the shape.
    pub point: [f32; 2],
    /// How far the position was from the shape.
    pub distance_m: f32,
}

/// How to choose the road a position is on.
#[derive(Clone, Copy, Debug)]
pub struct SnapOptions {
    /// Farthest a road may be from the position.
    pub radius_m: f32,
    /// The direction of travel as `[east, south]` (a unit vector): roads
    /// pointing against it are not considered, and roads at an angle lose
    /// against straighter ones.
    pub heading: Option<[f32; 2]>,
}

impl SnapOptions {
    pub fn anywhere(radius_m: f32) -> Self {
        Self {
            radius_m,
            heading: None,
        }
    }
}

/// A route: the points to draw, and its estimated length and time.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub points: Vec<[f32; 2]>,
    pub length_m: f32,
    pub time_s: f32,
    /// Where the route leaves plain road: its junctions, roundabouts, lines and
    /// turns round, in order along the route.
    pub stretches: Vec<Stretch>,
    /// Where it takes one side of a split or goes straight on over a crossing, in
    /// order along the route.
    pub forks: Vec<Fork>,
    /// Where it comes to a traffic light, in meters along the route, in order.
    pub lights_m: Vec<f32>,
    /// The lanes to use at the junctions where not every one leads on, in order along the route.
    pub lanes: Vec<LaneHint>,
}

impl Route {
    /// The ferry and train lines on it, by the game's figures, all together:
    /// zeros when there is none, `None` when one's are not known.
    pub fn crossing(&self) -> Option<Crossing> {
        self.stretches
            .iter()
            .filter(|s| s.kind == EdgeKind::Line)
            .try_fold(Crossing::default(), |sum, s| s.crossing.map(|c| sum.and(c)))
    }

    /// How much of `length_m` is on ferry and train lines, in meters on the map.
    pub fn ferry_m(&self) -> f32 {
        self.stretches
            .iter()
            .filter(|s| s.kind == EdgeKind::Line)
            .fold(0.0, |sum, s| sum + s.to_m - s.from_m)
    }

    /// How much of that is on trains; `None` when it is not known of a line which of the two it is.
    pub fn train_m(&self) -> Option<f32> {
        self.stretches
            .iter()
            .filter(|s| s.kind == EdgeKind::Line)
            .try_fold(0.0, |sum, s| {
                Some(sum + on_train(s.line?, s.to_m - s.from_m))
            })
    }
}

/// What `length_m` on a line of `kind` adds to the way by train.
pub(crate) fn on_train(kind: LineKind, length_m: f32) -> f32 {
    match kind {
        LineKind::Ferry => 0.0,
        LineKind::Train => length_m,
    }
}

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

/// The way a route takes where the road parts or crosses another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    /// Straight on over a crossing.
    Straight,
}

/// A place where the driver has to choose a way and no turn says which.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fork {
    /// Meters along the route to where the road parts, or to the crossing (its
    /// traffic light, where it has one).
    pub at_m: f32,
    pub side: Side,
}

/// A stretch of a route that is not plain road, by meters along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub kind: EdgeKind,
    /// For a roundabout, the exit it takes; 0 when not known.
    pub exit: u8,
    pub from_m: f32,
    pub to_m: f32,
    /// For a ferry or train line, the game's figures of it; `None` when not known.
    pub crossing: Option<Crossing>,
    /// For a line, which of the two it is; `None` when not known.
    pub line: Option<LineKind>,
}

/// A stretch by the points of the line it is on.
struct Mark {
    kind: EdgeKind,
    exit: u8,
    first: usize,
    last: usize,
    crossing: Option<Crossing>,
    line: Option<LineKind>,
    /// A junction in name only, see [`plain_junctions`].
    plain: bool,
}

/// A graph with a spatial index.
#[derive(Debug)]
pub struct Router {
    graph: RouteGraph,
    /// Segments `(edge, first point)` by cell.
    cells: HashMap<(i32, i32), Vec<(u32, u32)>>,
    /// The edges that are a junction in name only, see [`plain_junctions`].
    plain: Vec<bool>,
    /// How many times traffic waits at a light along each edge.
    lights: Vec<u8>,
}

fn cell_of(p: [f32; 2]) -> (i32, i32) {
    (
        (p[0] / CELL_M).floor() as i32,
        (p[1] / CELL_M).floor() as i32,
    )
}

/// The point on segment `a`-`b` nearest to `p`, as a fraction `0..=1`.
fn project(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dz * dz;
    if len2 <= f32::EPSILON {
        return 0.0;
    }
    (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / len2).clamp(0.0, 1.0)
}

fn lerp(a: [f32; 2], b: [f32; 2], t: f32) -> [f32; 2] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Router {
    pub fn new(mut graph: RouteGraph) -> Self {
        // The file can say 0, and a route would turn round for free.
        let edges = graph.edges.iter_mut();
        for edge in edges.filter(|edge| edge.kind == EdgeKind::UTurn) {
            edge.cost_s = edge.cost_s.max(TURN_ROUND_S);
        }
        let mut cells: HashMap<(i32, i32), Vec<(u32, u32)>> = HashMap::new();
        for e in 0..graph.edge_count() as u32 {
            let shape = graph.shape(e);
            for (i, pair) in shape.windows(2).enumerate() {
                let ((x0, z0), (x1, z1)) = (cell_of(pair[0]), cell_of(pair[1]));
                for cx in x0.min(x1)..=x0.max(x1) {
                    for cz in z0.min(z1)..=z0.max(z1) {
                        cells.entry((cx, cz)).or_default().push((e, i as u32));
                    }
                }
            }
        }
        let plain = plain_junctions(&graph);
        let lights = (0..graph.edge_count() as u32)
            .map(|e| {
                let mut at: Vec<f32> = lights_along(&graph, e).collect();
                one_light_a_stop(&mut at);
                at.len().min(usize::from(u8::MAX)) as u8
            })
            .collect();
        Self {
            graph,
            cells,
            plain,
            lights,
        }
    }

    pub fn graph(&self) -> &RouteGraph {
        &self.graph
    }

    /// Every edge segment within `radius_m` of `p`, nearest first, with its snap.
    fn candidates(&self, p: [f32; 2], radius_m: f32) -> Vec<(Snap, [f32; 2])> {
        let reach = (radius_m / CELL_M).ceil() as i32;
        let (cx, cz) = cell_of(p);
        let mut best: HashMap<u32, (Snap, [f32; 2])> = HashMap::new();
        for ix in cx - reach..=cx + reach {
            for iz in cz - reach..=cz + reach {
                let Some(list) = self.cells.get(&(ix, iz)) else {
                    continue;
                };
                for &(edge, i) in list {
                    let shape = self.graph.shape(edge);
                    let (a, b) = (shape[i as usize], shape[i as usize + 1]);
                    let t = project(p, a, b);
                    let point = lerp(a, b, t);
                    let distance_m = dist(p, point);
                    if distance_m > radius_m {
                        continue;
                    }
                    let along: f32 = shape[..=i as usize]
                        .windows(2)
                        .map(|w| dist(w[0], w[1]))
                        .sum::<f32>()
                        + dist(a, point);
                    let direction = {
                        let len = dist(a, b).max(f32::EPSILON);
                        [(b[0] - a[0]) / len, (b[1] - a[1]) / len]
                    };
                    let snap = Snap {
                        edge,
                        offset_m: along,
                        point,
                        distance_m,
                    };
                    match best.get(&edge) {
                        Some((old, _)) if old.distance_m <= distance_m => {}
                        _ => {
                            best.insert(edge, (snap, direction));
                        }
                    }
                }
            }
        }
        let mut found: Vec<_> = best.into_values().collect();
        // Edges at the same distance (the two ways of one road) in a fixed
        // order, so the same question has the same answer on every run.
        found.sort_by(|a, b| {
            a.0.distance_m
                .total_cmp(&b.0.distance_m)
                .then(a.0.edge.cmp(&b.0.edge))
        });
        found
    }

    /// The edge a vehicle at `p` most likely is on.
    pub fn snap(&self, p: [f32; 2], options: SnapOptions) -> Option<Snap> {
        let candidates = self.candidates(p, options.radius_m);
        let score = |snap: &Snap, direction: [f32; 2]| -> Option<f32> {
            match options.heading {
                None => Some(snap.distance_m),
                Some(h) => {
                    let along = h[0] * direction[0] + h[1] * direction[1];
                    // Against the direction of travel: not this road.
                    (along > 0.2).then_some(snap.distance_m + 30.0 * (1.0 - along))
                }
            }
        };
        candidates
            .iter()
            .filter_map(|(snap, direction)| score(snap, *direction).map(|s| (s, *snap)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, snap)| snap)
    }

    /// Every edge within `slack_m` of the nearest one: both directions of a
    /// two-way road, and the lanes that run side by side.
    pub fn snap_all(&self, p: [f32; 2], radius_m: f32, slack_m: f32) -> Vec<Snap> {
        let candidates = self.candidates(p, radius_m);
        let Some(nearest) = candidates.first().map(|(s, _)| s.distance_m) else {
            return Vec::new();
        };
        candidates
            .into_iter()
            .map(|(s, _)| s)
            .take_while(|s| s.distance_m <= nearest + slack_m)
            .collect()
    }

    /// Whether a vehicle on this road gets anywhere: it can drive to at least `OPEN_VERTICES` vertices. A piece of
    /// road that nothing connects to is far smaller.
    pub fn leads_out(&self, from: Snap) -> bool {
        let start = self.graph.edge(from.edge).to;
        let mut seen = HashSet::from([start]);
        let mut open = vec![start];
        while let Some(vertex) = open.pop() {
            for e in self.graph.edges_from(vertex) {
                let to = self.graph.edge(e).to;
                if seen.insert(to) {
                    open.push(to);
                }
            }
            if seen.len() >= OPEN_VERTICES {
                return true;
            }
        }
        false
    }

    /// The nearest road within `radius_m` of `p` that [leads out](Router::leads_out).
    pub fn snap_leading_out(&self, p: [f32; 2], radius_m: f32) -> Option<Snap> {
        self.candidates(p, radius_m)
            .into_iter()
            .map(|(snap, _)| snap)
            .find(|snap| self.leads_out(*snap))
    }

    /// Where a vehicle standing in a yard without lanes gets onto the road: the nearest gate that
    /// [leads out](Router::leads_out). A road beyond the fence can be nearer than the gate. `None` when `p` is in
    /// no such yard, when it has no such gate, and on a road that itself runs over the yard.
    pub fn snap_yard_gate(&self, p: [f32; 2]) -> Option<Snap> {
        let yards = self.graph.yards().iter().filter(|yard| yard.contains(p));
        let gates = yards.clone().flat_map(|yard| &yard.gates);
        let mut ways: Vec<Snap> = gates
            .flat_map(|&gate| self.graph.edges_from(gate))
            .map(|edge| {
                let point = self.graph.shape(edge)[0];
                Snap {
                    edge,
                    offset_m: 0.0,
                    point,
                    distance_m: dist(p, point),
                }
            })
            .collect();
        ways.sort_by(|a, b| {
            a.distance_m
                .total_cmp(&b.distance_m)
                .then(a.edge.cmp(&b.edge))
        });
        let way = ways.into_iter().find(|way| self.leads_out(*way))?;
        let on_a_road = self
            .candidates(p, ON_ROAD_M)
            .iter()
            .any(|(road, _)| yards.clone().any(|yard| yard.contains(road.point)));
        (!on_a_road).then_some(way)
    }

    /// The route from `from` to a destination point: to the nearest road within `reach_m` of it that can be driven
    /// to, and every such road within `slack_m` of that one. The road nearest to a place can be a piece that nothing
    /// connects to, or the place can be far from any road.
    pub fn route_near(
        &self,
        from: Snap,
        target: [f32; 2],
        reach_m: f32,
        slack_m: f32,
        mode: RouteMode,
    ) -> Option<Route> {
        self.way_near(from, target, reach_m, slack_m, mode)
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
        mode: RouteMode,
    ) -> Option<Vec<Route>> {
        let mut legs = Vec::with_capacity(targets.len());
        let mut from = from;
        for (i, target) in targets.iter().enumerate() {
            let near = |from| self.way_near(from, *target, reach_m, slack_m, mode);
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
        mode: RouteMode,
    ) -> Vec<Option<Reach>> {
        const NONE: u32 = u32::MAX;
        let g = &self.graph;
        let reached = self.reached_from(from);
        let ends: Vec<Vec<Snap>> = targets
            .iter()
            .map(|&target| self.ends_near(&reached, from, target, reach_m, slack_m))
            .collect();
        // The vertices still to be reached, all of which can be.
        let mut wanted: HashSet<u32> = ends
            .iter()
            .flatten()
            .map(|end| g.edge(end.edge).from)
            .filter(|&v| reached[v as usize])
            .collect();

        let mut cost = vec![f32::INFINITY; g.vertex_count()];
        let mut via = vec![NONE; g.vertex_count()];
        let mut heap = BinaryHeap::new();
        let mut begins: HashMap<u32, Snap> = HashMap::new();
        for start in self.starts(from) {
            let vertex = g.edge(start.edge).to;
            let f = self.weight(start.edge, mode) * self.after(&start);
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
                let next = f + self.weight(e, mode);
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

        let reach = |ends: &Vec<Snap>| -> Option<Reach> {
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
                    (self.weight(from.edge, mode) * share, way)
                });
            let around = ends
                .iter()
                .map(|end| {
                    let last = self.weight(end.edge, mode) * self.before(end);
                    let total = cost[g.edge(end.edge).from as usize] + last;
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
                way.train_m = (way.train_m.zip(g.line_kind(e)))
                    .map(|(sum, kind)| sum + on_train(kind, length_m));
            };
            let mut v = g.edge(end.edge).from;
            while via[v as usize] != NONE {
                let edge = g.edge(via[v as usize]);
                way.time_s += edge.cost_s;
                if edge.kind == EdgeKind::Line {
                    take_line(&mut way, via[v as usize], edge.length_m);
                } else {
                    way.road_m += edge.length_m;
                }
                v = edge.from;
            }
            let start = begins.get(&v)?;
            way.time_s += g.edge(start.edge).cost_s * self.after(start);
            let ahead_m = (g.edge(start.edge).length_m - start.offset_m).max(0.0);
            if self.boards(start) {
                take_line(&mut way, start.edge, ahead_m);
            } else {
                way.road_m += ahead_m;
            }
            Some(way)
        };
        ends.iter().map(reach).collect()
    }

    /// The route of [`route_near`](Self::route_near), and where on the road it ends.
    fn way_near(
        &self,
        from: Snap,
        target: [f32; 2],
        reach_m: f32,
        slack_m: f32,
        mode: RouteMode,
    ) -> Option<(Route, Snap)> {
        let reached = self.reached_from(from);
        self.way(
            from,
            &self.ends_near(&reached, from, target, reach_m, slack_m),
            mode,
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

    /// What driving edge `e` counts for in `mode`: the search finds the way where the sum is least. It is in
    /// seconds or in meters, so it only compares with others of its mode; the time a way takes is the sum of
    /// `cost_s`. What an edge is avoided for, such as leading through a depot, holds in every mode.
    fn weight(&self, e: u32, mode: RouteMode) -> f32 {
        let edge = self.graph.edge(e);
        match mode {
            RouteMode::Best => {
                let lights = f32::from(self.lights[e as usize]);
                edge.cost_s + edge.length_m * BEST_METER_S + lights * BEST_LIGHT_S
            }
            RouteMode::Shortest if edge.kind == EdgeKind::UTurn => SHORTEST_TURN_ROUND_M,
            RouteMode::Shortest => edge.length_m * edge.penalty,
            RouteMode::SmallRoads => {
                // A ferry or train is no small road either: it would be a way out of every highway along a coast.
                let factor = match edge.class {
                    _ if edge.kind == EdgeKind::Line => SMALL_ROADS_HIGHWAY,
                    RoadClass::Highway => SMALL_ROADS_HIGHWAY,
                    RoadClass::Divided => SMALL_ROADS_DIVIDED,
                    RoadClass::Local | RoadClass::Unknown => 1.0,
                };
                edge.cost_s * factor
            }
        }
    }

    /// How much of its edge is still ahead of a vehicle at `snap`, from 0 to 1.
    fn after(&self, snap: &Snap) -> f32 {
        let length_m = self.graph.edge(snap.edge).length_m;
        if length_m <= 0.0 {
            0.0
        } else {
            (length_m - snap.offset_m).max(0.0) / length_m
        }
    }

    /// How much of its edge lies before `snap`, from 0 to 1.
    fn before(&self, snap: &Snap) -> f32 {
        let length_m = self.graph.edge(snap.edge).length_m;
        if length_m <= 0.0 {
            0.0
        } else {
            snap.offset_m.min(length_m) / length_m
        }
    }

    /// Whether a vehicle that starts at `snap` has a ferry or train ahead on its own edge: at the terminal it is on
    /// the line itself. On the far half it has come off it.
    fn boards(&self, snap: &Snap) -> bool {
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
    /// how it stands there says nothing of where it should turn.
    fn starts(&self, from: Snap) -> Vec<Snap> {
        let own = *self.graph.edge(from.edge);
        let radius_m = match own.kind {
            EdgeKind::Line => SAME_PIER_M,
            EdgeKind::Junction if from.offset_m <= MOUTH_M => MOUTH_M,
            _ => return vec![from],
        };
        let others = self.candidates(from.point, radius_m).into_iter();
        let others = others.map(|(snap, _)| snap).filter(|snap| {
            let edge = self.graph.edge(snap.edge);
            snap.edge != from.edge
                && edge.kind == own.kind
                && (own.kind == EdgeKind::Line || edge.from == own.from)
        });
        std::iter::once(from).chain(others).collect()
    }

    /// The best route in `mode` from `from` to any of `to`. `None` when there is no
    /// way (the graph has no connection, or `to` is empty).
    pub fn route(&self, from: Snap, to: &[Snap], mode: RouteMode) -> Option<Route> {
        self.way(from, to, mode).map(|(route, _)| route)
    }

    /// [`route`](Self::route), and which of `to` it ends at.
    fn way(&self, from: Snap, to: &[Snap], mode: RouteMode) -> Option<(Route, Snap)> {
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

        const NONE: u32 = u32::MAX;
        const START: u32 = u32::MAX - 1;
        let n = g.vertex_count();
        let mut cost = vec![f32::INFINITY; n];
        let mut via = vec![NONE; n];
        let mut heap = BinaryHeap::new();
        let per_meter = mode.least_per_meter();
        let heuristic = |v: u32| dist(g.vertex(v), goal) * per_meter;
        // Where the search begins at each vertex it begins at.
        let mut begins: HashMap<u32, Snap> = HashMap::new();
        for start in self.starts(from) {
            let vertex = g.edge(start.edge).to;
            let start_cost = self.weight(start.edge, mode) * self.after(&start);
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
                    let total = here + self.weight(to[i].edge, mode) * self.before(&to[i]);
                    if best.is_none_or(|(b, _, _)| total < b) {
                        best = Some((total, vertex, i));
                    }
                }
            }
            for e in g.edges_from(vertex) {
                let edge = g.edge(e);
                let next = here + self.weight(e, mode);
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
            && best.is_none_or(|(b, _, _)| self.weight(from.edge, mode) * share <= b)
        {
            let time_s = g.edge(from.edge).cost_s * share;
            let shape = g.shape(from.edge);
            let mut points = vec![from.point];
            points.extend(slice_between(shape, from.offset_m, to[i].offset_m));
            points.push(to[i].point);
            let lights = self.lights_between(from.edge, from.offset_m, to[i].offset_m);
            let lights: Vec<_> = lights.map(|m| (0, m)).collect();
            return Some((finish(points, time_s, &[], &lights), to[i]));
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
        let from = begins[&v];
        let from_edge = *g.edge(from.edge);
        let time_s = from_edge.cost_s * self.after(&from)
            + chain.iter().map(|&e| g.edge(e).cost_s).sum::<f32>()
            + g.edge(to[i].edge).cost_s * self.before(&to[i]);
        let mut points = vec![from.point];
        points.extend(slice_between(
            g.shape(from.edge),
            from.offset_m,
            from_edge.length_m,
        ));
        points.push(g.vertex(from_edge.to));
        // Every edge of the route, and the points it has in the line.
        let mut edges = vec![from.edge];
        let mut ranges = vec![(0, points.len() - 1)];
        for e in chain {
            let first = points.len();
            points.extend_from_slice(g.shape(e));
            edges.push(e);
            ranges.push((first, points.len() - 1));
        }
        let last = to[i];
        let first = points.len();
        points.push(g.vertex(g.edge(last.edge).from));
        points.extend(slice_between(g.shape(last.edge), 0.0, last.offset_m));
        points.push(last.point);
        edges.push(last.edge);
        ranges.push((first, points.len() - 1));
        let ends: Vec<usize> = ranges.iter().map(|&(_, last)| last).collect();
        let forks = self.forks(&edges, &points, &ends);
        // The edges at the ends count when the route drives them whole, as those
        // of the gate it leaves or enters by.
        let last_edge = g.edge(last.edge);
        let is_whole = |edge: &Edge, left_out: f32| {
            matches!(edge.kind, EdgeKind::Junction | EdgeKind::Roundabout)
                && left_out <= MOUTH_M.min(edge.length_m / 2.0)
        };
        let leaves = is_whole(&from_edge, from.offset_m);
        let enters = is_whole(last_edge, last_edge.length_m - last.offset_m);
        let whole = usize::from(!leaves)..edges.len() - usize::from(!enters);
        let mut marks = self.marks(&edges, &ranges, whole);
        if self.boards(&from) {
            marks.insert(
                0,
                Mark {
                    kind: from_edge.kind,
                    exit: from_edge.exit,
                    first: ranges[0].0,
                    last: ranges[0].1,
                    crossing: g.crossing(from.edge),
                    line: g.line_kind(from.edge),
                    plain: false,
                },
            );
        }
        // Each light by the first point of its edge and the meters from there.
        let mut lights = Vec::new();
        for (k, &e) in edges.iter().enumerate() {
            let after = if k == 0 { from.offset_m } else { 0.0 };
            let before = if k + 1 == edges.len() {
                last.offset_m
            } else {
                f32::INFINITY
            };
            let on_edge = self.lights_between(e, after, before);
            lights.extend(on_edge.map(|m| (ranges[k].0, m)));
        }
        // `finish` drops double points, and `ends` counts them.
        let mut route = finish(points.clone(), time_s, &marks, &lights);
        let straights = self.straights(&edges, &points, &ends, &route.lights_m);
        route.forks = with_straights(forks, straights);
        route.lanes = self.lane_hints(&edges, &points, &ends);
        Some((route, last))
    }

    /// The traffic lights of an edge from `after` to `before` meters along it, in meters from `after`.
    fn lights_between(&self, e: u32, after: f32, before: f32) -> impl Iterator<Item = f32> + '_ {
        lights_along(&self.graph, e)
            .filter(move |m| (after..=before).contains(m))
            .map(move |m| m - after)
    }

    /// The point range of each part of the route that is not plain road. The
    /// edges on the way into a roundabout of several items, round it and out
    /// of it are one part. `whole` are the edges the route drives from end to end.
    fn marks(
        &self,
        edges: &[u32],
        ranges: &[(usize, usize)],
        whole: std::ops::Range<usize>,
    ) -> Vec<Mark> {
        let g = &self.graph;
        let ring = |k: usize| g.edge(edges[k]).kind == EdgeKind::Ring;
        // The turn that leads onto or off a ring, past any joint of no length.
        // The truck's own edge and the destination's are left out.
        let turn = |mut k: usize, step: isize| -> Option<usize> {
            while k > 0 && k + 1 < edges.len() {
                let edge = g.edge(edges[k]);
                if edge.length_m >= 1.0 {
                    return (edge.kind == EdgeKind::Junction && edge.length_m <= RING_TURN_MAX_M)
                        .then_some(k);
                }
                k = k.checked_add_signed(step)?;
            }
            None
        };

        let mut marks = Vec::new();
        let mut covered = 0;
        let mut k = 0;
        while k < edges.len() {
            if !ring(k) {
                k += 1;
                continue;
            }
            let mut end = k;
            while end + 1 < edges.len() && ring(end + 1) {
                end += 1;
            }
            let lead_in = k.checked_sub(1).and_then(|b| turn(b, -1)).unwrap_or(k);
            let lead_out = turn(end + 1, 1).unwrap_or(end);
            let exit = if end + 1 < edges.len() {
                self.exits_passed(&edges[k..=end])
            } else {
                0
            };
            marks.extend(self.plain_marks(edges, ranges, covered.max(whole.start)..lead_in));
            marks.push(Mark {
                kind: EdgeKind::Roundabout,
                exit,
                first: ranges[lead_in].0,
                last: ranges[lead_out].1,
                crossing: None,
                line: None,
                plain: false,
            });
            covered = lead_out + 1;
            k = end + 1;
        }
        marks.extend(self.plain_marks(edges, ranges, covered.max(whole.start)..whole.end));
        marks
    }

    /// The marks of single edges.
    fn plain_marks<'a>(
        &'a self,
        edges: &'a [u32],
        ranges: &'a [(usize, usize)],
        which: std::ops::Range<usize>,
    ) -> impl Iterator<Item = Mark> + 'a {
        which.filter_map(|k| {
            let edge = self.graph.edge(edges[k]);
            (edge.kind != EdgeKind::Road).then_some(Mark {
                kind: edge.kind,
                exit: edge.exit,
                first: ranges[k].0,
                last: ranges[k].1,
                crossing: self.graph.crossing(edges[k]),
                line: self.graph.line_kind(edges[k]),
                plain: self.plain[edges[k] as usize],
            })
        })
    }

    /// How many ways off a ring are passed going along `ring`, the one taken at
    /// its end included.
    fn exits_passed(&self, ring: &[u32]) -> u8 {
        let g = &self.graph;
        let mut count = 0_u8;
        let mut last: Option<[f32; 2]> = None;
        for &e in ring {
            let v = g.edge(e).to;
            let off = g.edges_from(v).any(|o| g.edge(o).kind != EdgeKind::Ring);
            let at = g.vertex(v);
            if off && last.is_none_or(|p| dist(p, at) > SAME_EXIT_M) {
                count = count.saturating_add(1);
                last = Some(at);
            }
        }
        count
    }
}

/// A truck no farther into a junction than this has not chosen its way through.
const MOUTH_M: f32 = 5.0;
/// A vehicle this near a road that runs over a yard is on that road.
const ON_ROAD_M: f32 = 8.0;
/// A leg that cannot begin where the last one ended begins on a road this near.
const LEAVE_REACH_M: f32 = 150.0;
/// Ferry and train lines this close to one another are at one pier.
const SAME_PIER_M: f32 = 10.0;
/// A turn onto or off a ring is at most this long.
const RING_TURN_MAX_M: f32 = 60.0;
/// Ways off a ring closer than this are one exit.
const SAME_EXIT_M: f32 = 5.0;

/// The traffic lights of an edge, in meters along it.
fn lights_along(graph: &RouteGraph, e: u32) -> impl Iterator<Item = f32> + '_ {
    let shape = graph.shape(e);
    (graph.lights(e)).map(|point| crate::graph::polyline_length(&shape[..=point as usize]))
}

/// Leaves one of the lights that are one stop, of `lights_m` in order along a way.
fn one_light_a_stop(lights_m: &mut Vec<f32>) {
    lights_m.dedup_by(|next, kept| *next - *kept < SAME_LIGHT_M);
}

/// The shape points strictly between `a` and `b` meters along it.
fn slice_between(shape: &[[f32; 2]], a: f32, b: f32) -> Vec<[f32; 2]> {
    let mut out = Vec::new();
    let mut at = 0.0_f32;
    for w in shape.windows(2) {
        at += dist(w[0], w[1]);
        if at > a && at < b {
            out.push(w[1]);
        }
    }
    out
}

/// The splits of a route and the crossings it goes straight over, in order. A
/// crossing beside a split says less than the split does.
fn with_straights(mut forks: Vec<Fork>, straights: Vec<Fork>) -> Vec<Fork> {
    let splits = forks.len();
    for straight in straights {
        let beside = |fork: &Fork| (fork.at_m - straight.at_m).abs() < SAME_CHOICE_M;
        if !forks[..splits].iter().any(beside) {
            forks.push(straight);
        }
    }
    forks.sort_by(|a, b| a.at_m.total_cmp(&b.at_m));
    forks
}

/// A road that bends this much is told of even where it is the only way.
pub(crate) const CORNER_DEG: f32 = 60.0;

/// Junctions this close are one crossing, as long as it reaches no farther than
/// [`CROSSING_REACH_M`]: a road with two carriageways is two of them. The app
/// finds the turns by the same two.
pub(crate) const CROSSING_GAP_M: f32 = 30.0;
pub(crate) const CROSSING_REACH_M: f32 = 60.0;

/// A split and a crossing this close are one choice.
const SAME_CHOICE_M: f32 = 100.0;

/// Traffic lights this close on the way are one stop: a big crossing has more than one signal.
const SAME_LIGHT_M: f32 = 30.0;

/// `marks` without the crossings that are junctions in name only all through and
/// no more than a bend. One with a real junction in it is kept whole, as the way
/// in and the way out are both needed to tell which way the route turns, and so
/// is a corner or a turn round.
fn with_choice<'a>(marks: &'a [Mark], line: &Line) -> Vec<&'a Mark> {
    let along = &line.along;
    let mut kept: Vec<&Mark> = Vec::with_capacity(marks.len());
    // Where the crossing at the end of `kept` begins, in meters and in `kept`.
    let mut crossing: Option<(f32, usize)> = None;
    let drop_plain = |kept: &mut Vec<&Mark>, first: usize| {
        let Some((start, end)) = kept.get(first).zip(kept.last()) else {
            return;
        };
        let bend = bend_over(line, along[start.first], along[end.last]);
        if bend.abs() < CORNER_DEG && kept[first..].iter().all(|mark| mark.plain) {
            kept.truncate(first);
        }
    };
    for mark in marks {
        let (from, to) = (along[mark.first], along[mark.last]);
        let joins = mark.kind == EdgeKind::Junction
            && crossing.is_some_and(|(start, _)| {
                let end = kept.last().map_or(start, |last| along[last.last]);
                from - end <= CROSSING_GAP_M && to - start <= CROSSING_REACH_M
            });
        if !joins {
            if let Some((_, first)) = crossing.take() {
                drop_plain(&mut kept, first);
            }
            if mark.kind == EdgeKind::Junction {
                crossing = Some((from, kept.len()));
            }
        }
        kept.push(mark);
    }
    if let Some((_, first)) = crossing {
        drop_plain(&mut kept, first);
    }
    kept
}

fn finish(
    mut points: Vec<[f32; 2]>,
    time_s: f32,
    marks: &[Mark],
    lights: &[(usize, f32)],
) -> Route {
    // Meters along the route at each point, before the duplicates go: they
    // are less than a centimeter apart, so the distances stay the same.
    let line = Line::new(&points);
    let along = &line.along;
    let stretches = with_choice(marks, &line)
        .into_iter()
        .map(|mark| Stretch {
            kind: mark.kind,
            exit: mark.exit,
            from_m: along[mark.first],
            to_m: along[mark.last],
            crossing: mark.crossing,
            line: mark.line,
        })
        .collect();
    let mut lights_m: Vec<f32> = lights.iter().map(|&(i, m)| along[i] + m).collect();
    one_light_a_stop(&mut lights_m);
    points.dedup_by(|a, b| dist(*a, *b) < 0.01);
    let length_m = crate::graph::polyline_length(&points);
    Route {
        points,
        length_m,
        time_s,
        stretches,
        forks: Vec::new(),
        lights_m,
        lanes: Vec::new(),
    }
}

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
