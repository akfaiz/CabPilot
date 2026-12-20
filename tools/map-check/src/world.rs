//! What `map-check` adds to `scs-world`: a spatial index over segments and
//! the distance and containment tests used to compare a drive with the map.

use std::collections::HashMap;

pub use scs_world::{Library, Point, Sectors, Segment, place, road_polyline, shape_of};

/// What a grid query found.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub distance: f64,
    /// Unit direction of the segment, from its first to its second point.
    pub direction: Point,
    /// The tag the segment was inserted with (a road look token; 0 if none).
    pub tag: u64,
    /// Signed distance across the segment: positive when the point lies to the
    /// right of the segment's direction (x east, z south, as on a map drawn
    /// north up), negative to the left. Measured from the infinite line, so it
    /// is the lateral offset, not the distance to the end.
    pub right: f64,
}

struct Stored {
    a: Point,
    b: Point,
    tag: u64,
}

/// Grid of segments, so each query only looks at nearby ones.
pub struct Grid {
    cell: f64,
    cells: HashMap<(i64, i64), Vec<Stored>>,
}

impl Grid {
    pub fn new(cell: f64) -> Self {
        Self {
            cell,
            cells: HashMap::new(),
        }
    }

    fn key(&self, p: Point) -> (i64, i64) {
        (
            (p[0] / self.cell).floor() as i64,
            (p[1] / self.cell).floor() as i64,
        )
    }

    pub fn insert(&mut self, a: Point, b: Point) {
        self.insert_tagged(a, b, 0);
    }

    pub fn insert_tagged(&mut self, a: Point, b: Point, tag: u64) {
        let (ka, kb) = (self.key(a), self.key(b));
        for x in ka.0.min(kb.0)..=ka.0.max(kb.0) {
            for z in ka.1.min(kb.1)..=ka.1.max(kb.1) {
                self.cells
                    .entry((x, z))
                    .or_default()
                    .push(Stored { a, b, tag });
            }
        }
    }

    pub fn extend(&mut self, segments: &[Segment]) {
        for (a, b) in segments {
            self.insert(*a, *b);
        }
    }

    /// Distance to the nearest segment within `reach` meters, and that
    /// segment's direction.
    pub fn nearest(&self, p: Point, reach: f64) -> Option<(f64, Point)> {
        self.nearest_hit(p, reach)
            .map(|h| (h.distance, h.direction))
    }

    /// The nearest segment within `reach` meters, with its tag and side.
    pub fn nearest_hit(&self, p: Point, reach: f64) -> Option<Hit> {
        let k = self.key(p);
        let n = (reach / self.cell).ceil() as i64;
        let mut best: Option<Hit> = None;
        for x in k.0 - n..=k.0 + n {
            for z in k.1 - n..=k.1 + n {
                for seg in self.cells.get(&(x, z)).into_iter().flatten() {
                    let d = point_segment(p, seg.a, seg.b);
                    if best.is_none_or(|h| d < h.distance) {
                        let (dx, dz) = (seg.b[0] - seg.a[0], seg.b[1] - seg.a[1]);
                        let len = dx.hypot(dz);
                        let (direction, right) = if len > 1e-9 {
                            let dir = [dx / len, dz / len];
                            // Perpendicular to the right of `dir` is (-dz, dx).
                            let across = (p[0] - seg.a[0]) * -dir[1] + (p[1] - seg.a[1]) * dir[0];
                            (dir, across)
                        } else {
                            ([0.0, 0.0], 0.0)
                        };
                        best = Some(Hit {
                            distance: d,
                            direction,
                            tag: seg.tag,
                            right,
                        });
                    }
                }
            }
        }
        best.filter(|h| h.distance <= reach)
    }
}

pub fn point_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dz * dz;
    let t = if len2 < 1e-12 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / len2).clamp(0.0, 1.0)
    };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dz))
}

/// Even-odd point-in-polygon test.
pub fn inside(ring: &[Point], p: Point) -> bool {
    let mut inside = false;
    let mut j = ring.len().wrapping_sub(1);
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[j]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<Point> {
        vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
    }

    #[test]
    fn a_point_is_inside_a_polygon_only_when_it_is() {
        assert!(inside(&square(), [5.0, 5.0]));
        assert!(!inside(&square(), [15.0, 5.0]));
        assert!(!inside(&square(), [5.0, -0.1]));
        // A concave "L": the notch is outside.
        let l = vec![
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 4.0],
            [4.0, 4.0],
            [4.0, 10.0],
            [0.0, 10.0],
        ];
        assert!(inside(&l, [2.0, 8.0]));
        assert!(!inside(&l, [8.0, 8.0]));
    }

    #[test]
    fn degenerate_polygons_hold_nothing() {
        assert!(!inside(&[], [0.0, 0.0]));
        assert!(!inside(&[[0.0, 0.0]], [0.0, 0.0]));
        assert!(!inside(&[[0.0, 0.0], [5.0, 5.0]], [2.0, 2.0]));
    }

    #[test]
    fn distance_to_a_segment_clamps_at_the_ends() {
        let (a, b) = ([0.0, 0.0], [10.0, 0.0]);
        assert!((point_segment([5.0, 3.0], a, b) - 3.0).abs() < 1e-12);
        assert!((point_segment([-3.0, 4.0], a, b) - 5.0).abs() < 1e-12);
        assert!((point_segment([13.0, 4.0], a, b) - 5.0).abs() < 1e-12);
        // A segment that is a single point.
        assert!((point_segment([3.0, 4.0], a, a) - 5.0).abs() < 1e-12);
    }

    #[test]
    fn the_grid_finds_the_nearest_segment_across_cells() {
        let mut grid = Grid::new(50.0);
        grid.insert([0.0, 0.0], [400.0, 0.0]); // spans many cells
        grid.insert([0.0, 100.0], [400.0, 100.0]);
        let (d, dir) = grid.nearest([200.0, 30.0], 200.0).unwrap();
        assert!((d - 30.0).abs() < 1e-9);
        assert_eq!(dir, [1.0, 0.0]);
        let (d, _) = grid.nearest([250.0, 80.0], 200.0).unwrap();
        assert!((d - 20.0).abs() < 1e-9);
        // Negative coordinates, and a reach that is too short.
        assert!(grid.nearest([-60.0, -60.0], 20.0).is_none());
        assert!(grid.nearest([-60.0, -60.0], 200.0).is_some());
        assert!(Grid::new(50.0).nearest([0.0, 0.0], 100.0).is_none());
    }

    #[test]
    fn the_side_is_right_of_the_direction_on_a_map_with_north_up() {
        // A segment heading east (+x). South (+z) is to its right.
        let mut grid = Grid::new(50.0);
        grid.insert_tagged([0.0, 0.0], [100.0, 0.0], 7);
        let south = grid.nearest_hit([50.0, 3.0], 20.0).unwrap();
        assert_eq!(south.tag, 7);
        assert!((south.right - 3.0).abs() < 1e-9, "{}", south.right);
        let north = grid.nearest_hit([50.0, -2.0], 20.0).unwrap();
        assert!((north.right + 2.0).abs() < 1e-9);
        // Heading south instead: west (-x) is to the right.
        let mut grid = Grid::new(50.0);
        grid.insert([0.0, 0.0], [0.0, 100.0]);
        let west = grid.nearest_hit([-4.0, 50.0], 20.0).unwrap();
        assert!((west.right - 4.0).abs() < 1e-9);
        // Untagged segments carry tag 0.
        assert_eq!(west.tag, 0);
    }
}
