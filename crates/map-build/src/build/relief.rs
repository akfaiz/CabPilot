//! How high the ground is where there is water, to tell the water one sees from that
//! under the ground.

use super::shore::{BLOCK, CELL_M, cells_in, center, place};
use scs_map::SurfaceGrid;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

/// The steps in which a height is kept, in meters.
const STEP_M: f64 = 0.02;
/// Water in more blocks than this goes without ground, and so does any past so many blocks
/// with ground: without it water is drawn over the roads. ETS2 has 73 thousand and 42
/// thousand, and with map mods that lay the sea in broad sheets 152 and 79 thousand. A damaged
/// file must not fill the memory: a block with water takes 24 bytes, one with ground 8 KB.
const WATER_BLOCKS_MOST: usize = 2_000_000;
const GROUND_BLOCKS_MOST: usize = 200_000;
/// The height of a cell without ground.
const NONE: i16 = i16::MIN;

/// The highest ground in each cell of the blocks that have water.
#[derive(Default)]
pub(super) struct Relief {
    /// The blocks with water. Heights in them are counted from here: the level of some
    /// water in the block.
    levels: Arc<HashMap<(i32, i32), f64>>,
    /// Row by row, for the blocks that have ground.
    tops: HashMap<(i32, i32), Vec<i16>>,
    /// Whether there was more than the limits allow.
    is_cut: bool,
}

impl Relief {
    /// With no ground yet, where `water` is.
    pub(super) fn under<'a>(water: impl IntoIterator<Item = &'a SurfaceGrid>) -> Self {
        let mut levels = HashMap::new();
        let mut is_cut = false;
        for grid in water {
            for (ring, level) in ground_triangles(grid) {
                cells_in(&ring, CELL_M, |j, cells| {
                    let at = place(cells.start, j).0;
                    if levels.len() < WATER_BLOCKS_MOST {
                        levels
                            .entry(at)
                            .or_insert_with(|| level.at(center(cells.start, j, CELL_M)));
                    } else {
                        is_cut |= !levels.contains_key(&at);
                    }
                });
            }
        }
        Self {
            levels: Arc::new(levels),
            tops: HashMap::new(),
            is_cut,
        }
    }

    /// With no ground yet, for the same water: for a part of the ground, to be joined.
    pub(super) fn part(&self) -> Self {
        Self {
            levels: Arc::clone(&self.levels),
            tops: HashMap::new(),
            is_cut: false,
        }
    }

    /// Adds the ground of a [`part`](Self::part).
    pub(super) fn join(&mut self, part: Self) {
        self.join_up_to(GROUND_BLOCKS_MOST, part);
    }

    fn join_up_to(&mut self, most: usize, mut part: Self) {
        if self.tops.len() + part.tops.len() > most {
            let before = part.tops.len();
            part.tops.retain(|at, _| self.tops.contains_key(at));
            self.is_cut |= part.tops.len() < before;
        }
        self.is_cut |= part.is_cut;
        join_tops(&mut self.tops, part.tops, i16::max);
    }

    /// How many blocks have water, and how many of them ground.
    pub(super) fn blocks(&self) -> (usize, usize) {
        (self.levels.len(), self.tops.len())
    }

    /// Whether some water goes without the ground over it, since there is too much.
    pub(super) fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// Lays a ground surface on what there is.
    pub(super) fn cover(&mut self, ground: &SurfaceGrid) {
        // Most ground is far from all water.
        if !self.is_near(&ground.corners) {
            return;
        }
        for (ring, height) in ground_triangles(ground) {
            cells_in(&ring, CELL_M, |j, cells| {
                let (at, row, bit) = place(cells.start, j);
                let Some(level) = self.levels.get(&at) else {
                    return;
                };
                if self.tops.len() >= GROUND_BLOCKS_MOST && !self.tops.contains_key(&at) {
                    self.is_cut = true;
                    return;
                }
                let block = self
                    .tops
                    .entry(at)
                    .or_insert_with(|| vec![NONE; (BLOCK * BLOCK) as usize]);
                let first = row * BLOCK as usize + bit as usize;
                let tops = &mut block[first..first + cells.len()];
                for (top, i) in tops.iter_mut().zip(cells) {
                    let steps = (height.at(center(i, j, CELL_M)) - level) / STEP_M;
                    let steps = steps.clamp(f64::from(NONE + 1), f64::from(i16::MAX)) as i16;
                    *top = steps.max(*top);
                }
            });
        }
    }

    /// Whether the box round `corners` has a block with water.
    fn is_near(&self, corners: &[[f64; 2]]) -> bool {
        let side = CELL_M * f64::from(BLOCK);
        let blocks = |k: usize| {
            let block = |v: f64| (v / side).floor() as i32;
            let ends = corners.iter().map(|p| block(p[k]));
            ends.fold((i32::MAX, i32::MIN), |(l, h), b| (l.min(b), h.max(b)))
        };
        let (x, z) = (blocks(0), blocks(1));
        // A surface as big as this is damaged; its pieces are looked at one by one.
        if x.1.saturating_sub(x.0).max(z.1.saturating_sub(z.0)) > 100 {
            return true;
        }
        (x.0..=x.1).any(|i| (z.0..=z.1).any(|j| self.levels.contains_key(&(i, j))))
    }

    /// The highest ground in a cell, if there is any.
    pub(super) fn top(&self, i: i32, j: i32) -> Option<f64> {
        let (at, row, bit) = place(i, j);
        let level = self.levels.get(&at)?;
        let steps = *self
            .tops
            .get(&at)?
            .get(row * BLOCK as usize + bit as usize)?;
        (steps != NONE).then(|| level + f64::from(steps) * STEP_M)
    }
}

/// Adds the blocks of `part` to `all`; where both have one, the `higher` of each cell.
pub(super) fn join_tops<T: Copy>(
    all: &mut HashMap<(i32, i32), Vec<T>>,
    part: HashMap<(i32, i32), Vec<T>>,
    higher: impl Fn(T, T) -> T,
) {
    for (at, tops) in part {
        match all.entry(at) {
            Entry::Vacant(place) => {
                place.insert(tops);
            }
            Entry::Occupied(mut place) => {
                for (top, other) in place.get_mut().iter_mut().zip(tops) {
                    *top = higher(*top, other);
                }
            }
        }
    }
}

/// The heights of a flat piece: that of one point, and how it changes to the east and
/// to the south.
#[derive(Clone, Copy, Debug)]
pub(super) struct Plane {
    from: [f64; 2],
    height: f64,
    change: [f64; 2],
}

impl Plane {
    fn through(ring: &[[f64; 2]; 3], heights: [f64; 3]) -> Self {
        let [a, b, c] = ring;
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
        let (du, dv) = (heights[1] - heights[0], heights[2] - heights[0]);
        let twice = u[0] * v[1] - u[1] * v[0];
        let change = if twice.abs() < 1e-9 {
            [0.0; 2]
        } else {
            [
                (du * v[1] - dv * u[1]) / twice,
                (dv * u[0] - du * v[0]) / twice,
            ]
        };
        Self {
            from: *a,
            height: heights[0],
            change,
        }
    }

    pub(super) fn at(&self, p: [f64; 2]) -> f64 {
        self.height
            + self.change[0] * (p[0] - self.from[0])
            + self.change[1] * (p[1] - self.from[1])
    }
}

/// The wanted quads of a surface, each as two triangles.
pub(super) fn ground_triangles(grid: &SurfaceGrid) -> impl Iterator<Item = ([[f64; 2]; 3], Plane)> {
    (0..grid.rows * grid.cols)
        .filter(|at| grid.wanted[*at])
        .flat_map(|at| triangles(grid, at / grid.cols, at % grid.cols))
}

/// The two triangles of a quad.
pub(super) fn triangles(grid: &SurfaceGrid, row: usize, col: usize) -> [([[f64; 2]; 3], Plane); 2] {
    let ring = [
        (row, col),
        (row, col + 1),
        (row + 1, col + 1),
        (row + 1, col),
    ];
    [[0, 1, 2], [0, 2, 3]].map(|corners| {
        let corners = corners.map(|k| ring[k]);
        let flat = corners.map(|(row, col)| grid.corner(row, col));
        let heights = corners.map(|(row, col)| grid.height(row, col));
        (flat, Plane::through(&flat, heights))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One quad from (0, 0) to (90, 90), with a height for its west and its east side.
    fn slope(west: f64, east: f64) -> SurfaceGrid {
        SurfaceGrid {
            cols: 1,
            rows: 1,
            corners: vec![[0.0, 0.0], [90.0, 0.0], [0.0, 90.0], [90.0, 90.0]],
            heights: vec![west, east, west, east],
            wanted: vec![true],
        }
    }

    #[test]
    fn ground_past_the_limit_is_left_out_and_told() {
        let far = |x: f64| {
            let mut quad = slope(1.0, 1.0);
            quad.corners.iter_mut().for_each(|corner| corner[0] += x);
            quad
        };
        let mut relief = Relief::under(&[far(0.0), far(1000.0)]);
        assert_eq!((relief.blocks(), relief.is_cut()), ((2, 0), false));
        for (x, is_cut) in [(0.0, false), (0.0, false), (1000.0, true)] {
            let mut part = relief.part();
            part.cover(&far(x));
            relief.join_up_to(1, part);
            assert_eq!((relief.blocks(), relief.is_cut()), ((2, 1), is_cut), "{x}");
        }
        assert!(relief.top(10, 10).is_some() && relief.top(343, 10).is_none());
    }

    #[test]
    fn the_highest_ground_counts_where_there_is_water() {
        let mut relief = Relief::under(&[slope(5.0, 5.0)]);
        assert_eq!(relief.top(10, 10), None);
        relief.cover(&slope(0.0, 9.0));
        relief.cover(&slope(2.0, 2.0));
        // The middle of the cell 10 is at 31.5 m, that of 1 at 4.5.
        let near = |i, height: f64| (relief.top(i, 10).unwrap() - height).abs() <= STEP_M;
        assert!(near(10, 3.15) && near(1, 2.0));
        assert_eq!(relief.top(40, 10), None, "past the ground");
        assert_eq!(relief.top(1000, 10), None, "far from water");
    }
}
