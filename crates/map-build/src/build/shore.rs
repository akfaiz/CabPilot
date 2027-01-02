//! From pieces of water to shapes with banks.
//!
//! The game lays water in quads: strips that meet with thin gaps and steps between
//! them, and lakes that are squares because the ground over their corners hides the
//! rest. Here the pieces become one [`Mask`], and its outlines are smoothed as far as
//! the water is wide, so that a lake loses its corners and a stream stays whole.

use std::collections::BTreeMap;
use std::ops::Range;

use map_tiles::{LandField, simplify};
use rayon::prelude::*;

/// The side of a cell of the mask in meters.
pub(super) const CELL_M: f64 = 3.0;
/// Gaps up to twice this many cells wide are closed.
const CLOSE_CELLS: usize = 3;
/// Cells along the side of a block of the mask.
pub(super) const BLOCK: i32 = 64;
/// No piece of the game is longer than this in meters; a damaged file may say so.
const PIECE_MOST_M: f64 = 20_000.0;
/// Water and islands smaller than this are left out, in square meters.
const WATER_LEAST_M2: f64 = 150.0;
const ISLAND_LEAST_M2: f64 = 500.0;
/// How far a bank is smoothed, as a share of the width of the water, and its limits
/// in meters. The least takes the steps of the cells away.
const SMOOTH_SHARE: f64 = 0.4;
const SMOOTH_M: std::ops::RangeInclusive<f64> = 6.0..=180.0;
/// How far a point of a bank may lie from the smoothed one, in meters.
const BANK_TOLERANCE_M: f64 = 0.5;
/// What is left of a coast between two mouths is dropped if it is shorter, in meters.
const COAST_LEAST_M: f64 = 100.0;
/// The steps in which a coast is looked at for water, in meters.
const COAST_STEP_M: f64 = 10.0;

/// Where there is water, in square cells.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Mask(BTreeMap<(i32, i32), [u64; BLOCK as usize]>);

/// Gives `each` the cells whose middle is inside a triangle, for cells of `side`
/// meters: the row of some, and from which to which they go. All are in one block.
pub(super) fn cells_in(triangle: &[[f64; 2]; 3], side: f64, mut each: impl FnMut(i32, Range<i32>)) {
    let [a, b, c] = triangle;
    let bounds = |k: usize| (a[k].min(b[k]).min(c[k]), a[k].max(b[k]).max(c[k]));
    let (x, z) = (bounds(0), bounds(1));
    let fits =
        |(low, high): (f64, f64)| high - low <= PIECE_MOST_M && low.abs().max(high.abs()) < 1e8;
    if !fits(x) || !fits(z) {
        return;
    }
    // The first cell whose middle is at `v` or after it.
    let cell = |v: f64| (v / side - 0.5).ceil() as i32;
    for j in cell(z.0)..cell(z.1) {
        let z = (f64::from(j) + 0.5) * side;
        let (mut from, mut to) = (f64::MAX, f64::MIN);
        for (a, b) in [(a, b), (b, c), (c, a)] {
            if (a[1] > z) != (b[1] > z) {
                let x = a[0] + (b[0] - a[0]) * (z - a[1]) / (b[1] - a[1]);
                (from, to) = (from.min(x), to.max(x));
            }
        }
        if from > to {
            continue;
        }
        let (mut i, end) = (cell(from), cell(to));
        while i < end {
            let next = end.min((i.div_euclid(BLOCK) + 1) * BLOCK);
            each(j, i..next);
            i = next;
        }
    }
}

/// Whether a step of many goes only to the sides: three of five, which makes an octagon.
fn is_straight(at: usize) -> bool {
    (at % 5).is_multiple_of(2)
}

/// The middle of a cell of `side` meters, in world meters.
pub(super) fn center(i: i32, j: i32, side: f64) -> [f64; 2] {
    [i, j].map(|k| (f64::from(k) + 0.5) * side)
}

/// A piece of water with its islands.
#[derive(Debug)]
pub(super) struct Shape {
    /// The outline and then the islands, each closed implicitly, in world meters.
    pub(super) rings: Vec<Vec<[f64; 2]>>,
    /// The parts of them that are on the land: open lines, or closed ones.
    pub(super) banks: Vec<Vec<[f64; 2]>>,
    /// About how wide the water is, in meters.
    pub(super) width: f64,
}

impl Mask {
    /// Adds a cell.
    pub(super) fn add(&mut self, i: i32, j: i32) {
        let (block, row, bit) = place(i, j);
        self.0.entry(block).or_insert([0; BLOCK as usize])[row] |= 1 << bit;
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Adds the cells that `other` has.
    pub(super) fn join(&mut self, other: Self) {
        for (at, rows) in other.0 {
            let all = self.0.entry(at).or_insert([0; BLOCK as usize]);
            for (row, more) in all.iter_mut().zip(rows) {
                *row |= more;
            }
        }
    }

    /// Leaves out the cells that `other` has.
    pub(super) fn without(mut self, other: &Self) -> Self {
        for (at, rows) in &mut self.0 {
            for (row, out) in rows.iter_mut().zip(other.0.get(at).into_iter().flatten()) {
                *row &= !out;
            }
        }
        self
    }

    /// Only the cells that `other` has too.
    pub(super) fn within(mut self, other: &Self) -> Self {
        self.0.retain(|at, rows| {
            let Some(both) = other.0.get(at) else {
                return false;
            };
            rows.iter_mut().zip(both).for_each(|(row, all)| *row &= all);
            rows.iter().any(|row| *row != 0)
        });
        self
    }

    /// The cells in the blocks in which `other` has some, and in those next to them.
    pub(super) fn in_blocks_of(&self, other: &Self) -> Self {
        let blocks = other.blocks_round().into_iter();
        Self(
            blocks
                .filter_map(|at| Some((at, *self.0.get(&at)?)))
                .collect(),
        )
    }

    pub(super) fn has(&self, i: i32, j: i32) -> bool {
        let (block, row, bit) = place(i, j);
        self.0
            .get(&block)
            .is_some_and(|rows| rows[row] >> bit & 1 == 1)
    }

    /// Whether there is water at a place in world meters.
    pub(super) fn holds(&self, at: [f64; 2]) -> bool {
        let [i, j] = at.map(|v| (v / CELL_M).floor() as i32);
        self.has(i, j)
    }

    /// The cells, in a fixed order.
    pub(super) fn cells(&self) -> impl Iterator<Item = (i32, i32)> {
        self.0.iter().flat_map(|((x, y), rows)| {
            (0..).zip(rows).flat_map(move |(j, row)| {
                let bits = (0..BLOCK).filter(move |i| row >> i & 1 == 1);
                bits.map(move |i| (x * BLOCK + i, y * BLOCK + j))
            })
        })
    }

    /// The cells for which `is_so`, in the blocks of this mask and those next to them. A
    /// block in which none of every eighth cell each way is so is passed over.
    pub(super) fn round(&self, is_so: impl Fn(i32, i32) -> bool + Sync) -> Self {
        let blocks = self.blocks_round().into_par_iter().filter_map(|(x, y)| {
            let at = |k: i32| k * 8 + 4;
            let some = (0..BLOCK / 8)
                .any(|j| (0..BLOCK / 8).any(|i| is_so(x * BLOCK + at(i), y * BLOCK + at(j))));
            if !some {
                return None;
            }
            let rows: [u64; BLOCK as usize] = std::array::from_fn(|j| {
                let is_so = |i: &i32| is_so(x * BLOCK + i, y * BLOCK + j as i32);
                (0..BLOCK).filter(is_so).fold(0, |row, i| row | 1 << i)
            });
            rows.iter().any(|row| *row != 0).then_some(((x, y), rows))
        });
        Self(blocks.collect())
    }

    /// The blocks with cells and those next to them.
    fn blocks_round(&self) -> Vec<(i32, i32)> {
        let round = |(x, y): &(i32, i32)| {
            let (x, y) = (*x, *y);
            (-1..=1).flat_map(move |dy| (-1..=1).map(move |dx| (x + dx, y + dy)))
        };
        let mut blocks: Vec<_> = self.0.keys().flat_map(round).collect();
        blocks.sort_unstable();
        blocks.dedup();
        blocks
    }

    /// Closes the gaps between the pieces.
    pub(super) fn close(self) -> Self {
        self.close_by(CLOSE_CELLS)
    }

    /// Closes gaps up to twice so many cells wide.
    pub(super) fn close_by(self, cells: usize) -> Self {
        let grown = self.grow(cells);
        (0..cells).fold(grown, |mask, _| mask.step(false))
    }

    /// So many cells more all round.
    pub(super) fn grow(self, cells: usize) -> Self {
        (0..cells).fold(self, |mask, _| mask.step(true))
    }

    /// So many cells more all round, as far over the corners as to the sides.
    pub(super) fn grow_round(self, cells: usize) -> Self {
        (0..cells).fold(self, |mask, at| mask.step_by(true, is_straight(at)))
    }

    /// So many cells less all round, and then as many more: without what is narrower than
    /// twice that.
    pub(super) fn open_round(self, cells: usize) -> Self {
        let less = (0..cells).fold(self, |mask, at| mask.step_by(false, is_straight(at)));
        less.grow_round(cells)
    }

    /// Closes gaps up to twice so many cells wide, and fills corners as round.
    pub(super) fn close_round(self, cells: usize) -> Self {
        let grown = self.grow_round(cells);
        (0..cells).fold(grown, |mask, at| mask.step_by(false, is_straight(at)))
    }

    /// The pieces that `other` is in or beside.
    pub(super) fn connected_to(&self, other: &Self) -> Self {
        let mut found = other.clone().grow(1).within(self);
        let mut open: Vec<(i32, i32)> = found.cells().collect();
        while let Some((i, j)) = open.pop() {
            for (i, j) in [(i + 1, j), (i, j + 1), (i - 1, j), (i, j - 1)] {
                if self.has(i, j) && !found.has(i, j) {
                    found.add(i, j);
                    open.push((i, j));
                }
            }
        }
        found
    }

    /// In cells `side` times as wide, a power of two: those at least half covered.
    pub(super) fn coarse(&self, side: i32) -> Self {
        let mut all = Self::default();
        for ((x, y), rows) in &self.0 {
            for (j, rows) in (0..).zip(rows.chunks(side as usize)) {
                for i in 0..BLOCK / side {
                    let bits = ((1_u64 << side) - 1) << (i * side);
                    let covered: u32 = rows.iter().map(|row| (row & bits).count_ones()).sum();
                    if covered * 2 >= (side * side) as u32 {
                        all.add(x * (BLOCK / side) + i, y * (BLOCK / side) + j);
                    }
                }
            }
        }
        all
    }

    /// In cells a `side`th as wide.
    pub(super) fn fine(&self, side: i32) -> Self {
        let mut all = Self::default();
        for (i, j) in self.cells() {
            for at in 0..side * side {
                all.add(i * side + at % side, j * side + at / side);
            }
        }
        all
    }

    /// One cell more all round, or one less.
    fn step(&self, grow: bool) -> Self {
        self.step_by(grow, false)
    }

    /// One cell more all round, or one less; if `straight` not over the corners.
    fn step_by(&self, grow: bool, straight: bool) -> Self {
        let keys = if grow {
            self.blocks_round()
        } else {
            self.0.keys().copied().collect()
        };
        const EMPTY: [u64; BLOCK as usize] = [0; BLOCK as usize];
        let last = BLOCK as usize - 1;
        let step = |(x, y): (i32, i32)| {
            // All rows use the same nine blocks. Look them up once.
            let blocks = [-1, 0, 1]
                .map(|dy| [-1, 0, 1].map(|dx| self.0.get(&(x + dx, y + dy)).unwrap_or(&EMPTY)));
            // A row of this column of blocks with its two neighbors, spread or drawn in.
            let row = |band: usize, row: usize, is_own: bool| {
                let [left, middle, right] = blocks[band].map(|block| block[row]);
                if straight && !is_own {
                    return middle;
                }
                let from_left = middle << 1 | left >> last;
                let from_right = middle >> 1 | right << last;
                if grow {
                    middle | from_left | from_right
                } else {
                    middle & from_left & from_right
                }
            };
            let rows: [u64; BLOCK as usize] = std::array::from_fn(|k| {
                let above = if k == 0 {
                    row(0, last, false)
                } else {
                    row(1, k - 1, false)
                };
                let below = if k == last {
                    row(2, 0, false)
                } else {
                    row(1, k + 1, false)
                };
                if grow {
                    above | row(1, k, true) | below
                } else {
                    above & row(1, k, true) & below
                }
            });
            (rows != EMPTY).then_some(((x, y), rows))
        };
        Self(keys.into_par_iter().filter_map(step).collect())
    }

    /// The outlines of the water: corners of cells, the water on the right hand of the
    /// walk (x east, z south), so that an outline has a positive area and an island a
    /// negative one.
    fn loops(&self) -> Vec<Vec<(i32, i32)>> {
        // The edges between water and none, by where they start.
        let edges_of = |((x, y), rows): (&(i32, i32), &[u64; BLOCK as usize])| {
            let mut edges = Vec::new();
            for (row, bits) in rows.iter().enumerate() {
                // Skip cells surrounded by water inside this block. Cells on
                // its rim still need the full check across block boundaries.
                let above = if row > 0 { rows[row - 1] } else { 0 };
                let below = rows.get(row + 1).copied().unwrap_or(0);
                let interior = above & below & (*bits << 1) & (*bits >> 1);
                let mut left = *bits & !interior;
                while left != 0 {
                    let bit = left.trailing_zeros() as i32;
                    left &= left - 1;
                    let (i, j) = (x * BLOCK + bit, y * BLOCK + row as i32);
                    for (open, from, to) in [
                        ((i, j - 1), (i, j), (i + 1, j)),
                        ((i + 1, j), (i + 1, j), (i + 1, j + 1)),
                        ((i, j + 1), (i + 1, j + 1), (i, j + 1)),
                        ((i - 1, j), (i, j + 1), (i, j)),
                    ] {
                        if !self.has(open.0, open.1) {
                            edges.push((from, to));
                        }
                    }
                }
            }
            edges
        };
        let mut edges: Vec<((i32, i32), (i32, i32))> =
            self.0.par_iter().flat_map_iter(edges_of).collect();
        edges.par_sort_unstable();
        let mut used = vec![false; edges.len()];
        let mut loops = Vec::new();
        for first in 0..edges.len() {
            let mut points = Vec::new();
            let mut at = first;
            while !used[at] {
                used[at] = true;
                let (from, to) = edges[at];
                points.push(from);
                let next = edges.partition_point(|(start, _)| *start < to);
                // Where two cells touch at a corner, stay with this one: turn right.
                let ahead = (to.0 - from.0, to.1 - from.1);
                let right = (to.0 - ahead.1, to.1 + ahead.0);
                at = match edges.get(next + 1) {
                    Some((start, end)) if *start == to && *end == right => next + 1,
                    _ => next,
                };
            }
            if points.len() >= 4 {
                loops.push(points);
            }
        }
        loops
    }

    /// The water as smooth shapes. Off the `land` nothing is smoothed, or a river
    /// would end short of the coast.
    pub(super) fn shapes(&self, land: &LandField) -> Vec<Shape> {
        let mut islands = Vec::new();
        let mut waters = Vec::new();
        for cells in self.loops() {
            let ring: Vec<[f64; 2]> = cells
                .iter()
                .map(|(i, j)| [i, j].map(|v| f64::from(*v) * CELL_M))
                .collect();
            let area = signed_area(&ring);
            if area >= WATER_LEAST_M2 {
                waters.push((ring, area));
            } else if area <= -ISLAND_LEAST_M2 {
                islands.push(ring);
            }
        }
        // The smallest first: an island is in the smallest water round it.
        waters.sort_by(|a, b| a.1.total_cmp(&b.1));
        let boxes: Vec<_> = waters.iter().map(|(ring, _)| box_of(ring)).collect();
        let mut held: Vec<Vec<Vec<[f64; 2]>>> = vec![Vec::new(); waters.len()];
        for island in islands {
            // The middle of its first edge, a little to the water's side of it.
            let (a, b) = (island[0], island[1]);
            let at = [
                (a[0] + b[0]) / 2.0 - (b[1] - a[1]) / 4.0,
                (a[1] + b[1]) / 2.0 + (b[0] - a[0]) / 4.0,
            ];
            let around = (0..waters.len()).find(|n| {
                let (low, high) = boxes[*n];
                (0..2).all(|k| low[k] <= at[k] && at[k] <= high[k])
                    && super::water::inside(at, &waters[*n].0)
            });
            if let Some(around) = around {
                held[around].push(island);
            }
        }
        waters
            .into_par_iter()
            .zip(held)
            .map(|((ring, area), islands)| {
                let width = 2.0 * area / (ring.len() as f64 * CELL_M);
                let reach = (SMOOTH_SHARE * width).clamp(*SMOOTH_M.start(), *SMOOTH_M.end());
                let mut shape = Shape {
                    rings: Vec::new(),
                    banks: Vec::new(),
                    width,
                };
                for ring in std::iter::once(ring).chain(islands) {
                    let on_land: Vec<bool> = ring.iter().map(|p| land.holds(p[0], p[1])).collect();
                    let mut smooth = smoothed(&ring, reach);
                    for (at, point) in smooth.iter_mut().enumerate() {
                        if !on_land[at] {
                            *point = ring[at];
                        }
                    }
                    shape.banks.extend(banks(&smooth, &on_land));
                    smooth.push(smooth[0]);
                    let mut smooth = simplify(&smooth, BANK_TOLERANCE_M);
                    smooth.pop();
                    shape.rings.push(smooth);
                }
                shape
            })
            .collect()
    }

    /// The parts of the `coast` lines that are not in the water, so that the sea is
    /// open to the mouth of a river.
    pub(super) fn open(&self, coast: Vec<Vec<[f64; 2]>>) -> Vec<Vec<[f64; 2]>> {
        let mut out = Vec::new();
        for line in coast {
            if !line.windows(2).any(|w| self.crosses(w[0], w[1])) {
                out.push(line);
                continue;
            }
            let cut_from = out.len();
            let mut part: Vec<[f64; 2]> = Vec::new();
            for pair in line.windows(2) {
                if !self.crosses(pair[0], pair[1]) {
                    if part.is_empty() {
                        part.push(pair[0]);
                    }
                    part.push(pair[1]);
                    continue;
                }
                for at in steps(pair[0], pair[1]) {
                    if !self.holds(at) {
                        part.push(at);
                    } else if !part.is_empty() {
                        out.push(std::mem::take(&mut part));
                    }
                }
            }
            out.push(part);
            let mut at = 0;
            out.retain(|part| {
                at += 1;
                at <= cut_from || length(part) >= COAST_LEAST_M
            });
        }
        out
    }

    fn crosses(&self, a: [f64; 2], b: [f64; 2]) -> bool {
        steps(a, b).any(|at| self.holds(at))
    }
}

/// The block, the row and the bit of a cell.
pub(super) fn place(i: i32, j: i32) -> ((i32, i32), usize, u32) {
    let block = (i.div_euclid(BLOCK), j.div_euclid(BLOCK));
    (
        block,
        j.rem_euclid(BLOCK) as usize,
        i.rem_euclid(BLOCK) as u32,
    )
}

/// Points from `a` to `b`, both included.
fn steps(a: [f64; 2], b: [f64; 2]) -> impl Iterator<Item = [f64; 2]> {
    let count = ((a[0] - b[0]).hypot(a[1] - b[1]) / COAST_STEP_M)
        .ceil()
        .max(1.0);
    (0..=count as usize).map(move |k| {
        let share = k as f64 / count;
        [0, 1].map(|axis| a[axis] + (b[axis] - a[axis]) * share)
    })
}

fn length(line: &[[f64; 2]]) -> f64 {
    line.windows(2)
        .map(|w| (w[0][0] - w[1][0]).hypot(w[0][1] - w[1][1]))
        .sum()
}

fn box_of(ring: &[[f64; 2]]) -> ([f64; 2], [f64; 2]) {
    super::package::bounding_box(ring.iter().copied())
}

/// The area inside a ring in square meters, negative if it turns the other way.
pub(super) fn signed_area(ring: &[[f64; 2]]) -> f64 {
    let next = ring.iter().cycle().skip(1);
    ring.iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        / 2.0
}

/// A ring of even steps of [`CELL_M`] with every point moved to the mean of those round
/// it, weighted by a bell about `reach` meters wide to each side: three running means.
fn smoothed(ring: &[[f64; 2]], reach: f64) -> Vec<[f64; 2]> {
    let n = ring.len();
    // A reach of a sixteenth of the way round draws a circle in by a fourteenth.
    let sigma = (reach / CELL_M).min(n as f64 / 16.0);
    let half = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as usize;
    let mut out = ring.to_vec();
    for _ in 0..3 {
        let mut sum = [0.0; 2];
        for k in 0..=2 * half {
            let p = out[(k + n - half % n) % n];
            sum = [sum[0] + p[0], sum[1] + p[1]];
        }
        let from = out.clone();
        for (at, point) in out.iter_mut().enumerate() {
            *point = sum.map(|v| v / (2 * half + 1) as f64);
            let (leaves, enters) = (from[(at + n - half % n) % n], from[(at + half + 1) % n]);
            sum = [0, 1].map(|k| sum[k] + enters[k] - leaves[k]);
        }
    }
    out
}

/// The runs of a ring that are on land, simplified: the whole ring, closed, if all of
/// it is.
fn banks(ring: &[[f64; 2]], on_land: &[bool]) -> Vec<Vec<[f64; 2]>> {
    let n = ring.len();
    let Some(sea) = on_land.iter().position(|land| !land) else {
        let mut closed = ring.to_vec();
        closed.push(ring[0]);
        return vec![simplify(&closed, BANK_TOLERANCE_M)];
    };
    let mut out = Vec::new();
    let mut run = Vec::new();
    for k in 1..=n {
        let at = (sea + k) % n;
        if on_land[at] {
            run.push(ring[at]);
        } else if !run.is_empty() {
            out.push(simplify(&std::mem::take(&mut run), BANK_TOLERANCE_M));
        }
    }
    out.retain(|run| run.len() >= 2);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_tiles::Land;

    fn cells() -> Vec<bool> {
        (0..2500)
            .map(|k| (10..40).contains(&(k % 50)) && (10..40).contains(&(k / 50)))
            .collect()
    }

    /// Land from x 0 to 3000 and z 0 to 3000; sea elsewhere.
    fn land() -> LandField {
        let grid = Land::from_mask([-1000.0, -1000.0], 100.0, 50, 50, cells());
        grid.field(1).smooth()
    }

    /// `ring` in triangles from its first corner.
    fn fill(mask: &mut Mask, ring: &[[f64; 2]]) {
        for side in ring[1..].windows(2) {
            cells_in(&[ring[0], side[0], side[1]], CELL_M, |j, cells| {
                cells.for_each(|i| mask.add(i, j));
            });
        }
    }

    fn rect(x0: f64, z0: f64, x1: f64, z1: f64) -> Vec<[f64; 2]> {
        vec![[x0, z0], [x1, z0], [x1, z1], [x0, z1]]
    }

    fn shapes(rings: &[Vec<[f64; 2]>]) -> Vec<Shape> {
        let mut mask = Mask::default();
        for ring in rings {
            fill(&mut mask, ring);
        }
        mask.close().shapes(&land())
    }

    fn far(ring: &[[f64; 2]], corner: [f64; 2]) -> f64 {
        ring.iter()
            .map(|p| (p[0] - corner[0]).hypot(p[1] - corner[1]))
            .fold(f64::MAX, f64::min)
    }

    #[test]
    fn water_grows_and_shrinks_across_block_corners() {
        // Span negative and positive blocks, with a dry cell at a block corner.
        let mut water = Mask::default();
        for j in -3..=BLOCK + 2 {
            for i in -3..=BLOCK + 2 {
                if (i, j) != (0, 0) {
                    water.add(i, j);
                }
            }
        }
        let grown = water.step(true);
        let shrunk = water.step(false);
        for j in -5..=BLOCK + 4 {
            for i in -5..=BLOCK + 4 {
                let nearby = (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (i + dx, j + dy)));
                let wet = nearby.filter(|&(x, y)| water.has(x, y)).count();
                assert_eq!(grown.has(i, j), wet > 0, "grow at {i},{j}");
                assert_eq!(shrunk.has(i, j), wet == 9, "shrink at {i},{j}");
            }
        }
        // Only the outer rim and the single dry cell have edges.
        let mut lengths: Vec<_> = water.loops().iter().map(Vec::len).collect();
        lengths.sort_unstable();
        assert_eq!(lengths, [4, 4 * (BLOCK as usize + 6)]);
    }

    #[test]
    fn a_square_lake_loses_its_corners_and_keeps_its_size() {
        let lake = &shapes(&[rect(300.0, 300.0, 900.0, 900.0)])[0];
        assert!(far(&lake.rings[0], [300.0, 300.0]) > 40.0);
        assert!(far(&lake.rings[0], [600.0, 300.0]) < 12.0);
        let area = signed_area(&lake.rings[0]);
        assert!((0.85..=1.0).contains(&(area / 360_000.0)), "{area}");
        assert_eq!(lake.banks.len(), 1);
        assert_eq!(lake.banks[0].first(), lake.banks[0].last());
    }

    #[test]
    fn pieces_with_a_thin_gap_are_one_and_a_stream_stays_whole() {
        let river = [
            rect(300.0, 300.0, 340.0, 800.0),
            rect(300.0, 812.0, 340.0, 1300.0),
        ];
        assert_eq!(shapes(&river).len(), 1);
        let apart = [river[0].clone(), rect(300.0, 850.0, 340.0, 1300.0)];
        assert_eq!(shapes(&apart).len(), 2);
        let stream = &shapes(&[rect(300.0, 300.0, 308.0, 1300.0)]);
        assert_eq!(stream.len(), 1);
        let (low, high) = box_of(&stream[0].rings[0]);
        assert!(high[1] - low[1] > 970.0, "{low:?} {high:?}");
    }

    #[test]
    fn an_island_is_a_ring_of_the_water_round_it() {
        let lake = [
            rect(300.0, 300.0, 900.0, 500.0),
            rect(300.0, 700.0, 900.0, 900.0),
            rect(300.0, 500.0, 500.0, 700.0),
            rect(700.0, 500.0, 900.0, 700.0),
            rect(2000.0, 2000.0, 2100.0, 2100.0),
        ];
        let found = shapes(&lake);
        assert_eq!(found.len(), 2);
        let (pond, lake) = (&found[0], &found[1]);
        assert_eq!((pond.rings.len(), lake.rings.len()), (1, 2));
        assert!(signed_area(&lake.rings[0]) > 0.0);
        assert!(signed_area(&lake.rings[1]) < 0.0, "an island turns back");
    }

    #[test]
    fn a_river_reaches_the_sea_and_the_coast_is_open_at_its_mouth() {
        let mut mask = Mask::default();
        fill(&mut mask, &rect(1000.0, 2000.0, 1060.0, 3100.0));
        let mask = mask.close();
        let river = &mask.shapes(&land())[0];
        assert!(box_of(&river.rings[0]).1[1] > 3090.0, "over the coast");
        assert_eq!(river.banks.len(), 1, "one line up and round and back");
        assert!(river.banks[0].iter().all(|p| p[1] <= 3002.0));

        let coast = vec![vec![[0.0, 2999.0], [3000.0, 2999.0]]];
        let open = mask.open(coast);
        assert_eq!(open.len(), 2);
        let (west, east) = (open[0].last().unwrap()[0], open[1][0][0]);
        assert!((985.0..=1000.0).contains(&west), "{west}");
        assert!((1060.0..=1075.0).contains(&east), "{east}");
        let far = vec![vec![[0.0, 0.0], [0.0, 3000.0]]];
        assert_eq!(mask.open(far.clone()), far);
    }

    #[test]
    fn a_piece_from_a_damaged_file_is_not_drawn() {
        for ring in [
            rect(0.0, 0.0, 1e12, 1e12),
            rect(1e30, 0.0, 1e30, 9.0),
            rect(f64::NAN, 0.0, 5.0, 5.0),
        ] {
            let mut mask = Mask::default();
            fill(&mut mask, &ring);
            assert!(mask.0.is_empty(), "{ring:?}");
        }
    }
}
