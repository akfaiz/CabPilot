//! Routing on small graphs built by hand, the file format and following a route.

use map_route::{
    Crossing, Drive, EdgeKind, FormatError, FoundKind, GraphBuilder, Guide, HEAD_BYTES,
    HIDDEN_PENALTY, Lane, Lanes, LineKind, MAGIC, PlaceIndex, PoiKind, Reach, RoadClass, Route,
    RouteGraph, RouteMode, Router, SERVICE_PENALTY, Side, SnapOptions, StopKind, Vehicle, Way,
    peek_source_map_id, simplify, simplify_keeping,
};

const SPEED: f32 = 10.0;

/// Adds both directions between two vertices as straight shapes.
fn two_way(b: &mut GraphBuilder, a: u32, c: u32, pa: [f32; 2], pc: [f32; 2]) {
    assert!(b.add_edge(a, c, vec![pa, pc], SPEED, 1.0));
    assert!(b.add_edge(c, a, vec![pc, pa], SPEED, 1.0));
}

/// A square of side 100 m: corners 0 (0,0), 1 (100,0), 2 (100,100), 3 (0,100),
/// two-way on three sides; the fourth side (3 to 0) runs one way, 3 to 0.
fn square() -> RouteGraph {
    let mut b = GraphBuilder::new();
    let p = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
    let v: Vec<u32> = p.iter().map(|&q| b.add_vertex(q)).collect();
    two_way(&mut b, v[0], v[1], p[0], p[1]);
    two_way(&mut b, v[1], v[2], p[1], p[2]);
    two_way(&mut b, v[2], v[3], p[2], p[3]);
    assert!(b.add_edge(v[3], v[0], vec![p[3], p[0]], SPEED, 1.0));
    b.finish("test-map")
}

fn at(router: &Router, p: [f32; 2]) -> map_route::Snap {
    router
        .snap(p, SnapOptions::anywhere(30.0))
        .expect("on a road")
}

#[test]
fn the_shortest_way_is_taken_and_costs_length_over_speed() {
    let router = Router::new(square());
    // From the middle of 0-1 to the middle of 2-3: via 1 and 2 (the other way
    // around the square is one way the wrong way, but 0-1 start to 3 is allowed:
    // through 0? No: 3 to 0 only runs towards 0).
    let from = router
        .snap(
            [50.0, 0.0],
            SnapOptions {
                radius_m: 10.0,
                heading: Some([1.0, 0.0]),
            },
        )
        .unwrap();
    let to = router.snap_all([50.0, 100.0], 10.0, 1.0);
    let route = router.route(from, &to, RouteMode::Best).expect("a route");
    // 50 to corner 1, 100 up to corner 2, 50 along to the target.
    assert!((route.length_m - 200.0).abs() < 0.1, "{route:?}");
    assert!((route.time_s - 20.0).abs() < 0.1, "{route:?}");
    assert_eq!(route.points.first(), Some(&[50.0, 0.0]));
    assert_eq!(route.points.last(), Some(&[50.0, 100.0]));
}

#[test]
fn a_one_way_edge_is_never_driven_backwards() {
    let router = Router::new(square());
    // Corner 0 to corner 3: the direct side only runs 3 to 0, so the way
    // round through 1 and 2 (300 m) is the only one.
    let from = at(&router, [0.0, 0.0]);
    let from = router
        .snap(
            [2.0, 0.0],
            SnapOptions {
                radius_m: 5.0,
                heading: Some([1.0, 0.0]),
            },
        )
        .unwrap_or(from);
    let to = router.snap_all([0.0, 98.0], 5.0, 1.0);
    let route = router.route(from, &to, RouteMode::Best).expect("a route");
    assert!(route.length_m > 290.0, "went the wrong way: {route:?}");
}

#[test]
fn a_destination_on_a_two_way_road_is_reached_from_either_direction() {
    let router = Router::new(square());
    let from = router
        .snap(
            [50.0, 100.0],
            SnapOptions {
                radius_m: 5.0,
                heading: Some([-1.0, 0.0]),
            },
        )
        .unwrap();
    // Heading west along the top side towards (0, 100); the target is on the
    // right side, behind: the route must turn around via the corners.
    let to = router.snap_all([90.0, 0.0], 5.0, 1.0);
    assert!(to.len() >= 2, "both directions of a two-way road: {to:?}");
    let route = router.route(from, &to, RouteMode::Best).expect("a route");
    assert!(route.length_m > 0.0);
}

#[test]
fn heading_picks_the_direction_and_rejects_the_opposite_one_way() {
    let router = Router::new(square());
    // On the one-way side (3 to 0, running north along x = 0; z grows south),
    // heading south finds no road: the only road there points the other way.
    let against = router.snap(
        [0.0, 50.0],
        SnapOptions {
            radius_m: 5.0,
            heading: Some([0.0, 1.0]),
        },
    );
    assert!(against.is_none());
    let with = router
        .snap(
            [0.0, 50.0],
            SnapOptions {
                radius_m: 5.0,
                heading: Some([0.0, -1.0]),
            },
        )
        .unwrap();
    assert!((with.offset_m - 50.0).abs() < 0.1);
    // Two-way road: heading selects the matching direction.
    let east = router
        .snap(
            [50.0, 1.0],
            SnapOptions {
                radius_m: 5.0,
                heading: Some([1.0, 0.0]),
            },
        )
        .unwrap();
    let west = router
        .snap(
            [50.0, 1.0],
            SnapOptions {
                radius_m: 5.0,
                heading: Some([-1.0, 0.0]),
            },
        )
        .unwrap();
    assert_ne!(east.edge, west.edge);
}

#[test]
fn the_target_ahead_on_the_same_edge_needs_no_graph() {
    let router = Router::new(square());
    let from = router
        .snap(
            [10.0, 0.0],
            SnapOptions {
                radius_m: 5.0,
                heading: Some([1.0, 0.0]),
            },
        )
        .unwrap();
    let to = router.snap_all([80.0, 0.0], 5.0, 1.0);
    let route = router.route(from, &to, RouteMode::Best).unwrap();
    assert!((route.length_m - 70.0).abs() < 0.1, "{route:?}");
    assert!((route.time_s - 7.0).abs() < 0.1);
}

#[test]
fn no_route_between_islands() {
    let mut b = GraphBuilder::new();
    let (a, c) = (b.add_vertex([0.0, 0.0]), b.add_vertex([100.0, 0.0]));
    two_way(&mut b, a, c, [0.0, 0.0], [100.0, 0.0]);
    let (d, e) = (b.add_vertex([0.0, 1000.0]), b.add_vertex([100.0, 1000.0]));
    two_way(&mut b, d, e, [0.0, 1000.0], [100.0, 1000.0]);
    let router = Router::new(b.finish("islands"));
    let from = at(&router, [10.0, 0.0]);
    let to = router.snap_all([10.0, 1000.0], 5.0, 1.0);
    assert!(router.route(from, &to, RouteMode::Best).is_none());
    assert!(router.route(from, &[], RouteMode::Best).is_none());
}

#[test]
fn a_destination_beside_a_road_nothing_connects_to_is_reached_on_the_nearest_road_that_does() {
    let mut b = GraphBuilder::new();
    let points = [[0.0, 0.0], [1000.0, 0.0], [1000.0, 400.0], [1000.0, 460.0]];
    let v: Vec<u32> = points.iter().map(|p| b.add_vertex(*p)).collect();
    two_way(&mut b, v[0], v[1], points[0], points[1]);
    // A piece of road on its own, far north of the first one.
    two_way(&mut b, v[2], v[3], points[2], points[3]);
    let router = Router::new(b.finish("test-map"));
    let from = at(&router, [100.0, 0.0]);

    // Right beside the piece, and then far from every road.
    for target in [[1005.0, 420.0], [700.0, 300.0]] {
        let route = router
            .route_near(from, target, 1500.0, 3.0, RouteMode::Best)
            .unwrap();
        let end = *route.points.last().unwrap();
        assert!(end[1].abs() < 0.1, "{end:?}");
        assert!((end[0] - target[0].min(1000.0)).abs() < 0.1, "{end:?}");
    }
    // No road that can be driven to is near enough.
    assert!(
        router
            .route_near(from, [1005.0, 420.0], 200.0, 3.0, RouteMode::Best)
            .is_none()
    );
}

#[test]
fn a_road_that_leads_nowhere_is_passed_over_for_one_that_leads_out() {
    let mut b = GraphBuilder::new();
    // A long road, and beside its start a piece on its own.
    let v: Vec<u32> = (0..1100)
        .map(|i| b.add_vertex([i as f32 * 10.0, 0.0]))
        .collect();
    for (i, pair) in v.windows(2).enumerate() {
        let (a, c) = ([i as f32 * 10.0, 0.0], [(i + 1) as f32 * 10.0, 0.0]);
        two_way(&mut b, pair[0], pair[1], a, c);
    }
    let (a, c) = ([80.0, 100.0], [120.0, 100.0]);
    let (x, y) = (b.add_vertex(a), b.add_vertex(c));
    two_way(&mut b, x, y, a, c);
    let router = Router::new(b.finish("test-map"));

    let yard = at(&router, [100.0, 100.0]);
    assert!(!router.leads_out(yard));
    let road = router.snap_leading_out([100.0, 100.0], 150.0).unwrap();
    assert!(router.leads_out(road));
    assert!(road.point[1].abs() < 0.1, "{road:?}");
    assert!(router.snap_leading_out([100.0, 100.0], 50.0).is_none());
}

#[test]
fn a_route_through_places_goes_on_from_each_the_way_it_came() {
    let router = Router::new(square());
    let east = SnapOptions {
        radius_m: 10.0,
        heading: Some([1.0, 0.0]),
    };
    let from = router.snap([20.0, 0.0], east).unwrap();
    let targets = [[60.0, 0.0], [100.0, 50.0], [50.0, 100.0]];
    let legs = router
        .route_through(from, &targets, 30.0, 1.0, RouteMode::Best)
        .unwrap();
    let lengths: Vec<f32> = legs.iter().map(|leg| leg.length_m.round()).collect();
    assert_eq!(lengths, [40.0, 90.0, 100.0]);
    // Each begins where the last one ended.
    for pair in legs.windows(2) {
        assert_eq!(pair[0].points.last(), pair[1].points.first());
    }
    let far = [[60.0, 0.0], [5000.0, 0.0]];
    assert!(
        router
            .route_through(from, &far, 30.0, 1.0, RouteMode::Best)
            .is_none()
    );
}

#[test]
fn a_place_at_the_end_of_a_one_way_road_is_left_by_the_nearest_road_that_leads_out() {
    let mut b = GraphBuilder::new();
    let point = |i: u16| [f32::from(i) * 10.0, 0.0];
    let road: Vec<u32> = (0..=1100).map(|i| b.add_vertex(point(i))).collect();
    for i in 0..1100_u16 {
        let (u, v) = (road[usize::from(i)], road[usize::from(i) + 1]);
        two_way(&mut b, u, v, point(i), point(i + 1));
    }
    let end = b.add_vertex([1000.0, 80.0]);
    assert!(b.add_edge(road[100], end, vec![point(100), [1000.0, 80.0]], SPEED, 1.0));
    let router = Router::new(b.finish("spur"));
    let legs = router
        .route_through(
            at(&router, [900.0, 0.0]),
            &[[1000.0, 82.0], [2000.0, 0.0]],
            30.0,
            1.0,
            RouteMode::Best,
        )
        .expect("the way goes on");
    assert_eq!(legs[0].points.last(), Some(&[1000.0, 80.0]));
    assert_eq!(legs[1].points.first(), Some(&[1000.0, 0.0]));
}

#[test]
fn a_penalty_steers_the_route_around_a_road_it_would_rather_avoid() {
    // Two ways from 0 to 3: a short one with a penalty and a longer one without.
    let mut b = GraphBuilder::new();
    let p = [[0.0, 0.0], [50.0, 10.0], [50.0, -60.0], [100.0, 0.0]];
    let v: Vec<u32> = p.iter().map(|&q| b.add_vertex(q)).collect();
    let feeder = b.add_vertex([-50.0, 0.0]);
    assert!(b.add_edge(feeder, v[0], vec![[-50.0, 0.0], p[0]], SPEED, 1.0));
    assert!(b.add_edge(v[0], v[1], vec![p[0], p[1]], SPEED, 10.0));
    assert!(b.add_edge(v[1], v[3], vec![p[1], p[3]], SPEED, 10.0));
    assert!(b.add_edge(v[0], v[2], vec![p[0], p[2]], SPEED, 1.0));
    assert!(b.add_edge(v[2], v[3], vec![p[2], p[3]], SPEED, 1.0));
    let router = Router::new(b.finish("penalty"));
    let from = router
        .snap(
            [-40.0, 0.0],
            SnapOptions {
                radius_m: 5.0,
                heading: None,
            },
        )
        .unwrap();
    let to = router.snap_all([99.0, 0.0], 5.0, 1.0);
    let route = router.route(from, &to, RouteMode::Best).unwrap();
    assert!(route.points.contains(&[50.0, -60.0]), "{route:?}");
}

#[test]
fn builder_refuses_bad_edges() {
    let mut b = GraphBuilder::new();
    let (a, c) = (b.add_vertex([0.0, 0.0]), b.add_vertex([10.0, 0.0]));
    assert!(!b.add_edge(a, a, vec![[0.0, 0.0], [1.0, 0.0]], SPEED, 1.0));
    assert!(!b.add_edge(a, c, vec![[0.0, 0.0]], SPEED, 1.0));
    assert!(!b.add_edge(a, c, vec![[0.0, 0.0], [f32::NAN, 0.0]], SPEED, 1.0));
    assert!(!b.add_edge(a, c, vec![[0.0, 0.0], [1.0, 0.0]], 0.0, 1.0));
    assert!(!b.add_edge(a, 9, vec![[0.0, 0.0], [1.0, 0.0]], SPEED, 1.0));
    assert!(
        b.add_edge(a, c, vec![[0.0, 0.0], [1.0, 0.0]], SPEED, 0.5),
        "a penalty below 1 is raised to 1"
    );
    let graph = b.finish("x");
    assert_eq!(graph.edge_count(), 1);
    assert!(
        (graph.edge(0).cost_s - 1.0).abs() < 1e-4,
        "shape ends are pinned to the vertices: 10 m at 10 m/s"
    );
}

#[test]
fn the_file_round_trips_and_damage_is_refused() {
    let graph = square();
    let bytes = graph.to_bytes();
    assert_eq!(&bytes[..8], MAGIC);
    assert_eq!(RouteGraph::from_bytes(&bytes).unwrap(), graph);
    // The map it belongs to can be read from the head alone.
    assert_eq!(
        peek_source_map_id(&bytes[..bytes.len().min(HEAD_BYTES)]).as_deref(),
        Some("test-map")
    );
    assert_eq!(peek_source_map_id(b"CABROUTE"), None);
    assert_eq!(peek_source_map_id(b"not a graph at all"), None);

    assert_eq!(
        RouteGraph::from_bytes(b"nope").unwrap_err(),
        FormatError::NotAGraph
    );
    let mut other_version = bytes.clone();
    for version in [0, 2, 3] {
        other_version[8] = version;
        assert_eq!(
            RouteGraph::from_bytes(&other_version),
            Err(FormatError::UnsupportedVersion(u32::from(version)))
        );
        assert_eq!(peek_source_map_id(&other_version), None);
    }
    // Every cut-off prefix is refused, none panics.
    for len in 0..bytes.len() {
        assert!(
            RouteGraph::from_bytes(&bytes[..len]).is_err(),
            "prefix {len}"
        );
    }
    // A count far beyond the bytes is refused before anything is allocated.
    let id_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let counts = 16 + id_len;
    let mut huge = bytes.clone();
    huge[counts..counts + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(RouteGraph::from_bytes(&huge).is_err());
    // An edge naming a vertex that does not exist is refused.
    let mut dangling = bytes.clone();
    let edges_at = counts + 12 + graph.vertex_count() * 8;
    dangling[edges_at + 4..edges_at + 8].copy_from_slice(&99_u32.to_le_bytes());
    assert!(matches!(
        RouteGraph::from_bytes(&dangling),
        Err(FormatError::Corrupt(_))
    ));
}

fn straight_route() -> Route {
    Route {
        points: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]],
        length_m: 200.0,
        time_s: 20.0,
        stretches: Vec::new(),
        forks: Vec::new(),
        lights_m: Vec::new(),
        lanes: Vec::new(),
    }
}

#[test]
fn a_guide_counts_down_the_distance_and_time() {
    let mut guide = Guide::new(&straight_route());
    let start = guide.locate([0.0, 0.0]);
    assert!((start.remaining_m - 200.0).abs() < 0.1);
    assert!(!start.arrived);
    let middle = guide.locate([100.0, 0.5]);
    assert!((middle.remaining_m - 100.0).abs() < 1.0, "{middle:?}");
    assert!((middle.remaining_s - 10.0).abs() < 0.5);
    let near_end = guide.locate([100.0, 90.0]);
    assert!(near_end.arrived, "{near_end:?}");
}

#[test]
fn a_guide_notices_leaving_the_route_and_finding_it_again() {
    let mut guide = Guide::new(&straight_route());
    guide.locate([50.0, 0.0]);
    let off = guide.locate([50.0, -300.0]);
    assert!(off.off_route_m > 250.0, "{off:?}");
    assert!(!off.arrived);
    // Back on the road after a jump to the far end of the route.
    let back = guide.locate([100.0, 80.0]);
    assert!(back.off_route_m < 1.0);
    assert!(back.remaining_m < 25.0);
}

#[test]
fn an_empty_route_is_arrived() {
    let mut guide = Guide::new(&Route {
        points: vec![],
        length_m: 0.0,
        time_s: 0.0,
        stretches: Vec::new(),
        forks: Vec::new(),
        lights_m: Vec::new(),
        lanes: Vec::new(),
    });
    assert!(guide.locate([5.0, 5.0]).arrived);
}

#[test]
fn places_are_found_by_name_whatever_the_accents_and_a_city_leads_to_a_depot() {
    let mut b = GraphBuilder::new();
    b.add_place(1, 0, [1000.0, 0.0]);
    // A second center item of the same city: still one city.
    b.add_place(1, 0, [1020.0, 0.0]);
    b.add_place(1, 10, [1100.0, 0.0]);
    b.add_place(1, 11, [3000.0, 0.0]);
    b.add_place(2, 10, [200.0, 0.0]);
    b.add_place(3, 0, [50.0, 0.0]);
    b.name_city(1, "Düsseldorf");
    b.name_city(2, "Łódź");
    b.name_company(10, "Stokes");
    b.name_company(11, "  ");
    let graph = b.finish("map");
    assert!(graph.has_names());
    assert_eq!(RouteGraph::from_bytes(&graph.to_bytes()), Ok(graph.clone()));

    let from = Some([0.0, 0.0]);
    let found = graph.search("dusseldorf", from, 10);
    assert_eq!(found.len(), 2, "the unnamed company is left out");
    assert_eq!((found[0].name, found[0].city), ("Düsseldorf", None));
    assert_eq!(found[0].position, [1100.0, 0.0], "the depot nearest to it");
    assert_eq!(found[0].distance_m, Some(1100.0));
    assert_eq!(
        (found[1].name, found[1].city),
        ("Stokes", Some("Düsseldorf"))
    );

    let stokes = graph.search("  STOKES ", from, 10);
    assert_eq!(stokes[0].city, Some("Łódź"), "the nearest depot first");
    assert_eq!(graph.search("stokes lodz", None, 10).len(), 1);
    assert_eq!(graph.search("stokes", from, 1).len(), 1);
    assert!(graph.search("   ", from, 10).is_empty());
    assert!(graph.search("nowhere", from, 10).is_empty());

    // Without the roads the same is found.
    let index = PlaceIndex::new(graph.clone()).unwrap();
    for query in ["dusseldorf", "stokes", "nowhere"] {
        assert_eq!(index.search(query, from, 10), graph.search(query, from, 10));
    }

    let unnamed = GraphBuilder::new().finish("map");
    assert!(!unnamed.has_names());
    assert!(PlaceIndex::new(unnamed).is_none());
}

#[test]
fn stops_round_trip_and_an_unknown_kind_is_refused() {
    let mut b = GraphBuilder::new();
    let (a, c) = (b.add_vertex([0.0, 0.0]), b.add_vertex([10.0, 0.0]));
    assert!(b.add_edge(a, c, vec![[0.0, 0.0], [10.0, 0.0]], 10.0, 1.0));
    b.add_stop(StopKind::Fuel, [1.0, 2.0]);
    b.add_stop(StopKind::Rest, [3.0, 4.0]);
    b.add_stop(StopKind::Rest, [f32::NAN, 0.0]);
    let graph = b.finish("map");
    assert_eq!(graph.stops().len(), 2, "a stop needs a position");
    let bytes = graph.to_bytes();
    assert_eq!(RouteGraph::from_bytes(&bytes), Ok(graph.clone()));

    // The counts of names, crossings, lights, yards, line kinds, coach stops and lanes (none) come after the last stop.
    let mut garage = bytes.clone();
    garage[bytes.len() - 28 - 9] = 3;
    let read = RouteGraph::from_bytes(&garage).unwrap();
    assert_eq!(read.stops()[1].kind, StopKind::Garage);
    assert_eq!(read.to_bytes(), garage);

    let mut unknown = bytes.clone();
    unknown[bytes.len() - 28 - 9] = 7;
    assert_eq!(
        RouteGraph::from_bytes(&unknown),
        Err(FormatError::Corrupt("a stop has an unknown kind"))
    );
    assert_eq!(
        RouteGraph::from_bytes(&bytes[..bytes.len() - 1]),
        Err(FormatError::Truncated)
    );
}

#[test]
fn a_coach_stop_is_found_by_its_city_or_viewpoint_and_survives_the_file() {
    let mut b = GraphBuilder::new();
    let (a, c) = (b.add_vertex([0.0, 0.0]), b.add_vertex([10.0, 0.0]));
    assert!(b.add_edge(a, c, vec![[0.0, 0.0], [10.0, 0.0]], 10.0, 1.0));
    b.add_place(1, 0, [100.0, 0.0]);
    b.add_place(2, 0, [200.0, 0.0]);
    b.add_coach_stop(true, 1, [30.0, 0.0]);
    b.add_coach_stop(false, 1, [10.0, 0.0]);
    b.add_coach_stop(false, 3, [f32::NAN, 0.0]);
    let graph = b.finish("map");
    assert_eq!(graph.find_coach_stop(false, 1), Some([10.0, 0.0]));
    assert_eq!(graph.find_coach_stop(true, 1), Some([30.0, 0.0]));
    let center = graph.find_coach_stop(false, 2);
    assert_eq!(center, Some([200.0, 0.0]), "no station: the city itself");
    assert_eq!(
        graph.find_coach_stop(true, 2),
        None,
        "a viewpoint is no city"
    );
    assert_eq!(graph.find_coach_stop(false, 3), None);
    assert_eq!(graph.find_coach_stop(false, 0), None);

    let bytes = graph.to_bytes();
    assert_eq!(RouteGraph::from_bytes(&bytes), Ok(graph));
    // The count of lanes (none) comes after the last stop.
    let end = bytes.len() - 4;
    let mut unknown = bytes.clone();
    unknown[end - 17] = 2;
    let refused = FormatError::Corrupt("a coach stop is of an unknown thing");
    assert_eq!(RouteGraph::from_bytes(&unknown), Err(refused));
    let mut nowhere = bytes.clone();
    nowhere[end - 4..end].copy_from_slice(&f32::NAN.to_le_bytes());
    let refused = FormatError::Corrupt("a coach stop is not a position");
    assert_eq!(RouteGraph::from_bytes(&nowhere), Err(refused));
    let mut many = bytes.clone();
    many[end - 2 * 17 - 4..][..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(RouteGraph::from_bytes(&many), Err(FormatError::Truncated));
}

/// A long road, and beside it a yard whose gate is on the far side: a road leads from it back to the long one. Another
/// road runs over the yard's east end.
fn road_and_yard() -> RouteGraph {
    let mut b = GraphBuilder::new();
    let at = |i: u16| [f32::from(i) * 10.0, 0.0];
    let v: Vec<u32> = (0..1100).map(|i| b.add_vertex(at(i))).collect();
    for (i, pair) in (0..).zip(v.windows(2)) {
        two_way(&mut b, pair[0], pair[1], at(i), at(i + 1));
    }
    let gate = b.add_vertex([100.0, 150.0]);
    two_way(&mut b, gate, v[0], [100.0, 150.0], [0.0, 0.0]);
    let over = b.add_vertex([290.0, 400.0]);
    two_way(&mut b, v[29], over, [290.0, 0.0], [290.0, 400.0]);
    // A second gate, that nothing leads away from.
    let shut = b.add_vertex([300.0, 100.0]);
    let ground = vec![[100.0, 30.0], [300.0, 30.0], [300.0, 200.0], [100.0, 200.0]];
    assert!(b.add_yard(ground.clone(), vec![shut, gate]));
    assert!(!b.add_yard(ground.clone(), vec![]), "no gate");
    assert!(!b.add_yard(ground, vec![9999]), "a gate that is not there");
    assert!(!b.add_yard(vec![[0.0, 0.0], [1.0, 0.0]], vec![gate]));
    b.finish("map")
}

#[test]
fn a_yard_is_left_by_its_gate_and_not_by_the_nearer_road_beyond_the_fence() {
    let router = Router::new(road_and_yard());
    let gate = router.snap_yard_gate([200.0, 60.0]).expect("in the yard");
    assert_eq!((gate.point, gate.offset_m), ([100.0, 150.0], 0.0));
    let road = router
        .snap([200.0, 60.0], SnapOptions::anywhere(150.0))
        .unwrap();
    assert!(road.distance_m < gate.distance_m, "the road is nearer");
    assert_eq!(router.snap_yard_gate([200.0, 20.0]), None, "outside");
    assert_eq!(
        router.snap_yard_gate([285.0, 60.0]),
        None,
        "on the road over it"
    );
}

/// A yard whose gate is on a road that goes on both ways, with a second gate nearer to where the truck stands.
#[test]
fn a_yard_beside_a_road_is_left_either_way() {
    let mut b = GraphBuilder::new();
    let at = |i: u16| [f32::from(i) * 10.0, 0.0];
    // One vertex for each direction, as where two roads meet: nobody turns round on the way.
    let east: Vec<u32> = (0..1200).map(|i| b.add_vertex(at(i))).collect();
    let west: Vec<u32> = (0..1200).map(|i| b.add_vertex(at(i))).collect();
    for (i, pair) in (0..).zip(east.windows(2)) {
        assert!(b.add_edge(pair[0], pair[1], vec![at(i), at(i + 1)], 20.0, 1.0));
    }
    for (i, pair) in (0..).zip(west.windows(2)) {
        assert!(b.add_edge(pair[1], pair[0], vec![at(i + 1), at(i)], 20.0, 1.0));
    }
    assert!(b.add_turn_round(east[1199], west[1199]));
    assert!(b.add_turn_round(west[0], east[0]));
    let ground = vec![[500.0, 5.0], [900.0, 5.0], [900.0, 200.0], [500.0, 200.0]];
    assert!(b.add_yard(ground, vec![east[60], west[60], east[80], west[80]]));
    let router = Router::new(b.finish("map"));

    let here = [780.0, 100.0];
    let gate = router.snap_yard_gate(here).expect("in the yard");
    assert_eq!(gate.point, [800.0, 0.0], "the nearest gate");
    let length = |from, target| {
        router
            .route_near(from, target, 100.0, 3.0, RouteMode::Best)
            .expect("a route")
            .length_m
    };
    assert_eq!(length(gate, [0.0, 0.0]).round(), 800.0);
    assert_eq!(length(gate, [2000.0, 0.0]).round(), 1200.0);

    // Bound for the other gate it is there already, not a drive round the fence away.
    let own = router.snap_gate_at(here, [600.0, 0.0]).expect("its gate");
    assert_eq!(length(own, [600.0, 0.0]), 0.0);
    assert_eq!(router.snap_gate_at(here, [700.0, 0.0]), None, "no gate");
    assert_eq!(router.snap_gate_at([780.0, 300.0], [600.0, 0.0]), None);
}

#[test]
fn yards_round_trip_and_damage_to_them_is_refused() {
    let graph = road_and_yard();
    assert_eq!(graph.yards().len(), 1);
    let bytes = graph.to_bytes();
    assert_eq!(RouteGraph::from_bytes(&bytes), Ok(graph.clone()));
    // One yard: its count, the counts of its 4 corners and 2 gates, and those.
    // The counts of line kinds, coach stops and lanes (none) come after.
    let end = bytes.len() - 12;
    let yard = end - (4 * 8 + 2 * 4) - 2;
    for cut in yard - 4..bytes.len() {
        assert_eq!(
            RouteGraph::from_bytes(&bytes[..cut]),
            Err(FormatError::Truncated)
        );
    }
    let damaged = |at: usize, with: [u8; 4]| {
        let mut bytes = bytes.clone();
        bytes[at..at + 4].copy_from_slice(&with);
        RouteGraph::from_bytes(&bytes)
    };
    let refused = Err(FormatError::Corrupt("a yard has no ground or no gate"));
    assert_eq!(damaged(end - 4, [0xff; 4]), refused, "no such gate");
    assert_eq!(damaged(yard + 2, f32::NAN.to_le_bytes()), refused);
    assert_eq!(damaged(yard - 4, [0xff; 4]), Err(FormatError::Truncated));

    // A clipped graph keeps the yards it has a gate of, by its own numbers.
    let part = graph.clipped([-10.0, -10.0], [150.0, 160.0]);
    let [yard] = part.yards() else {
        panic!("{:?}", part.yards());
    };
    let gates: Vec<_> = yard.gates.iter().map(|&v| part.vertex(v)).collect();
    assert_eq!(gates, [[100.0, 150.0]]);
    assert!(
        graph
            .clipped([5000.0, -1.0], [6000.0, 1.0])
            .yards()
            .is_empty()
    );
}

#[test]
fn a_clipped_graph_keeps_what_is_inside_and_still_routes() {
    // A road along x from 0 to 4000 m in 1000 m pieces, a station and two cities, one outside.
    let mut b = GraphBuilder::new();
    let at: Vec<u32> = (0..5)
        .map(|i| b.add_vertex([i as f32 * 1000.0, 0.0]))
        .collect();
    for pair in at.windows(2) {
        let (a, c) = (b.vertex_position(pair[0]), b.vertex_position(pair[1]));
        assert!(b.add_edge(pair[0], pair[1], vec![a, c], 20.0, 1.0));
        assert!(b.add_edge(pair[1], pair[0], vec![c, a], 20.0, 1.0));
    }
    b.add_place(1, 0, [500.0, 5.0]);
    b.add_place(2, 0, [3900.0, 5.0]);
    b.add_stop(StopKind::Fuel, [1500.0, 5.0]);
    b.add_stop(StopKind::Fuel, [3800.0, 5.0]);
    b.add_coach_stop(false, 1, [600.0, 5.0]);
    b.add_coach_stop(false, 2, [3700.0, 5.0]);
    b.name_city(1, "Lyon");
    b.name_city(2, "Torino");
    b.name_country_of_city(1, "France");
    b.name_country_of_city(2, "Italy");
    let whole = b.finish("map");

    let part = whole.clipped([-10.0, -10.0], [2100.0, 10.0]);
    assert_eq!(part.source_map_id, "map", "it serves the same map");
    assert_eq!(part.vertex_count(), 3, "the vertices at 0, 1000 and 2000 m");
    assert_eq!(part.edge_count(), 4, "two pieces, both ways");
    assert_eq!(part.places().len(), 1);
    assert_eq!(part.stops().len(), 1);
    assert_eq!(part.coach_stops().len(), 1);
    let near = part.locate([0.0, 0.0]).unwrap();
    assert_eq!((near.city, near.country), ("Lyon", Some("France")));
    assert!(
        part.locate([4000.0, 0.0]).unwrap().city == "Lyon",
        "Torino is outside and gone"
    );
    assert_eq!(RouteGraph::from_bytes(&part.to_bytes()), Ok(part.clone()));

    let router = Router::new(part);
    let (from, to) = (
        router
            .snap([0.0, 0.0], SnapOptions::anywhere(50.0))
            .unwrap(),
        router
            .snap([2000.0, 0.0], SnapOptions::anywhere(50.0))
            .unwrap(),
    );
    let route = router
        .route(from, &[to], RouteMode::Best)
        .expect("a route along what is left");
    assert!((route.length_m - 2000.0).abs() < 50.0, "{}", route.length_m);
    assert_eq!(
        whole
            .clipped([5000.0, 5000.0], [6000.0, 6000.0])
            .edge_count(),
        0
    );
}

#[test]
fn a_point_is_placed_at_the_nearest_city_with_its_country() {
    let mut b = GraphBuilder::new();
    b.add_place(1, 0, [1000.0, 0.0]);
    // A second center item of the same city, and a city with no name: neither is answered.
    b.add_place(1, 0, [9000.0, 0.0]);
    b.add_place(2, 0, [50.0, 0.0]);
    b.add_place(3, 0, [5000.0, 0.0]);
    b.add_place(3, 10, [5100.0, 0.0]);
    b.name_city(1, "Lyon");
    b.name_city(3, "Torino");
    b.name_country_of_city(1, "France");
    b.name_country_of_city(3, "  ");
    let graph = b.finish("map");
    assert_eq!(RouteGraph::from_bytes(&graph.to_bytes()), Ok(graph.clone()));

    let near_lyon = graph.locate([1300.0, 400.0]).unwrap();
    assert_eq!(
        (near_lyon.city, near_lyon.country),
        ("Lyon", Some("France"))
    );
    assert_eq!(near_lyon.distance_m, 500.0);
    let near_torino = graph.locate([4000.0, 0.0]).unwrap();
    assert_eq!((near_torino.city, near_torino.country), ("Torino", None));
    assert!(graph.locate([f32::NAN, 0.0]).is_none());
    assert!(
        GraphBuilder::new()
            .finish("map")
            .locate([0.0, 0.0])
            .is_none()
    );
}

/// A point of a ring of radius `r`, `deg` degrees round it anticlockwise as the map draws it.
fn round(r: f32, deg: f32) -> [f32; 2] {
    let a = deg.to_radians();
    [r * a.cos(), -r * a.sin()]
}

/// A roundabout of radius 20 m out of eight pieces, junctions and road in turn, with four arms: at 0, 90, 180 and
/// 270 degrees a way off, and 45 degrees on from each a way on. The vertices are the ring's (0 to 7), then per arm
/// the end of the way off and the start of the way on.
fn ring_of_pieces(two_way: bool) -> GraphBuilder {
    ring_scaled(two_way, 1.0)
}

/// [`ring_of_pieces`] with every distance `scale` times as long.
fn ring_scaled(two_way: bool, scale: f32) -> GraphBuilder {
    let round = |r: f32, deg: f32| round(r * scale, deg);
    let mut b = GraphBuilder::new();
    let ring: Vec<u32> = (0..8)
        .map(|i| b.add_vertex(round(20.0, i as f32 * 45.0)))
        .collect();
    for i in 0..8 {
        let at = i as f32 * 45.0;
        let shape = vec![
            round(20.0, at),
            round(20.0, at + 22.5),
            round(20.0, at + 45.0),
        ];
        let kind = if i % 2 == 0 {
            EdgeKind::Junction
        } else {
            EdgeKind::Road
        };
        let (from, to) = (ring[i], ring[(i + 1) % 8]);
        assert!(b.add_edge_of(kind, 0, from, to, shape.clone(), 10.0, 1.0));
        if two_way {
            let back = shape.into_iter().rev().collect();
            assert!(b.add_edge_of(kind, 0, to, from, back, 10.0, 1.0));
        }
    }
    for arm in 0..4 {
        let at = arm as f32 * 90.0;
        let (off, on) = (round(35.0, at + 10.0), round(35.0, at + 35.0));
        let (off_v, on_v) = (b.add_vertex(off), b.add_vertex(on));
        let (far_off, far_on) = (
            b.add_vertex(round(100.0, at + 10.0)),
            b.add_vertex(round(100.0, at + 35.0)),
        );
        let (leave, join) = (ring[arm * 2], ring[arm * 2 + 1]);
        assert!(b.add_edge_of(
            EdgeKind::Junction,
            0,
            leave,
            off_v,
            vec![round(20.0, at), off],
            10.0,
            1.0
        ));
        assert!(b.add_edge_of(
            EdgeKind::Junction,
            0,
            on_v,
            join,
            vec![on, round(20.0, at + 45.0)],
            10.0,
            1.0
        ));
        assert!(b.add_edge(
            off_v,
            far_off,
            vec![off, round(100.0, at + 10.0)],
            10.0,
            1.0
        ));
        assert!(b.add_edge(far_on, on_v, vec![round(100.0, at + 35.0), on], 10.0, 1.0));
    }
    b
}

#[test]
fn a_roundabout_built_of_several_pieces_is_one_stretch_with_its_exit() {
    let mut b = ring_of_pieces(false);
    assert_eq!(b.mark_rings(), 1);
    let graph = b.finish("map");
    let bytes = graph.to_bytes();
    assert_eq!(RouteGraph::from_bytes(&bytes), Ok(graph.clone()));
    let router = Router::new(graph);
    // On from the arm at 0 degrees; off at 90, 180 and 270 is exit 1, 2 and 3.
    for (arm, exit) in [(90.0, 1), (180.0, 2), (270.0, 3)] {
        let from = router
            .snap(round(80.0, 35.0), SnapOptions::anywhere(5.0))
            .unwrap();
        let to = router.snap_all(round(80.0, arm + 10.0), 5.0, 1.0);
        let route = router.route(from, &to, RouteMode::Best).unwrap();
        let [stretch] = route.stretches.as_slice() else {
            panic!("one stretch, not {:?}", route.stretches);
        };
        assert_eq!(
            (stretch.kind, stretch.exit),
            (EdgeKind::Roundabout, exit),
            "off at {arm}"
        );
        // The ring is entered at 45 degrees; a quarter of it is 31 m.
        let off = stretch.off_m.expect("where it leaves the ring");
        let left = round(20.0, arm);
        let at = point_along(&route, off);
        assert!((at[0] - left[0]).hypot(at[1] - left[1]) < 0.5, "{at:?}");
        // From the turn onto the ring to the turn off it.
        assert!(
            stretch.from_m > 40.0 && stretch.to_m < route.length_m - 40.0,
            "{stretch:?}"
        );
    }
}

/// The point `m` meters along a route.
fn point_along(route: &Route, m: f32) -> [f32; 2] {
    let mut at = 0.0;
    for pair in route.points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let span = (b[0] - a[0]).hypot(b[1] - a[1]);
        if at + span >= m {
            let t = (m - at) / span;
            return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        }
        at += span;
    }
    *route.points.last().unwrap()
}

#[test]
fn a_large_roundabout_of_pieces_is_found_but_not_a_ring_road() {
    // 628 m round, then 1.3 km round.
    assert_eq!(ring_scaled(false, 5.0).mark_rings(), 1);
    assert_eq!(ring_scaled(false, 10.0).mark_rings(), 0);
}

/// A one-way loop of four straight streets of `side` meters and corners of `radius`, with a way off at each corner.
fn block(side: f32, radius: f32) -> GraphBuilder {
    let mut b = GraphBuilder::new();
    let half = side / 2.0;
    // The corner to the north-east, from the end of the street before it to the start of the next.
    let corner: Vec<[f32; 2]> = (0..=6)
        .map(|i| round(radius, i as f32 * 15.0))
        .map(|[x, z]| [x + half, z - half])
        .collect();
    let turned = |[x, z]: [f32; 2], quarter: usize| match quarter {
        0 => [x, z],
        1 => [z, -x],
        2 => [-x, -z],
        _ => [-z, x],
    };
    let v: Vec<[u32; 2]> = (0..4)
        .map(|q| [corner[0], corner[6]].map(|p| b.add_vertex(turned(p, q))))
        .collect();
    for q in 0..4 {
        let shape: Vec<[f32; 2]> = corner.iter().map(|&p| turned(p, q)).collect();
        let (end, start) = (shape[6], turned(corner[0], (q + 1) % 4));
        let kind = EdgeKind::Junction;
        assert!(b.add_edge_of(kind, 0, v[q][0], v[q][1], shape, 10.0, 1.0));
        assert!(b.add_edge(v[q][1], v[(q + 1) % 4][0], vec![end, start], 10.0, 1.0));
        let off = [end[0] * 3.0, end[1] * 3.0];
        let last = b.add_vertex(off);
        assert!(b.add_edge_of(kind, 0, v[q][1], last, vec![end, off], 10.0, 1.0));
    }
    b
}

#[test]
fn a_block_of_one_way_streets_with_wide_corners_is_no_roundabout() {
    assert_eq!(block(70.0, 18.0).mark_rings(), 0);
    // Hardly any street between the corners: this one is driven as a roundabout.
    assert_eq!(block(15.0, 30.0).mark_rings(), 1);
}

#[test]
fn a_ring_road_or_a_square_block_is_no_roundabout() {
    assert_eq!(ring_of_pieces(true).mark_rings(), 0, "both ways round");

    // A one-way block of four streets with a way off at each corner.
    let mut b = GraphBuilder::new();
    let corners = [[0.0, 0.0], [0.0, 50.0], [50.0, 50.0], [50.0, 0.0]];
    let v: Vec<u32> = corners.iter().map(|&p| b.add_vertex(p)).collect();
    for i in 0..4 {
        let next = (i + 1) % 4;
        assert!(b.add_edge_of(
            EdgeKind::Junction,
            0,
            v[i],
            v[next],
            vec![corners[i], corners[next]],
            10.0,
            1.0
        ));
        let out = [corners[i][0] * 3.0 - 50.0, corners[i][1] * 3.0 - 50.0];
        let end = b.add_vertex(out);
        assert!(b.add_edge(v[i], end, vec![corners[i], out], 10.0, 1.0));
    }
    assert_eq!(b.mark_rings(), 0);
}

#[test]
fn a_job_destination_is_found_by_company_and_city() {
    let mut b = GraphBuilder::new();
    let (lyon, paris, nice) = (11, 22, 33);
    let (tradeaux, bricks) = (100, 200);
    b.add_place(lyon, tradeaux, [10.0, 10.0]);
    b.add_place(paris, tradeaux, [20.0, 20.0]);
    b.add_place(nice, bricks, [30.0, 30.0]);
    b.add_place(lyon, 0, [1.0, 1.0]);
    b.add_place(paris, 0, [2.0, 2.0]);
    b.add_place(7, 0, [f32::NAN, 0.0]);
    let g = b.finish("places");
    assert_eq!(
        g.places().len(),
        5,
        "a place that is not a position is dropped"
    );
    // The right depot of a company that has several.
    assert_eq!(g.find_place(paris, tradeaux), Some([20.0, 20.0]));
    assert_eq!(g.find_place(lyon, tradeaux), Some([10.0, 10.0]));
    // A company with one depot is found whatever city the job names.
    assert_eq!(g.find_place(lyon, bricks), Some([30.0, 30.0]));
    // Several depots and none in that city: ambiguous, so fall back to the city.
    assert_eq!(g.find_place(nice, tradeaux), None);
    assert_eq!(g.find_place(lyon, 0), Some([1.0, 1.0]));
    // No company the map knows, but the city: its center.
    assert_eq!(g.find_place(paris, 999), Some([2.0, 2.0]));
    assert_eq!(g.find_place(0, 0), None);
    assert_eq!(g.find_place(0, 999), None);
    // They survive the file.
    assert_eq!(RouteGraph::from_bytes(&g.to_bytes()).unwrap(), g);
}

#[test]
fn simplifying_keeps_the_ends_and_the_corners() {
    let line: Vec<[f32; 2]> = (0..=10)
        .map(|i| [i as f32 * 10.0, 0.0])
        .chain((1..=10).map(|i| [100.0, i as f32 * 10.0]))
        .collect();
    let thin = simplify(&line, 0.5);
    assert_eq!(thin, vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]]);
    assert_eq!(simplify(&line[..2], 0.5), line[..2].to_vec());
    assert!(simplify(&[], 1.0).is_empty());
    // Within the tolerance a slight bend goes; beyond it, it stays.
    let bent = [[0.0, 0.0], [50.0, 0.4], [100.0, 0.0]];
    assert_eq!(simplify(&bent, 0.5).len(), 2);
    assert_eq!(simplify(&bent, 0.2).len(), 3);
}

#[test]
fn a_position_without_a_heading_picks_the_same_way_of_a_two_way_road_every_time() {
    // Two ways of one road are at the same distance; which one a router picks
    // must not depend on the order its hash map happened to use.
    let graph = square();
    let first = at(&Router::new(graph.clone()), [50.0, 0.0]).edge;
    for _ in 0..40 {
        let router = Router::new(graph.clone());
        assert_eq!(at(&router, [50.0, 0.0]).edge, first);
    }
}

/// A straight line of 4 vertices: road 100 m, a junction 20 m, a roundabout
/// edge 30 m that takes exit 2, road 50 m; one way, east. With `side_road` there
/// is another way out of the junction.
fn with_kinds(side_road: bool) -> RouteGraph {
    let mut b = GraphBuilder::new();
    let xs = [0.0, 100.0, 120.0, 150.0, 200.0];
    let v: Vec<u32> = xs.iter().map(|&x| b.add_vertex([x, 0.0])).collect();
    let shape = |i: usize| vec![[xs[i], 0.0], [xs[i + 1], 0.0]];
    assert!(b.add_edge(v[0], v[1], shape(0), SPEED, 1.0));
    assert!(b.add_edge_of(EdgeKind::Junction, 0, v[1], v[2], shape(1), SPEED, 1.0));
    assert!(b.add_edge_of(EdgeKind::Roundabout, 2, v[2], v[3], shape(2), SPEED, 1.0));
    assert!(b.add_edge(v[3], v[4], shape(3), SPEED, 1.0));
    if side_road {
        let side = b.add_vertex([110.0, 60.0]);
        let shape = vec![[xs[1], 0.0], [110.0, 60.0]];
        assert!(b.add_edge_of(EdgeKind::Junction, 0, v[1], side, shape, SPEED, 1.0));
    }
    b.finish("kinds")
}

#[test]
fn a_route_says_where_its_junctions_and_roundabouts_are() {
    let router = Router::new(with_kinds(true));
    let from = at(&router, [10.0, 0.0]);
    let to = router.snap_all([190.0, 0.0], 30.0, 2.0);
    let route = router.route(from, &to, RouteMode::Best).expect("a route");
    let kinds: Vec<_> = route.stretches.iter().map(|s| (s.kind, s.exit)).collect();
    assert_eq!(kinds, [(EdgeKind::Junction, 0), (EdgeKind::Roundabout, 2)]);
    // The route starts 10 m into the first road: the junction is 90 m along.
    let near = |a: f32, b: f32| (a - b).abs() < 0.1;
    assert!(
        near(route.stretches[0].from_m, 90.0),
        "{:?}",
        route.stretches
    );
    assert!(near(route.stretches[0].to_m, 110.0));
    assert!(near(route.stretches[1].from_m, 110.0));
    assert!(near(route.stretches[1].to_m, 140.0));
}

#[test]
fn a_route_over_plain_road_has_no_stretches() {
    let router = Router::new(square());
    let route = router
        .route(
            at(&router, [10.0, 0.0]),
            &router.snap_all([100.0, 60.0], 30.0, 2.0),
            RouteMode::Best,
        )
        .expect("a route");
    assert!(route.stretches.is_empty());
}

#[test]
fn the_kind_and_exit_of_an_edge_survive_the_file_and_an_unknown_kind_is_refused() {
    let graph = with_kinds(false);
    let bytes = graph.to_bytes();
    let back = RouteGraph::from_bytes(&bytes).expect("reads");
    assert_eq!(back, graph);
    let kinds: Vec<_> = (0..back.edge_count() as u32)
        .map(|e| (back.edge(e).kind, back.edge(e).exit))
        .collect();
    assert_eq!(
        kinds,
        [
            (EdgeKind::Road, 0),
            (EdgeKind::Junction, 0),
            (EdgeKind::Roundabout, 2),
            (EdgeKind::Road, 0)
        ]
    );
    // The kind byte of the first edge, found from the end of the fixed parts.
    let id_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let vertices = u32::from_le_bytes(bytes[16 + id_len..20 + id_len].try_into().unwrap()) as usize;
    let first_kind = 16 + id_len + 12 + vertices * 8 + 21;
    let mut damaged = bytes.clone();
    damaged[first_kind] = 99;
    assert!(matches!(
        RouteGraph::from_bytes(&damaged),
        Err(FormatError::Corrupt(_))
    ));
}

#[test]
fn simplifying_can_keep_the_points_a_caller_names() {
    // A nearly straight line with a tiny wobble that plain simplify drops.
    let line: Vec<[f32; 2]> = (0..=20)
        .map(|i| [i as f32 * 10.0, if i == 7 || i == 13 { 0.05 } else { 0.0 }])
        .collect();
    let plain = simplify(&line, 0.5);
    assert_eq!(plain.len(), 2);
    let (kept, at) = simplify_keeping(&line, 0.5, &[13, 7]);
    assert_eq!(kept.len(), 4);
    assert_eq!(kept[at[0]], line[13]);
    assert_eq!(kept[at[1]], line[7]);
    assert_eq!((at[0], at[1]), (2, 1));
    // Ends are the ends, and an index past the end is the last point.
    assert_eq!(kept.first(), line.first());
    let (kept2, at2) = simplify_keeping(&line, 0.5, &[0, 99]);
    assert_eq!(kept2.len(), 2);
    assert_eq!(at2, [0, 1]);
}

/// A road north from (0,0) that splits at (0,-200): straight on to (0,-600), and
/// `branch` from the split. A route from the start to the end of either.
fn split(kind: EdgeKind, branch: &[[f32; 2]], take_branch: bool) -> Vec<Side> {
    let mut b = GraphBuilder::new();
    let (start, at, end) = ([0.0, 0.0], [0.0, -200.0], [0.0, -600.0]);
    let v: Vec<u32> = [start, at, end].iter().map(|&p| b.add_vertex(p)).collect();
    assert!(b.add_edge(v[0], v[1], vec![start, at], SPEED, 1.0));
    assert!(b.add_edge(v[1], v[2], vec![at, end], SPEED, 1.0));
    let tip = branch[branch.len() - 1];
    let last = b.add_vertex(tip);
    let mut shape = vec![at];
    shape.extend_from_slice(branch);
    assert!(b.add_edge_of(kind, 0, v[1], last, shape, SPEED, 1.0));
    let router = Router::new(b.finish("test-map"));
    let to = router.snap_all(if take_branch { tip } else { end }, 3.0, 0.5);
    let route = router
        .route(at_start(&router), &to, RouteMode::Best)
        .expect("a route");
    route.forks.iter().map(|f| f.side).collect()
}

fn at_start(router: &Router) -> map_route::Snap {
    at(router, [0.0, -1.0])
}

const EXIT: [[f32; 2]; 4] = [
    [8.0, -260.0],
    [35.0, -330.0],
    [75.0, -400.0],
    [120.0, -470.0],
];

#[test]
fn an_exit_taken_names_its_side_and_one_passed_says_nothing() {
    assert_eq!(split(EdgeKind::Road, &EXIT, true), [Side::Right]);
    assert_eq!(split(EdgeKind::Road, &EXIT, false), []);
    let left = EXIT.map(|[x, z]| [-x, z]);
    assert_eq!(split(EdgeKind::Road, &left, true), [Side::Left]);
}

/// What is told where a road of `class` north from (0,0) splits at (0,-200) and the route takes
/// `ramp`: the side, and whether it is an exit. `off` and `on` are the lanes the ramp and the
/// road straight on come out in, of `into` lanes.
fn leaving(
    class: RoadClass,
    ramp: &[[f32; 2]],
    main: [f32; 2],
    (into, off, on): (usize, u8, u8),
    crossing: bool,
) -> Vec<(Side, bool)> {
    let mut b = GraphBuilder::new();
    let (start, at) = ([0.0, 0.0], [0.0, -200.0]);
    let tip = ramp[ramp.len() - 1];
    let v: Vec<u32> = [start, at, tip, main, [-400.0, -200.0]]
        .iter()
        .map(|&p| b.add_vertex(p))
        .collect();
    assert!(b.add_road(v[0], v[1], vec![start, at], SPEED, 1.0, class));
    let mut shape = vec![at];
    shape.extend_from_slice(ramp);
    assert!(b.add_edge_of(EdgeKind::Junction, 0, v[1], v[2], shape, SPEED, 1.0));
    assert!(b.add_edge_of(
        EdgeKind::Junction,
        0,
        v[1],
        v[3],
        vec![at, main],
        SPEED,
        1.0
    ));
    if crossing {
        let side = vec![at, [-400.0, -200.0]];
        assert!(b.add_edge_of(EdgeKind::Junction, 0, v[1], v[4], side, SPEED, 1.0));
    }
    if into > 0 {
        b.set_lanes(v[1], v[2], lanes(&vec![(ON, 1); into], off));
        b.set_lanes(v[1], v[3], lanes(&vec![(ON, 1); into], on));
    }
    let router = Router::new(b.finish("test-map"));
    let to = router.snap_all(tip, 3.0, 0.5);
    let route = router
        .route(at_start(&router), &to, RouteMode::Best)
        .expect("a route");
    route.forks.iter().map(|f| (f.side, f.exit)).collect()
}

#[test]
fn a_route_that_leaves_a_large_road_which_goes_on_takes_an_exit() {
    use RoadClass::{Highway, Local};
    let on = [0.0, -600.0];
    let (exit, keep) = ([(Side::Right, true)], [(Side::Right, false)]);
    // The lanes tell, on a road of any class.
    assert_eq!(leaving(Local, &EXIT, on, (3, 1, 2), false), exit);
    // Without them the class does, where the route is clearly not the way straight on.
    let ramp = [[8.0, -240.0], [30.0, -280.0], [120.0, -380.0]];
    assert_eq!(leaving(Highway, &ramp, on, (0, 0, 0), false), exit);
    assert_eq!(leaving(Local, &ramp, on, (0, 0, 0), false), keep);
    // Two and two lanes: the road parts. More lanes: the route is on the main road.
    assert_eq!(leaving(Highway, &ramp, on, (4, 2, 2), false), keep);
    assert_eq!(leaving(Highway, &EXIT, on, (3, 2, 1), false), keep);
    // One and one: the route bends hardly more than the other.
    assert_eq!(leaving(Highway, &EXIT, on, (2, 1, 1), false), keep);
    // At a crossing there is no exit.
    assert_eq!(leaving(Local, &EXIT, on, (3, 1, 2), true), keep);
}

/// What is told where a motorway north from (0,0) has an exit at (0,-200) to a lane beside it, which parts
/// `gap` meters further: straight on, and a ramp to the side of the exit. `mirror` is -1 for an exit to the left.
fn after_an_exit(gap: f32, mirror: f32, take_ramp: bool) -> Vec<(Side, bool)> {
    let mut b = GraphBuilder::new();
    let at = |x: f32, z: f32| [x * mirror, z];
    let (start, exit, main) = (at(0.0, 0.0), at(0.0, -200.0), at(0.0, -900.0));
    let parts = at(20.0, -200.0 - gap);
    let on = at(20.0, parts[1] - 400.0);
    let ramp = [
        parts,
        at(32.0, parts[1] - 50.0),
        at(70.0, parts[1] - 120.0),
        at(250.0, parts[1] - 400.0),
    ];
    let v = [start, exit, main, parts, on, ramp[3]].map(|p| b.add_vertex(p));
    let class = RoadClass::Highway;
    assert!(b.add_road(v[0], v[1], vec![start, exit], SPEED, 1.0, class));
    for (from, to, shape) in [
        (1, 2, vec![exit, main]),
        (1, 3, vec![exit, at(20.0, -230.0), parts]),
        (3, 4, vec![parts, on]),
        (3, 5, ramp.to_vec()),
    ] {
        assert!(b.add_edge_of(EdgeKind::Junction, 0, v[from], v[to], shape, SPEED, 1.0));
    }
    b.set_lanes(v[1], v[3], lanes(&[(ON, 1); 3], 1));
    b.set_lanes(v[1], v[2], lanes(&[(ON, 1); 3], 2));
    let router = Router::new(b.finish("test-map"));
    let route = way(&router, if take_ramp { ramp[3] } else { on });
    route.forks.iter().map(|f| (f.side, f.exit)).collect()
}

#[test]
fn a_way_off_that_parts_again_is_told_whichever_way_the_route_goes() {
    use Side::{Left, Right};
    for gap in [60.0, 95.0, 150.0] {
        // Straight on, but the driver was just told to go right.
        assert_eq!(
            after_an_exit(gap, 1.0, false),
            [(Right, true), (Left, false)],
            "{gap}"
        );
        assert_eq!(
            after_an_exit(gap, -1.0, false),
            [(Left, true), (Right, false)],
            "{gap}"
        );
        let sides = |mirror| after_an_exit(gap, mirror, true).into_iter().map(|f| f.0);
        assert!(sides(1.0).eq([Right, Right]), "{gap}");
        assert!(sides(-1.0).eq([Left, Left]), "{gap}");
    }
    // Far from the exit a ramp passed says nothing again.
    assert_eq!(after_an_exit(400.0, 1.0, false), [(Right, true)]);
}

/// A road north from (0,0) through `shapes`, one after another: a junction where `true`, else road.
/// `ramp` leaves where the shape of that number begins. The route goes to the end, or to that of the ramp.
fn along(shapes: &[(bool, &[[f32; 2]])], ramp: Option<(usize, &[[f32; 2]], bool)>) -> Route {
    let mut b = GraphBuilder::new();
    let mut at = b.add_vertex(shapes[0].1[0]);
    let mut to = [0.0; 2];
    for (i, &(junction, shape)) in shapes.iter().enumerate() {
        let kind = |junction| {
            if junction {
                EdgeKind::Junction
            } else {
                EdgeKind::Road
            }
        };
        if let Some((_, ramp, taken)) = ramp.filter(|r| r.0 == i) {
            let end = b.add_vertex(ramp[ramp.len() - 1]);
            assert!(b.add_edge_of(kind(true), 0, at, end, ramp.to_vec(), SPEED, 1.0));
            if taken {
                to = ramp[ramp.len() - 1];
            }
        }
        let next = b.add_vertex(shape[shape.len() - 1]);
        assert!(b.add_edge_of(kind(junction), 0, at, next, shape.to_vec(), SPEED, 1.0));
        at = next;
    }
    if to == [0.0; 2] {
        let last = shapes[shapes.len() - 1].1;
        to = last[last.len() - 1];
    }
    way(&Router::new(b.finish("along")), to)
}

/// The most the line of a route turns at one point, in degrees.
fn sharpest(route: &Route) -> f32 {
    let headings = route.points.windows(2);
    let headings = headings.map(|w| (w[1][0] - w[0][0]).atan2(w[0][1] - w[1][1]));
    let headings: Vec<f32> = headings.collect();
    (headings.windows(2)).fold(0.0, |most, w| most.max((w[1] - w[0]).to_degrees().abs()))
}

/// To the middle of the road, 15 m sideways to a carriageway of its own, and on.
const TO_THE_SIDE: [(bool, &[[f32; 2]]); 3] = [
    (false, &[[0.0, 0.0], [0.0, -200.0]]),
    (true, &[[0.0, -200.0], [15.0, -204.0]]),
    (true, &[[15.0, -204.0], [15.0, -700.0]]),
];

#[test]
fn a_step_sideways_to_another_carriageway_is_no_turn() {
    let route = along(&TO_THE_SIDE, None);
    assert_eq!((route.stretches.len(), route.forks.len()), (0, 0));
    assert!(sharpest(&route) < 15.0, "{:?}", route.points);
    // There and back, over a middle that both ways share.
    let back: [(bool, &[[f32; 2]]); 4] = [
        (false, &[[0.0, 0.0], [0.0, -200.0]]),
        (true, &[[0.0, -200.0], [-15.0, -205.0]]),
        (true, &[[-15.0, -205.0], [0.0, -210.0], [0.0, -300.0]]),
        (false, &[[0.0, -300.0], [0.0, -700.0]]),
    ];
    let route = along(&back, None);
    assert!(route.stretches.iter().all(|s| s.bend_deg.is_none()));
    assert!(sharpest(&route) < 15.0, "{:?}", route.points);
}

#[test]
fn an_exit_beside_a_step_sideways_is_told_only_to_those_who_take_it() {
    // From the carriageway, right after the step.
    let ramp = [
        [15.0, -204.0],
        [23.0, -264.0],
        [50.0, -334.0],
        [135.0, -474.0],
    ];
    assert_eq!(along(&TO_THE_SIDE, Some((2, &ramp, false))).forks, []);
    let taken = along(&TO_THE_SIDE, Some((2, &ramp, true))).forks;
    assert_eq!(
        taken.iter().map(|f| f.side).collect::<Vec<_>>(),
        [Side::Right]
    );
    // One that is passed before the road goes over to the other side.
    let before: [(bool, &[[f32; 2]]); 4] = [
        (false, &[[0.0, 0.0], [0.0, -200.0]]),
        (true, &[[0.0, -200.0], [0.0, -270.0]]),
        (true, &[[0.0, -270.0], [-15.0, -274.0]]),
        (false, &[[-15.0, -274.0], [-15.0, -900.0]]),
    ];
    assert_eq!(along(&before, Some((1, &EXIT, false))).forks, []);
}

#[test]
fn a_ramp_that_begins_with_a_corner_and_a_staggered_crossing_stay_as_they_are() {
    // The road goes straight on beside it, so the corner is the ramp's own.
    let straight: [(bool, &[[f32; 2]]); 2] = [
        (false, &[[0.0, 0.0], [0.0, -200.0]]),
        (true, &[[0.0, -200.0], [0.0, -700.0]]),
    ];
    let ramp = [
        [0.0, -200.0],
        [6.0, -206.0],
        [10.0, -260.0],
        [40.0, -330.0],
        [120.0, -470.0],
    ];
    let route = along(&straight, Some((1, &ramp, true)));
    let told: Vec<_> = route.forks.iter().map(|f| f.side).collect();
    assert_eq!(told, [Side::Right]);
    assert!(route.points.contains(&ramp[1]));
    // To the right and to the left again, each turn in the direction of the road.
    let staggered: [(bool, &[[f32; 2]]); 4] = [
        (false, &[[0.0, 0.0], [0.0, -200.0]]),
        (
            true,
            &[[0.0, -200.0], [1.0, -205.0], [5.0, -209.0], [10.0, -210.0]],
        ),
        (
            true,
            &[
                [10.0, -210.0],
                [15.0, -211.0],
                [19.0, -215.0],
                [20.0, -220.0],
            ],
        ),
        (false, &[[20.0, -220.0], [20.0, -700.0]]),
    ];
    let bends: Vec<i32> = (along(&staggered, None).stretches.iter())
        .filter_map(|s| s.bend_deg.map(|bend| bend.signum() as i32))
        .collect();
    assert_eq!(bends, [1, -1]);
}

/// What is told where a road north joins another in a junction that bends 45 degrees to
/// the right. With `choice` another way leaves where it begins.
fn joining(choice: bool) -> usize {
    let mut b = GraphBuilder::new();
    let (start, begins, ends) = ([0.0, 0.0], [0.0, -200.0], [10.0, -220.0]);
    let (last, other, ahead) = ([310.0, -520.0], [-290.0, 80.0], [0.0, -600.0]);
    let v = [start, begins, ends, last, other, ahead].map(|p| b.add_vertex(p));
    assert!(b.add_edge(v[0], v[1], vec![start, begins], SPEED, 1.0));
    let mut junction = |from: usize, to: usize, shape| {
        assert!(b.add_edge_of(EdgeKind::Junction, 0, v[from], v[to], shape, SPEED, 1.0));
    };
    junction(1, 2, vec![begins, [2.0, -212.0], ends]);
    junction(4, 2, vec![other, ends]);
    if choice {
        junction(1, 5, vec![begins, ahead]);
    }
    assert!(b.add_edge(v[2], v[3], vec![ends, last], SPEED, 1.0));
    let route = way(&Router::new(b.finish("joining")), last);
    route.stretches.len()
}

#[test]
fn a_ramp_that_joins_a_road_is_no_turn_where_there_is_no_other_way() {
    assert_eq!(joining(false), 0);
    assert_eq!(joining(true), 1);
}

#[test]
fn a_loop_is_an_exit_and_a_wide_corner_is_not() {
    let on = [0.0, -600.0];
    // 75 degrees off the road 120 m on, but beside it at first.
    let ramp = [
        [6.0, -240.0],
        [25.0, -262.0],
        [70.0, -262.0],
        [400.0, -180.0],
    ];
    let lanes = (3, 1, 2);
    assert_eq!(
        leaving(RoadClass::Highway, &ramp, on, lanes, false),
        [(Side::Right, true)]
    );
    let corner = [
        [4.0, -215.0],
        [15.0, -226.0],
        [30.0, -230.0],
        [400.0, -230.0],
    ];
    assert_eq!(leaving(RoadClass::Highway, &corner, on, lanes, false), []);
}

#[test]
fn a_ramp_that_keeps_curving_is_still_an_exit() {
    // 43 degrees off the road 120 m on: more than another road may be.
    let ramp = [
        [20.0, -245.0],
        [65.0, -280.0],
        [130.0, -295.0],
        [250.0, -300.0],
    ];
    assert_eq!(split(EdgeKind::Road, &ramp, true), [Side::Right]);
}

#[test]
fn where_a_road_parts_both_ways_the_side_is_named_even_when_it_bends_less() {
    let mut b = GraphBuilder::new();
    let (start, at) = ([0.0, 0.0], [0.0, -200.0]);
    // 14 degrees to the right, 19 to the left.
    let (right, left) = ([97.0, -588.0], [-130.0, -578.0]);
    let v: Vec<u32> = [start, at, right, left]
        .iter()
        .map(|&p| b.add_vertex(p))
        .collect();
    assert!(b.add_edge(v[0], v[1], vec![start, at], SPEED, 1.0));
    assert!(b.add_edge(v[1], v[2], vec![at, right], SPEED, 1.0));
    assert!(b.add_edge(v[1], v[3], vec![at, left], SPEED, 1.0));
    let router = Router::new(b.finish("test-map"));
    for (tip, side) in [(right, Side::Right), (left, Side::Left)] {
        let to = router.snap_all(tip, 3.0, 0.5);
        let route = router
            .route(at_start(&router), &to, RouteMode::Best)
            .expect("a route");
        let sides: Vec<Side> = route.forks.iter().map(|f| f.side).collect();
        assert_eq!(sides, [side]);
    }
}

/// What is told where a road north from (0,0) parts at (0,-200) and the route goes straight on, or takes `branch`.
/// Of the lanes, from the left, those of `on` lead straight on and those of `off` to the branch.
fn lanes_part(branch: &[[f32; 2]], on: &[u8], off: &[u8], take_branch: bool) -> Vec<(Side, bool)> {
    let mut b = GraphBuilder::new();
    let (start, at, end) = ([0.0, 0.0], [0.0, -200.0], [0.0, -900.0]);
    let tip = branch[branch.len() - 1];
    let v = [start, at, end].map(|p| b.add_vertex(p));
    // A branch that ends where the road does meets it again.
    let last = if tip == end { v[2] } else { b.add_vertex(tip) };
    let class = RoadClass::Highway;
    assert!(b.add_road(v[0], v[1], vec![start, at], SPEED, 1.0, class));
    let mut shape = vec![at];
    shape.extend_from_slice(branch);
    let middle = b.add_vertex([0.0, -240.0]);
    let straight = vec![at, [0.0, -240.0]];
    assert!(b.add_edge_of(EdgeKind::Junction, 0, v[1], middle, straight, SPEED, 1.0));
    // In two pieces, so that the end is farther on than the other way is always looked for.
    let (half, half_at) = ([0.0, -600.0], b.add_vertex([0.0, -600.0]));
    assert!(b.add_road(
        middle,
        half_at,
        vec![[0.0, -240.0], half],
        SPEED,
        1.0,
        class
    ));
    assert!(b.add_road(half_at, v[2], vec![half, end], SPEED, 1.0, class));
    // The end of the branch is a road of its own, so that both can end at one vertex.
    let fork = b.add_vertex(branch[0]);
    assert!(b.add_edge_of(
        EdgeKind::Junction,
        0,
        v[1],
        fork,
        shape[..2].to_vec(),
        SPEED,
        1.0
    ));
    assert!(b.add_road(fork, last, branch.to_vec(), SPEED, 1.0, class));
    let of = |leads: &[u8]| {
        let lanes_of: Vec<(u8, u8)> = leads.iter().map(|&to| (ON, to)).collect();
        let out = leads.iter().fold(0, |bits, to| bits | to);
        lanes(&lanes_of, out.count_ones() as u8)
    };
    b.set_lanes(v[1], middle, of(on));
    b.set_lanes(v[1], fork, of(off));
    // On beyond where the two meet, or where the road ends.
    let beyond = b.add_vertex([0.0, -1300.0]);
    assert!(b.add_road(v[2], beyond, vec![end, [0.0, -1300.0]], SPEED, 1.0, class));
    let router = Router::new(b.finish("test-map"));
    let route = way(&router, if take_branch { tip } else { [0.0, -1300.0] });
    route.forks.iter().map(|f| (f.side, f.exit)).collect()
}

#[test]
fn a_road_that_parts_evenly_names_the_side_of_the_straighter_way_too() {
    // 15 degrees to the side after 120 m, and more after that.
    let branch = [[4.0, -240.0], [30.0, -317.0], [300.0, -700.0]];
    let to_left = branch.map(|[x, z]| [-x, z]);
    let (left, right) = ([(Side::Left, false)], [(Side::Right, false)]);
    let (one_two, three_four) = ([1, 2, 0, 0], [0, 0, 1, 2]);
    assert_eq!(lanes_part(&branch, &one_two, &three_four, false), left);
    assert_eq!(lanes_part(&branch, &one_two, &three_four, true), right);
    assert_eq!(lanes_part(&to_left, &three_four, &one_two, false), right);
    // One lane each, hardly apart.
    let beside = [[3.0, -240.0], [22.0, -318.0], [200.0, -900.0]];
    assert_eq!(lanes_part(&beside, &[1, 0], &[0, 1], false), left);
}

#[test]
fn an_exit_passed_is_no_road_that_parts_evenly() {
    let exit = [[6.0, -240.0], [45.0, -310.0], [300.0, -700.0]];
    let passed = |on: &[u8], off: &[u8]| lanes_part(&exit, on, off, false);
    assert_eq!(passed(&[1, 2, 0], &[0, 0, 1]), [], "more lanes go on");
    assert_eq!(passed(&[1, 2, 0], &[0, 0, 3]), [], "the exit widens");
    assert_eq!(passed(&[1, 2, 0], &[0, 1, 2]), [], "a lane leads both ways");
    assert_eq!(passed(&[1, 0], &[0, 1]), [], "one lane each, and it bends");
    // Around an island and back: either way will do.
    let island = [[4.0, -240.0], [30.0, -317.0], [30.0, -700.0], [0.0, -900.0]];
    let halves = lanes_part(&island, &[1, 2, 0, 0], &[0, 0, 1, 2], false);
    assert_eq!(halves, [], "the halves meet again");
}

#[test]
fn a_turning_a_rejoining_lane_and_a_roundabout_are_not_splits() {
    let turning = [[30.0, -205.0], [300.0, -210.0]];
    assert_eq!(split(EdgeKind::Road, &turning, true), [], "a turn");
    assert_eq!(
        split(EdgeKind::Road, &turning, false),
        [],
        "a turning passed"
    );
    let beside = [[6.0, -240.0], [8.0, -400.0], [6.0, -600.0]];
    assert_eq!(
        split(EdgeKind::Road, &beside, true),
        [],
        "lanes of one road"
    );
    assert_eq!(split(EdgeKind::Roundabout, &EXIT, true), []);
}

/// Road, a line of 500 m on the map, road, another line, road: one way, east.
fn with_lines(figures: [Option<Crossing>; 2]) -> RouteGraph {
    let mut b = GraphBuilder::new();
    let xs = [0.0, 100.0, 600.0, 700.0, 1200.0, 1300.0];
    let v: Vec<u32> = xs.iter().map(|&x| b.add_vertex([x, 0.0])).collect();
    for i in 0..5 {
        let line = i % 2 == 1;
        let kind = if line { EdgeKind::Line } else { EdgeKind::Road };
        let shape = vec![[xs[i], 0.0], [xs[i + 1], 0.0]];
        assert!(b.add_edge_of(kind, 0, v[i], v[i + 1], shape, SPEED, 1.0));
        if line && let Some(crossing) = figures[i / 2] {
            b.set_crossing(v[i], v[i + 1], crossing);
        }
    }
    b.finish("lines")
}

const LONG: Crossing = Crossing {
    distance_m: 1_050_000.0,
    time_s: 208_800.0,
};
const SHORT: Crossing = Crossing {
    distance_m: 40_000.0,
    time_s: 5_400.0,
};

#[test]
fn the_lines_still_ahead_are_told_by_the_games_own_figures() {
    let ahead = |figures, x: f32| {
        let router = Router::new(with_lines(figures));
        let to = router.snap_all([1290.0, 0.0], 30.0, 2.0);
        let route = router
            .route(at(&router, [10.0, 0.0]), &to, RouteMode::Best)
            .expect("a way");
        Guide::new(&route).locate([x, 0.0]).crossing
    };
    let both = [Some(LONG), Some(SHORT)];
    let sum = Crossing {
        distance_m: 1_090_000.0,
        time_s: 214_200.0,
    };
    assert_eq!(ahead(both, 20.0), Some(sum));
    assert_eq!(ahead(both, 100.0), Some(sum), "at the first terminal");
    assert_eq!(ahead(both, 600.0), Some(SHORT), "over the first");
    assert_eq!(ahead(both, 1250.0), Some(Crossing::default()), "over both");
    // One that is not known leaves the sum unknown, until it is behind.
    assert_eq!(ahead([None, Some(SHORT)], 20.0), None);
    assert_eq!(ahead([None, Some(SHORT)], 650.0), Some(SHORT));
}

#[test]
fn the_road_and_the_lines_of_a_way_are_told_apart() {
    let router = Router::new(with_lines([Some(LONG), None]));
    let from = |x: f32| at(&router, [x, 0.0]);
    let targets = [[1290.0, 0.0], [650.0, 0.0], [60.0, 0.0], [5.0, 0.0]];
    let ways = router.reach_near(from(10.0), &targets, 30.0, 2.0, RouteMode::Best);
    let parts = |way: Option<Reach>| way.map(|w| (w.road_m.round(), w.ferry_m.round()));
    assert_eq!(parts(ways[0]), Some((280.0, 1000.0)));
    assert_eq!(parts(ways[1]), Some((140.0, 500.0)));
    assert_eq!(parts(ways[2]), Some((50.0, 0.0)), "on the road it is on");
    assert_eq!(parts(ways[3]), None, "behind it on a road one way");

    // The route there says the same, and so does the progress along it.
    let route = router.route_near(from(10.0), targets[0], 30.0, 2.0, RouteMode::Best);
    let route = route.expect("a way");
    let way = ways[0].unwrap();
    assert!((route.length_m - way.length_m()).abs() < 0.5);
    assert!((route.ferry_m() - way.ferry_m).abs() < 0.5);
    assert!((route.time_s - way.time_s).abs() < 0.1);
    let mut guide = Guide::new(&route);
    let mut left = |x: f32| {
        let fix = guide.locate([x, 0.0]);
        (fix.remaining_m.round(), fix.ferry_m.round())
    };
    assert_eq!(left(50.0), (1240.0, 1000.0));
    assert_eq!(left(200.0), (1090.0, 900.0), "aboard");
    assert_eq!(left(500.0), (790.0, 500.0), "come off it, on the pier");
    assert_eq!(left(1250.0), (40.0, 0.0));

    // From the terminal the line is ahead; from the pier beyond it, it is not.
    let end = [targets[0]];
    let one = |x: f32| parts(router.reach_near(from(x), &end, 30.0, 2.0, RouteMode::Best)[0]);
    assert_eq!(one(130.0), Some((190.0, 970.0)));
    assert_eq!(one(580.0), Some((210.0, 500.0)));
}

#[test]
fn a_ferry_and_a_train_are_told_apart_and_a_line_of_no_known_kind_is_not_guessed() {
    let mut b = GraphBuilder::new();
    let xs = [0.0, 100.0, 600.0, 700.0, 900.0, 1000.0];
    let v: Vec<u32> = xs.iter().map(|&x| b.add_vertex([x, 0.0])).collect();
    for i in 0..5 {
        let kind = [EdgeKind::Road, EdgeKind::Line][i % 2];
        let shape = vec![[xs[i], 0.0], [xs[i + 1], 0.0]];
        assert!(b.add_edge_of(kind, 0, v[i], v[i + 1], shape, SPEED, 1.0));
    }
    b.set_line_kind(v[1], v[2], LineKind::Ferry);
    b.set_line_kind(v[3], v[4], LineKind::Train);
    b.set_line_kind(v[0], v[1], LineKind::Train); // a road
    let graph = b.finish("lines");
    let bytes = graph.to_bytes();
    assert_eq!(RouteGraph::from_bytes(&bytes), Ok(graph.clone()));
    let kinds = |g: &RouteGraph| {
        let edges = 0..g.edge_count() as u32;
        edges.map(|e| g.line_kind(e)).collect::<Vec<_>>()
    };
    let (ferry, train) = (Some(LineKind::Ferry), Some(LineKind::Train));
    assert_eq!(kinds(&graph), [None, ferry, None, train, None]);
    let part = graph.clipped([590.0, -10.0], [1010.0, 10.0]);
    assert_eq!(kinds(&part), [None, train, None], "with its new number");

    let told = |graph: RouteGraph| {
        let router = Router::new(graph);
        let from = at(&router, [10.0, 0.0]);
        let there = [[990.0, 0.0], [650.0, 0.0], [90.0, 0.0]];
        let ways = router.reach_near(from, &there, 30.0, 2.0, RouteMode::Best);
        let route = router
            .route_near(from, there[0], 30.0, 2.0, RouteMode::Best)
            .expect("a way");
        assert_eq!(route.train_m(), ways[0].unwrap().train_m);
        let mut guide = Guide::new(&route);
        (
            ways.iter().map(|w| w.unwrap().train_m).collect::<Vec<_>>(),
            route.stretches.iter().map(|s| s.line).collect::<Vec<_>>(),
            [50.0, 750.0, 950.0].map(|x| guide.locate([x, 0.0]).train_m.map(f32::round)),
        )
    };
    let (ways, lines, left) = told(graph);
    assert_eq!(ways, [Some(200.0), Some(0.0), Some(0.0)]);
    assert_eq!(lines, [ferry, train]);
    assert_eq!(left, [Some(200.0), Some(150.0), Some(0.0)]);

    // The table is a count and two kinds of 5 bytes; the counts of coach stops and lanes (none) come after.
    // The same graph with none.
    let table = bytes.len() - 4 - 2 * 5 - 8;
    let mut unsaid = bytes[..table].to_vec();
    unsaid.extend_from_slice(&[0; 12]);
    let (ways, lines, left) = told(RouteGraph::from_bytes(&unsaid).unwrap());
    assert_eq!(ways, [None, None, Some(0.0)], "no line, nothing to ask");
    assert_eq!(lines, [None, None]);
    assert_eq!(left, [None, None, Some(0.0)]);

    let refused = |at: usize, with: u8| {
        let mut bytes = bytes.clone();
        bytes[at] = with;
        RouteGraph::from_bytes(&bytes).is_err()
    };
    assert!(refused(table + 3, 0xff), "too many");
    assert!(refused(table + 4, 0), "a road");
    assert!(refused(table + 8, 2), "neither of the two");
}

#[test]
fn a_route_from_the_terminal_begins_with_the_line_and_one_from_the_far_end_does_not() {
    let router = Router::new(with_lines([Some(LONG), Some(SHORT)]));
    let to = router.snap_all([1290.0, 0.0], 30.0, 2.0);
    let lines = |x: f32| {
        let route = router
            .route(at(&router, [x, 0.0]), &to, RouteMode::Best)
            .expect("a way");
        let first = route.stretches.first().map(|s| s.from_m);
        let ahead = Guide::new(&route).locate([x, 0.0]).crossing;
        (route.stretches.len(), first, ahead)
    };
    let sum = Crossing {
        distance_m: 1_090_000.0,
        time_s: 214_200.0,
    };
    assert_eq!(lines(130.0), (2, Some(0.0), Some(sum)), "on the pier");
    assert_eq!(lines(580.0), (1, Some(120.0), Some(SHORT)), "come off it");
}

#[test]
fn at_a_terminal_the_line_that_leads_there_is_taken_whichever_is_nearest() {
    // A road from the town to a pier of 100 m, where lines to two islands leave and come in.
    let mut b = GraphBuilder::new();
    let (town, port) = ([0.0, 0.0], [500.0, 0.0]);
    let islands = [[20_600.0, -9_000.0], [20_600.0, 9_000.0]];
    let (t, p) = (b.add_vertex(town), b.add_vertex(port));
    two_way(&mut b, t, p, town, port);
    let mut villages = Vec::new();
    for [x, z] in islands {
        let landing = b.add_vertex([x, z]);
        let mut way = vec![port, [600.0, 0.0], [x, z]];
        assert!(b.add_edge_of(EdgeKind::Line, 0, p, landing, way.clone(), 20.0, 1.0));
        way.reverse();
        assert!(b.add_edge_of(EdgeKind::Line, 0, landing, p, way, 20.0, 1.0));
        let village = b.add_vertex([x + 500.0, z]);
        two_way(&mut b, landing, village, [x, z], [x + 500.0, z]);
        villages.push([x + 400.0, z]);
    }
    let router = Router::new(b.finish("port"));
    let on_pier = router.snap_all([580.0, 0.0], 30.0, 2.0);
    assert_eq!(on_pier.len(), 4, "two lines, both ways");
    for from in on_pier {
        for village in &villages {
            let to = router.snap_all(*village, 30.0, 2.0);
            let route = router
                .route(from, &to, RouteMode::Best)
                .expect("a way over");
            let lines: Vec<_> = route
                .stretches
                .iter()
                .filter(|s| s.kind == EdgeKind::Line)
                .collect();
            assert_eq!(lines.len(), 1, "straight over, not by the other island");
            assert_eq!(lines[0].from_m, 0.0, "from the pier, not back to the road");
        }
        let home = router.snap_all([100.0, 0.0], 30.0, 2.0);
        let route = router
            .route(from, &home, RouteMode::Best)
            .expect("a way back");
        assert!((route.length_m - 480.0).abs() < 1.0, "{}", route.length_m);
        assert!(route.stretches.is_empty(), "off the pier, over no water");
    }
}

#[test]
fn a_truck_at_a_gate_takes_the_shorter_way_out_however_it_stands() {
    // A gate on a road: left the long way round to the same place, right straight there.
    let mut b = GraphBuilder::new();
    let (gate, west, east) = ([0.0, 0.0], [-15.0, -10.0], [15.0, -10.0]);
    let (far, there) = ([-15.0, -900.0], [15.0, -400.0]);
    let [g, w, e, f, t] = [gate, west, east, far, there].map(|p| b.add_vertex(p));
    assert!(b.add_edge_of(EdgeKind::Junction, 0, g, w, vec![gate, west], SPEED, 1.0));
    assert!(b.add_edge_of(EdgeKind::Junction, 0, g, e, vec![gate, east], SPEED, 1.0));
    two_way(&mut b, w, f, west, far);
    two_way(&mut b, f, t, far, there);
    two_way(&mut b, e, t, east, there);
    let router = Router::new(b.finish("gate"));
    let length = |p: [f32; 2], heading: [f32; 2]| {
        let from = router
            .snap(
                p,
                SnapOptions {
                    radius_m: 10.0,
                    heading: Some(heading),
                },
            )
            .expect("on a way out");
        let route = router.route_near(from, [15.0, -300.0], 30.0, 2.0, RouteMode::Best);
        route.expect("a way").length_m
    };
    let (left, right) = ([-0.83, -0.55], [0.83, -0.55]);
    // Still in the yard, 2 m behind the gate.
    for heading in [left, right] {
        assert!((length([0.0, 2.0], heading) - 308.0).abs() < 1.0);
    }
    // Well into the left turn it is on that way, and goes on.
    assert!(length([-10.0, -6.67], left) > 1000.0);
}

#[test]
fn the_figures_of_a_line_survive_the_file_and_damaged_ones_are_refused() {
    let graph = with_lines([Some(LONG), Some(SHORT)]);
    let bytes = graph.to_bytes();
    assert_eq!(RouteGraph::from_bytes(&bytes), Ok(graph.clone()));
    let part = graph.clipped([590.0, -10.0], [1310.0, 10.0]);
    let kept: Vec<_> = (0..part.edge_count() as u32)
        .filter_map(|e| part.crossing(e))
        .collect();
    assert_eq!(kept, [SHORT], "with the edge's new number");

    // The table is a count, then 12 bytes each; the counts of lights, yards, line kinds, coach stops and lanes (none) come after.
    let table = bytes.len() - 4 - 2 * 12 - 20;
    let damaged = |at: usize, with: [u8; 4]| {
        let mut bytes = bytes.clone();
        bytes[at..at + 4].copy_from_slice(&with);
        RouteGraph::from_bytes(&bytes).is_err()
    };
    assert!(damaged(table, u32::MAX.to_le_bytes()), "too many");
    assert!(damaged(table + 4, 0_u32.to_le_bytes()), "a road");
    assert!(damaged(table + 4, 99_u32.to_le_bytes()), "no edge");
    assert!(damaged(table + 8, f32::NAN.to_le_bytes()));
    assert!(damaged(table + 12, (-1.0_f32).to_le_bytes()));
}

/// A road from 0 to 3000 m in three edges; lights at 0 and 400 m of the first,
/// at the start of the second and 20 m on, and in the last.
fn with_lights() -> RouteGraph {
    let mut b = GraphBuilder::new();
    let xs = [0.0, 1000.0, 2000.0, 3000.0];
    let v: Vec<u32> = xs.iter().map(|&x| b.add_vertex([x, 0.0])).collect();
    for (i, stops) in [vec![0, 1], vec![0, 1], vec![1]].into_iter().enumerate() {
        let (x, middle) = (xs[i], [400.0, 20.0, 700.0][i]);
        let shape = vec![[x, 0.0], [x + middle, 0.0], [x + 1000.0, 0.0]];
        assert!(b.add_edge(v[i], v[i + 1], shape, SPEED, 1.0));
        b.set_lights(v[i], v[i + 1], stops);
    }
    b.set_lights(v[2], v[0], vec![0]); // no such edge
    b.finish("lights")
}

#[test]
fn a_route_tells_where_its_traffic_lights_are() {
    let router = Router::new(with_lights());
    let lights = |from: f32, to: f32| {
        let to = router.snap_all([to, 0.0], 30.0, 2.0);
        let route = router
            .route(at(&router, [from, 0.0]), &to, RouteMode::Best)
            .expect("a way");
        route.lights_m
    };
    let close = |got: Vec<f32>, want: &[f32]| {
        assert_eq!(got.len(), want.len(), "{got:?}");
        assert!(
            got.iter().zip(want).all(|(a, b)| (a - b).abs() < 0.5),
            "{got:?}"
        );
    };
    // The one behind the truck is not on the way, and two 20 m apart are one stop.
    close(lights(100.0, 2900.0), &[300.0, 900.0, 2600.0]);
    close(lights(500.0, 2500.0), &[500.0]);
    // On one edge.
    close(lights(100.0, 900.0), &[300.0]);
    close(lights(500.0, 900.0), &[]);
}

#[test]
fn traffic_lights_survive_the_file_and_damaged_ones_are_refused() {
    let graph = with_lights();
    let bytes = graph.to_bytes();
    assert_eq!(RouteGraph::from_bytes(&bytes), Ok(graph.clone()));
    let of = |g: &RouteGraph| -> Vec<Vec<u32>> {
        (0..g.edge_count() as u32)
            .map(|e| g.lights(e).collect())
            .collect()
    };
    assert_eq!(of(&graph), [vec![0, 1], vec![0, 1], vec![1]]);
    let part = graph.clipped([1900.0, -10.0], [3100.0, 10.0]);
    assert_eq!(of(&part), [[1]], "with the edge's new number");

    // The table is a count, then 8 bytes each; the counts of yards, line kinds, coach stops and lanes (none) come after.
    let table = bytes.len() - 5 * 8 - 20;
    let damaged = |at: usize, with: u32| {
        let mut bytes = bytes.clone();
        bytes[at..at + 4].copy_from_slice(&with.to_le_bytes());
        RouteGraph::from_bytes(&bytes).is_err()
    };
    assert!(damaged(table, u32::MAX), "too many");
    assert!(damaged(table + 4, 99), "no edge");
    assert!(damaged(table + 4, u32::MAX), "no edge");
    assert!(damaged(table + 8, 3), "past the shape");
}

/// A road north from (0,0) through a junction between (0,-200) and (0,-230),
/// on to (0,-700), with `roads` off it: each to a side (x of its first point)
/// and as long as it says.
fn crossroads(roads: &[(f32, f32)], light: bool) -> Router {
    crossroads_of(roads, light, 1.0)
}

/// The same with `roads` that cost `penalty`.
fn crossroads_of(roads: &[(f32, f32)], light: bool, penalty: f32) -> Router {
    let mut b = GraphBuilder::new();
    let line = [[0.0, 0.0], [0.0, -200.0], [0.0, -230.0], [0.0, -700.0]];
    let v = line.map(|p| b.add_vertex(p));
    let kinds = [EdgeKind::Road, EdgeKind::Junction, EdgeKind::Road];
    for (i, kind) in kinds.into_iter().enumerate() {
        let shape = vec![line[i], line[i + 1]];
        assert!(b.add_edge_of(kind, 0, v[i], v[i + 1], shape, SPEED, 1.0));
    }
    for &(x, length) in roads {
        let (gate, end) = ([x, -215.0], [x + length * x.signum(), -215.0]);
        let (g, e) = (b.add_vertex(gate), b.add_vertex(end));
        let shape = vec![line[1], [0.0, -210.0], gate];
        assert!(b.add_edge_of(EdgeKind::Junction, 0, v[1], g, shape, SPEED, 1.0));
        assert!(b.add_edge(g, e, vec![gate, end], SPEED, penalty));
    }
    if light {
        b.set_lights(v[1], v[2], vec![0]);
    }
    Router::new(b.finish("crossroads"))
}

fn way(router: &Router, to: [f32; 2]) -> map_route::Route {
    let to = router.snap_all(to, 3.0, 0.5);
    router
        .route(at_start(router), &to, RouteMode::Best)
        .expect("a route")
}

#[test]
fn a_crossing_gone_straight_over_is_told_of_where_it_could_be_mistaken() {
    let told = |roads: &[(f32, f32)], light: bool| {
        let route = way(&crossroads(roads, light), [0.0, -690.0]);
        let told: Vec<_> = route.forks.iter().map(|f| (f.side, f.at_m)).collect();
        told
    };
    let straight = [(Side::Straight, 199.0)];
    assert_eq!(told(&[(-15.0, 500.0), (15.0, 500.0)], false), straight);
    assert_eq!(told(&[(15.0, 500.0)], true), straight, "one way off, lit");
    assert_eq!(told(&[(15.0, 40.0)], true), straight, "a drive, lit");
    assert_eq!(told(&[(15.0, 500.0)], false), [], "a side road passed");
    assert_eq!(told(&[(-15.0, 40.0), (15.0, 500.0)], false), [], "a drive");
    assert_eq!(told(&[], true), [], "nowhere else to go");
}

#[test]
fn a_crossing_with_roads_the_map_hides_or_with_places_beside_it_is_passed_in_silence() {
    let told = |length: f32, penalty: f32| {
        let roads = [(-15.0, length), (15.0, length)];
        let router = crossroads_of(&roads, false, penalty);
        way(&router, [0.0, -690.0]).forks.len()
    };
    assert_eq!(told(500.0, 1.0), 1);
    assert_eq!(told(500.0, HIDDEN_PENALTY), 0, "not on the map");
    assert_eq!(told(40.0, SERVICE_PENALTY), 0, "a station on either side");
}

#[test]
fn a_turn_at_a_crossing_is_not_straight_on() {
    let router = crossroads(&[(-15.0, 500.0), (15.0, 500.0)], true);
    let route = way(&router, [400.0, -215.0]);
    assert_eq!(route.forks, []);
    assert_eq!(route.stretches.len(), 1, "the app finds the turn there");
}

/// A road north whose middle, built as junctions, goes by way of `middle`; with
/// `branch` another way leaves where the last of them begins.
fn built_as_junctions(middle: &[[f32; 2]], branch: bool) -> Vec<EdgeKind> {
    let mut b = GraphBuilder::new();
    let line: Vec<_> = [[0.0, 0.0]].iter().chain(middle).copied().collect();
    let v: Vec<u32> = line.iter().map(|&p| b.add_vertex(p)).collect();
    for i in 1..line.len() {
        let kind = if i == 1 || i + 1 == line.len() {
            EdgeKind::Road
        } else {
            EdgeKind::Junction
        };
        let shape = vec![line[i - 1], line[i]];
        assert!(b.add_edge_of(kind, 0, v[i - 1], v[i], shape, SPEED, 1.0));
    }
    if branch {
        let from = line.len() - 3;
        let tip = [line[from][0] - 300.0, line[from][1]];
        let t = b.add_vertex(tip);
        let shape = vec![line[from], tip];
        assert!(b.add_edge_of(EdgeKind::Junction, 0, v[from], t, shape, SPEED, 1.0));
    }
    let route = way(&Router::new(b.finish("bend")), line[line.len() - 1]);
    route.stretches.iter().map(|s| s.kind).collect()
}

#[test]
fn a_bend_built_as_a_junction_is_road_and_a_corner_or_a_real_junction_is_not() {
    // 45 degrees to the right over two junctions.
    let bend = [
        [0.0, -200.0],
        [5.0, -215.0],
        [15.0, -225.0],
        [215.0, -425.0],
    ];
    assert_eq!(built_as_junctions(&bend, false), []);
    // With another way at the second it is a crossing, of which the first is a part.
    assert_eq!(built_as_junctions(&bend, true), [EdgeKind::Junction]);
    let corner = [[0.0, -200.0], [10.0, -210.0], [300.0, -210.0]];
    assert_eq!(built_as_junctions(&corner, false), [EdgeKind::Junction]);
}

/// A road that bends 40 degrees to the right around a junction it runs straight
/// through, from 20 degrees before it to 20 after it, and its way on. `side` leaves
/// where the junction begins, that many degrees to the right of straight on.
fn passed_in_a_bend(side: Option<f32>, inside: f32, light: bool) -> map_route::Route {
    beside(side, inside, light, 400.0, 1.0, false)
}

/// The same with a side road `length` meters long that costs `penalty`, to the gate of a `yard` or to nowhere.
fn beside(
    side: Option<f32>,
    inside: f32,
    light: bool,
    length: f32,
    penalty: f32,
    yard: bool,
) -> map_route::Route {
    let mut b = GraphBuilder::new();
    let on = |p: [f32; 2], degrees: f32, meters: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [p[0] + sin * meters, p[1] - cos * meters]
    };
    let begins = on([0.0, 0.0], -20.0, 200.0);
    let middle = on(begins, -inside / 2.0, 10.0);
    let ends = on(middle, inside / 2.0, 10.0);
    let last = on(ends, 20.0, 400.0);
    let v = [[0.0, 0.0], begins, ends, last].map(|p| b.add_vertex(p));
    assert!(b.add_edge(v[0], v[1], vec![[0.0, 0.0], begins], SPEED, 1.0));
    let through = vec![begins, middle, ends];
    assert!(b.add_edge_of(EdgeKind::Junction, 0, v[1], v[2], through, SPEED, 1.0));
    assert!(b.add_edge(v[2], v[3], vec![ends, last], SPEED, 1.0));
    if let Some(degrees) = side {
        let mouth = on(begins, 0.0, 5.0);
        let (gate, end) = (on(mouth, degrees, 10.0), on(mouth, degrees, 10.0 + length));
        let (g, e) = (b.add_vertex(gate), b.add_vertex(end));
        let shape = vec![begins, mouth, gate];
        assert!(b.add_edge_of(EdgeKind::Junction, 0, v[1], g, shape, SPEED, 1.0));
        assert!(b.add_edge(g, e, vec![gate, end], SPEED, penalty));
        let back = b.add_vertex(end);
        assert!(b.add_turn_round(e, back));
        assert!(b.add_edge(back, g, vec![end, gate], SPEED, penalty));
        if yard {
            let ground = vec![end, on(end, degrees, 50.0), on(end, degrees + 90.0, 50.0)];
            assert!(b.add_yard(ground, vec![back]));
        }
    }
    if light {
        b.set_lights(v[1], v[2], vec![0]);
    }
    way(&Router::new(b.finish("passed")), last)
}

#[test]
fn a_side_road_passed_in_a_bend_of_the_road_is_no_turn() {
    let told =
        |side: Option<f32>, inside: f32| passed_in_a_bend(side, inside, false).stretches.len();
    assert_eq!(told(Some(-118.0), 0.0), 0, "back to the left");
    assert_eq!(told(Some(90.0), 0.0), 0, "off to the right");
    assert_eq!(told(Some(-30.0), 0.0), 1, "it could be the way on");
    assert_eq!(told(Some(-50.0), 0.0), 1, "ahead where the road came from");
    // From the road before it 60 degrees to the left, and the route 40 to the right.
    assert_eq!(told(Some(-80.0), 0.0), 1, "the road parts");
    assert_eq!(told(Some(-118.0), 40.0), 1, "the junction itself turns");
}

#[test]
fn a_bend_past_a_dead_end_is_no_turn_and_one_past_a_way_to_go_is() {
    // The road goes on 40 degrees to the right, and the other way nearly straight ahead.
    let told = |length: f32, penalty: f32, yard: bool| {
        let route = beside(Some(-30.0), 0.0, false, length, penalty, yard);
        (route.stretches.len(), route.forks.len())
    };
    assert_eq!(told(400.0, 1.0, false), (1, 1), "a road");
    assert_eq!(told(150.0, 1.0, false), (0, 0), "a dead end");
    assert_eq!(told(400.0, HIDDEN_PENALTY, false), (0, 0), "not on the map");
    assert_eq!(told(150.0, 1.0, true).0, 1, "the way to a depot");
    assert_eq!(told(150.0, HIDDEN_PENALTY, true).0, 1, "the same, hidden");
    assert_eq!(told(150.0, SERVICE_PENALTY, false).0, 1, "a parking");
    // The junction itself turns: told of only where there is somewhere else to go.
    let turning = |length| beside(Some(-118.0), 40.0, false, length, 1.0, false);
    assert_eq!(turning(150.0).stretches, []);
    assert_eq!(turning(400.0).stretches.len(), 1);
}

/// How many crossings are told where the route bends 40 degrees to the right over
/// one it goes straight through, and the other way leaves 75 degrees to the left
/// and then runs on `beyond` degrees to the left.
fn parting(beyond: f32) -> usize {
    let mut b = GraphBuilder::new();
    let on = |p: [f32; 2], degrees: f32, meters: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [p[0] + sin * meters, p[1] - cos * meters]
    };
    let crossing = [0.0, -200.0];
    let start = b.add_vertex([0.0, 0.0]);
    let begins = b.add_vertex(crossing);
    assert!(b.add_edge(start, begins, vec![[0.0; 2]; 2], SPEED, 1.0));
    let mut last = [0.0; 2];
    for (inside, after) in [(-75.0, -beyond), (20.0, 40.0)] {
        let mouth = on(crossing, inside, 20.0);
        last = on(mouth, after, 400.0);
        let (m, end) = (b.add_vertex(mouth), b.add_vertex(last));
        let shape = vec![crossing, mouth];
        assert!(b.add_edge_of(EdgeKind::Junction, 0, begins, m, shape, SPEED, 1.0));
        assert!(b.add_edge(m, end, vec![mouth, last], SPEED, 1.0));
    }
    way(&Router::new(b.finish("parting")), last).stretches.len()
}

#[test]
fn a_way_that_leaves_to_the_side_and_then_runs_beside_the_route_is_no_side_road() {
    assert_eq!(parting(75.0), 0, "a side road");
    assert_eq!(parting(30.0), 1, "the road parts");
}

#[test]
fn a_light_passed_in_a_bend_of_the_road_is_straight_on() {
    let route = passed_in_a_bend(Some(-118.0), 0.0, true);
    assert_eq!(route.stretches, []);
    let told: Vec<_> = route.forks.iter().map(|f| f.side).collect();
    assert_eq!(told, [Side::Straight]);
}

/// A yard's gate at (0,0), a junction of `mouth` meters north to a road going
/// east and west, and the same again at (600,0): its two ways out are junctions
/// that begin at the gate, and those in end at it.
fn between_gates(mouth: f32) -> Router {
    let mut b = GraphBuilder::new();
    let road = -mouth;
    let (gate, there) = (b.add_vertex([0.0, 0.0]), b.add_vertex([600.0, 0.0]));
    let east = b.add_vertex([mouth, road]);
    let west = b.add_vertex([-mouth, road]);
    let far_west = b.add_vertex([-500.0, road]);
    let before = b.add_vertex([600.0 - mouth, road]);
    let past = b.add_vertex([700.0, road]);
    let turn = |b: &mut GraphBuilder, from, to, shape: Vec<[f32; 2]>| {
        assert!(b.add_edge_of(EdgeKind::Junction, 0, from, to, shape, SPEED, 1.0));
    };
    let m = mouth / 2.0;
    turn(
        &mut b,
        gate,
        east,
        vec![[0.0, 0.0], [0.0, -m], [m, road], [mouth, road]],
    );
    turn(
        &mut b,
        gate,
        west,
        vec![[0.0, 0.0], [0.0, -m], [-m, road], [-mouth, road]],
    );
    assert!(b.add_edge(
        west,
        far_west,
        vec![[-mouth, road], [-500.0, road]],
        SPEED,
        1.0
    ));
    assert!(b.add_edge(
        east,
        before,
        vec![[mouth, road], [600.0 - mouth, road]],
        SPEED,
        1.0
    ));
    let start = [600.0 - mouth, road];
    turn(
        &mut b,
        before,
        there,
        vec![start, [600.0 - m, road], [600.0, -m], [600.0, 0.0]],
    );
    turn(&mut b, before, past, vec![start, [700.0, road]]);
    Router::new(b.finish("gates"))
}

#[test]
fn the_junctions_of_the_gates_a_route_leaves_and_enters_by_are_told() {
    for mouth in [20.0, 4.0] {
        let router = between_gates(mouth);
        let from = at(&router, [0.0, 0.0]);
        let to = router.snap_all([600.0, 0.0], 3.0, 0.5);
        let route = router.route(from, &to, RouteMode::Best).expect("a route");
        let [out, into] = route.stretches[..] else {
            panic!("{mouth}: {:?}", route.stretches);
        };
        assert_eq!(
            (out.kind, into.kind),
            (EdgeKind::Junction, EdgeKind::Junction)
        );
        assert!(out.from_m < 0.01 && out.to_m > mouth, "{out:?}");
        assert!((into.to_m - route.length_m).abs() < 0.01, "{into:?}");
        assert!(into.from_m < route.length_m - mouth, "{into:?}");
        for turn in [out, into] {
            let bend = turn.bend_deg.expect("a turn");
            assert!((70.0..=91.0).contains(&bend), "to the right: {turn:?}");
        }
    }
    // Begun or ended well inside a junction it is not driven whole.
    let router = between_gates(20.0);
    let from = at(&router, [5.0, -15.0]);
    let to = router.snap_all([595.0, -15.0], 3.0, 0.5);
    let route = router.route(from, &to, RouteMode::Best).expect("a route");
    assert_eq!(route.stretches, []);
}

/// A road from the south to a crossing, and one on to the west that is reached by a
/// lane for small vehicles only, at ten times its time. On the other side is a
/// yard to turn round in. With `far`, not the lane but only a loop of that many
/// meters leads west.
fn yard_beside_a_crossing(far: Option<f32>) -> Router {
    let mut b = GraphBuilder::new();
    let south = b.add_vertex([0.0, 500.0]);
    let crossing = b.add_vertex([0.0, 20.0]);
    let (yard, back) = (b.add_vertex([20.0, 0.0]), b.add_vertex([20.0, 0.0]));
    let west = b.add_vertex([-20.0, 0.0]);
    let far_west = b.add_vertex([-500.0, 0.0]);
    assert!(b.add_edge(south, crossing, vec![[0.0; 2]; 2], SPEED, 1.0));
    let turn = |b: &mut GraphBuilder, from, to, penalty| {
        assert!(b.add_edge_of(
            EdgeKind::Junction,
            0,
            from,
            to,
            vec![[0.0; 2]; 3],
            15.0,
            penalty
        ));
    };
    turn(&mut b, crossing, yard, 1.0);
    turn(&mut b, back, west, 1.0);
    assert!(b.add_turn_round(yard, back));
    match far {
        None => turn(&mut b, crossing, west, 10.0),
        Some(m) => {
            let loop_round = vec![[0.0, 20.0], [0.0, -m / 2.0], [-20.0, 0.0]];
            assert!(b.add_edge(crossing, west, loop_round, SPEED, 1.0));
        }
    }
    assert!(b.add_edge(west, far_west, vec![[0.0; 2]; 2], SPEED, 1.0));
    Router::new(b.finish("yard"))
}

#[test]
fn a_route_turns_at_the_crossing_rather_than_round_in_the_yard_beside_it() {
    let turns_round = |far| {
        let router = yard_beside_a_crossing(far);
        let from = at(&router, [0.0, 400.0]);
        let to = router.snap_all([-400.0, 0.0], 3.0, 0.5);
        let route = router.route(from, &to, RouteMode::Best).expect("a route");
        let rounds = route.stretches.iter();
        (
            rounds.filter(|s| s.kind == EdgeKind::UTurn).count(),
            route.time_s,
        )
    };
    assert_eq!(turns_round(None).0, 0);
    // Half a minute more by the road is no reason to turn round, minutes are.
    assert_eq!(turns_round(Some(300.0)).0, 0);
    let (rounds, time_s) = turns_round(Some(3000.0));
    assert_eq!(rounds, 1);
    assert!(time_s > map_route::TURN_ROUND_S, "{time_s}");
}

#[test]
fn turning_round_costs_its_time_whatever_the_file_says() {
    let mut b = GraphBuilder::new();
    let (a, c) = (b.add_vertex([0.0, 0.0]), b.add_vertex([0.0, 0.0]));
    assert!(b.add_edge_of(EdgeKind::UTurn, 0, a, c, vec![[0.0; 2]; 2], 1.0, 1.0));
    let graph = b.finish("free");
    assert_eq!(graph.edge(0).cost_s, 0.0);
    let read = RouteGraph::from_bytes(&graph.to_bytes()).expect("a graph");
    let router = Router::new(read);
    assert_eq!(router.graph().edge(0).cost_s, map_route::TURN_ROUND_S);
}

fn lanes(of: &[(u8, u8)], leaving: u8) -> Lanes {
    let lanes = of.iter().map(|&(ways, leads_to)| Lane { ways, leads_to });
    Lanes {
        lanes: lanes.collect(),
        leaving,
    }
}

const ON: u8 = Way::Through as u8;
const RIGHT: u8 = Way::Right as u8;
const LEFT: u8 = Way::Left as u8;

/// A road north over junctions of 30 m with the given lanes, `road` meters apart.
fn over_junctions(kind: EdgeKind, road: f32, junctions: &[Lanes]) -> GraphBuilder {
    let mut b = GraphBuilder::new();
    let mut z = 0.0;
    let mut last = b.add_vertex([0.0, z]);
    let mut add = |b: &mut GraphBuilder, kind: EdgeKind, length: f32| {
        let next = b.add_vertex([0.0, z - length]);
        let shape = vec![[0.0, z], [0.0, z - length]];
        assert!(b.add_edge_of(kind, 0, last, next, shape, SPEED, 1.0));
        z -= length;
        let ends = (last, next);
        last = next;
        ends
    };
    for of in junctions {
        add(&mut b, EdgeKind::Road, road);
        let (from, to) = add(&mut b, kind, 30.0);
        b.set_lanes(from, to, of.clone());
    }
    add(&mut b, EdgeKind::Road, road);
    b
}

/// Where the lanes are named, and which are used.
fn named(b: GraphBuilder, to: f32) -> Vec<(f32, Vec<bool>)> {
    let route = way(&Router::new(b.finish("lanes")), [0.0, -to]);
    (route.lanes.iter())
        .map(|hint| {
            let used = hint.lanes.iter().map(|lane| lane.used).collect();
            (hint.at_m.round(), used)
        })
        .collect()
}

#[test]
fn lanes_are_named_where_not_every_one_leads_on() {
    let junction = EdgeKind::Junction;
    let turn = lanes(&[(ON, 0), (ON | RIGHT, 1)], 1);
    let route = |of: Lanes| named(over_junctions(junction, 500.0, &[of]), 1000.0);
    // `at_start` is a meter up the road.
    assert_eq!(route(turn.clone()), [(499.0, vec![false, true])]);
    let every = lanes(&[(ON, 1), (ON | RIGHT, 2)], 2);
    let none = lanes(&[(ON, 0), (ON, 0)], 1);
    assert_eq!(route(every), [], "either lane will do");
    assert_eq!(route(none), [], "no lane for a truck");
    let round = over_junctions(EdgeKind::Roundabout, 500.0, &[turn]);
    assert_eq!(named(round, 1000.0), [(499.0, vec![false, true])]);
}

#[test]
fn an_interchange_built_as_one_junction_turns_with_its_lanes_where_the_ramp_leaves() {
    // The junction begins 200 m up the road. A ramp to the left leaves it right away, and
    // the one to the right 300 m on.
    let mut b = GraphBuilder::new();
    let mut vertex = |x: f32, z: f32| (b.add_vertex([x, z]), [x, z]);
    let (start, into) = (vertex(0.0, 0.0), vertex(0.0, -200.0));
    let (left, on, right) = (
        vertex(-200.0, -250.0),
        vertex(0.0, -800.0),
        vertex(100.0, -520.0),
    );
    let ends = [
        vertex(-900.0, -250.0),
        vertex(0.0, -1500.0),
        vertex(900.0, -520.0),
    ];
    let mut add = |kind: EdgeKind, from: (u32, [f32; 2]), to: (u32, [f32; 2]), by: &[[f32; 2]]| {
        let shape = [&[from.1], by, &[to.1]].concat();
        assert!(b.add_edge_of(kind, 0, from.0, to.0, shape, SPEED, 1.0));
    };
    add(EdgeKind::Road, start, into, &[]);
    add(EdgeKind::Junction, into, left, &[[0.0, -230.0]]);
    add(EdgeKind::Junction, into, on, &[]);
    let ramp = [[0.0, -500.0], [20.0, -520.0]];
    add(EdgeKind::Junction, into, right, &ramp);
    for (from, to) in [left, on, right].into_iter().zip(ends) {
        add(EdgeKind::Road, from, to, &[]);
    }
    // From left to right: only to the left, to the left or on, on or to the right.
    let ways = [LEFT, LEFT | ON, ON | RIGHT];
    for (to, leads) in [(left, [1, 1, 0]), (on, [0, 1, 1]), (right, [0, 0, 1])] {
        let of: Vec<_> = ways.into_iter().zip(leads).collect();
        b.set_lanes(into.0, to.0, lanes(&of, 1));
    }
    let route = way(&Router::new(b.finish("interchange")), [890.0, -520.0]);
    let [turn] = route.stretches[..] else {
        panic!("one turn: {:?}", route.stretches);
    };
    // `at_start` is a meter up the road.
    assert!((turn.from_m - 499.0).abs() < 10.0, "{turn:?}");
    assert!(turn.bend_deg.is_some_and(|bend| (bend - 90.0).abs() < 5.0));
    // The ramp to the left is behind the truck there, and so is the lane that led only to it.
    let [hint] = &route.lanes[..] else {
        panic!("the lanes of the turn: {:?}", route.lanes);
    };
    assert_eq!(hint.at_m, turn.from_m);
    let lanes: Vec<_> = hint.lanes.iter().map(|l| (l.ways, l.used)).collect();
    assert_eq!(lanes, [(ON, false), (ON | RIGHT, true)]);
}

#[test]
fn a_ramp_that_leaves_at_a_small_angle_is_told_where_it_leaves() {
    // The ramp leaves the road at 6 degrees 200 m into the junction and turns 200 m later.
    let mut b = GraphBuilder::new();
    let line = [[0.0, 0.0], [0.0, -200.0], [0.0, -900.0], [0.0, -1500.0]];
    let v = line.map(|p| b.add_vertex(p));
    let (end, far) = ([120.0, -640.0], [900.0, -640.0]);
    let (e, f) = (b.add_vertex(end), b.add_vertex(far));
    let ramp = vec![line[1], [0.0, -400.0], [21.0, -600.0], [50.0, -640.0], end];
    for (kind, from, to, shape) in [
        (EdgeKind::Road, v[0], v[1], vec![line[0], line[1]]),
        (EdgeKind::Junction, v[1], v[2], vec![line[1], line[2]]),
        (EdgeKind::Road, v[2], v[3], vec![line[2], line[3]]),
        (EdgeKind::Junction, v[1], e, ramp),
        (EdgeKind::Road, e, f, vec![end, far]),
    ] {
        assert!(b.add_edge_of(kind, 0, from, to, shape, SPEED, 1.0));
    }
    b.set_lanes(v[1], v[2], lanes(&[(ON, 1), (RIGHT, 0)], 1));
    b.set_lanes(v[1], e, lanes(&[(ON, 0), (RIGHT, 1)], 1));
    let route = way(&Router::new(b.finish("ramp")), [890.0, -640.0]);
    let turn = route.stretches[0];
    assert!((400.0..530.0).contains(&turn.from_m), "{turn:?}");
    let [hint] = &route.lanes[..] else {
        panic!("the lanes of the turn: {:?}", route.lanes);
    };
    assert_eq!(hint.at_m, turn.from_m);
    let lanes: Vec<_> = hint.lanes.iter().map(|l| (l.ways, l.used)).collect();
    assert_eq!(lanes, [(ON, false), (RIGHT, true)]);
}

#[test]
fn lanes_beside_a_dead_end_are_not_named_unless_the_route_turns_there() {
    let turn = lanes(&[(ON, 1), (RIGHT, 0)], 1);
    let beside = |length: f32| {
        let mut b = over_junctions(EdgeKind::Junction, 500.0, std::slice::from_ref(&turn));
        let from = b.vertex_position(1);
        let mouth = [from[0] + 20.0, from[1]];
        let end = [mouth[0] + length, mouth[1]];
        let (m, e) = (b.add_vertex(mouth), b.add_vertex(end));
        assert!(b.add_edge_of(EdgeKind::Junction, 0, 1, m, vec![from, mouth], SPEED, 1.0));
        assert!(b.add_edge(m, e, vec![mouth, end], SPEED, 1.0));
        named(b, 1000.0)
    };
    assert_eq!(beside(400.0), [(499.0, vec![true, false])], "a road");
    assert_eq!(beside(100.0), [], "a dead end");
    let corner = way(&dead_end_at_a_corner(&turn), [400.0, -200.0]);
    assert_eq!(corner.lanes.len(), 1, "{:?}", corner.stretches);
}

/// A road north that turns right at a junction 200 m on, whose way straight on ends after 100 m.
fn dead_end_at_a_corner(of: &Lanes) -> Router {
    let mut b = GraphBuilder::new();
    let start = b.add_vertex([0.0, 0.0]);
    let begins = b.add_vertex([0.0, -180.0]);
    assert!(b.add_edge(start, begins, vec![[0.0; 2]; 2], SPEED, 1.0));
    for (mouth, end) in [
        ([20.0, -200.0], [400.0, -200.0]),
        ([0.0, -220.0], [0.0, -320.0]),
    ] {
        let (m, e) = (b.add_vertex(mouth), b.add_vertex(end));
        let shape = vec![[0.0, -180.0], [0.0, -200.0], mouth];
        assert!(b.add_edge_of(EdgeKind::Junction, 0, begins, m, shape, SPEED, 1.0));
        assert!(b.add_edge(m, e, vec![mouth, end], SPEED, 1.0));
        b.set_lanes(begins, m, of.clone());
    }
    Router::new(b.finish("corner"))
}

#[test]
fn a_junction_close_ahead_decides_between_lanes_that_both_lead_on() {
    let turn = lanes(&[(ON, 0), (ON, 0), (RIGHT, 1)], 1);
    let both = |leads: [u8; 3], leaving: u8| {
        lanes(
            &[(ON, leads[0]), (ON, leads[1]), (ON | RIGHT, leads[2])],
            leaving,
        )
    };
    let used = |road: f32, first: Lanes, second: &Lanes| {
        let all = over_junctions(EdgeKind::Junction, road, &[first, second.clone()]);
        let named = named(all, 3.0 * road);
        named.into_iter().map(|(_, used)| used).collect::<Vec<_>>()
    };
    let last = vec![false, false, true];
    // Each lane goes on in its own.
    assert_eq!(
        used(200.0, both([1, 2, 4], 3), &turn),
        [last.clone(), last.clone()]
    );
    // Shifted by one: the middle lane comes out in the last.
    assert_eq!(
        used(200.0, both([2, 4, 0], 3), &turn),
        [vec![false, true, false], last.clone()]
    );
    // Far enough to change lanes, or a road of another width: only what the junction itself asks.
    assert_eq!(
        used(400.0, both([1, 2, 4], 3), &turn),
        std::slice::from_ref(&last)
    );
    assert_eq!(
        used(200.0, both([1, 2, 2], 2), &turn),
        std::slice::from_ref(&last)
    );
    // Round a roundabout there is time to change them.
    let mut round = over_junctions(EdgeKind::Roundabout, 200.0, &[both([1, 2, 4], 3)]);
    let end = round.vertex_count() as u32 - 1;
    let mut on = |kind, length: f32| {
        let last = round.vertex_count() as u32 - 1;
        let at = round.vertex_position(last);
        let next = round.add_vertex([0.0, at[1] - length]);
        let shape = vec![at, [0.0, at[1] - length]];
        assert!(round.add_edge_of(kind, 0, last, next, shape, SPEED, 1.0));
    };
    on(EdgeKind::Junction, 30.0);
    on(EdgeKind::Road, 200.0);
    round.set_lanes(end, end + 1, turn.clone());
    assert_eq!(named(round, 600.0), [(429.0, last.clone())]);
    // No lane does for both: those of the first are named.
    assert_eq!(
        used(200.0, both([1, 2, 0], 3), &turn),
        [vec![true, true, false], last.clone()]
    );
}

#[test]
fn a_widening_passes_the_lanes_on_and_is_not_named_itself() {
    let wider = lanes(&[(ON, 0b001), (ON, 0b110)], 3);
    let first = lanes(&[(ON, 1), (ON | RIGHT, 2)], 2);
    let turn = lanes(&[(ON, 0), (ON, 0), (RIGHT, 1)], 1);
    let all = over_junctions(EdgeKind::Junction, 100.0, &[first, wider, turn]);
    // The turn is 230 m past the first junction, with the widening between them.
    assert_eq!(
        named(all, 450.0),
        [(99.0, vec![false, true]), (359.0, vec![false, false, true])]
    );
}

/// [`ring_of_pieces`] with two lanes in and round, numbered from the left, which is the inner side of an anticlockwise
/// ring. The outer lane leads off at every arm and on, the inner one only on, except at the arm at 270 degrees, where
/// both lead off. `on` is where the two lanes into the ring come out.
fn ring_with_lanes(on: [u8; 2]) -> GraphBuilder {
    let mut b = ring_of_pieces(false);
    for arm in 0..4 {
        let (leave, join) = (arm * 2, arm * 2 + 1);
        let (off, enter) = (8 + arm * 4, 9 + arm * 4);
        let last = arm == 3;
        b.set_lanes(leave, join, lanes(&[(ON, 1), (ON, 2)], 2));
        b.set_lanes(
            leave,
            off,
            lanes(
                &[(RIGHT, u8::from(last)), (RIGHT, if last { 2 } else { 1 })],
                1 + u8::from(last),
            ),
        );
        b.set_lanes(enter, join, lanes(&[(RIGHT, on[0]), (RIGHT, on[1])], 2));
    }
    assert_eq!(b.mark_rings(), 1);
    b
}

/// The lanes named from the arm at 0 degrees to the one at `arm`: where, their arrows and which are used.
fn round_to(b: GraphBuilder, arm: f32) -> Vec<(Vec<Way>, bool)> {
    let router = Router::new(b.finish("lanes"));
    let from = (router.snap(round(80.0, 35.0), SnapOptions::anywhere(5.0))).unwrap();
    let to = router.snap_all(round(80.0, arm + 10.0), 5.0, 1.0);
    let route = router.route(from, &to, RouteMode::Best).unwrap();
    let Some(hint) = route.lanes.first() else {
        return Vec::new();
    };
    assert_eq!(route.lanes.len(), 1, "none on the way round or off it");
    assert!((hint.at_m - route.stretches[0].from_m).abs() < 0.1);
    (hint.lanes.iter())
        .map(|lane| (Way::all_in(lane.ways).collect(), lane.used))
        .collect()
}

#[test]
fn a_ring_of_pieces_tells_which_lane_to_enter_it_by() {
    use Way::{Left, SharpRight, Through};
    let each = || ring_with_lanes([1, 2]);
    // Off at the first two arms only from the outer lane, and at the third from both. The arrows show every arm a
    // lane leads to without going round again.
    let first = round_to(each(), 90.0);
    let used = |lanes: &[(Vec<Way>, bool)]| lanes.iter().map(|lane| lane.1).collect::<Vec<_>>();
    assert_eq!(used(&first), [false, true]);
    assert_eq!(used(&round_to(each(), 180.0)), [false, true]);
    assert_eq!(round_to(each(), 270.0), [], "either lane will do");
    // The first arm is a turn of 115 degrees to the right, the next 25 and the last 65 to the left.
    assert_eq!(first[0].0, [Left]);
    assert!(
        first[1].0.contains(&Through) && first[1].0.contains(&SharpRight),
        "{first:?}"
    );
    // A lane that does not lead onto the ring.
    assert_eq!(
        used(&round_to(ring_with_lanes([0, 1]), 270.0)),
        [false, true]
    );

    // Where the lanes of two pieces do not fit nothing is told.
    let mut b = ring_of_pieces(false);
    b.set_lanes(9, 1, lanes(&[(RIGHT, 1), (RIGHT, 2)], 2));
    for arm in 0..4 {
        b.set_lanes(arm * 2, arm * 2 + 1, lanes(&[(ON, 1)], 1));
    }
    assert_eq!(b.mark_rings(), 1);
    assert_eq!(round_to(b, 180.0), []);
}

#[test]
fn a_single_lane_is_kept_only_on_a_ring() {
    let one = lanes(&[(ON, 1)], 1);
    let kept = |kind| {
        let graph = over_junctions(kind, 500.0, std::slice::from_ref(&one)).finish("lanes");
        assert_eq!(RouteGraph::from_bytes(&graph.to_bytes()), Ok(graph.clone()));
        graph.lanes(1).is_some()
    };
    assert!(kept(EdgeKind::Ring));
    assert!(!kept(EdgeKind::Junction) && !kept(EdgeKind::Roundabout));
}

#[test]
fn lanes_survive_the_file_and_damaged_ones_are_refused() {
    let turn = lanes(&[(ON, 0), (ON | RIGHT, 1)], 1);
    let mut b = over_junctions(EdgeKind::Junction, 500.0, &[turn.clone(), turn.clone()]);
    b.set_lanes(0, 1, turn.clone()); // a road
    b.set_lanes(1, 2, lanes(&[(ON, 2), (ON, 0)], 1)); // leads past the last lane: not taken
    let graph = b.finish("lanes");
    let bytes = graph.to_bytes();
    assert_eq!(RouteGraph::from_bytes(&bytes), Ok(graph.clone()));
    let of = |g: &RouteGraph| -> Vec<Option<Lanes>> {
        (0..g.edge_count() as u32)
            .map(|e| g.lanes(e).cloned())
            .collect()
    };
    let some = Some(turn);
    assert_eq!(of(&graph), [None, some.clone(), None, some.clone(), None]);
    let part = graph.clipped([-10.0, -1600.0], [10.0, -1000.0]);
    assert_eq!(of(&part), [some, None], "with the edge's new number");

    // The table is a count, then for each: the edge, two counts and two lanes of two bytes.
    let table = bytes.len() - 4 - 2 * 10;
    let damaged = |at: usize, with: u8| {
        let mut bytes = bytes.clone();
        bytes[table + at] = with;
        RouteGraph::from_bytes(&bytes).is_err()
    };
    assert!(damaged(0, 3), "one more than there is");
    assert!(damaged(3, 0xff), "far too many");
    assert!(damaged(4, 0), "a road");
    assert!(damaged(4, 99), "no edge");
    assert!(damaged(8, 1), "one lane");
    assert!(damaged(8, 9), "too many lanes");
    assert!(damaged(9, 0), "it leads into no lane");
    assert!(damaged(9, 9));
    assert!(damaged(11, 2), "a lane past the last");
    for cut in 1..=24 {
        assert!(RouteGraph::from_bytes(&bytes[..bytes.len() - cut]).is_err());
    }
}

const MODES: [RouteMode; 3] = [RouteMode::Best, RouteMode::Shortest, RouteMode::SmallRoads];

/// From S (0,0) to T (1000,0) by three ways, with a road before S and one after T: straight on over a slow road
/// with three traffic lights, round the north on a highway, and round the south on a country road.
fn three_ways() -> RouteGraph {
    let mut b = GraphBuilder::new();
    let ends = [[-100.0, 0.0], [0.0, 0.0], [1000.0, 0.0], [1100.0, 0.0]];
    let v = ends.map(|p| b.add_vertex(p));
    assert!(b.add_edge(v[0], v[1], vec![ends[0], ends[1]], 10.0, 1.0));
    assert!(b.add_edge(v[2], v[3], vec![ends[2], ends[3]], 10.0, 1.0));
    let mut by = |over: [f32; 2], speed: f32, class: RoadClass| {
        let middle = b.add_vertex(over);
        for (from, to) in [(v[1], middle), (middle, v[2])] {
            let shape = vec![b.vertex_position(from), b.vertex_position(to)];
            assert!(b.add_road(from, to, shape, speed, 1.0, class));
        }
        middle
    };
    let town = by([500.0, 0.0], 10.0, RoadClass::Local);
    by([500.0, -600.0], 30.0, RoadClass::Highway);
    by([500.0, 400.0], 15.0, RoadClass::Local);
    b.set_lights(v[1], town, vec![1]);
    b.set_lights(town, v[2], vec![1]);
    b.finish("three-ways")
}

#[test]
fn each_mode_takes_the_way_it_is_for_and_tells_its_real_time() {
    let router = Router::new(three_ways());
    let from = at(&router, [-50.0, 0.0]);
    let target = [1050.0, 0.0];
    // 50 m at 10 m/s at either end, and the way between.
    let highway = 2.0 * 500.0_f32.hypot(600.0);
    let country = 2.0 * 500.0_f32.hypot(400.0);
    for (mode, z, length_m, time_s) in [
        (RouteMode::Best, -600.0, highway, highway / 30.0),
        (RouteMode::Shortest, 0.0, 1000.0, 100.0),
        (RouteMode::SmallRoads, 400.0, country, country / 15.0),
    ] {
        let route = router.route_near(from, target, 30.0, 2.0, mode);
        let route = route.expect("a way");
        assert!(route.points.contains(&[500.0, z]), "{mode:?}: {route:?}");
        assert!((route.length_m - length_m - 100.0).abs() < 0.5, "{mode:?}");
        assert!((route.time_s - time_s - 10.0).abs() < 0.1, "{mode:?}");
        let reach = router.reach_near(from, &[target], 30.0, 2.0, mode)[0].expect("a way");
        assert!((reach.road_m - route.length_m).abs() < 0.5, "{mode:?}");
        assert!((reach.time_s - route.time_s).abs() < 0.1, "{mode:?}");
        // On the road it is on there is one way, and it takes its time and no more.
        let near = router.route_near(from, [-20.0, 0.0], 10.0, 2.0, mode);
        let ahead = router.reach_near(from, &[[-20.0, 0.0]], 10.0, 2.0, mode)[0];
        assert!((near.expect("ahead").time_s - 3.0).abs() < 0.01);
        assert!((ahead.expect("ahead").time_s - 3.0).abs() < 0.01);
    }
}

#[test]
fn best_goes_a_little_out_of_its_way_for_a_traffic_light_and_not_far() {
    // Two ways alike but for a light on the straight one.
    let with_detour = |z: f32| {
        let mut b = GraphBuilder::new();
        let ends = [[-100.0, 0.0], [0.0, 0.0], [1000.0, 0.0], [1100.0, 0.0]];
        let v = ends.map(|p| b.add_vertex(p));
        let round = b.add_vertex([500.0, z]);
        for (i, j) in [
            (v[0], v[1]),
            (v[1], v[2]),
            (v[1], round),
            (round, v[2]),
            (v[2], v[3]),
        ] {
            let shape = vec![b.vertex_position(i), b.vertex_position(j)];
            assert!(b.add_edge(i, j, shape, SPEED, 1.0));
        }
        b.set_lights(v[1], v[2], vec![1]);
        let router = Router::new(b.finish("light"));
        let from = at(&router, [-50.0, 0.0]);
        let route = router.route_near(from, [1050.0, 0.0], 30.0, 2.0, RouteMode::Best);
        route.expect("a way").lights_m.len()
    };
    assert_eq!(with_detour(150.0), 0, "44 m more, 4 seconds");
    assert_eq!(with_detour(500.0), 1, "414 m more, 41 seconds");
}

#[test]
fn small_roads_takes_no_ferry_to_keep_off_a_highway() {
    let mut b = GraphBuilder::new();
    let ends = [[-100.0, 0.0], [0.0, 0.0], [1000.0, 0.0], [1100.0, 0.0]];
    let v = ends.map(|p| b.add_vertex(p));
    let cape = b.add_vertex([500.0, 200.0]);
    let shape = |i: usize, j: usize| vec![ends[i], ends[j]];
    assert!(b.add_edge(v[0], v[1], shape(0, 1), 20.0, 1.0));
    assert!(b.add_edge(v[2], v[3], shape(2, 3), 20.0, 1.0));
    let sea = shape(1, 2);
    assert!(b.add_edge_of(EdgeKind::Line, 0, v[1], v[2], sea, 20.0, 1.0));
    for (from, to) in [(v[1], cape), (cape, v[2])] {
        let shape = vec![b.vertex_position(from), b.vertex_position(to)];
        assert!(b.add_road(from, to, shape, 25.0, 1.0, RoadClass::Highway));
    }
    let router = Router::new(b.finish("ferry"));
    let from = at(&router, [-50.0, 0.0]);
    let route = router.route_near(from, [1050.0, 0.0], 30.0, 2.0, RouteMode::SmallRoads);
    assert_eq!(route.expect("a way").ferry_m(), 0.0);
}

#[test]
fn no_mode_cuts_through_a_depot_or_turns_round_for_free() {
    // A depot 100 m through, or 300 m round it.
    let mut b = GraphBuilder::new();
    let points = [
        [-100.0, 0.0],
        [0.0, 0.0],
        [100.0, 0.0],
        [200.0, 0.0],
        [0.0, 100.0],
        [100.0, 100.0],
    ];
    let v = points.map(|p| b.add_vertex(p));
    for (i, j, penalty) in [
        (0, 1, 1.0),
        (1, 2, 4.0),
        (2, 3, 1.0),
        (1, 4, 1.0),
        (4, 5, 1.0),
        (5, 2, 1.0),
    ] {
        assert!(b.add_edge(v[i], v[j], vec![points[i], points[j]], SPEED, penalty));
    }
    let depot = Router::new(b.finish("depot"));
    // A dead end 50 m ahead to turn round in, or a loop of 800 m that comes back the other way.
    let mut b = GraphBuilder::new();
    let (home, out, back) = ([-100.0, 0.0], [0.0, 0.0], [0.0, 1.0]);
    let v = [
        home,
        out,
        back,
        [-100.0, 1.0],
        [50.0, 0.0],
        [50.0, 1.0],
        [0.0, 400.0],
    ];
    let at_vertex = v.map(|p| b.add_vertex(p));
    for (i, j) in [(0, 1), (1, 4), (5, 2), (1, 6), (6, 2), (2, 3)] {
        assert!(b.add_edge(at_vertex[i], at_vertex[j], vec![v[i], v[j]], SPEED, 1.0));
    }
    assert!(b.add_turn_round(at_vertex[4], at_vertex[5]));
    let dead_end = Router::new(b.finish("dead-end"));
    for mode in MODES {
        let from = at(&depot, [-50.0, 0.0]);
        let round = depot.route_near(from, [150.0, 0.0], 30.0, 2.0, mode);
        assert_eq!(round.expect("a way").length_m.round(), 400.0, "{mode:?}");
        let east = SnapOptions {
            radius_m: 5.0,
            heading: Some([1.0, 0.0]),
        };
        let from = dead_end.snap([-90.0, 0.0], east).expect("on the road");
        let to = dead_end.snap_all([-50.0, 1.0], 0.5, 0.1);
        let route = dead_end.route(from, &to, mode).expect("a way");
        let turns = |r: &Route| r.stretches.iter().any(|s| s.kind == EdgeKind::UTurn);
        // Turning round costs a minute; the loop is 20 seconds more than that.
        assert_eq!(turns(&route), mode != RouteMode::Shortest, "{mode:?}");
    }
}

#[test]
fn what_a_road_is_survives_the_file_and_an_impossible_one_is_refused() {
    let mut b = GraphBuilder::new();
    let points = [0.0, 100.0, 200.0, 300.0, 400.0].map(|x| [x, 0.0]);
    let v = points.map(|p| b.add_vertex(p));
    let classes = [
        RoadClass::Highway,
        RoadClass::Divided,
        RoadClass::Local,
        RoadClass::Unknown,
    ];
    for (i, class) in classes.into_iter().enumerate() {
        let shape = vec![points[i], points[i + 1]];
        assert!(b.add_road(v[i], v[i + 1], shape, SPEED, 1.0 + i as f32, class));
    }
    let graph = b.finish("test-map");
    let bytes = graph.to_bytes();
    let read = RouteGraph::from_bytes(&bytes).expect("a graph");
    assert_eq!(read, graph);
    for (i, class) in classes.into_iter().enumerate() {
        let edge = read.edge(i as u32);
        assert_eq!((edge.class, edge.penalty), (class, 1.0 + i as f32));
    }
    // After the head with an id of 8 bytes, the three counts and 5 vertices: from, to, cost, length, penalty, class.
    let edge = 8 + 4 + 4 + 8 + 12 + 5 * 8;
    let refused = |at: usize, with: &[u8]| {
        let mut bytes = bytes.clone();
        bytes[edge + at..edge + at + with.len()].copy_from_slice(with);
        matches!(RouteGraph::from_bytes(&bytes), Err(FormatError::Corrupt(_)))
    };
    assert!(refused(20, &[4]), "no such class");
    for penalty in [0.5, -1.0, f32::NAN, f32::INFINITY] {
        assert!(refused(16, &penalty.to_le_bytes()), "{penalty}");
    }
}

#[test]
fn dealers_and_landmarks_are_searched_by_name_kind_and_city_and_survive_the_file() {
    let mut b = GraphBuilder::new();
    b.add_vertex([0.0, 0.0]);
    b.add_place(1, 0, [1000.0, 0.0]);
    b.name_city(1, "Lyon");
    b.add_poi(PoiKind::Dealer, [900.0, 0.0], "Volvo");
    b.add_poi(PoiKind::Landmark, [1200.0, 0.0], "Old Lighthouse");
    b.add_poi(PoiKind::Landmark, [1.0, 0.0], "  ");
    b.add_poi(PoiKind::Dealer, [f32::NAN, 0.0], "Scania");
    let graph = b.finish("map");
    let without = GraphBuilder::new().finish("map").to_bytes().len();
    let bytes = graph.to_bytes();
    let read = RouteGraph::from_bytes(&bytes).unwrap();
    assert_eq!(read.pois(), graph.pois());
    assert_eq!(read.pois().len(), 2, "no name and no position are not kept");

    let found = |query: &str| -> Vec<(FoundKind, &str, Option<&str>)> {
        (read.search(query, Some([0.0, 0.0]), 10).iter())
            .map(|f| (f.kind, f.name, f.city))
            .collect()
    };
    let dealer = (FoundKind::Dealer, "Volvo", Some("Lyon"));
    let landmark = (FoundKind::Landmark, "Old Lighthouse", Some("Lyon"));
    assert_eq!(found("volvo"), [dealer]);
    assert_eq!(found("Truck Dealer"), [dealer]);
    assert_eq!(found("Lkw-Händler"), [dealer]);
    assert_eq!(found("landmark"), [landmark]);
    assert_eq!(found("lighthouse lyon"), [landmark]);
    assert_eq!(
        found("lyon"),
        [(FoundKind::City, "Lyon", None), dealer, landmark]
    );
    // A part of a kind's word asks for nothing.
    assert_eq!(found("land"), []);
    assert_eq!(found("volvo landmark"), []);

    // Cut anywhere inside the section, the file is refused.
    let section = bytes.len() - (4 + (11 + 5) + (11 + 14));
    assert!(section >= without);
    for cut in section + 1..bytes.len() {
        assert!(
            RouteGraph::from_bytes(&bytes[..cut]).is_err(),
            "cut at {cut}"
        );
    }
    assert!(
        RouteGraph::from_bytes(&bytes[..section])
            .unwrap()
            .pois()
            .is_empty()
    );
}

/// A border from W (0,0) to E (400,0): cars and coaches go straight on, trucks round by a gate 60 m to the south.
/// A road leads there and one goes on.
fn border(truck_lane: bool) -> RouteGraph {
    let mut b = GraphBuilder::new();
    let ends = [[-100.0, 0.0], [0.0, 0.0], [400.0, 0.0], [500.0, 0.0]];
    let v = ends.map(|p| b.add_vertex(p));
    assert!(b.add_edge(v[0], v[1], vec![ends[0], ends[1]], 20.0, 1.0));
    assert!(b.add_edge(v[2], v[3], vec![ends[2], ends[3]], 20.0, 1.0));
    let mut by = |over: [f32; 2], speed: f32, closed: u8| {
        let middle = b.add_vertex(over);
        for (from, to) in [(v[1], middle), (middle, v[2])] {
            let shape = vec![b.vertex_position(from), b.vertex_position(to)];
            assert!(b.add_edge(from, to, shape, speed, 1.0));
            b.set_closed(from, to, closed);
        }
    };
    by([200.0, 0.0], 20.0, Vehicle::Truck.bit());
    if truck_lane {
        by(
            [200.0, 60.0],
            10.0,
            Vehicle::Coach.bit() | Vehicle::Car.bit(),
        );
    }
    b.finish("border")
}

#[test]
fn each_vehicle_keeps_to_the_lanes_that_are_its_own() {
    let way = |router: &Router, mode, vehicle| {
        let from = at(router, [-50.0, 0.0]);
        let drive = Drive { mode, vehicle };
        let target = [450.0, 0.0];
        let route = router.route_near(from, target, 30.0, 2.0, drive);
        let route = route.expect("a way");
        let reach = router.reach_near(from, &[target], 30.0, 2.0, drive)[0].expect("a way");
        assert!((reach.time_s - route.time_s).abs() < 0.1);
        route
    };
    let router = Router::new(border(true));
    for mode in MODES {
        let truck = way(&router, mode, Vehicle::Truck);
        assert!(truck.points.contains(&[200.0, 60.0]), "{mode:?}: {truck:?}");
        for vehicle in [Vehicle::Coach, Vehicle::Car] {
            let straight = way(&router, mode, vehicle);
            assert!(!straight.points.contains(&[200.0, 60.0]), "{mode:?}");
            assert!((straight.time_s - 25.0).abs() < 0.1, "{mode:?}");
        }
    }
    // Where there is no other way it is the way, and takes no longer than it does.
    let router = Router::new(border(false));
    let truck = way(&router, RouteMode::Best, Vehicle::Truck);
    assert!((truck.time_s - 25.0).abs() < 0.1, "{truck:?}");
}

#[test]
fn what_a_road_is_closed_to_survives_the_file_and_a_damaged_one_is_refused() {
    let graph = border(true);
    let bytes = graph.to_bytes();
    assert_eq!(RouteGraph::from_bytes(&bytes), Ok(graph.clone()));
    let part = graph.clipped([-10.0, -10.0], [410.0, 70.0]);
    let of = |graph: &RouteGraph| -> Vec<u8> {
        (0..graph.edge_count() as u32)
            .map(|e| graph.closed_to(e))
            .filter(|&closed| closed != 0)
            .collect()
    };
    let mut closed = of(&part);
    closed.sort_unstable();
    assert_eq!(closed, [1, 1, 6, 6]);

    // The section: a count, then an edge and its vehicles four times over.
    let section = bytes.len() - (4 + 4 * 5);
    let before = RouteGraph::from_bytes(&bytes[..section]).expect("a file from before it");
    assert!(of(&before).is_empty());
    for cut in section + 1..bytes.len() {
        assert!(RouteGraph::from_bytes(&bytes[..cut]).is_err(), "{cut}");
    }
    let damaged = |at: usize, value: u8| {
        let mut bytes = bytes.clone();
        bytes[section + at] = value;
        RouteGraph::from_bytes(&bytes).is_err()
    };
    assert!(damaged(4 + 1, 1), "no such edge");
    assert!(damaged(4 + 4, 0), "closed to nothing");
    assert!(damaged(4 + 4, 8), "no such vehicle");
}
