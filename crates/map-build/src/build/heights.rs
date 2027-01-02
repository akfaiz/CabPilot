//! The heights of the ground, for the elevation bands and the shading of slopes.

use super::relief::{ground_triangles, join_tops};
use super::shore::{BLOCK, cells_in, center, place};
use rayon::prelude::*;
use scs_map::SurfaceGrid;
use std::collections::{HashMap, HashSet};

/// The side of a cell in meters. The finest pixel of the shading is 19 m.
const CELL_M: f64 = 12.0;
/// How far apart the points for the bands are: less than their finest cell.
const BANDS_STEP_M: f64 = 50.0;
/// Heights outside are placeholders, as with the nodes of roads, or ground that is hidden.
const HEIGHTS_M: std::ops::Range<f64> = -500.0..5000.0;
/// Ground in more blocks than this is left out. The maps of the games have under twenty-five
/// thousand, and one with many map mods 38 thousand. A damaged file must not fill the memory:
/// a block takes 16 KB.
pub(super) const BLOCKS_MOST: usize = 100_000;
/// Between two cells side by side more than this is a cliff, in meters: a slope of 68 degrees.
const CLIFF_M: f32 = 30.0;
/// Sunk ground rises at least this much from cell to cell, in meters: 5 degrees.
const SUNK_RISE_M: f32 = 1.0;
/// A pit lower than this is of sunk ground, in meters: hardly a road is as low.
const PIT_M: f32 = -60.0;
/// Ground that falls off to an edge lower than this is the end of sunk ground, in meters,
/// unless a road near by is [`ROAD_OVER_M`] over it or lower, as in an open mine.
const END_M: f32 = -20.0;
const ROAD_OVER_M: f32 = 20.0;
/// The side of the squares in which the lowest road is kept, in cells: 300 m. Near by is
/// in the same square or one next to it.
const ROADS_CELLS: i32 = 25;
/// Stands for ground below all heights, which is sunk wherever it is.
const ABYSS: f32 = f32::NEG_INFINITY;
/// It ends this far below the top of the cliff.
const SUNK_REST_M: f32 = 10.0;
/// The steps to the cells beside a cell.
const BESIDE: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

/// The highest ground in the middle of each cell, by block; NaN where there is none.
#[derive(Default)]
pub(super) struct Heights {
    blocks: HashMap<(i32, i32), Vec<f32>>,
}

impl Heights {
    /// How many blocks have ground.
    pub(super) fn blocks(&self) -> usize {
        self.blocks.len()
    }

    /// The height of a cell, if there is ground in it.
    fn at(&self, i: i32, j: i32) -> Option<f32> {
        let (at, row, bit) = place(i, j);
        let top = self.blocks.get(&at)?[row * BLOCK as usize + bit as usize];
        (!top.is_nan()).then_some(top)
    }

    /// Takes away the ground the game hides under other ground. Its sheets of terrain go
    /// down out of sight where the next one covers them, up to hundreds of meters, and end
    /// at a cliff up to it. So from the foot of each cliff the ground is followed as long
    /// as it rises, nearly up to the top of that cliff. The floor of a valley does not rise
    /// from the foot of its walls, and stays. Where no other ground is on top there is no
    /// cliff: then it is followed from the bottom of a deep pit, from where it ends deep down
    /// on a slope and far below the `roads` near by (points `[x, z, height]`), or from where
    /// it is below all heights, nearly up to the level of the sea. Gives the number of cells.
    pub(super) fn drop_sunk(&mut self, roads: &[[f64; 3]]) -> usize {
        let mut lowest = HashMap::new();
        for [x, z, height] in roads {
            let square = [x, z].map(|v| ((v / CELL_M).floor() as i32).div_euclid(ROADS_CELLS));
            let low = lowest.entry(square).or_insert(f32::MAX);
            *low = low.min(*height as f32);
        }
        // What the first time leaves in the middle of such ground is a pit the second.
        (0..2).map(|_| self.drop_sunk_once(&lowest)).sum()
    }

    /// With the height of the `lowest` road in each square that has one.
    fn drop_sunk_once(&mut self, lowest: &HashMap<[i32; 2], f32>) -> usize {
        let has_low_road = |i: i32, j: i32, top: f32| {
            let [x, y] = [i, j].map(|v| v.div_euclid(ROADS_CELLS));
            let mut near = (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| [x, y]));
            near.any(|square| {
                lowest
                    .get(&square)
                    .is_some_and(|road| *road <= top + ROAD_OVER_M)
            })
        };
        let mut feet: Vec<([i32; 2], f32)> = (self.blocks.par_iter())
            .flat_map_iter(|(at, tops)| {
                let cells = (0..).zip(tops).filter(|(_, top)| !top.is_nan());
                cells.filter_map(|(k, top)| {
                    let [i, j] = [at.0 * BLOCK + k % BLOCK, at.1 * BLOCK + k / BLOCK];
                    let beside = BESIDE.map(|(di, dj)| self.at(i + di, j + dj));
                    // Down to an edge: no ground on one side, and higher ground on the other.
                    let falls_off = (0..4).any(|side| {
                        beside[side].is_none()
                            && beside[(side + 2) % 4]
                                .is_some_and(|height| height >= top + SUNK_RISE_M)
                    });
                    let beside = || beside.into_iter().flatten();
                    let highest = beside().fold(f32::MIN, f32::max);
                    let is_pit =
                        || *top < PIT_M && beside().all(|height| height >= top + SUNK_RISE_M);
                    // The lower end of a sheet, which can be a long line of one height.
                    let is_end = || {
                        *top < END_M
                            && falls_off
                            && !beside().any(|height| height <= top - SUNK_RISE_M)
                            && !has_low_road(i, j, *top)
                    };
                    if *top == ABYSS || is_pit() || is_end() {
                        return Some(([i, j], highest.max(0.0)));
                    }
                    (highest - top > CLIFF_M).then_some(([i, j], highest))
                })
            })
            .collect();
        // From the highest cliff on, so a cell is reached first with all it can lead to.
        feet.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let mut sunk = HashSet::new();
        let mut open = Vec::new();
        for (foot, cliff) in feet {
            if sunk.insert(foot) {
                open.push(foot);
            }
            while let Some([i, j]) = open.pop() {
                let Some(top) = self.at(i, j) else { continue };
                for (di, dj) in BESIDE {
                    let next = [i + di, j + dj];
                    let rises = self.at(next[0], next[1]).is_some_and(|height| {
                        height >= top + SUNK_RISE_M && height < cliff - SUNK_REST_M
                    });
                    if rises && sunk.insert(next) {
                        open.push(next);
                    }
                }
            }
        }
        for [i, j] in &sunk {
            let (at, row, bit) = place(*i, *j);
            if let Some(tops) = self.blocks.get_mut(&at) {
                tops[row * BLOCK as usize + bit as usize] = f32::NAN;
            }
        }
        sunk.len()
    }

    /// The highest ground at most `far` meters east or west and north or south of a place.
    pub(super) fn highest(&self, at: [f64; 2], far: f64) -> Option<f64> {
        let cell = |v: f64| (v / CELL_M).floor() as i32;
        let of = |v: f64| cell(v - far)..=cell(v + far);
        (of(at[0]).flat_map(|i| of(at[1]).filter_map(move |j| self.at(i, j))))
            .reduce(f32::max)
            .map(f64::from)
    }

    /// Calls `each` with the ground between two corners, and some round it, as points
    /// `[x, z, height]` in a fixed order.
    pub(super) fn visit(&self, lo: [f64; 2], hi: [f64; 2], each: &mut dyn FnMut([f64; 3])) {
        let block = |v: f64| (v / (CELL_M * f64::from(BLOCK))).floor() as i32;
        for y in block(lo[1])..=block(hi[1]) {
            for x in block(lo[0])..=block(hi[0]) {
                if let Some(tops) = self.blocks.get(&(x, y)) {
                    points_of((x, y), tops).for_each(&mut *each);
                }
            }
        }
    }

    /// Lays a ground surface on what there is.
    pub(super) fn cover(&mut self, ground: &SurfaceGrid) {
        for (triangle, height) in ground_triangles(ground) {
            cells_in(&triangle, CELL_M, |j, cells| {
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
                    let height = height.at(center(i, j, CELL_M));
                    let height = if HEIGHTS_M.contains(&height) {
                        height as f32
                    } else if height < HEIGHTS_M.start {
                        ABYSS
                    } else {
                        continue;
                    };
                    // Of no height and one it is the one.
                    *top = top.max(height);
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

    /// The ground for the bands as points `[x, z, height]` a step apart, and those of
    /// `others` where there is none.
    pub(super) fn points(&self, others: &[[f64; 3]]) -> Vec<[f64; 3]> {
        let height = |[x, z]: [f64; 2]| {
            let [i, j] = [x, z].map(|v| (v / CELL_M).floor() as i32);
            self.at(i, j).filter(|top| *top != ABYSS)
        };
        // In a fixed order, so that the same map gives the same file.
        let mut blocks: Vec<_> = self.blocks.keys().copied().collect();
        blocks.sort_unstable();
        // The steps with their middle in a block, on one axis.
        let steps = |block: i32| {
            let first = |block: i32| {
                let edge = f64::from(block) * f64::from(BLOCK) * CELL_M;
                (edge / BANDS_STEP_M - 0.5).ceil() as i32
            };
            first(block)..first(block + 1)
        };
        let ground = blocks.into_iter().flat_map(|(x, y)| {
            let middles = steps(y).flat_map(move |j| steps(x).map(move |i| (i, j)));
            middles.filter_map(|(i, j)| {
                let [x, z] = center(i, j, BANDS_STEP_M);
                Some([x, z, f64::from(height([x, z])?)])
            })
        });
        let is_known = |p: &[f64; 3]| {
            let [i, j] = [p[0], p[1]].map(|v| (v / BANDS_STEP_M).floor() as i32);
            height(center(i, j, BANDS_STEP_M)).is_some()
        };
        let others = others.iter().filter(|p| !is_known(p)).copied();
        ground.chain(others).collect()
    }
}

/// The ground of a block as points `[x, z, height]`.
fn points_of((x, y): (i32, i32), tops: &[f32]) -> impl Iterator<Item = [f64; 3]> {
    let known = tops.iter().zip(0..).filter(|(top, _)| top.is_finite());
    known.map(move |(top, k)| {
        let [x, z] = center(x * BLOCK + k % BLOCK, y * BLOCK + k / BLOCK, CELL_M);
        [x, z, f64::from(*top)]
    })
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
        let mut heights = Heights::default();
        heights.cover(&ground);
        let visited = |lo: [f64; 2], hi: [f64; 2]| {
            let mut points = Vec::new();
            heights.visit(lo, hi, &mut |p| points.push(p));
            points
        };
        // Row by row in a block, and block by block in rows.
        let order = |p: &[f64; 3]| {
            let [i, j] = [p[0], p[1]].map(|v| (v / CELL_M).floor() as i32);
            (j.div_euclid(BLOCK), i.div_euclid(BLOCK), j, i)
        };
        let all = visited([-9000.0; 2], [9000.0; 2]);
        assert_eq!(all.len(), 666 * 8);
        assert!(all.is_sorted_by(|a, b| order(a) < order(b)));
        let some = visited([-10.0, 0.0], [10.0, 50.0]);
        let middle = CELL_M / 2.0;
        for x in [-middle, middle] {
            assert!(some.contains(&[x, middle, 5.0]), "{x}");
        }
        assert!(some.len() < all.len());
        assert!(visited([20_000.0; 2], [21_000.0; 2]).is_empty());
    }

    /// Ground a cell deep to the south with these heights from west to east.
    fn row_of(tops: &[f64]) -> Heights {
        let mut heights = Heights::default();
        for (k, height) in tops.iter().enumerate() {
            let (x, side) = (k as f64 * CELL_M, CELL_M);
            heights.cover(&SurfaceGrid {
                cols: 1,
                rows: 1,
                corners: vec![[x, 0.0], [x + side, 0.0], [x, side], [x + side, side]],
                heights: vec![*height; 4],
                wanted: vec![true],
            });
        }
        heights
    }

    /// The heights that are left of such a row.
    fn left_of(tops: &[f64]) -> Vec<Option<f64>> {
        let mut heights = row_of(tops);
        let dropped = heights.drop_sunk(&[]);
        let left: Vec<_> = (0..tops.len() as i32)
            .map(|i| heights.at(i, 0).map(f64::from))
            .collect();
        assert_eq!(dropped, left.iter().filter(|top| top.is_none()).count());
        left
    }

    #[test]
    fn ground_that_dives_under_the_next_goes() {
        // It goes down from 5 m to 200 m under, where the next sheet of ground ends.
        let left = left_of(&[5.0, 4.0, -40.0, -90.0, -150.0, -200.0, 6.0, 6.0]);
        let (five, four, six) = (Some(5.0), Some(4.0), Some(6.0));
        assert_eq!(left, [five, four, None, None, None, None, six, six]);
    }

    #[test]
    fn ground_that_dives_below_all_heights_goes() {
        // It ends at the edge of the ground, so there is no cliff.
        let left = left_of(&[5.0, 3.0, -100.0, -300.0, -490.0, -600.0, -700.0]);
        let mut want = vec![None; 7];
        (want[0], want[1]) = (Some(5.0), Some(3.0));
        assert_eq!(left, want);
        // Nor where two of them meet far down.
        let left = left_of(&[4.0, -20.0, -45.0, -70.0, -95.0, -75.0, -50.0, -25.0, 6.0]);
        let mut want = vec![None; 9];
        (want[0], want[8]) = (Some(4.0), Some(6.0));
        assert_eq!(left, want);
        // Nor does it count before it is taken away.
        assert!(row_of(&[-600.0; 9]).points(&[]).is_empty());
    }

    /// A slope down to the east, from 5 m by `fall` a cell, that ends after 13 cells at a
    /// line which hardly falls: the cells left in its first row.
    fn left_of_a_slope(fall: f64, roads: &[[f64; 3]]) -> Vec<i32> {
        let mut heights = Heights::default();
        for (i, j) in (0..13).flat_map(|i| (0..20).map(move |j| (i, j))) {
            let [x, z] = [i, j].map(|v| f64::from(v) * CELL_M);
            let (east, south) = (x + CELL_M, z + CELL_M);
            heights.cover(&SurfaceGrid {
                cols: 1,
                rows: 1,
                corners: vec![[x, z], [east, z], [x, south], [east, south]],
                heights: vec![5.0 - f64::from(i) * fall - f64::from(j) * 0.2; 4],
                wanted: vec![true],
            });
        }
        heights.drop_sunk(roads);
        let left = |j| (0..13).filter(|i| heights.at(*i, j).is_some()).collect();
        let first: Vec<i32> = left(0);
        assert_eq!(first, left(4));
        first
    }

    #[test]
    fn ground_that_ends_deep_down_along_a_line_goes() {
        assert_eq!(left_of_a_slope(25.0, &[]), [0]);
        assert_eq!(left_of_a_slope(4.0, &[]), [0, 1, 2, 3]);
        // The road the sheet goes down from does not hold it.
        assert_eq!(left_of_a_slope(4.0, &[[6.0, 6.0, 5.0]]), [0, 1, 2, 3]);
        // Not deep enough to tell.
        assert_eq!(left_of_a_slope(1.5, &[]).len(), 13);
    }

    #[test]
    fn low_ground_with_a_road_stays() {
        // Down in an open mine, at 43 m below the sea.
        assert_eq!(left_of_a_slope(4.0, &[[200.0, 6.0, -43.0]]).len(), 13);
        // One far away says nothing.
        assert_eq!(left_of_a_slope(4.0, &[[2000.0, 6.0, -43.0]]).len(), 4);
    }

    #[test]
    fn a_valley_keeps_its_floor_and_its_slopes() {
        // Down a slope to a floor, which is level up to the cliff on its other side.
        let valley = [90.0, 70.0, 45.0, 20.0, 0.0, 0.0, 0.0, 0.0, 95.0];
        let mut want: Vec<_> = valley.map(Some).into();
        // Only the foot of the cliff, where the ground is as steep as a wall.
        want[7] = None;
        assert_eq!(left_of(&valley), want);
        // With no cliff nothing goes, be it deep with a level floor or a pit that is not deep.
        let deep = [0.0, -25.0, -50.0, -75.0, -75.0, -50.0, -25.0, -55.0, -30.0];
        assert_eq!(left_of(&deep), deep.map(Some));
    }
}
