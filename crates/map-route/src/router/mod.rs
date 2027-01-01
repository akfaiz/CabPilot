//! Snapping a position to a road, and routes over the graph.

mod mode;
mod route;
mod search;
mod snap;

use std::collections::HashSet;

use crate::graph::{EdgeKind, RouteGraph, TURN_ROUND_S};
use crate::straight::plain_junctions;

pub use mode::{Drive, FASTEST_MPS, RouteMode};
pub(crate) use route::{CORNER_DEG, CROSSING_GAP_M, CROSSING_REACH_M, on_train};
pub use route::{Fork, Route, Side, Stretch};
pub use search::Reach;
pub use snap::{Snap, SnapOptions};

/// A graph with a spatial index.
#[derive(Debug)]
pub struct Router {
    graph: RouteGraph,
    cells: snap::Cells,
    /// The edges that are a junction in name only, see [`plain_junctions`].
    plain: Vec<bool>,
    /// How many times traffic waits at a light along each edge.
    lights: Vec<u8>,
    /// The vehicles kept off each edge, see [`RouteGraph::closed_to`].
    closed: Vec<u8>,
    /// The vertices at the gates of the yards, for traffic that leaves and that comes.
    gates: HashSet<u32>,
}

impl Router {
    pub fn new(mut graph: RouteGraph) -> Self {
        // The file can say 0, and a route would turn round for free.
        let edges = graph.edges.iter_mut();
        for edge in edges.filter(|edge| edge.kind == EdgeKind::UTurn) {
            edge.cost_s = edge.cost_s.max(TURN_ROUND_S);
        }
        let cells = snap::index(&graph);
        let plain = plain_junctions(&graph);
        let lights = (0..graph.edge_count() as u32)
            .map(|e| {
                let mut at: Vec<f32> = route::lights_along(&graph, e).collect();
                route::one_light_a_stop(&mut at);
                at.len().min(usize::from(u8::MAX)) as u8
            })
            .collect();
        let closed = (0..graph.edge_count() as u32)
            .map(|e| graph.closed_to(e))
            .collect();
        let mut gates: HashSet<u32> = (graph.yards.iter())
            .flat_map(|yard| yard.gates.iter().copied())
            .collect();
        let rounds = graph.edges.iter().filter(|e| e.kind == EdgeKind::UTurn);
        let coming: Vec<u32> = rounds
            .filter(|e| gates.contains(&e.to))
            .map(|e| e.from)
            .collect();
        gates.extend(coming);
        Self {
            graph,
            cells,
            plain,
            lights,
            closed,
            gates,
        }
    }

    pub fn graph(&self) -> &RouteGraph {
        &self.graph
    }

    /// Whether edge `e` is a junction in name only.
    pub(crate) fn is_plain(&self, e: u32) -> bool {
        self.plain[e as usize]
    }

    /// Whether vertex `v` is at the gate of a yard.
    pub(crate) fn is_gate(&self, v: u32) -> bool {
        self.gates.contains(&v)
    }
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
