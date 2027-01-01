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
mod spatial;

use map_route::RouteGraph;
use map_tiles::simplify;
use scs_world::{Library, Sectors};

use items::Items;
use network::Network;

pub use ferry::ferry_curve;
pub(crate) use roads::drawn_class;

/// What was read and what was left out, for the build's log.
#[derive(Debug, Default)]
pub struct RouteStats {
    pub roads: usize,
    pub one_way_roads: usize,
    pub roads_skipped: usize,
    /// Roads the game keeps the player's trucks off, and its buses.
    pub roads_closed_to_trucks: usize,
    pub roads_closed_to_buses: usize,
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

    let mut network = Network::new(sectors, &items.at_node, &items.hidden);
    network.add_items(items.pending);
    network.add_yards(items.yards, &mut stats);
    let nodes = spatial::RoadNodes::new(sectors, network.nodes());
    let terminals = ferry::terminals(&network, sectors, &nodes, &items.piers, &mut stats);
    // Before the lines, so that it sees the roads and junctions alone.
    stats.rings = network.graph.mark_rings();
    ferry::add_lines(&mut network, library, &terminals, &mut stats);
    network.add_places(sectors, &nodes, &items.company_yards, &mut stats);
    drop(nodes);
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
        let (library, sectors) = depot_map(spawns);
        build(&library, &sectors, "map").0
    }

    fn node(uid: u64, x: f64, z: f64) -> (u64, Node) {
        let node = Node {
            uid,
            position: [x, 0.0, z],
            rotation: [1.0, 0.0, 0.0, 0.0],
            flags: 0,
        };
        (uid, node)
    }

    #[test]
    fn nearby_nodes_keep_uid_order_and_both_edges_of_the_search() {
        let mut sectors = Sectors::default();
        sectors.nodes.extend([
            node(1, 0.0, -100.0),
            node(2, -200.0, -100.0),
            node(3, -100.0, -200.0),
            node(4, -100.0, 0.0),
            node(5, -200.01, -100.0),
            node(6, -100.0, 0.01),
            node(7, 0.0, -100.0),
        ]);
        let nodes = super::spatial::RoadNodes::new(&sectors, 1..=8);
        let nearby = nodes.near([-100.0, -100.0], 100.0);
        assert_eq!(
            nearby.iter().map(|n| n.0).collect::<Vec<_>>(),
            [1, 2, 3, 4, 7]
        );
    }

    #[test]
    fn loading_points_find_each_area_once_in_map_order() {
        let mut sectors = Sectors::default();
        for (i, (lo, hi)) in [
            (-300.0, 20.0),
            (-1e6, 1e6),
            (-500.0, -300.0),
            (800.0, 900.0),
        ]
        .into_iter()
        .enumerate()
        {
            let uid = 4 * i as u64;
            sectors.nodes.extend([
                node(uid, 0.0, lo),
                node(uid + 1, 0.0, hi),
                node(uid + 2, 20.0, hi),
            ]);
            sectors.map_areas.push(scs_world::PlacedMapArea {
                nodes: (uid..uid + 4).collect(),
                color: 0,
                flags: 0,
                hidden: false,
            });
        }
        let index = super::spatial::DrawnAreas::new(&sectors);
        assert_eq!(
            index.candidates(&[[1.0, 0.0], [1.0, -300.0], [2.0, -300.0]]),
            [0, 1, 2]
        );
        assert!(index.candidates(&[]).is_empty());
    }

    fn hidden_road(start_node: u64, end_node: u64) -> (scs_map::RoadItem, bool, [f32; 3]) {
        let road = scs_map::RoadItem {
            look: 0,
            start_node,
            end_node,
            secret: false,
            variants: [0; 2],
        };
        // Hidden, so that it needs no look.
        (road, true, [0.0; 3])
    }

    fn depot_map(spawns: bool) -> (Library, Sectors) {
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
        sectors
            .nodes
            .extend([node(10, -200.0, 0.0), node(11, 0.0, 0.0)]);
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
        sectors.roads.push(hidden_road(10, 11));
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
        (library, sectors)
    }

    #[test]
    fn a_road_is_closed_to_the_vehicles_its_nodes_keep_off_it() {
        let (library, mut sectors) = depot_map(true);
        // The roads 10 to 11 and 11 to 12, the first closed to trucks.
        sectors.nodes.extend([node(12, 0.0, 200.0)]);
        sectors.roads.push(hidden_road(11, 12));
        let mut flag = |uid: u64, flags: u32| {
            sectors.nodes.get_mut(&uid).expect("a node").flags = flags;
        };
        flag(10, 0x0000_0025);
        flag(11, 0x1000_0005);
        let (graph, stats) = build(&library, &sectors, "map");
        assert_eq!(stats.roads_closed_to_trucks, 1);
        assert_eq!(stats.roads_closed_to_buses, 0);
        let truck = map_route::Vehicle::Truck.bit();
        let (mut closed, mut open) = (0, 0);
        for e in 0..graph.edge_count() as u32 {
            let edge = graph.edge(e);
            if edge.length_m < 1.0 {
                assert_eq!(graph.closed_to(e), 0, "a joint or a turn round");
                continue;
            }
            let ends = [edge.from, edge.to].map(|v| graph.vertex(v));
            if ends.contains(&[-200.0, 0.0]) {
                assert_eq!(graph.closed_to(e), truck);
                closed += 1;
            } else {
                assert_eq!(graph.closed_to(e), 0);
                open += 1;
            }
        }
        assert_eq!((closed, open), (2, 2), "both ways");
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
    fn a_yard_that_nothing_meets_has_its_gate_where_the_nearest_road_ends() {
        let build_with_road_to = |x: f64| {
            let (library, mut sectors) = depot_map(true);
            sectors.nodes.extend([node(12, x, 0.0)]);
            sectors.roads[0] = hidden_road(10, 12);
            build(&library, &sectors, "map").0
        };
        let graph = build_with_road_to(-40.0);
        assert_eq!(graph.find_place(7, COMPANY), Some([-40.0, 0.0]));
        let [yard] = graph.yards() else {
            panic!("{:?}", graph.yards());
        };
        assert!(yard.contains([90.0, 40.0]));
        assert!(!yard.gates.is_empty());
        assert!((yard.gates.iter()).all(|&gate| graph.vertex(gate) == [-40.0, 0.0]));

        let graph = build_with_road_to(-120.0);
        assert_eq!(graph.find_place(7, COMPANY), Some([95.0, 30.0]), "too far");
        assert!(graph.yards().is_empty());
    }

    /// A road the game's map does not show is often closed, so its gate is not the one to come or go by.
    #[test]
    fn a_gate_on_a_road_the_map_shows_comes_before_a_nearer_one_on_a_hidden_road() {
        let with_east_gate = |shown: bool| {
            let (mut library, mut sectors) = depot_map(true);
            let lanes = || vec!["traffic_lane.road.local".to_owned()];
            let look = scs_map::RoadLook {
                name: "look5".into(),
                token: 5,
                title: None,
                lanes_left: lanes(),
                lanes_right: lanes(),
                size_left: None,
                size_right: None,
                offset: 0.0,
            };
            library.looks.insert(5, look);
            let descriptor = library.descriptors.get_mut(&1).expect("the depot");
            descriptor.nodes.push(scs_map::PrefabNode {
                position: [100.0, 0.0],
                direction: [1.0, 0.0],
                lanes: 0,
            });
            descriptor.node_lanes.push(NodeLanes::default());
            sectors
                .nodes
                .extend([node(12, 100.0, 0.0), node(13, 300.0, 0.0)]);
            sectors.prefabs[0].nodes = vec![11, 12];
            let (mut road, _, middle) = hidden_road(13, 12);
            road.look = 5;
            sectors.roads.push((road, !shown, middle));
            // Nearest to the gate in the west, on the hidden road.
            sectors.companies[0].position = [5.0, 0.0, 30.0];
            build(&library, &sectors, "map").0
        };
        let graph = with_east_gate(true);
        assert_eq!(graph.find_place(7, COMPANY), Some([100.0, 0.0]));
        let yard = &graph.yards()[0];
        assert!((yard.gates.iter()).all(|&gate| graph.vertex(gate) == [100.0, 0.0]));

        // With nothing but hidden roads, the nearest is as good as any.
        let graph = with_east_gate(false);
        assert_eq!(graph.find_place(7, COMPANY), Some([0.0, 0.0]));
        assert_eq!(graph.yards()[0].gates.len(), 2);
    }

    /// A company whose prefab is a small entrance, its ground drawn on the map behind it.
    #[test]
    fn a_yard_behind_its_entrance_is_the_ground_its_loading_points_are_on() {
        let (library, mut sectors) = depot_map(false);
        let corners = [(100.0, -50.0), (250.0, -50.0), (250.0, 50.0), (100.0, 50.0)];
        let ring = (20..).zip(corners);
        sectors
            .nodes
            .extend(ring.map(|(uid, (x, z))| node(uid, x, z)));
        sectors.map_areas.push(scs_world::PlacedMapArea {
            nodes: (20..24).collect(),
            color: 0,
            flags: 0,
            hidden: false,
        });
        sectors.nodes.extend([node(40, 200.0, 10.0)]);
        sectors.companies[0].nodes = vec![(40, 0xF1)];
        let graph = build(&library, &sectors, "map").0;
        let place = graph.find_place(7, COMPANY).expect("the company");
        assert_eq!(place, [0.0, 0.0]);
        let router = map_route::Router::new(graph);
        assert!(router.snap_gate_at([200.0, 10.0], place).is_some());
        assert_eq!(router.snap_gate_at([300.0, 10.0], place), None);
    }

    /// A company whose prefab is 10 m of a road that goes on, its ground drawn on the map beside it.
    #[test]
    fn a_yard_with_lanes_is_the_ground_its_loading_points_are_on() {
        let (mut library, mut sectors) = depot_map(false);
        let descriptor = library.descriptors.get_mut(&1).expect("the depot");
        descriptor.map_points.clear();
        descriptor.nodes[0].direction = [-1.0, 0.0];
        descriptor.nodes.push(scs_map::PrefabNode {
            position: [10.0, 0.0],
            direction: [1.0, 0.0],
            lanes: 0,
        });
        descriptor.node_lanes.clear();
        for (i, (from, to)) in (0..).zip([(0.0, 10.0), (10.0, 0.0)]) {
            descriptor.curves.push(scs_map::NavCurve {
                start: [from, 0.0],
                end: [to, 0.0],
                start_rotation: [1.0, 0.0, 0.0, 0.0],
                end_rotation: [1.0, 0.0, 0.0, 0.0],
                length: 10.0,
                next: Vec::new(),
                flags: 0,
                semaphore: None,
            });
            descriptor.node_lanes.push(NodeLanes {
                inputs: vec![i],
                outputs: vec![1 - i],
            });
        }
        sectors
            .nodes
            .extend([node(12, 10.0, 0.0), node(13, 300.0, 0.0)]);
        sectors.prefabs[0].nodes = vec![11, 12];
        sectors.roads.push(hidden_road(12, 13));
        // The ground of the company, and that of a neighbour.
        for (first, x) in [(20, 0.0), (30, 200.0)] {
            let corners = [(x, 5.0), (x + 100.0, 5.0), (x + 100.0, 80.0), (x, 80.0)];
            let ring = (first..).zip(corners);
            sectors
                .nodes
                .extend(ring.map(|(uid, (x, z))| node(uid, x, z)));
            sectors.map_areas.push(scs_world::PlacedMapArea {
                nodes: (first..first + 4).collect(),
                color: 0,
                flags: 0,
                hidden: false,
            });
        }
        sectors.nodes.extend([node(40, 60.0, 50.0)]);
        // The site, where the logo is, is across the road.
        sectors.companies[0].position = [5.0, 0.0, -60.0];
        sectors.companies[0].nodes = vec![(40, 0xF1)];

        let (graph, stats) = build(&library, &sectors, "map");
        assert_eq!((stats.companies, stats.companies_by_gate), (2, 1));
        let place = graph.find_place(7, COMPANY).expect("the company");
        assert_eq!(place[1], 0.0, "{place:?}");
        let [yard] = graph.yards() else {
            panic!("{:?}", graph.yards());
        };
        assert!(yard.contains([60.0, 50.0]) && !yard.contains([260.0, 50.0]));

        // Standing by the load, the truck is there; the road goes on both ways from the gate.
        let router = map_route::Router::new(graph);
        let gate = router.snap_gate_at([60.0, 50.0], place).expect("its gate");
        for (target, length) in [(place, 0.0), ([-200.0, 0.0], 200.0), ([300.0, 0.0], 300.0)] {
            let route = router
                .route_near(gate, target, 1500.0, 3.0, map_route::RouteMode::Best)
                .expect("a route");
            // The roads are curved: their ends face north.
            let longest = length * 1.2 + 10.0;
            assert!(
                (length - 11.0..=longest).contains(&route.length_m),
                "{target:?}: {}",
                route.length_m
            );
        }
        assert_eq!(router.snap_gate_at([260.0, 50.0], place), None);
    }

    #[test]
    fn ground_where_no_truck_stops_is_no_yard() {
        assert!(depot(false).yards().is_empty());
    }
}
