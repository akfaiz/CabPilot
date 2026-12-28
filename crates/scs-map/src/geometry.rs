//! Sector addressing and the shape of a road between its two nodes.

use crate::sector::Node;

/// Edge length of a map sector in meters.
pub const SECTOR_SIZE: f64 = 4000.0;

/// The sector indices `(ix, iz)` containing the world point `(x, z)`.
pub fn sector_of(x: f64, z: f64) -> (i32, i32) {
    (
        (x / SECTOR_SIZE).floor() as i32,
        (z / SECTOR_SIZE).floor() as i32,
    )
}

/// The file stem of a sector, for example `sec-0015-0027` or `sec+0003+0006`.
pub fn sector_name(ix: i32, iz: i32) -> String {
    let part = |v: i32| format!("{}{:04}", if v < 0 { '-' } else { '+' }, v.unsigned_abs());
    format!("sec{}{}", part(ix), part(iz))
}

impl Node {
    /// The horizontal direction the node faces, as `[east, south]` (a unit
    /// vector, or zero if the quaternion points straight up or down). The
    /// game's forward axis is -Z, so a node with no rotation faces north.
    pub fn forward(&self) -> [f64; 2] {
        let [w, x, y, z] = self.rotation.map(f64::from);
        let east = -2.0 * (x * z + w * y);
        let south = -(1.0 - 2.0 * (x * x + y * y));
        let length = east.hypot(south);
        if length < 1e-9 {
            [0.0, 0.0]
        } else {
            [east / length, south / length]
        }
    }
}

/// Points along the road from `start` to `end`: a cubic Hermite curve whose
/// end tangents are the nodes' facing directions scaled by the distance
/// between them. `segments` is the number of straight pieces (at least 1);
/// the result has `segments + 1` points of `[east, south]`.
pub fn road_curve(start: &Node, end: &Node, segments: usize) -> Vec<[f64; 2]> {
    let segments = segments.max(1);
    let p0 = [start.position[0], start.position[2]];
    let p1 = [end.position[0], end.position[2]];
    let chord = (p1[0] - p0[0]).hypot(p1[1] - p0[1]);
    let (f0, f1) = (start.forward(), end.forward());
    let m0 = [f0[0] * chord, f0[1] * chord];
    let m1 = [f1[0] * chord, f1[1] * chord];
    (0..=segments)
        .map(|i| {
            let s = i as f64 / segments as f64;
            let (s2, s3) = (s * s, s * s * s);
            let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
            let h10 = s3 - 2.0 * s2 + s;
            let h01 = -2.0 * s3 + 3.0 * s2;
            let h11 = s3 - s2;
            [
                h00 * p0[0] + h10 * m0[0] + h01 * p1[0] + h11 * m1[0],
                h00 * p0[1] + h10 * m0[1] + h01 * p1[1] + h11 * m1[1],
            ]
        })
        .collect()
}

/// The heights of the points of [`road_curve`].
pub fn road_curve_heights(start: &Node, end: &Node, segments: usize) -> Vec<f64> {
    let segments = segments.max(1);
    let ([ax, ay, az], [bx, by, bz]) = (start.position, end.position);
    let chord = ((bx - ax).powi(2) + (by - ay).powi(2) + (bz - az).powi(2)).sqrt();
    // How much the forward axis of a node points up.
    let climb = |node: &Node| {
        let [w, x, y, z] = node.rotation.map(f64::from);
        2.0 * (w * x - y * z) * chord
    };
    let (m0, m1) = (climb(start), climb(end));
    (0..=segments)
        .map(|i| {
            let s = i as f64 / segments as f64;
            let (s2, s3) = (s * s, s * s * s);
            (2.0 * s3 - 3.0 * s2 + 1.0) * ay
                + (s3 - 2.0 * s2 + s) * m0
                + (3.0 * s2 - 2.0 * s3) * by
                + (s3 - s2) * m1
        })
        .collect()
}
