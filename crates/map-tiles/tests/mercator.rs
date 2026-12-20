//! `cabpilot-mercator-v1` against the shared fixture
//! (`docs/protocol/fixtures/mercator.json`, computed by an independent Python
//! implementation of the formulas in `map-package.md`) and its invariants.

use map_tiles::{EARTH_RADIUS_M, MercatorProjection, ProjectionError, TileId, WORLD_SPAN_M};
use serde_json::Value;

fn fixture() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/protocol/fixtures/mercator.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn projection(fixture: &Value) -> MercatorProjection {
    let p = &fixture["projection"];
    assert_eq!(p["type"], MercatorProjection::TYPE);
    assert_eq!(p["earthRadiusM"].as_f64().unwrap(), EARTH_RADIUS_M);
    MercatorProjection::new(
        p["originX"].as_f64().unwrap(),
        p["originZ"].as_f64().unwrap(),
        p["span"].as_f64().unwrap(),
    )
    .unwrap()
}

#[test]
fn every_case_of_the_shared_fixture_holds() {
    let fixture = fixture();
    let projection = projection(&fixture);
    let tol = &fixture["tolerance"];
    let (tol_deg, tol_tile, tol_m) = (
        tol["lonLatDegrees"].as_f64().unwrap(),
        tol["tileFraction"].as_f64().unwrap(),
        tol["gameMeters"].as_f64().unwrap(),
    );
    let cases = fixture["cases"].as_array().unwrap();
    assert!(cases.len() >= 10);
    let (mut inside, mut outside) = (0, 0);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let (x, z) = (case["x"].as_f64().unwrap(), case["z"].as_f64().unwrap());
        if !case["inside"].as_bool().unwrap() {
            outside += 1;
            assert!(!projection.contains(x, z), "{name}");
            assert_eq!(projection.to_lon_lat(x, z), None, "{name}");
            for zoom in [6, 14] {
                assert_eq!(projection.tile_of(x, z, zoom).unwrap(), None, "{name}");
            }
            continue;
        }
        inside += 1;
        assert!(projection.contains(x, z), "{name}");
        let (lon, lat) = projection.to_lon_lat(x, z).unwrap();
        assert!(
            (lon - case["lon"].as_f64().unwrap()).abs() <= tol_deg,
            "{name}: lon {lon}"
        );
        assert!(
            (lat - case["lat"].as_f64().unwrap()).abs() <= tol_deg,
            "{name}: lat {lat}"
        );
        // And back.
        let (bx, bz) = projection.from_lon_lat(lon, lat).unwrap();
        assert!(
            (bx - x).abs() <= tol_m && (bz - z).abs() <= tol_m,
            "{name}: round trip ({bx}, {bz})"
        );
        for tile in case["tiles"].as_array().unwrap() {
            let zoom = tile["zoom"].as_u64().unwrap() as u8;
            let (fx, fy) = projection.tile_position(x, z, zoom).unwrap();
            assert!(
                (fx - tile["fx"].as_f64().unwrap()).abs() <= tol_tile,
                "{name}: fx {fx} at zoom {zoom}"
            );
            assert!(
                (fy - tile["fy"].as_f64().unwrap()).abs() <= tol_tile,
                "{name}: fy {fy} at zoom {zoom}"
            );
            assert_eq!(
                projection.tile_of(x, z, zoom).unwrap(),
                Some(TileId {
                    zoom,
                    x: tile["tileX"].as_u64().unwrap() as u32,
                    y: tile["tileY"].as_u64().unwrap() as u32,
                }),
                "{name}: tile at zoom {zoom}"
            );
        }
    }
    assert!(
        inside >= 8 && outside >= 4,
        "{inside} inside, {outside} outside"
    );
}

#[test]
fn north_is_up_and_east_is_right() {
    let p = MercatorProjection::new(-1000.0, -1000.0, 2000.0).unwrap();
    let (lon0, lat0) = p.to_lon_lat(0.0, 0.0).unwrap();
    assert!(
        lon0.abs() < 1e-12 && lat0.abs() < 1e-12,
        "the center is (0, 0)"
    );
    let (east, _) = p.to_lon_lat(100.0, 0.0).unwrap();
    let (_, north) = p.to_lon_lat(0.0, -100.0).unwrap(); // z grows south
    let (_, south) = p.to_lon_lat(0.0, 100.0).unwrap();
    assert!(east > 0.0 && north > 0.0 && south < 0.0);
    // One game meter is one Mercator meter, and the tile row of a more northern point is smaller.
    let (fx0, fy0) = p.tile_position(0.0, 0.0, 14).unwrap();
    let (fx1, fy1) = p.tile_position(1.0, -1.0, 14).unwrap();
    let per_meter = 16384.0 / WORLD_SPAN_M;
    assert!((fx1 - fx0 - per_meter).abs() < 1e-9);
    assert!((fy0 - fy1 - per_meter).abs() < 1e-9);
}

#[test]
fn the_tile_range_holds_the_extent_and_not_the_far_edge() {
    // An extent that starts and ends exactly on tile edges at zoom 6 (the world
    // tile there is 626172.13 m wide, so use a span that cannot reach an edge
    // except at the center): the center of the extent is on tile (32, 32).
    let p = MercatorProjection::new(-1000.0, -1000.0, 2000.0).unwrap();
    assert_eq!(p.tile_range(6).unwrap(), (31, 31, 32, 32));
    // At zoom 0 everything is one tile.
    assert_eq!(p.tile_range(0).unwrap(), (0, 0, 0, 0));
    // Every point inside the extent is in the range.
    for zoom in [0, 6, 14] {
        let (x0, y0, x1, y1) = p.tile_range(zoom).unwrap();
        for (x, z) in [(-1000.0, -1000.0), (999.999, 999.999), (0.0, 0.0)] {
            let tile = p.tile_of(x, z, zoom).unwrap().unwrap();
            assert!((x0..=x1).contains(&tile.x) && (y0..=y1).contains(&tile.y));
        }
    }
}

#[test]
fn a_bad_projection_or_zoom_is_refused() {
    for (x, z, s) in [
        (f64::NAN, 0.0, 10.0),
        (0.0, f64::INFINITY, 10.0),
        (0.0, 0.0, 0.0),
        (0.0, 0.0, -5.0),
        (0.0, 0.0, f64::NAN),
    ] {
        assert_eq!(
            MercatorProjection::new(x, z, s),
            Err(ProjectionError::NotFinite)
        );
    }
    let p = MercatorProjection::new(0.0, 0.0, 10.0).unwrap();
    assert_eq!(
        p.tile_position(1.0, 1.0, 25),
        Err(ProjectionError::ZoomTooHigh(25))
    );
    assert_eq!(p.from_lon_lat(f64::NAN, 0.0), None);
    assert_eq!(p.from_lon_lat(0.0, 90.0), None);
    // A longitude and latitude that land outside the extent give nothing.
    assert_eq!(p.from_lon_lat(10.0, 10.0), None);
}

#[test]
fn the_manifest_block_names_the_projection() {
    let p = MercatorProjection::new(-93118.0, -121962.0, 262144.0).unwrap();
    let json = serde_json::to_value(p.info()).unwrap();
    assert_eq!(json["type"], "cabpilot-mercator-v1");
    assert_eq!(json["originX"], -93118.0);
    assert_eq!(json["originZ"], -121962.0);
    assert_eq!(json["span"], 262144.0);
    assert_eq!(json["zPositive"], "south");
    assert_eq!(json["earthRadiusM"], 6378137.0);
}

#[test]
fn a_262_km_map_keeps_scale_error_under_a_thousandth() {
    // Documented claim of map-package.md: about 0.02 % at the edge.
    let p = MercatorProjection::new(-131_072.0, -131_072.0, 262_144.0).unwrap();
    let (_, _, _, max_lat) = p.lon_lat_bounds();
    let scale_error = 1.0 / max_lat.to_radians().cos() - 1.0;
    assert!(scale_error < 0.000_3, "{scale_error}");
}
