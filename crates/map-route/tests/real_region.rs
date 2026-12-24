//! The real map region kept in `local/fixtures/real-region` (git-ignored; see "Building the real map region" in
//! docs/development.md): a part of the game's map from Calais
//! past Lille, Brussels and Antwerp to Rotterdam, with the route graph clipped to it. These tests keep the fixture
//! whole and meaningful, so a long road with real stops, cities and countries is there when something needs one.

use std::path::PathBuf;

use map_route::{RouteGraph, Router, StopKind, peek_source_map_id};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/fixtures/real-region")
}

/// The fixture is game data and is not in the repository, so a checkout that has not built it skips these tests.
fn present() -> bool {
    let there = dir().join("region.pmtiles.cabroute").is_file();
    if !there {
        eprintln!(
            "skipped: no real map region in local/fixtures/real-region (docs/development.md says how to build it)"
        );
    }
    there
}

fn graph_bytes() -> Vec<u8> {
    std::fs::read(dir().join("region.pmtiles.cabroute")).expect("the fixture graph")
}

fn graph() -> RouteGraph {
    RouteGraph::from_bytes(&graph_bytes()).expect("the fixture graph reads")
}

#[test]
fn the_package_manifest_and_graph_belong_together() {
    if !present() {
        return;
    }
    let manifest = std::fs::read_to_string(dir().join("region.pmtiles.manifest.json")).unwrap();
    let id = peek_source_map_id(&graph_bytes()).expect("the graph names its map");
    assert!(
        manifest.contains(&format!("\"sourceMapId\": \"{id}\"")),
        "the manifest's sourceMapId is the graph's"
    );
    let size = std::fs::metadata(dir().join("region.pmtiles"))
        .unwrap()
        .len();
    assert!(
        manifest.contains(&format!("\"packageSize\": {size}")),
        "the manifest describes this package"
    );
    // Nothing of the player in it: the profile is the scratch one made for the build.
    assert!(manifest.contains("\"name\": \"scratch\""));
}

#[test]
fn cities_are_named_in_english_with_their_countries() {
    if !present() {
        return;
    }
    let g = graph();
    let at = |x: f32, z: f32| {
        let found = g.locate([x, z]).expect("a city");
        (found.city.to_owned(), found.country.map(str::to_owned))
    };
    assert_eq!(
        at(-31140.0, -5505.0),
        ("Calais".into(), Some("France".into()))
    );
    assert_eq!(
        at(-23504.0, -3583.0),
        ("Brussels".into(), Some("Belgium".into()))
    );
    assert_eq!(
        at(-20545.0, -9305.0),
        ("Rotterdam".into(), Some("Netherlands".into()))
    );
}

#[test]
fn a_long_road_runs_from_calais_to_rotterdam() {
    if !present() {
        return;
    }
    let g = graph();
    let place = |name: &str| g.search(name, None, 1)[0].position;
    let (from, to) = (place("calais"), place("rotterdam"));
    let router = Router::new(g);
    let starts = router.snap_all(from, 1500.0, 1500.0);
    let ends = router.snap_all(to, 1500.0, 1500.0);
    let route = starts
        .iter()
        .take(60)
        .filter_map(|start| router.route(*start, &ends, map_route::RouteMode::Best))
        .min_by(|a, b| a.time_s.total_cmp(&b.time_s))
        .expect("a route between the two cities");
    assert!(
        (10_000.0..25_000.0).contains(&route.length_m),
        "{} m",
        route.length_m
    );
    assert!(route.points.len() > 500, "{} points", route.points.len());
    assert!(!route.stretches.is_empty(), "junctions along it");
}

#[test]
fn the_region_has_stops_of_every_kind() {
    if !present() {
        return;
    }
    let g = graph();
    let count = |kind: StopKind| g.stops().iter().filter(|s| s.kind == kind).count();
    assert!(count(StopKind::Fuel) > 10, "{} fuel", count(StopKind::Fuel));
    assert!(count(StopKind::Rest) > 10, "{} rest", count(StopKind::Rest));
    assert!(
        count(StopKind::Repair) > 0,
        "{} repair",
        count(StopKind::Repair)
    );
    assert!(
        count(StopKind::Garage) > 0,
        "{} garages",
        count(StopKind::Garage)
    );
}

#[test]
fn how_far_a_place_is_agrees_with_the_route_there() {
    if !present() {
        return;
    }
    let g = graph();
    let truck = g.search("calais", None, 1)[0].position;
    let targets: Vec<[f32; 2]> = g.stops().iter().step_by(10).map(|s| s.position).collect();
    let router = Router::new(g);
    let from = router.snap_leading_out(truck, 1500.0).expect("a road");
    let ways = router.reach_near(from, &targets, 300.0, 3.0, map_route::RouteMode::Best);
    let mut compared = 0;
    for (target, way) in targets.iter().zip(ways) {
        let route = router.route_near(from, *target, 300.0, 3.0, map_route::RouteMode::Best);
        assert_eq!(route.is_some(), way.is_some(), "{target:?}");
        if let (Some(route), Some(way)) = (route, way) {
            // Two ways can cost the same to within rounding, so the cost is what has to agree closely.
            assert!((route.time_s - way.time_s).abs() < 1.0, "{target:?}");
            let off = (route.length_m - way.length_m()).abs();
            assert!(off < 5.0 + route.length_m * 0.01, "{target:?}: {off} m");
            compared += 1;
        }
    }
    assert!(compared > 5, "{compared} compared");
}
