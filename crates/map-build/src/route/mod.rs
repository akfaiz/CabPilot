//! The route graph of a map: which way traffic can drive.
//!
//! Roads are edges between their two nodes, both ways unless the road's look
//! has lanes on one side only. A prefab (a junction, ramp or roundabout) is
//! read through its navigation curves, the lanes the game's own traffic
//! follows: from each node traffic can enter, the cheapest lane path to every
//! other node it can leave through becomes one edge. That keeps turns the game
//! forbids out of the graph, and the direction of one-way ramps right.
//!
//! Where two items meet at a node there is one vertex per direction, so
//! traffic cannot turn round on the spot; where three or more meet, each pair
//! is joined by an edge of no length, again never an item with itself. Only
//! where a road ends in nothing can traffic turn round, for `map_route::TURN_ROUND_S`.
//!
//! Most depots, garages, dealers and repair shops have no lanes, so no edges:
//! they are kept as yards, their ground and the vertices their gates lead to.

mod ferry;
mod items;
mod junction;
mod network;
mod roads;

use map_route::RouteGraph;
use map_tiles::simplify;
use scs_world::{Library, Sectors};

use items::Items;
use network::Network;

pub use ferry::ferry_curve;
pub(crate) use roads::drawn_class;

/// Hidden roads are real roads the game's map leaves out; they are driven
/// only when it saves a lot.
const HIDDEN_PENALTY: f32 = 2.5;

/// What was read and what was left out, for the build's log.
#[derive(Debug, Default)]
pub struct RouteStats {
    pub roads: usize,
    pub one_way_roads: usize,
    pub roads_skipped: usize,
    pub prefabs: usize,
    pub prefab_turns: usize,
    /// Ways through a prefab that have a traffic light.
    pub turns_with_lights: usize,
    /// Ways through a junction or roundabout that begin with more than one lane, each with where it leads.
    pub turns_with_lanes: usize,
    /// Roads left out because all their lanes are railway or tramway (counted in `roads_skipped` too).
    pub rails_skipped: usize,
    /// Roads whose speed is the game's limit for trucks in their country, and those that fell back to the class speeds.
    pub roads_with_limit: usize,
    pub roads_without_limit: usize,
    /// Why a road has no limit: what was missing, with how many roads.
    pub limit_missing: std::collections::BTreeMap<&'static str, usize>,
    /// Prefabs that are roundabouts, and how many of their turns got an exit number.
    pub roundabouts: usize,
    pub roundabout_turns_numbered: usize,
    pub prefabs_without_lanes: usize,
    pub prefabs_skipped: usize,
    pub vertices: usize,
    pub places: usize,
    pub edges: usize,
    /// One-way roads checked against the lanes of the prefab at an end, and how many agreed.
    pub direction_checked: usize,
    pub direction_agreed: usize,
    /// Roundabouts built out of several items, found by their shape.
    pub rings: usize,
    /// Ferry and train lines that became edges, and terminals that are on the road network.
    pub ferry_lines: usize,
    pub ferry_terminals: usize,
    /// Terminals that had to be joined to the nearest node, not their own.
    pub ferry_terminals_snapped: usize,
    /// Terminals joined to the road by the pier they stand on.
    pub ferry_terminals_on_pier: usize,
    /// Yards without lanes that a road leads to.
    pub yards: usize,
    /// Company sites, and those a route leads to by a gate of their yard.
    pub companies: usize,
    pub companies_by_gate: usize,
    /// Coach stations of cities and the stops of tourist jobs.
    pub coach_stops: usize,
}

impl RouteStats {
    fn count_limit(&mut self, limit: Result<f32, &'static str>) {
        match limit {
            Ok(_) => self.roads_with_limit += 1,
            Err(why) => {
                self.roads_without_limit += 1;
                *self.limit_missing.entry(why).or_default() += 1;
            }
        }
    }
}

pub fn build(
    library: &Library,
    sectors: &Sectors,
    source_map_id: &str,
) -> (RouteGraph, RouteStats) {
    let mut stats = RouteStats::default();
    let mut items = Items::default();
    items.read_prefabs(library, sectors, &mut stats);
    items.read_roads(library, sectors, &mut stats);

    let mut network = Network::new(sectors, &items.at_node);
    network.add_items(items.pending);
    network.add_yards(items.yards, &mut stats);
    let terminals = ferry::terminals(&network, sectors, &items.piers, &mut stats);
    // Before the lines, so that it sees the roads and junctions alone.
    stats.rings = network.graph.mark_rings();
    ferry::add_lines(&mut network, library, &terminals, &mut stats);
    network.add_places(sectors, &items.without_lanes, &mut stats);
    network.add_names(library, sectors);
    network.add_stops(library, sectors, &mut stats);

    let graph = network.graph;
    stats.vertices = graph.vertex_count();
    stats.edges = graph.edge_count();
    (graph.finish(source_map_id), stats)
}

fn point(p: [f64; 2]) -> [f32; 2] {
    [p[0] as f32, p[1] as f32]
}

/// Fewest points that keep a shape within this many meters of the original.
const SHAPE_TOLERANCE_M: f64 = 0.3;

fn thin(points: &[[f64; 2]]) -> Vec<[f32; 2]> {
    simplify(points, SHAPE_TOLERANCE_M)
        .into_iter()
        .map(point)
        .collect()
}

#[cfg(test)]
mod tests {
    use map_route::RouteGraph;
    use scs_map::{Node, NodeLanes, PrefabDescriptor};
    use scs_world::{Library, PlacedPrefab, Sectors};

    use super::build;

    const COMPANY: u64 = 1000;

    /// A depot 100 m square with a building on it and no lanes, its gate where a road from the west ends.
    fn depot(spawns: bool) -> RouteGraph {
        let mut bytes = vec![0_u8; 0x60];
        bytes[0] = 25;
        let mut descriptor = PrefabDescriptor::parse(&bytes).expect("an empty descriptor");
        descriptor.nodes.push(scs_map::PrefabNode {
            position: [0.0, 0.0],
            direction: [0.0, -1.0],
            lanes: 0,
        });
        descriptor.node_lanes.push(NodeLanes::default());
        let building = [[40.0, -10.0], [60.0, -10.0], [60.0, 10.0], [40.0, 10.0]];
        let ground = [[0.0, -50.0], [100.0, -50.0], [100.0, 50.0], [0.0, 50.0]];
        for ring in [building, ground] {
            let first = descriptor.map_points.len() as u32;
            for (i, position) in (0..4).zip(ring) {
                descriptor.map_points.push(scs_map::MapPoint {
                    position,
                    neighbours: vec![first + (i + 1) % 4, first + (i + 3) % 4],
                    hidden: false,
                    lane_type: scs_map::LANE_TYPE_AREA,
                    color_flags: 2,
                });
            }
        }
        if spawns {
            descriptor.spawn_points.push(scs_map::SpawnPoint {
                position: [50.0, 20.0],
                kind: scs_map::SPAWN_COMPANY,
            });
        }
        let mut library = Library::default();
        library.descriptors.insert(1, descriptor);
        let mut sectors = Sectors::default();
        for (uid, x) in [(10, -200.0), (11, 0.0)] {
            let node = Node {
                uid,
                position: [x, 0.0, 0.0],
                rotation: [1.0, 0.0, 0.0, 0.0],
                flags: 0,
            };
            sectors.nodes.insert(uid, node);
        }
        sectors.prefabs.push(PlacedPrefab {
            uid: 0,
            token: 1,
            nodes: vec![11],
            origin: 0,
            hidden: false,
            secret: false,
            semaphores: false,
            semaphore_profile: 0,
            position: [0.0; 3],
        });
        let road = scs_map::RoadItem {
            look: 0,
            start_node: 10,
            end_node: 11,
            secret: false,
            variants: [0; 2],
        };
        // Hidden, so that it needs no look.
        sectors.roads.push((road, true, [0.0; 3]));
        // Two companies at the far end of the ground, the second without a yard on the map.
        for (token, prefab) in [(COMPANY, 0), (COMPANY + 1, 404)] {
            sectors.companies.push(scs_world::PlacedCompany {
                city: 7,
                token,
                prefab,
                position: [95.0, 0.0, 30.0],
                nodes: Vec::new(),
            });
        }
        build(&library, &sectors, "map").0
    }

    #[test]
    fn a_depot_without_lanes_is_a_yard_with_a_gate_to_the_road() {
        let graph = depot(true);
        let [yard] = graph.yards() else {
            panic!("{:?}", graph.yards());
        };
        assert!(yard.contains([90.0, 40.0]) && yard.contains([50.0, 0.0]));
        assert!(!yard.contains([-10.0, 0.0]) && !yard.contains([110.0, 0.0]));
        let [gate] = yard.gates[..] else {
            panic!("{:?}", yard.gates);
        };
        assert_eq!(graph.vertex(gate), [0.0, 0.0]);
        let ways: Vec<u32> = graph.edges_from(gate).collect();
        let [way] = ways[..] else {
            panic!("{ways:?}");
        };
        assert_eq!(graph.shape(way).last(), Some(&[-200.0, 0.0]));
    }

    #[test]
    fn a_company_is_reached_by_the_gate_of_its_yard() {
        let graph = depot(true);
        assert_eq!(graph.find_place(7, COMPANY), Some([0.0, 0.0]));
        assert_eq!(
            graph.find_place(7, COMPANY + 1),
            Some([95.0, 30.0]),
            "no yard is known: the site itself"
        );

        // From the road the way ends at the gate; from inside the yard there is none left to drive.
        let gate = [0.0, 0.0];
        let router = map_route::Router::new(graph);
        let road = map_route::SnapOptions {
            // The road is curved: its ends face north.
            radius_m: 100.0,
            heading: Some([1.0, 0.0]),
        };
        let from = router.snap([-100.0, 0.0], road).unwrap();
        let route = router
            .route_near(from, gate, 1500.0, 3.0, map_route::RouteMode::Best)
            .unwrap();
        assert_eq!(route.points.last(), Some(&gate));
        assert!(route.length_m > 50.0, "{}", route.length_m);
        // As `snap_yard_gate` starts it, which needs a longer road to lead out.
        let way = router.graph().yards()[0].gates[0];
        let inside = map_route::Snap {
            edge: router.graph().edges_from(way).next().unwrap(),
            offset_m: 0.0,
            point: gate,
            distance_m: 99.6,
        };
        let left = router
            .route_near(inside, gate, 1500.0, 3.0, map_route::RouteMode::Best)
            .unwrap();
        assert!(left.length_m.abs() < 0.01, "{}", left.length_m);
    }

    #[test]
    fn ground_where_no_truck_stops_is_no_yard() {
        assert!(depot(false).yards().is_empty());
    }
}
