//! Which road a position is on.

use std::collections::{HashMap, HashSet};

use super::{Router, dist};
use crate::graph::RouteGraph;

/// Side of a cell of the index in meters.
const CELL_M: f32 = 128.0;
/// How many vertices a road must lead to for a vehicle on it to get anywhere.
const OPEN_VERTICES: usize = 1000;
/// A vehicle this near a road that runs over a yard is on that road.
const ON_ROAD_M: f32 = 8.0;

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

/// Segments `(edge, first point)` of the graph by cell.
pub(super) type Cells = HashMap<(i32, i32), Vec<(u32, u32)>>;

pub(super) fn index(graph: &RouteGraph) -> Cells {
    let mut cells: Cells = HashMap::new();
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
    cells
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

impl Router {
    /// Every edge segment within `radius_m` of `p`, nearest first, with its snap.
    pub(super) fn candidates(&self, p: [f32; 2], radius_m: f32) -> Vec<(Snap, [f32; 2])> {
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

    /// The gate at `place` of the yard a vehicle at `p` stands in. `None` when it is in no yard with a gate there.
    pub fn snap_gate_at(&self, p: [f32; 2], place: [f32; 2]) -> Option<Snap> {
        let yards = self.graph.yards().iter().filter(|yard| yard.contains(p));
        yards
            .flat_map(|yard| &yard.gates)
            .filter(|&&gate| dist(self.graph.vertex(gate), place) < 1.0)
            .flat_map(|&gate| self.graph.edges_from(gate))
            .map(|edge| Snap {
                edge,
                offset_m: 0.0,
                point: self.graph.shape(edge)[0],
                distance_m: dist(p, place),
            })
            .next()
    }

    /// How much of its edge is still ahead of a vehicle at `snap`, from 0 to 1.
    pub(super) fn after(&self, snap: &Snap) -> f32 {
        let length_m = self.graph.edge(snap.edge).length_m;
        if length_m <= 0.0 {
            0.0
        } else {
            (length_m - snap.offset_m).max(0.0) / length_m
        }
    }

    /// How much of its edge lies before `snap`, from 0 to 1.
    pub(super) fn before(&self, snap: &Snap) -> f32 {
        let length_m = self.graph.edge(snap.edge).length_m;
        if length_m <= 0.0 {
            0.0
        } else {
            snap.offset_m.min(length_m) / length_m
        }
    }
}
