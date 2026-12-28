//! The heights of the ground, for the elevation bands.

use super::relief::{ground_triangles, join_tops};
use super::shore::{BLOCK, cells_in, center, place};
use scs_map::SurfaceGrid;
use std::collections::HashMap;

/// The side of a cell in meters: finer than the finest cell of the bands.
const CELL_M: f64 = 50.0;
/// Heights outside are placeholders, as with the nodes of roads.
const HEIGHTS_M: std::ops::Range<f64> = -500.0..5000.0;
/// Ground in more blocks than this is left out. The maps of the games have a few
/// thousand, and a damaged file must not fill the memory.
const BLOCKS_MOST: usize = 50_000;

/// The highest ground in the middle of each cell, by block.
#[derive(Default)]
pub(super) struct Heights(HashMap<(i32, i32), Vec<f32>>);

impl Heights {
    /// Lays a ground surface on what there is.
    pub(super) fn cover(&mut self, ground: &SurfaceGrid) {
        for (triangle, height) in ground_triangles(ground) {
            cells_in(&triangle, CELL_M, |j, cells| {
                let (at, row, bit) = place(cells.start, j);
                if self.0.len() >= BLOCKS_MOST && !self.0.contains_key(&at) {
                    return;
                }
                let tops = self
                    .0
                    .entry(at)
                    .or_insert_with(|| vec![f32::NAN; (BLOCK * BLOCK) as usize]);
                let first = row * BLOCK as usize + bit as usize;
                for (top, i) in tops[first..].iter_mut().zip(cells) {
                    let height = height.at(center(i, j, CELL_M));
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
        if self.0.len() + part.0.len() > BLOCKS_MOST {
            part.0.retain(|at, _| self.0.contains_key(at));
        }
        // Of no height and one it is the one.
        join_tops(&mut self.0, part.0, f32::max);
    }

    /// The ground as points `[x, z, height]`, and those of `others` where there is none.
    pub(super) fn points(&self, others: &[[f64; 3]]) -> Vec<[f64; 3]> {
        let is_known = |p: &[f64; 3]| {
            let [i, j] = [p[0], p[1]].map(|v| (v / CELL_M).floor() as i32);
            let (at, row, bit) = place(i, j);
            let tops = self.0.get(&at);
            tops.is_some_and(|tops| !tops[row * BLOCK as usize + bit as usize].is_nan())
        };
        // In a fixed order, so that the same map gives the same file.
        let mut blocks: Vec<_> = self.0.iter().collect();
        blocks.sort_unstable_by_key(|(at, _)| **at);
        let ground = blocks.into_iter().flat_map(|((x, y), tops)| {
            tops.iter()
                .zip(0..)
                .filter(|(top, _)| !top.is_nan())
                .map(move |(top, k)| {
                    let [x, z] = center(x * BLOCK + k % BLOCK, y * BLOCK + k / BLOCK, CELL_M);
                    [x, z, f64::from(*top)]
                })
        });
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
        let mut heights = Heights::default();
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
        let mut whole = Heights::default();
        pieces.iter().for_each(|piece| whole.cover(piece));
        let joined = |order: [usize; 3]| {
            let mut all = Heights::default();
            for k in order {
                let mut part = Heights::default();
                part.cover(&pieces[k]);
                all.join(part);
            }
            all.points(&[])
        };
        assert_eq!(whole.points(&[]).len(), 10);
        assert_eq!(joined([0, 1, 2]), whole.points(&[]));
        assert_eq!(joined([2, 1, 0]), whole.points(&[]));
    }
}
