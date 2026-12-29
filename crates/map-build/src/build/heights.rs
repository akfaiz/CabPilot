//! The heights of the ground, for the elevation bands and the shading of slopes.

use super::relief::{ground_triangles, join_tops};
use super::shore::{BLOCK, cells_in, center, place};
use scs_map::SurfaceGrid;
use std::collections::HashMap;

/// The side of a cell in meters for the bands: finer than their finest cell.
const BANDS_CELL_M: f64 = 50.0;
/// And for the shading, whose finest pixel is 19 m.
const SHADING_CELL_M: f64 = 12.0;
/// Heights outside are placeholders, as with the nodes of roads.
const HEIGHTS_M: std::ops::Range<f64> = -500.0..5000.0;
/// Ground in more blocks than this is left out. The maps of the games have a few
/// thousand for the bands and under twenty-five thousand for the shading, and a damaged file must
/// not fill the memory.
const BLOCKS_MOST: usize = 50_000;

/// The highest ground in the middle of each cell, by block.
pub(super) struct Heights {
    cell: f64,
    blocks: HashMap<(i32, i32), Vec<f32>>,
}

impl Heights {
    /// No ground yet, for the bands.
    pub(super) fn for_bands() -> Self {
        Self::with_cell(BANDS_CELL_M)
    }

    /// No ground yet, for the shading.
    pub(super) fn for_shading() -> Self {
        Self::with_cell(SHADING_CELL_M)
    }

    fn with_cell(cell: f64) -> Self {
        Self {
            cell,
            blocks: HashMap::new(),
        }
    }

    /// Calls `each` with the ground between two corners, and some round it, as points
    /// `[x, z, height]` in a fixed order.
    pub(super) fn visit(&self, lo: [f64; 2], hi: [f64; 2], each: &mut dyn FnMut([f64; 3])) {
        let block = |v: f64| (v / (self.cell * f64::from(BLOCK))).floor() as i32;
        for y in block(lo[1])..=block(hi[1]) {
            for x in block(lo[0])..=block(hi[0]) {
                if let Some(tops) = self.blocks.get(&(x, y)) {
                    self.points_of((x, y), tops).for_each(&mut *each);
                }
            }
        }
    }

    fn points_of<'a>(
        &self,
        (x, y): (i32, i32),
        tops: &'a [f32],
    ) -> impl Iterator<Item = [f64; 3]> + use<'a> {
        let cell = self.cell;
        let known = tops.iter().zip(0..).filter(|(top, _)| !top.is_nan());
        known.map(move |(top, k)| {
            let [x, z] = center(x * BLOCK + k % BLOCK, y * BLOCK + k / BLOCK, cell);
            [x, z, f64::from(*top)]
        })
    }

    /// Lays a ground surface on what there is.
    pub(super) fn cover(&mut self, ground: &SurfaceGrid) {
        for (triangle, height) in ground_triangles(ground) {
            cells_in(&triangle, self.cell, |j, cells| {
                let (at, row, bit) = place(cells.start, j);
                if self.blocks.len() >= BLOCKS_MOST && !self.blocks.contains_key(&at) {
                    return;
                }
                let tops = self
                    .blocks
                    .entry(at)
                    .or_insert_with(|| vec![f32::NAN; (BLOCK * BLOCK) as usize]);
                let first = row * BLOCK as usize + bit as usize;
                for (top, i) in tops[first..].iter_mut().zip(cells) {
                    let height = height.at(center(i, j, self.cell));
                    if HEIGHTS_M.contains(&height) {
                        // Of no height and one it is the one.
                        *top = top.max(height as f32);
                    }
                }
            });
        }
    }

    /// Adds another part of the ground.
    pub(super) fn join(&mut self, mut part: Self) {
        if self.blocks.len() + part.blocks.len() > BLOCKS_MOST {
            part.blocks.retain(|at, _| self.blocks.contains_key(at));
        }
        // Of no height and one it is the one.
        join_tops(&mut self.blocks, part.blocks, f32::max);
    }

    /// The ground as points `[x, z, height]`, and those of `others` where there is none.
    pub(super) fn points(&self, others: &[[f64; 3]]) -> Vec<[f64; 3]> {
        let is_known = |p: &[f64; 3]| {
            let [i, j] = [p[0], p[1]].map(|v| (v / self.cell).floor() as i32);
            let (at, row, bit) = place(i, j);
            let tops = self.blocks.get(&at);
            tops.is_some_and(|tops| !tops[row * BLOCK as usize + bit as usize].is_nan())
        };
        // In a fixed order, so that the same map gives the same file.
        let mut blocks: Vec<_> = self.blocks.iter().collect();
        blocks.sort_unstable_by_key(|(at, _)| **at);
        let ground = blocks
            .into_iter()
            .flat_map(|(at, tops)| self.points_of(*at, tops));
        let others = others.iter().filter(|p| !is_known(p)).copied();
        ground.chain(others).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_counts_and_a_road_only_where_there_is_none() {
        // 100 m by 100 m west and south of (0, 0), at two heights, and one placeholder.
        let ground = |height: f64| SurfaceGrid {
            cols: 1,
            rows: 1,
            corners: vec![[-100.0, 0.0], [0.0, 0.0], [-100.0, 100.0], [0.0, 100.0]],
            heights: vec![height; 4],
            wanted: vec![true],
        };
        let mut heights = Heights::for_bands();
        for height in [7.0, 12.0, 9000.0, 3.0] {
            heights.cover(&ground(height));
        }
        let mut points = heights.points(&[[-10.0, 10.0, 1.0], [10.0, 10.0, 2.0]]);
        points.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let want = [
            [-75.0, 25.0, 12.0],
            [-75.0, 75.0, 12.0],
            [-25.0, 25.0, 12.0],
            [-25.0, 75.0, 12.0],
            [10.0, 10.0, 2.0],
        ];
        assert_eq!(points, want);
    }

    #[test]
    fn parts_of_the_ground_join_in_any_order() {
        // Two pieces of 100 m, one of them over a half of the other.
        let ground = |x: f64, height: f64| SurfaceGrid {
            cols: 1,
            rows: 1,
            corners: vec![[x, 0.0], [x + 100.0, 0.0], [x, 100.0], [x + 100.0, 100.0]],
            heights: vec![height; 4],
            wanted: vec![true],
        };
        let pieces = [ground(0.0, 5.0), ground(50.0, 9.0), ground(9000.0, 1.0)];
        let mut whole = Heights::for_bands();
        pieces.iter().for_each(|piece| whole.cover(piece));
        let joined = |order: [usize; 3]| {
            let mut all = Heights::for_bands();
            for k in order {
                let mut part = Heights::for_bands();
                part.cover(&pieces[k]);
                all.join(part);
            }
            all.points(&[])
        };
        assert_eq!(whole.points(&[]).len(), 10);
        assert_eq!(joined([0, 1, 2]), whole.points(&[]));
        assert_eq!(joined([2, 1, 0]), whole.points(&[]));
    }

    #[test]
    fn the_ground_of_a_place_is_visited_in_a_fixed_order() {
        let ground = SurfaceGrid {
            cols: 1,
            rows: 1,
            corners: vec![
                [-4000.0, 0.0],
                [4000.0, 0.0],
                [-4000.0, 100.0],
                [4000.0, 100.0],
            ],
            heights: vec![5.0; 4],
            wanted: vec![true],
        };
        let mut heights = Heights::for_shading();
        heights.cover(&ground);
        let visited = |lo: [f64; 2], hi: [f64; 2]| {
            let mut points = Vec::new();
            heights.visit(lo, hi, &mut |p| points.push(p));
            points
        };
        assert_eq!(
            visited([-9000.0; 2], [9000.0; 2]),
            heights.points(&[]).as_slice().to_vec()
        );
        let some = visited([-10.0, 0.0], [10.0, 50.0]);
        let middle = SHADING_CELL_M / 2.0;
        for x in [-middle, middle] {
            assert!(some.contains(&[x, middle, 5.0]), "{x}");
        }
        assert!(some.len() < heights.points(&[]).len());
        assert!(visited([20_000.0; 2], [21_000.0; 2]).is_empty());
    }
}
