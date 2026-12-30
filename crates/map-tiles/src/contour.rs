//! Elevation bands: the ground colored by height, as the reference map's
//! "contours" layer.
//!
//! The game has no height map. The caller gives points with heights, as many as it has;
//! between them the surface is an estimate. The points are averaged per grid cell, cells
//! without any are filled from ever coarser grids and get [`Hills`], and each cell is cut
//! into two triangles whose height is linear. The pieces of one band are joined block by
//! block.
//! The bands cover the land: a cell the coast crosses is cut into finer pieces, each
//! clipped to the land, so the bands end on the coast, and ground with no point at all
//! is covered with the heights of its surroundings.

use std::collections::{BTreeMap, HashMap};

use rayon::prelude::*;

use crate::hills::Hills;
use crate::land::{Cover, LandField};

/// The side of a game sector in meters.
pub const SECTOR_M: f64 = 4000.0;

/// A piece of ground between two heights, in game coordinates (x east, z south).
#[derive(Clone, Debug, PartialEq)]
pub struct ContourBand {
    /// A ring without holes, not closed (the first point is not repeated).
    pub ring: Vec<[f64; 2]>,
    /// The lower limit of the band in meters; the band is `interval` high.
    pub elevation: i32,
}

/// The largest grid, in cells; a bigger map gets no bands rather than a
/// gigabyte of memory.
pub(crate) const MAX_CELLS: usize = 40_000_000;

/// Cells on the side of a block whose pieces are joined; a power of two.
const BLOCK_CELLS: usize = 16;

/// Bands for the points `[x, z, height]` over the land of `land`, on a grid of
/// about `cell` meters (a whole number of the field's spacings, at least one)
/// and bands `interval` meters high. Points that are not finite, or that lie off
/// the field, are ignored. Cells with no point get `hills`. A cell the coast crosses is cut
/// into pieces of the field's spacing and each is clipped to the land, so the bands end on
/// the coast.
#[must_use]
pub fn contour_bands(
    points: &[[f64; 3]],
    hills: &Hills,
    land: &LandField,
    cell: f64,
    interval: f64,
) -> Vec<ContourBand> {
    let points: Vec<&[f64; 3]> = points
        .iter()
        .filter(|p| p.iter().all(|v| v.is_finite()))
        .collect();
    if points.is_empty() || cell <= 0.0 || interval <= 0.0 || land.is_empty() {
        return Vec::new();
    }
    // A cell of the bands is `per` land pieces across.
    let per = (cell / land.spacing()).round().max(1.0) as usize;
    let cell = per as f64 * land.spacing();
    let (land_nx, land_nz) = land.cells();
    let (nx, nz) = (land_nx.div_ceil(per), land_nz.div_ceil(per));
    if nx.saturating_mul(nz) > MAX_CELLS {
        return Vec::new();
    }
    // The grid starts where the field does, a sector corner, so sectors hold whole cells.
    let origin = land.origin();

    let mut sum = vec![0.0_f32; nx * nz];
    let mut count = vec![0_u32; nx * nz];
    for p in &points {
        let (i, j) = (
            ((p[0] - origin[0]) / cell).floor(),
            ((p[1] - origin[1]) / cell).floor(),
        );
        if i < 0.0 || j < 0.0 || i >= nx as f64 || j >= nz as f64 {
            continue;
        }
        let at = j as usize * nx + i as usize;
        sum[at] += p[2] as f32;
        count[at] += 1;
    }
    if count.iter().all(|c| *c == 0) {
        return Vec::new();
    }

    let heights = Heights {
        corners: corner_heights(&sum, &count, [nx, nz], cell, (hills, origin)),
        nx,
        origin,
        cell,
        interval,
    };
    // Each row of blocks for itself: its pieces, and the cells of blocks all in one band.
    let row = |bj: usize| {
        let (mut out, mut whole) = (Vec::new(), Vec::new());
        for bi in (0..nx).step_by(BLOCK_CELLS) {
            // The cells that are all land and are drawn, with their lowest and highest band.
            let mut cells = Vec::with_capacity(BLOCK_CELLS * BLOCK_CELLS);
            for j in bj..(bj + BLOCK_CELLS).min(nz) {
                for i in bi..(bi + BLOCK_CELLS).min(nx) {
                    let cover = land.cover(i * per, j * per, per);
                    if cover == Cover::Sea || land.draws(i * per, j * per, per) != Some(true) {
                        continue;
                    }
                    if cover == Cover::Land {
                        cells.push(([i, j], heights.bands(i, j)));
                    } else {
                        // The coast crosses the cell: pieces of the field's spacing, with
                        // the height of the cell's corners spread over them, each cut to
                        // the land.
                        let v = heights.of_cell(i, j).map(|p| p[2]);
                        coast_cell(land, [i, j], per, v, interval, &mut out);
                    }
                }
            }
            let Some((_, first)) = cells.first().copied() else {
                continue;
            };
            if first.0 == first.1 && cells.iter().all(|(_, bands)| *bands == first) {
                for ([i, j], _) in cells {
                    whole.push((j * nx + i, first.0));
                }
            } else {
                heights.join(&cells, [bi, bj], BLOCK_CELLS, &mut out);
            }
        }
        (out, whole)
    };
    let starts: Vec<usize> = (0..nz).step_by(BLOCK_CELLS).collect();
    let rows: Vec<_> = starts.into_par_iter().map(row).collect();
    let mut out = Vec::new();
    // The band of each cell of a block that is all in one, drawn with its neighbors.
    let mut level: Vec<Option<i32>> = vec![None; nx * nz];
    for (pieces, whole) in rows {
        out.extend(pieces);
        for (at, band) in whole {
            level[at] = Some(band);
        }
    }
    level_ground(&mut level, nx, |band, from, to| {
        let at = |cells: [usize; 2]| [0, 1].map(|k| origin[k] + cells[k] as f64 * cell);
        let ([x0, z0], [x1, z1]) = (at(from), at(to));
        out.push(ContourBand {
            ring: vec![[x0, z0], [x1, z0], [x1, z1], [x0, z1]],
            elevation: (f64::from(band) * interval).round() as i32,
        });
    });
    out
}

/// A cell and its lowest and highest band.
type BandedCell = ([usize; 2], (i32, i32));

/// The heights of the corners of a grid, and how it lies.
struct Heights {
    corners: Vec<f32>,
    nx: usize,
    origin: [f64; 2],
    cell: f64,
    interval: f64,
}

/// A corner of a piece: its place, and whether it is where a line between two bands
/// crosses the diagonal of a cell.
#[derive(Clone, Copy, Debug)]
struct Corner {
    at: [f64; 2],
    on_diagonal: bool,
}

impl Corner {
    fn key(self) -> [u64; 2] {
        self.at.map(f64::to_bits)
    }
}

impl Heights {
    /// The corners of a cell, `[x, z, height]`, going round it.
    fn of_cell(&self, i: usize, j: usize) -> [[f64; 3]; 4] {
        [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(di, dj)| {
            let (i, j) = (i + di, j + dj);
            [
                self.origin[0] + i as f64 * self.cell,
                self.origin[1] + j as f64 * self.cell,
                f64::from(self.corners[j * (self.nx + 1) + i]),
            ]
        })
    }

    fn bands(&self, i: usize, j: usize) -> (i32, i32) {
        let bands = self.of_cell(i, j).map(|p| band_of(p[2], self.interval));
        bands
            .iter()
            .fold((i32::MAX, i32::MIN), |(l, h), b| (l.min(*b), h.max(*b)))
    }

    /// Joins the pieces of each band in the block of `size` cells from `first`. A band
    /// with a hole in it (a hilltop, a hollow) is made in quarters, down to one cell,
    /// where there are none: a ring has no holes.
    fn join(
        &self,
        cells: &[BandedCell],
        first: [usize; 2],
        size: usize,
        out: &mut Vec<ContourBand>,
    ) {
        let mut edges: BTreeMap<i32, Edges> = BTreeMap::new();
        for ([i, j], (low, high)) in cells {
            let [a, b, c, d] = self.of_cell(*i, *j);
            for band in *low..=*high {
                let edges = edges.entry(band).or_default();
                for triangle in [[a, b, c], [a, c, d]] {
                    edges.add(&slab(&triangle, band, self.interval));
                }
            }
        }
        for (band, edges) in edges {
            let Some(rings) = edges.rings() else {
                let half = size / 2;
                for (di, dj) in [(0, 0), (half, 0), (0, half), (half, half)] {
                    let from = [first[0] + di, first[1] + dj];
                    let quarter: Vec<BandedCell> = cells
                        .iter()
                        .filter(|(cell, _)| {
                            (0..2).all(|k| (from[k]..from[k] + half).contains(&cell[k]))
                        })
                        .filter(|(_, (low, high))| (*low..=*high).contains(&band))
                        .map(|(cell, _)| (*cell, (band, band)))
                        .collect();
                    self.join(&quarter, from, half, out);
                }
                continue;
            };
            let elevation = (f64::from(band) * self.interval).round() as i32;
            out.extend(
                rings
                    .into_iter()
                    .map(|ring| ContourBand { ring, elevation }),
            );
        }
    }
}

fn band_of(height: f64, interval: f64) -> i32 {
    (height / interval).floor() as i32
}

/// The part of a triangle `[x, z, height]` in a band, going round as the triangle does.
/// The first and the last corner are the ends of the diagonal of a cell, in some order.
/// Where an edge crosses a limit of the band is the same to the last bit for both
/// triangles that share the edge and for both bands.
fn slab(triangle: &[[f64; 3]; 3], band: i32, interval: f64) -> Vec<Corner> {
    let limits = [band, band + 1].map(|b| f64::from(b) * interval);
    let mut ring = Vec::with_capacity(5);
    for k in 0..3 {
        let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
        if (limits[0]..=limits[1]).contains(&a[2]) {
            ring.push(Corner {
                at: [a[0], a[1]],
                on_diagonal: false,
            });
        }
        let (p, q) = if [a[0], a[1]] < [b[0], b[1]] {
            (a, b)
        } else {
            (b, a)
        };
        let mut cut = |limit: f64| {
            if (a[2] < limit) != (b[2] < limit) && a[2] != limit && b[2] != limit {
                let t = (limit - p[2]) / (q[2] - p[2]);
                ring.push(Corner {
                    at: [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t],
                    on_diagonal: a[0] != b[0] && a[1] != b[1],
                });
            }
        };
        if a[2] <= b[2] {
            limits.into_iter().for_each(&mut cut);
        } else {
            limits.into_iter().rev().for_each(&mut cut);
        }
    }
    ring
}

/// The edges of pieces that go round the same way. An edge two of them share is in
/// neither, so that what is left goes round all of them together.
#[derive(Default)]
struct Edges(HashMap<([u64; 2], [u64; 2]), [Corner; 2]>);

impl Edges {
    fn add(&mut self, ring: &[Corner]) {
        if ring.len() < 3 {
            return;
        }
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let (from, to) = (a.key(), b.key());
            if from != to && self.0.remove(&(to, from)).is_none() {
                self.0.insert((from, to), [*a, *b]);
            }
        }
    }

    /// The rings the edges make, or `None` if one of them is a hole.
    fn rings(self) -> Option<Vec<Vec<[f64; 2]>>> {
        // In a fixed order, so that the same map gives the same file.
        let mut edges: Vec<_> = self.0.into_iter().collect();
        edges.sort_unstable_by_key(|(key, _)| *key);
        let edges: Vec<[Corner; 2]> = edges.into_iter().map(|(_, edge)| edge).collect();
        let mut from: HashMap<[u64; 2], Vec<usize>> = HashMap::new();
        for (k, [a, _]) in edges.iter().enumerate() {
            from.entry(a.key()).or_default().push(k);
        }
        let mut used = vec![false; edges.len()];
        let mut rings = Vec::new();
        for first in 0..edges.len() {
            let mut ring = Vec::new();
            let mut next = Some(first).filter(|k| !used[*k]);
            while let Some(k) = next {
                used[k] = true;
                let [a, b] = edges[k];
                ring.push(a);
                // Where two pieces touch at a corner, each keeps to itself.
                next = from.get(&b.key()).and_then(|ways| {
                    let ways = ways.iter().copied().filter(|w| !used[*w]);
                    ways.max_by(|v, w| {
                        let turn = |k: usize| turn(a.at, b.at, edges[k][1].at);
                        turn(*v).total_cmp(&turn(*w))
                    })
                });
                if b.key() == edges[first][0].key() {
                    break;
                }
            }
            let ring = tidy(&ring);
            if ring.len() < 3 {
                continue;
            }
            if twice_area(&ring) < 0.0 {
                return None;
            }
            rings.push(ring);
        }
        Some(rings)
    }
}

/// The angle from the way `a` to `b` to the way on to `c`, more the sharper it turns to
/// the inside of a piece.
fn turn(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
    (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1])
}

fn twice_area(ring: &[[f64; 2]]) -> f64 {
    let next = ring.iter().cycle().skip(1);
    ring.iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum()
}

/// A ring without the corners it does not need: those on a diagonal, which are left out
/// of both bands that meet there, and those on a straight side of the grid.
fn tidy(ring: &[Corner]) -> Vec<[f64; 2]> {
    let ring: Vec<[f64; 2]> = ring
        .iter()
        .filter(|c| !c.on_diagonal)
        .map(|c| c.at)
        .collect();
    let n = ring.len();
    (0..n)
        .filter(|k| {
            let (a, b, c) = (ring[(k + n - 1) % n], ring[*k], ring[(k + 1) % n]);
            !(0..2).any(|axis| a[axis] == b[axis] && b[axis] == c[axis])
        })
        .map(|k| ring[k])
        .collect()
}

/// Takes the cells of `level` as few rectangles of one band each: from the first cell
/// left as far east as the band goes, then as far south as all of that row does.
/// Far out a cell is less than a pixel, and a plain made of strips would fade.
/// `found` gets the band, the first cell, and the column and row after the last.
fn level_ground(
    level: &mut [Option<i32>],
    nx: usize,
    mut found: impl FnMut(i32, [usize; 2], [usize; 2]),
) {
    for first in 0..level.len() {
        let Some(band) = level[first] else {
            continue;
        };
        let (i, j) = (first % nx, first / nx);
        let wide = (i..nx)
            .take_while(|c| level[j * nx + c] == Some(band))
            .count();
        let mut end = j;
        while let Some(row) = level.get_mut(end * nx + i..end * nx + i + wide)
            && row.iter().all(|c| *c == Some(band))
        {
            row.fill(None);
            end += 1;
        }
        found(band, [i, j], [i + wide, end]);
    }
}

/// The land of `land` as flat pieces, all of elevation 0, for the zooms with no
/// bands: the style needs ground to draw as land, since the sea is the
/// background. A cell the coast crosses is one piece clipped to the land, as the coast
/// layer has it.
#[must_use]
pub fn land_pieces(land: &LandField) -> Vec<ContourBand> {
    let flat = |ring| ContourBand { ring, elevation: 0 };
    let pieces = pieces(land, Cover::Land, |i, j| {
        land.piece(i, j).into_iter().collect()
    });
    pieces.into_iter().map(flat).collect()
}

/// The sea of `land` as rings, to draw over what shades the ground: with
/// [`land_pieces`] it fills the field, with no gap and no overlap.
#[must_use]
pub fn sea_pieces(land: &LandField) -> Vec<Vec<[f64; 2]>> {
    pieces(land, Cover::Sea, |i, j| land.sea_pieces(i, j))
}

/// The drawn cells of `land` that are `wanted`: a few large squares far from the coast,
/// found by halving blocks of cells until each is wholly land or sea, and of a cell the
/// coast crosses what `cut` gives.
fn pieces(
    land: &LandField,
    wanted: Cover,
    cut: impl Fn(usize, usize) -> Vec<Vec<[f64; 2]>>,
) -> Vec<Vec<[f64; 2]>> {
    /// Cells on the side of the first blocks; a power of two.
    const FIRST_BLOCK: usize = 64;
    let (nx, nz) = land.cells();
    let (spacing, origin) = (land.spacing(), land.origin());
    let mut out = Vec::new();
    let mut open: Vec<(usize, usize, usize)> = Vec::new();
    for j in (0..nz).step_by(FIRST_BLOCK) {
        for i in (0..nx).step_by(FIRST_BLOCK) {
            open.push((i, j, FIRST_BLOCK));
        }
    }
    while let Some((i, j, size)) = open.pop() {
        let whole = match land.draws(i, j, size) {
            Some(true) => i + size <= nx && j + size <= nz,
            Some(false) => continue,
            None => false,
        };
        match land.cover(i, j, size) {
            Cover::Coast if size == 1 => out.extend(cut(i, j)),
            cover if whole && cover == wanted => {
                let (x0, z0) = (
                    origin[0] + i as f64 * spacing,
                    origin[1] + j as f64 * spacing,
                );
                let side = size as f64 * spacing;
                out.push(vec![
                    [x0, z0],
                    [x0 + side, z0],
                    [x0 + side, z0 + side],
                    [x0, z0 + side],
                ]);
            }
            cover if cover == wanted || cover == Cover::Coast => {
                let half = size / 2;
                for (di, dj) in [(0, 0), (half, 0), (0, half), (half, half)] {
                    if i + di < nx && j + dj < nz {
                        open.push((i + di, j + dj, half));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The bands of one cell that the coast crosses, whose corner heights are `v`
/// (the corners in the order of [`LandField::corners`]); the height inside it is
/// spread bilinearly.
fn coast_cell(
    land: &LandField,
    cell: [usize; 2],
    per: usize,
    v: [f64; 4],
    interval: f64,
    out: &mut Vec<ContourBand>,
) {
    let spacing = land.spacing();
    let origin = land.origin();
    let height = |a: usize, b: usize| -> f64 {
        let (u, w) = (a as f64 / per as f64, b as f64 / per as f64);
        v[0] * (1.0 - u) * (1.0 - w) + v[1] * u * (1.0 - w) + v[2] * u * w + v[3] * (1.0 - u) * w
    };
    for b in 0..per {
        for a in 0..per {
            let (fi, fj) = (cell[0] * per + a, cell[1] * per + b);
            let corners = land.corners(fi, fj);
            let inside = corners.iter().filter(|c| **c).count();
            if inside == 0 {
                continue;
            }
            let clip = if inside == 4 {
                None
            } else if let Some(piece) = land.piece(fi, fj) {
                Some(piece)
            } else {
                continue;
            };
            let at = |k: usize| -> [f64; 3] {
                let (da, db) = [(0, 0), (1, 0), (1, 1), (0, 1)][k];
                [
                    origin[0] + (fi + da) as f64 * spacing,
                    origin[1] + (fj + db) as f64 * spacing,
                    height(a + da, b + db),
                ]
            };
            let corner = [at(0), at(1), at(2), at(3)];
            let low = corner.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
            let high = corner.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
            let (first, last) = (
                (low / interval).floor() as i32,
                (high / interval).floor() as i32,
            );
            if inside == 4 && first == last {
                out.push(ContourBand {
                    ring: corner.iter().map(|p| [p[0], p[1]]).collect(),
                    elevation: (f64::from(first) * interval).round() as i32,
                });
                continue;
            }
            for triangle in [
                [corner[0], corner[1], corner[2]],
                [corner[0], corner[2], corner[3]],
            ] {
                cut_triangle(&triangle, interval, clip.as_deref(), out);
            }
        }
    }
}

/// How far from a point the ground takes the heights round it, in meters. Past
/// the first half of it they fade to level ground (0), so that the land the picture
/// draws far beyond the roads is a plain, with no hills the game could tell of,
/// and there is no edge where the estimate stops.
pub(crate) const REACH_M: f64 = 12_000.0;

/// How often the filled cells of each grid are evened out.
const EVEN_OUT: usize = 8;

/// The heights of the cells of a grid `nx` wide, from the sum and the number of the
/// heights in each. A cell with no point takes its height from grids of twice the cell,
/// then four times and so on, of which the finest that has one counts, and is evened out
/// with its neighbors. Also gives how far each cell is from one with a point, in meters.
pub(crate) fn cell_heights(
    sum: &[f32],
    count: &[u32],
    nx: usize,
    cell: f64,
) -> (Vec<f32>, Vec<f32>) {
    if count.is_empty() {
        return (Vec::new(), Vec::new());
    }
    // Distances depend only on which cells have samples. Work them out while
    // interpolating, then fade the finished heights as before.
    let (mut heights, far) = rayon::join(
        || interpolate(sum, count, nx),
        || distances(count, nx, cell),
    );
    for (height, far) in heights.iter_mut().zip(&far) {
        *height *= fade(*far);
    }
    (heights, far)
}

/// Keep the samples as sums and counts. This saves a full grid of optional means
/// while the distances are being calculated. Each step halves both dimensions.
fn interpolate(sum: &[f32], count: &[u32], nx: usize) -> Vec<f32> {
    let mean = |k: usize| sum[k] / count[k] as f32;
    if count.len() == 1 {
        return vec![if count[0] == 0 { 0.0 } else { mean(0) }];
    }
    let (cw, ch) = (nx.div_ceil(2), (count.len() / nx).div_ceil(2));
    let coarse = {
        let mut sums = vec![0.0; cw * ch];
        let mut counts = vec![0; cw * ch];
        // Each occupied cell contributes its mean once, in row order.
        for (k, &n) in count.iter().enumerate() {
            if n > 0 {
                let parent = k / nx / 2 * cw + k % nx / 2;
                sums[parent] += mean(k);
                counts[parent] += 1;
            }
        }
        interpolate(&sums, &counts, cw)
    };
    let mut filled: Vec<_> = count
        .par_iter()
        .with_min_len(4096)
        .enumerate()
        .map(|(k, &n)| {
            if n > 0 {
                mean(k)
            } else {
                between(&coarse, [cw, ch], [k % nx, k / nx])
            }
        })
        .collect();
    even_out(&mut filled, nx, |k| count[k] == 0);
    filled
}

/// How much of a height is left `far` meters from the nearest point.
pub(crate) fn fade(far: f32) -> f32 {
    (2.0 - far / (REACH_M / 2.0) as f32).clamp(0.0, 1.0)
}

/// The heights at the corners of the grid: means of the four cells round them.
fn corner_heights(
    sum: &[f32],
    count: &[u32],
    [nx, nz]: [usize; 2],
    cell: f64,
    (hills, corner): (&Hills, [f64; 2]),
) -> Vec<f32> {
    let (mut heights, far) = cell_heights(sum, count, nx, cell);
    hills.raise(&mut heights, &far, nx, corner, cell);
    let height = |i: usize, j: usize| heights[j * nx + i];
    let mut out = Vec::with_capacity((nx + 1) * (nz + 1));
    for j in 0..=nz {
        for i in 0..=nx {
            let (west, east) = (i.saturating_sub(1), i.min(nx - 1));
            let (north, south) = (j.saturating_sub(1), j.min(nz - 1));
            let round = height(west, north)
                + height(east, north)
                + height(west, south)
                + height(east, south);
            out.push(round / 4.0);
        }
    }
    out
}

/// Brings the cells that `may_change` toward the mean of their neighbors, so that a
/// height from a coarser grid joins on to the points beside it.
pub(crate) fn even_out(heights: &mut [f32], width: usize, may_change: impl Fn(usize) -> bool) {
    if heights.len() <= 1 {
        return;
    }
    let rows = heights.len() / width;
    for _ in 0..EVEN_OUT {
        // The west and north neighbors already have their new heights. Keep the
        // sweep and the sum in order, but handle the four-neighbor interior directly.
        for j in 0..rows {
            let middle = j > 0 && j + 1 < rows;
            for i in 0..width {
                let k = j * width + i;
                if !may_change(k) {
                    continue;
                }
                if middle && i > 0 && i + 1 < width {
                    heights[k] =
                        (heights[k - 1] + heights[k + 1] + heights[k - width] + heights[k + width])
                            / 4.0;
                } else {
                    let mut sum = 0.0;
                    let mut beside = 0_u8;
                    for side in [
                        (i > 0).then(|| k - 1),
                        (i + 1 < width).then_some(k + 1),
                        (j > 0).then(|| k - width),
                        (j + 1 < rows).then_some(k + width),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        sum += heights[side];
                        beside += 1;
                    }
                    heights[k] = sum / f32::from(beside);
                }
            }
        }
    }
}

/// The height in the middle of the cell `at` of a grid from one of twice its cells.
pub(crate) fn between(coarse: &[f32], [w, h]: [usize; 2], at: [usize; 2]) -> f32 {
    let place = |k: usize, most: usize| {
        let v = ((at[k] as f32 - 0.5) / 2.0).clamp(0.0, (most - 1) as f32);
        let low = v as usize;
        (low, (low + 1).min(most - 1), v - low as f32)
    };
    let ((x0, x1, fx), (y0, y1, fy)) = (place(0, w), place(1, h));
    let row = |y: usize| coarse[y * w + x0] * (1.0 - fx) + coarse[y * w + x1] * fx;
    row(y0) * (1.0 - fy) + row(y1) * fy
}

/// How far each cell is from one with a point, in meters, by steps to its eight
/// neighbors: found in one pass over the grid and one back.
fn distances(count: &[u32], nx: usize, cell: f64) -> Vec<f32> {
    let (side, corner) = (cell as f32, (cell * std::f64::consts::SQRT_2) as f32);
    let start = |count: &u32| if *count > 0 { 0.0 } else { f32::MAX };
    let mut far: Vec<f32> = count.iter().map(start).collect();
    for _ in 0..2 {
        let mut above: Option<&[f32]> = None;
        for row in far.chunks_mut(nx) {
            for i in 0..row.len() {
                let mut near = row[i];
                if i > 0 {
                    near = near.min(row[i - 1] + side);
                }
                if let Some(prev) = above {
                    near = near.min(prev[i] + side);
                    if i > 0 {
                        near = near.min(prev[i - 1] + corner);
                    }
                    if i + 1 < nx {
                        near = near.min(prev[i + 1] + corner);
                    }
                }
                row[i] = near;
            }
            above = Some(row);
        }
        // The way back, and then as it was.
        far.reverse();
    }
    far
}

/// Cuts a triangle `[x, z, height]` into one convex piece per band it touches,
/// and keeps of each the part inside the convex polygon `within`, if there is one.
fn cut_triangle(
    triangle: &[[f64; 3]; 3],
    interval: f64,
    within: Option<&[[f64; 2]]>,
    out: &mut Vec<ContourBand>,
) {
    let heights = triangle.map(|p| p[2]);
    let low = heights.iter().copied().fold(f64::MAX, f64::min);
    let high = heights.iter().copied().fold(f64::MIN, f64::max);
    let (first, last) = (
        (low / interval).floor() as i32,
        (high / interval).floor() as i32,
    );
    for band in first..=last {
        let (from, to) = (f64::from(band) * interval, f64::from(band + 1) * interval);
        let mut ring: Vec<[f64; 3]> = triangle.to_vec();
        ring = clip(&ring, |h| h - from);
        ring = clip(&ring, |h| to - h);
        if ring.len() < 3 {
            continue;
        }
        let mut flat: Vec<[f64; 2]> = ring.iter().map(|p| [p[0], p[1]]).collect();
        if let Some(clip) = within {
            flat = clip_convex(&flat, clip);
        }
        if flat.len() >= 3 {
            out.push(ContourBand {
                ring: flat,
                elevation: (f64::from(band) * interval).round() as i32,
            });
        }
    }
}

/// Sutherland-Hodgman: a convex ring cut to a convex polygon (either winding).
fn clip_convex(ring: &[[f64; 2]], clip: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let turn: f64 = (0..clip.len())
        .map(|i| {
            let (a, b) = (clip[i], clip[(i + 1) % clip.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    let sign = if turn < 0.0 { -1.0 } else { 1.0 };
    let mut current = ring.to_vec();
    for i in 0..clip.len() {
        if current.is_empty() {
            break;
        }
        let (a, b) = (clip[i], clip[(i + 1) % clip.len()]);
        // Positive inside.
        let side =
            |p: [f64; 2]| sign * ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]));
        let mut next = Vec::with_capacity(current.len() + 2);
        for k in 0..current.len() {
            let (p, q) = (current[k], current[(k + 1) % current.len()]);
            let (sp, sq) = (side(p), side(q));
            if sp >= 0.0 {
                next.push(p);
            }
            if (sp >= 0.0) != (sq >= 0.0) {
                let t = sp / (sp - sq);
                next.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        current = next;
    }
    current
}

/// Keeps the part of a convex ring where `side(height) >= 0` (the part of a
/// triangle above a height is found by moving along the edges where the linear
/// height crosses it).
fn clip(ring: &[[f64; 3]], side: impl Fn(f64) -> f64) -> Vec<[f64; 3]> {
    let mut out = Vec::with_capacity(ring.len() + 2);
    for (index, a) in ring.iter().enumerate() {
        let b = &ring[(index + 1) % ring.len()];
        let (fa, fb) = (side(a[2]), side(b[2]));
        if fa >= 0.0 {
            out.push(*a);
        }
        if (fa >= 0.0) != (fb >= 0.0) {
            let t = fa / (fa - fb);
            out.push([
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::land::Land;

    #[test]
    fn each_occupied_cell_contributes_one_mean_on_an_odd_grid() {
        let mut sums = [0.0; 35];
        let mut counts = [0; 35];
        for (k, height) in [(0, 20.0), (1, 60.0), (13, -5.0), (34, 100.0)] {
            sums[k] = height;
            counts[k] = 1;
        }
        let expected = cell_heights(&sums, &counts, 7, 76.0);
        sums[0] *= 10.0;
        counts[0] = 10;
        // Unsampled cells may still hold ground heights when leveling the sea.
        sums[14] = 900.0;
        assert_eq!(cell_heights(&sums, &counts, 7, 76.0), expected);
        assert_eq!(expected.0[34], 100.0);
    }

    #[test]
    fn smoothing_keeps_the_same_sweep_on_edges_and_inside() {
        for (width, rows) in [(1, 1), (1, 9), (7, 1), (2, 4), (13, 8)] {
            let mut grid: Vec<f32> = (0..width * rows).map(|k| (k % 7) as f32 - 3.5).collect();
            let mut expected = grid.clone();
            let fill = |k: usize| !k.is_multiple_of(5);
            for _ in 0..EVEN_OUT {
                for k in (0..grid.len()).filter(|&k| fill(k)) {
                    let (x, y) = (k % width, k / width);
                    let mut sum = 0.0;
                    let mut count = 0;
                    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                        let (i, j) = (x.wrapping_add_signed(dx), y.wrapping_add_signed(dy));
                        if i < width && j < rows {
                            sum += expected[j * width + i];
                            count += 1;
                        }
                    }
                    expected[k] = sum / count as f32;
                }
            }
            even_out(&mut grid, width, fill);
            assert_eq!(grid, expected);
        }
    }

    #[test]
    fn distances_keep_the_two_sides_of_each_row_separate() {
        let side = 3.0;
        let diagonal = (side * std::f64::consts::SQRT_2) as f32;
        let grid = [0, 0, 1, 0, 0, 0];
        assert_eq!(
            distances(&grid, 3, side),
            [6.0, 3.0, 0.0, 3.0 + diagonal, diagonal, 3.0]
        );
        assert_eq!(distances(&grid, 1, side), [6.0, 3.0, 0.0, 3.0, 6.0, 9.0]);
    }

    fn area(ring: &[[f64; 2]]) -> f64 {
        let n = ring.len();
        (0..n)
            .map(|i| ring[i][0] * ring[(i + 1) % n][1] - ring[(i + 1) % n][0] * ring[i][1])
            .sum::<f64>()
            .abs()
            / 2.0
    }

    fn total(bands: &[ContourBand]) -> f64 {
        bands.iter().map(|b| area(&b.ring)).sum()
    }

    /// The land of the sectors that hold a point, at a spacing of `factor` cells.
    fn sectors_of(points: &[[f64; 3]], factor: u32) -> LandField {
        Land::from_sectors(points, 250.0).unwrap().field(factor)
    }

    #[test]
    fn level_ground_is_few_rectangles_that_hold_every_cell_once() {
        // Two bands and a hole:  1 1 1 .
        //                        1 1 1 2
        //                        1 . 1 2
        let (a, b) = (Some(1), Some(2));
        let cells = [a, a, a, None, a, a, a, b, a, None, a, b];
        let mut level = cells.to_vec();
        let mut drawn = vec![None; cells.len()];
        let mut count = 0;
        level_ground(&mut level, 4, |band, from, to| {
            count += 1;
            for j in from[1]..to[1] {
                for i in from[0]..to[0] {
                    assert_eq!(drawn[j * 4 + i].replace(band), None, "drawn twice");
                }
            }
        });
        assert_eq!(drawn, cells);
        assert_eq!(count, 4);
    }

    #[test]
    fn flat_ground_is_one_band_over_each_sector_that_has_a_point() {
        let points = [[100.0, 100.0, 12.0], [4100.0, 100.0, 14.0]];
        let bands = contour_bands(
            &points,
            &Hills::default(),
            &sectors_of(&points, 1),
            1000.0,
            25.0,
        );
        assert!(bands.iter().all(|b| b.elevation == 0), "{bands:?}");
        // Two sectors side by side: 2 x 4000 x 4000 m, less the corners the coast cuts.
        let sum = total(&bands);
        let want = 2.0 * SECTOR_M * SECTOR_M;
        assert!((sum - want).abs() < want * 0.01, "{sum}");
    }

    #[test]
    fn a_slope_gives_bands_that_rise_with_the_ground() {
        // Height grows with x: 0 m at x = 0, 100 m at x = 4000, over one sector.
        let points: Vec<[f64; 3]> = (0..40)
            .flat_map(|i| {
                (0..40).map(move |j| {
                    [
                        f64::from(i) * 100.0 + 50.0,
                        f64::from(j) * 100.0 + 50.0,
                        f64::from(i) * 2.5 + 1.25,
                    ]
                })
            })
            .collect();
        let land = sectors_of(&points, 1);
        let bands = contour_bands(&points, &Hills::default(), &land, 500.0, 25.0);
        let mut levels: Vec<i32> = bands.iter().map(|b| b.elevation).collect();
        levels.sort_unstable();
        levels.dedup();
        assert!(
            levels.len() >= 4 && levels[0] <= 0 && *levels.last().unwrap() >= 75,
            "{levels:?}"
        );
        // No gap and no overlap: cut at every 25 m or not cut at all, the pieces
        // cover the same ground.
        let one_band = contour_bands(&points, &Hills::default(), &land, 500.0, 1e9);
        let (cut, whole) = (total(&bands), total(&one_band));
        assert!((cut - whole).abs() < 10.0, "{cut} {whole}");
        let want = SECTOR_M * SECTOR_M;
        assert!((cut - want).abs() < want * 0.01, "{cut}");
        // A piece of the band `e` lies where the ground is between `e` and `e + 25`
        // (the estimate is exact for a plane only away from the edges, so be loose).
        let centre = |ring: &[[f64; 2]]| ring.iter().map(|p| p[0]).sum::<f64>() / ring.len() as f64;
        for b in bands.iter().filter(|b| b.elevation == 50) {
            let x = centre(&b.ring);
            assert!((1000.0..3000.0).contains(&x), "x {x}");
        }
    }

    #[test]
    fn a_hilltop_is_a_ring_of_the_band_below_it_and_not_drawn_twice() {
        // A cone 110 m high in the middle of a sector, far from every side of a block.
        let points: Vec<[f64; 3]> = (0..80)
            .flat_map(|i| (0..80).map(move |j| [i, j].map(|k| f64::from(k) * 50.0 + 25.0)))
            .map(|[x, z]| [x, z, (110.0 - (x - 1100.0).hypot(z - 900.0) / 8.0).max(1.0)])
            .collect();
        let land = sectors_of(&points, 1);
        let bands = contour_bands(&points, &Hills::default(), &land, 250.0, 25.0);
        let holds = |ring: &[[f64; 2]], [x, z]: [f64; 2]| {
            let sides = ring.iter().zip(ring.iter().cycle().skip(1));
            let crossed = sides.filter(|(a, b)| {
                (a[1] > z) != (b[1] > z) && x < (b[0] - a[0]) * (z - a[1]) / (b[1] - a[1]) + a[0]
            });
            crossed.count() % 2 == 1
        };
        for i in 0..59 {
            for j in 0..59 {
                let at = [i, j].map(|k| 500.3 + f64::from(k) * 51.7);
                let over: Vec<i32> = bands
                    .iter()
                    .filter(|b| holds(&b.ring, at))
                    .map(|b| b.elevation)
                    .collect();
                let [band] = over[..] else {
                    panic!("{at:?} is in {over:?}");
                };
                // Two cells off the top and the foot the estimate is close to the cone.
                let real = 110.0 - (at[0] - 1100.0).hypot(at[1] - 900.0) / 8.0;
                if (10.0..80.0).contains(&real) {
                    let band = f64::from(band);
                    assert!(
                        (band - 8.0..band + 33.0).contains(&real),
                        "{real} in {band}"
                    );
                }
            }
        }
        // Joined: far fewer pieces than the 256 cells cut into triangles.
        assert!(bands.len() < 80, "{}", bands.len());
    }

    #[test]
    fn a_gap_joins_on_to_the_heights_beside_it() {
        // Ground at 40 m, then a gap of ten cells, then ground at 80 m.
        let count: Vec<u32> = (0..14 * 4)
            .map(|k| u32::from(!(2..12).contains(&(k % 14))))
            .collect();
        let sum: Vec<f32> = (0..14 * 4)
            .map(|k| [40.0, 0.0, 80.0][[k % 14 > 1, k % 14 > 11].iter().filter(|b| **b).count()])
            .collect();
        let corners = corner_heights(&sum, &count, [14, 4], 500.0, (&Hills::default(), [0.0; 2]));
        let row = &corners[15..30];
        assert_eq!((row[1], row[13]), (40.0, 80.0));
        for pair in row.windows(2) {
            assert!((0.0..=16.0).contains(&(pair[1] - pair[0])), "{row:?}");
        }
    }

    #[test]
    fn nothing_is_made_without_points() {
        let land = sectors_of(&[[0.0, 0.0, 1.0]], 1);
        assert!(contour_bands(&[], &Hills::default(), &land, 500.0, 25.0).is_empty());
        assert!(
            contour_bands(
                &[[f64::NAN, 0.0, 1.0]],
                &Hills::default(),
                &land,
                500.0,
                25.0
            )
            .is_empty()
        );
    }

    /// A round island of `radius` meters at the middle of a 5 x 5 sector grid.
    fn island(radius: f64) -> Land {
        let (n, cell) = (80, 250.0);
        let mid = f64::from(n) * cell / 2.0;
        let mut mask = vec![false; n as usize * n as usize];
        for j in 0..n {
            for i in 0..n {
                let (x, z) = (
                    (f64::from(i) + 0.5) * cell - mid,
                    (f64::from(j) + 0.5) * cell - mid,
                );
                mask[(j * n + i) as usize] = x * x + z * z < radius * radius;
            }
        }
        Land::from_mask([0.0, 0.0], cell, n as usize, n as usize, mask)
    }

    #[test]
    fn the_bands_end_on_the_coast_and_cover_all_the_land() {
        let radius = 6000.0;
        let mid = 10_000.0;
        // Ground that rises to the east, from the middle of the island.
        let points: Vec<[f64; 3]> = (0..40)
            .flat_map(|i| {
                (0..40).map(move |j| {
                    [
                        mid - 4000.0 + f64::from(i) * 200.0,
                        mid - 4000.0 + f64::from(j) * 200.0,
                        f64::from(i) * 5.0,
                    ]
                })
            })
            .collect();
        for (factor, cell) in [(1, 500.0), (2, 2000.0), (4, 4000.0)] {
            let land = island(radius).field(factor);
            let bands = contour_bands(&points, &Hills::default(), &land, cell, 25.0);
            // Every piece lies on the island, give or take a field spacing.
            for b in &bands {
                for p in &b.ring {
                    let d = ((p[0] - mid).powi(2) + (p[1] - mid).powi(2)).sqrt();
                    assert!(
                        d < radius + land.spacing(),
                        "factor {factor}: {p:?} is {d} m out"
                    );
                }
            }
            // And the island is covered: its area, to a percent or two.
            let want = std::f64::consts::PI * radius * radius;
            let sum = total(&bands);
            assert!(
                (sum - want).abs() < want * 0.03,
                "factor {factor}: {sum} against {want}"
            );
            // The same ground with no cutting at 25 m is the same area.
            let one_band = total(&contour_bands(&points, &Hills::default(), &land, cell, 1e9));
            assert!(
                (sum - one_band).abs() < 10.0,
                "factor {factor}: {sum} against {one_band}"
            );
        }
    }

    #[test]
    fn ground_far_from_every_point_is_level_and_the_change_has_no_edge() {
        // One sector of points at 300 m, and land 60 km to the east of it.
        let mut points = Vec::new();
        for k in 0..40 {
            let t = f64::from(k) * 100.0 + 50.0;
            for p in [[t, 50.0], [t, 3950.0], [50.0, t], [3950.0, t]] {
                points.push([p[0], p[1], 300.0]);
            }
        }
        let mask = vec![true; 16 * 2 * 4];
        let land = Land::from_mask([0.0, 0.0], 1000.0, 16 * 4, 2, mask).field(1);
        let bands = contour_bands(&points, &Hills::default(), &land, 1000.0, 25.0);
        let at = |x: f64| -> Vec<i32> {
            bands
                .iter()
                .filter(|b| {
                    let (lo, hi) = b
                        .ring
                        .iter()
                        .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[0]), h.max(p[0])));
                    lo <= x && x <= hi
                })
                .map(|b| b.elevation)
                .collect()
        };
        assert!(at(2000.0).iter().all(|e| *e == 300), "{:?}", at(2000.0));
        let far = at(60_000.0);
        assert!(!far.is_empty() && far.iter().all(|e| *e == 0), "{far:?}");
        // Going out, the height only falls: no step up.
        let mut last = 300;
        for x in (4000..40_000).step_by(1000) {
            let top = at(f64::from(x)).into_iter().max().unwrap_or(last);
            assert!(top <= last, "at {x} m: {top} after {last}");
            last = top;
        }
    }

    #[test]
    fn ground_with_no_point_in_it_gets_the_heights_around_it() {
        // Points on the edges of a sector only; the middle of it has none and is land.
        let mut points = Vec::new();
        for k in 0..40 {
            let t = f64::from(k) * 100.0 + 50.0;
            for p in [[t, 50.0], [t, 3950.0], [50.0, t], [3950.0, t]] {
                points.push([p[0], p[1], 60.0]);
            }
        }
        let land = sectors_of(&points, 1);
        let bands = contour_bands(&points, &Hills::default(), &land, 500.0, 25.0);
        let sum = total(&bands);
        assert!(
            (sum - SECTOR_M * SECTOR_M).abs() < SECTOR_M * SECTOR_M * 0.01,
            "{sum}"
        );
        assert!(bands.iter().all(|b| b.elevation == 50), "all of 50 to 75 m");
    }
    #[test]
    fn the_land_as_flat_pieces_covers_the_island_with_few_of_them() {
        let radius = 6000.0;
        let mid = 10_000.0;
        let land = island(radius).field(1);
        let pieces = land_pieces(&land);
        assert!(pieces.iter().all(|b| b.elevation == 0));
        for b in &pieces {
            for p in &b.ring {
                let d = ((p[0] - mid).powi(2) + (p[1] - mid).powi(2)).sqrt();
                assert!(d < radius + land.spacing(), "{p:?} is {d} m out");
            }
        }
        let want = std::f64::consts::PI * radius * radius;
        let sum = total(&pieces);
        assert!((sum - want).abs() < want * 0.03, "{sum} against {want}");
        // The middle is a few large squares: far fewer pieces than cells of land.
        assert!(
            pieces.len() < land.cells().0 * land.cells().1 / 6,
            "{}",
            pieces.len()
        );
    }

    #[test]
    fn the_land_of_a_sea_only_field_is_no_pieces() {
        let land = Land::from_mask([0.0, 0.0], 250.0, 8, 8, vec![false; 64]).field(1);
        assert!(land_pieces(&land).is_empty());
    }

    #[test]
    fn the_sea_is_all_that_is_not_land() {
        // An island with a bay and a lake, and two that touch at a corner.
        let (nx, nz) = (70, 40);
        let on_land = |i: usize, j: usize| {
            let island = (5..60).contains(&i) && (4..20).contains(&j);
            let water =
                (20..23).contains(&i) && j < 9 || (30..36).contains(&i) && (9..14).contains(&j);
            island && !water || (60..64).contains(&i) && (20..24).contains(&j)
        };
        let mask = (0..nx * nz).map(|k| on_land(k % nx, k / nx)).collect();
        let spacing = 250.0;
        let field = Land::from_mask([0.0, 0.0], spacing, nx, nz, mask).field(1);
        let area = |ring: &[[f64; 2]]| {
            let next = ring.iter().cycle().skip(1);
            let twice = |(a, b): (&[f64; 2], &[f64; 2])| a[0] * b[1] - b[0] * a[1];
            ring.iter().zip(next).map(twice).sum::<f64>().abs() / 2.0
        };
        let (land, sea) = (land_pieces(&field), sea_pieces(&field));
        let land_area: f64 = land.iter().map(|piece| area(&piece.ring)).sum();
        let sea_area: f64 = sea.iter().map(|ring| area(ring)).sum();
        let (across, down) = field.cells();
        let all = (across * down) as f64 * spacing * spacing;
        assert!((land_area + sea_area - all).abs() < 1e-6 * all);
        // The middle of every piece is on its own side of the coast.
        let middle = |ring: &[[f64; 2]]| {
            let sum = ring
                .iter()
                .fold([0.0; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
            sum.map(|v| v / ring.len() as f64)
        };
        let is_square = |ring: &[[f64; 2]]| area(ring) > 0.99 * spacing * spacing;
        for ring in sea.iter().filter(|ring| is_square(ring)) {
            let [x, z] = middle(ring);
            assert!(!field.holds(x, z), "{ring:?}");
        }
    }
}
