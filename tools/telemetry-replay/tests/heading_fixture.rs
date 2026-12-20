//! The heading convention, checked against positions from a real ETS2 drive
//! (`docs/protocol/fixtures/heading-convention.csv`). The Kotlin app must pass
//! the same file with the same formula.

use std::f64::consts::TAU;

const FIXTURE: &str = include_str!("../../../docs/protocol/fixtures/heading-convention.csv");

/// Direction of travel in world axes `(east, south)` for an SDK heading in turns.
/// Heading is counterclockwise from north: 0 north, 0.25 west, 0.5 south, 0.75 east.
fn heading_direction(turns: f64) -> (f64, f64) {
    let angle = TAU * turns;
    (-angle.sin(), -angle.cos())
}

fn rows() -> Vec<[f64; 5]> {
    FIXTURE
        .lines()
        .filter(|line| {
            !line.starts_with('#') && !line.starts_with("heading_turns") && !line.is_empty()
        })
        .map(|line| {
            let values: Vec<f64> = line
                .split(',')
                .map(|v| v.parse().expect("number"))
                .collect();
            values.try_into().expect("five columns")
        })
        .collect()
}

#[test]
fn real_drive_positions_agree_with_the_heading_formula() {
    let rows = rows();
    assert!(rows.len() >= 4);
    for [heading, x0, z0, x1, z1] in rows {
        let (dx, dz) = (x1 - x0, z1 - z0);
        let length = dx.hypot(dz);
        assert!(length > 3.0, "row at heading {heading} barely moved");
        let (east, south) = heading_direction(heading);
        let cosine = (dx * east + dz * south) / length;
        assert!(
            cosine > 0.99,
            "heading {heading}: travel ({dx:.1}, {dz:.1}) vs predicted ({east:.2}, {south:.2}), cos {cosine:.4}"
        );
    }
}

#[test]
fn the_formula_gives_the_documented_cardinal_directions() {
    let near = |actual: (f64, f64), expected: (f64, f64)| {
        (actual.0 - expected.0).abs() < 1e-9 && (actual.1 - expected.1).abs() < 1e-9
    };
    assert!(near(heading_direction(0.0), (0.0, -1.0)), "north is -Z");
    assert!(
        near(heading_direction(0.25), (-1.0, 0.0)),
        "0.25 is west (-X)"
    );
    assert!(
        near(heading_direction(0.5), (0.0, 1.0)),
        "0.5 is south (+Z)"
    );
    assert!(
        near(heading_direction(0.75), (1.0, 0.0)),
        "0.75 is east (+X)"
    );
}
