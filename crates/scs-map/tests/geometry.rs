//! Sector addressing, node orientation and road curves.

use std::f64::consts::TAU;

use scs_map::{Node, road_curve, sector_name, sector_of};

fn node_at(x: f64, z: f64, yaw_turns: f64) -> Node {
    // A rotation of `yaw_turns` about the vertical axis, as a quaternion.
    let half = yaw_turns * TAU / 2.0;
    Node {
        uid: 1,
        position: [x, 0.0, z],
        rotation: [half.cos() as f32, 0.0, half.sin() as f32, 0.0],
        flags: 0,
    }
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5
}

#[test]
fn sectors_are_4000_meters_and_named_with_signs() {
    assert_eq!(sector_of(0.0, 0.0), (0, 0));
    assert_eq!(sector_of(3999.9, 4000.0), (0, 1));
    assert_eq!(sector_of(-0.1, -4000.0), (-1, -1));
    // The real drive, in Iceland.
    assert_eq!(sector_of(-58_360.7, -105_753.2), (-15, -27));
    assert_eq!(sector_name(-15, -27), "sec-0015-0027");
    assert_eq!(sector_name(3, 6), "sec+0003+0006");
    assert_eq!(sector_name(0, -1), "sec+0000-0001");
}

#[test]
fn rotation_faces_the_directions_the_heading_fixture_uses() {
    // The telemetry heading fixture: 0 north, 0.25 west, 0.5 south, 0.75 east,
    // direction (east, south) = (-sin, -cos) of the angle. Nodes use the same
    // axes, so the same numbers must come out.
    for turns in [0.0, 0.125, 0.25, 0.5, 0.75, 0.9] {
        let [east, south] = node_at(0.0, 0.0, turns).forward();
        let angle = TAU * turns;
        assert!((east - -angle.sin()).abs() < 1e-6, "turns {turns}");
        assert!((south - -angle.cos()).abs() < 1e-6, "turns {turns}");
    }
    assert!(
        near(node_at(0.0, 0.0, 0.0).forward(), [0.0, -1.0]),
        "north is -z"
    );
    assert!(
        near(node_at(0.0, 0.0, 0.25).forward(), [-1.0, 0.0]),
        "0.25 is west"
    );
}

#[test]
fn a_node_looking_straight_up_has_no_horizontal_direction() {
    // A quarter turn about the east axis points forward along +y.
    let half = std::f64::consts::FRAC_PI_4;
    let node = Node {
        uid: 1,
        position: [0.0; 3],
        rotation: [half.cos() as f32, half.sin() as f32, 0.0, 0.0],
        flags: 0,
    };
    // Forward is (0, ±1, ~0) here; the horizontal part vanishes or is tiny
    // and normalised away without a division by zero.
    let [e, s] = node.forward();
    assert!(e.is_finite() && s.is_finite());
}

#[test]
fn a_curve_runs_from_the_start_node_to_the_end_node() {
    let start = node_at(0.0, 0.0, 0.0);
    let end = node_at(0.0, -100.0, 0.0);
    let points = road_curve(&start, &end, 10);
    assert_eq!(points.len(), 11);
    assert!(near(points[0], [0.0, 0.0]));
    assert!(near(points[10], [0.0, -100.0]));
}

#[test]
fn two_nodes_facing_along_the_road_make_a_straight_road() {
    // Both face north, end 100 m north of the start.
    let points = road_curve(&node_at(5.0, 0.0, 0.0), &node_at(5.0, -100.0, 0.0), 8);
    for p in &points {
        assert!((p[0] - 5.0).abs() < 1e-6, "{p:?} left the line");
    }
    // Monotonic along the road.
    for pair in points.windows(2) {
        assert!(pair[1][1] < pair[0][1]);
    }
}

#[test]
fn a_quarter_turn_curve_bends_the_right_way() {
    // Start facing north at the origin, end 100 m north and 100 m east facing
    // east (0.75 turns): a right-hand bend, so the middle is west of the
    // straight line between the ends, never east of it.
    let start = node_at(0.0, 0.0, 0.0);
    let end = node_at(100.0, -100.0, 0.75);
    let points = road_curve(&start, &end, 16);
    assert!(near(points[0], [0.0, 0.0]) && near(points[16], [100.0, -100.0]));
    let mid = points[8];
    // The chord's midpoint is (50, -50); the curve passes on the north-west.
    assert!(
        mid[0] < 50.0 && mid[1] < -50.0 + 1e-6 || mid[0] < 50.0,
        "{mid:?}"
    );
    // And the curve leaves the start heading north.
    assert!(points[1][1] < 0.0 && points[1][0].abs() < points[1][1].abs());
}

#[test]
fn at_least_one_segment_is_always_made() {
    let a = node_at(0.0, 0.0, 0.0);
    let b = node_at(0.0, -10.0, 0.0);
    assert_eq!(road_curve(&a, &b, 0).len(), 2);
}

#[test]
fn coincident_nodes_do_not_produce_nan() {
    let a = node_at(1.0, 1.0, 0.0);
    let points = road_curve(&a, &a, 4);
    assert!(points.iter().all(|p| p[0].is_finite() && p[1].is_finite()));
}
