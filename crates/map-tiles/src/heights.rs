//! The heights of the ground as raster tiles, for the shading of slopes.
//!
//! The bands of [`contour_bands`](crate::contour_bands) say how high the ground is; a
//! renderer that has the heights themselves can light its slopes too. They are the same
//! estimate from the same points, one height for each pixel, in WebP tiles of the encoding
//! map renderers read (`height = -10000 + 0.1 * (65536 r + 256 g + b)`), as a PMTiles
//! archive of their own.

use rayon::prelude::*;

use crate::contour::{MAX_CELLS, REACH_M, between, cell_heights, even_out};
use crate::hills::Hills;
use crate::land::Land;
use crate::mercator::MercatorProjection;
use crate::package::PackageError;
use crate::pmtiles::height_archive;
use crate::tile::TileId;
use crate::webp::encode_rgb;

/// The side of a tile in pixels.
const TILE_PX: usize = 512;
/// The first zoom with heights. From there to `MAX_ZOOM` there are tiles all over.
pub const HEIGHTS_MIN_ZOOM: u8 = 6;
/// A pixel is 76 m here.
const MAX_ZOOM: u8 = 10;
/// The zooms after those, with tiles only where the ground is known more finely (see
/// [`Finer`]). A pixel is 19 m at the last.
const FINER_ZOOMS: u8 = 2;
/// How far past its edge a finer tile is worked out, in pixels, so that the estimate
/// between the points is the same on both sides of the edge.
const MARGIN_PX: usize = 32;
/// The pixels on each side of an edge that are changed for the slopes to meet there.
const EDGE_PX: usize = 2;
/// Where the land is looked up for the hills of a finer tile: every so many pixels. None
/// are in the sea further from the coast than this.
const SEA_STEP_PX: usize = 8;
/// How much of the difference between a height and the ground round it is added to it at the
/// finer zooms, for the small shapes of a slope to show in the shade of the large ones.
const RELIEF: f32 = 0.5;
/// How far round a place the ground is that its height is held against, in meters: the
/// standard deviation of the weights.
const RELIEF_M: f64 = 80.0;

/// The points of the ground nearer to each other than those of the grid: gives those in the
/// box between two corners, `[x, z, height]`, always in the same order.
pub type Finer<'a> = &'a (dyn Fn([f64; 2], [f64; 2], &mut dyn FnMut([f64; 3])) + Sync);

/// The heights at one zoom, over whole tiles.
struct Level {
    zoom: u8,
    /// The first tile, and how many there are each way.
    first: [u32; 2],
    tiles: [usize; 2],
    /// Row by row, `tiles[0] * TILE_PX` wide.
    heights: Vec<f32>,
}

/// The heights at the finest zoom that covers the whole map, without hills.
struct Ground {
    level: Level,
    /// How far each cell is from one with a point, in meters.
    far: Vec<f32>,
    is_land: Vec<bool>,
    /// The corner of the first cell.
    corner: [f64; 2],
    /// The side of a cell in meters.
    cell: f64,
}

/// What the tiles of the finer zooms are made from.
#[derive(Clone, Copy)]
struct Sources<'a> {
    finer: Finer<'a>,
    hills: &'a Hills,
    land: &'a Land,
    projection: &'a MercatorProjection,
}

/// The archive of height tiles for the points `[x, z, height]` on `land`, or `None` if no
/// point is on it. Points in the sea are left out, so its bed is not shaded, and points
/// that are not finite or lie off the map. Between the points the ground gets `hills`. A
/// map too large for the finest zoom starts at a coarser one. The tiles of two more zooms
/// are made from the points of `finer`, where it has any, with the small shapes of the
/// ground brought out: heights to shade, not to read.
pub fn height_tiles(
    points: &[[f64; 3]],
    finer: Finer<'_>,
    hills: &Hills,
    land: &Land,
    projection: &MercatorProjection,
) -> Result<Option<Vec<u8>>, PackageError> {
    let points: Vec<&[f64; 3]> = (points.par_iter())
        .filter(|p| p[2].is_finite() && projection.contains(p[0], p[1]) && land.holds(p[0], p[1]))
        .collect();
    if points.is_empty() {
        return Ok(None);
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - REACH_M);
            hi[k] = hi[k].max(p[k] + REACH_M);
        }
    }
    let Some(ground) = finest(&points, land, lo, hi, projection)? else {
        return Ok(None);
    };
    let mut tiles = ground.refined(Sources {
        finer,
        hills,
        land,
        projection,
    });
    let mut level = ground.with_hills(hills);
    loop {
        tiles.extend(level.encode());
        if level.zoom == HEIGHTS_MIN_ZOOM {
            break;
        }
        level = level.halved();
    }
    if tiles.is_empty() {
        return Ok(None);
    }
    height_archive(tiles, projection).map(Some)
}

/// The heights at the finest zoom at which the box from `lo` to `hi` is not too large.
fn finest(
    points: &[&[f64; 3]],
    land: &Land,
    lo: [f64; 2],
    hi: [f64; 2],
    projection: &MercatorProjection,
) -> Result<Option<Ground>, PackageError> {
    let place = |p: [f64; 2], zoom: u8| {
        projection
            .tile_position(p[0], p[1], zoom)
            .map_err(|e| PackageError::Format(e.to_string()))
    };
    for zoom in (HEIGHTS_MIN_ZOOM..=MAX_ZOOM).rev() {
        let last = f64::from((1_u32 << zoom) - 1);
        let tile = |(x, y): (f64, f64)| [x, y].map(|v| v.floor().clamp(0.0, last) as u32);
        let (first, end) = (tile(place(lo, zoom)?), tile(place(hi, zoom)?));
        let tiles = [0, 1].map(|k| (end[k] - first[k]) as usize + 1);
        let [nx, nz] = tiles.map(|n| n * TILE_PX);
        if nx * nz > MAX_CELLS {
            continue;
        }
        let mut sum = vec![0.0_f32; nx * nz];
        let mut count = vec![0_u32; nx * nz];
        for p in points {
            let (x, y) = place([p[0], p[1]], zoom)?;
            let i = ((x - f64::from(first[0])) * TILE_PX as f64).max(0.0) as usize;
            let j = ((y - f64::from(first[1])) * TILE_PX as f64).max(0.0) as usize;
            if i < nx && j < nz {
                sum[j * nx + i] += p[2] as f32;
                count[j * nx + i] += 1;
            }
        }
        let cell = crate::WORLD_SPAN_M / f64::from(1_u32 << zoom) / TILE_PX as f64;
        // The corner of the first cell, from where a cell is a step of `cell`.
        let half = f64::from(1_u32 << zoom) / 2.0;
        let (cx, cz) = projection.center();
        let corner = [(first[0], cx), (first[1], cz)]
            .map(|(t, c)| c + (f64::from(t) - half) * TILE_PX as f64 * cell);
        let (mut heights, far) = cell_heights(&sum, &count, nx, cell);
        drop((sum, count));
        let is_land: Vec<bool> = (0..nx * nz)
            .into_par_iter()
            .map(|k| {
                land.holds(
                    corner[0] + ((k % nx) as f64 + 0.5) * cell,
                    corner[1] + ((k / nx) as f64 + 0.5) * cell,
                )
            })
            .collect();
        level_the_sea(&mut heights, &is_land, nx, cell);
        return Ok(Some(Ground {
            far,
            is_land,
            corner,
            cell,
            level: Level {
                zoom,
                first,
                tiles,
                heights,
            },
        }));
    }
    Ok(None)
}

/// The tile whose pixels `at` gives, also those up to [`EDGE_PX`] past its edges, or `None`
/// if it is level ground at 0 all over.
fn encoded_tile(at: impl Fn([isize; 2]) -> f32) -> Option<Vec<u8>> {
    let stored = |height: f32| {
        let v = ((f64::from(height) + 10_000.0) * 10.0).round();
        v.clamp(0.0, f64::from(0xff_ffff)) as u32
    };
    let size = TILE_PX + 2 * EDGE_PX;
    let mut heights: Vec<f32> = (0..size * size)
        .map(|k| at([k % size, k / size].map(|v| v as isize - EDGE_PX as isize)))
        .collect();
    let inner = |k: usize| (k + EDGE_PX) * size + EDGE_PX;
    let mut rows = (0..TILE_PX).map(|row| &heights[inner(row)..][..TILE_PX]);
    if rows.all(|row| row.iter().all(|height| stored(*height) == 100_000)) {
        return None;
    }
    meet_the_next_tiles(&mut heights, size);
    let mut rgb = Vec::with_capacity(TILE_PX * TILE_PX * 3);
    for row in 0..TILE_PX {
        for height in &heights[inner(row)..][..TILE_PX] {
            rgb.extend_from_slice(&stored(*height).to_be_bytes()[1..]);
        }
    }
    encode_rgb(TILE_PX as u32, TILE_PX as u32, &rgb)
}

/// Makes the slope the same on both sides of each edge of a tile, `heights` being the tile
/// with [`EDGE_PX`] around it. A renderer works out the slopes of each tile, and blends
/// them between its pixels, without the tiles beside it, so a slope that changes at an edge
/// is a line on the map when the tile is enlarged. The two pixels at an edge get one height,
/// and those behind them lie as far above it as below it. The next tile works out the same.
fn meet_the_next_tiles(heights: &mut [f32], size: usize) {
    for (step, along) in [(1, size), (size, 1)] {
        for line in 0..size {
            for first in [0, size - 2 * EDGE_PX] {
                let [a, b, c, d] = [0, 1, 2, 3].map(|k| line * along + (first + k) * step);
                let middle = (heights[b] + heights[c]) / 2.0;
                let rise = (heights[d] - heights[a]) / 2.0;
                heights[a] = middle - rise;
                heights[b] = middle;
                heights[c] = middle;
                heights[d] = middle + rise;
            }
        }
    }
}

/// Gives the cells of the sea the heights of the coast nearest them, fading to 0 away from
/// it. The estimate of the ground would go on into the sea with the slope of the hills
/// behind the coast, and be shaded there.
fn level_the_sea(heights: &mut [f32], is_land: &[bool], nx: usize, cell: f64) {
    let nz = heights.len() / nx;
    let mut count = vec![0_u32; heights.len()];
    count.par_chunks_mut(nx).enumerate().for_each(|(j, row)| {
        for (i, sample) in row.iter_mut().enumerate() {
            if is_land[j * nx + i] {
                let beside_the_sea = (j.saturating_sub(1)..=(j + 1).min(nz - 1)).any(|z| {
                    (i.saturating_sub(1)..=(i + 1).min(nx - 1)).any(|x| !is_land[z * nx + x])
                });
                *sample = u32::from(beside_the_sea);
            }
        }
    });
    // A coastal cell has just one sample. The heights already hold its sum,
    // and cell_heights ignores every other cell.
    let (coast, _) = cell_heights(heights, &count, nx, cell);
    for (k, height) in heights.iter_mut().enumerate() {
        if !is_land[k] {
            *height = coast[k];
        }
    }
}

impl Ground {
    /// The heights with the hills on the land.
    fn with_hills(self, hills: &Hills) -> Level {
        let mut level = self.level;
        let width = level.tiles[0] * TILE_PX;
        hills.raise(&mut level.heights, &self.far, width, self.corner, self.cell);
        level_the_sea(&mut level.heights, &self.is_land, width, self.cell);
        level
    }

    /// The tiles of the [`FINER_ZOOMS`] after this one that have a point of `finer` on `land`
    /// in them. A renderer enlarges the tiles of the zoom above for the others. Each tile is
    /// worked out for itself, so the size of the map does not matter.
    fn refined(&self, from: Sources<'_>) -> Vec<(TileId, Vec<u8>)> {
        let level = &self.level;
        let coarse = level.tiles.map(|n| n * TILE_PX);
        let across = level.tiles[0] * 2;
        (0..across * level.tiles[1] * 2)
            .into_par_iter()
            .flat_map_iter(|k| {
                let tile = [k % across, k / across];
                let id = TileId {
                    zoom: level.zoom + 1,
                    x: level.first[0] * 2 + tile[0] as u32,
                    y: level.first[1] * 2 + tile[1] as u32,
                };
                // The same place on the grid of this zoom, twice as fine.
                let above = |at: [usize; 2]| {
                    let at = [0, 1].map(|a| {
                        let place = (tile[a] * TILE_PX + at[a]).saturating_sub(MARGIN_PX);
                        place.min(coarse[a] * 2 - 1)
                    });
                    [&level.heights, &self.far].map(|grid| between(grid, coarse, at))
                };
                let mut tiles = Vec::new();
                if let Some(patch) = Patch::new(id, from, above) {
                    patch.encode(FINER_ZOOMS - 1, from, &mut tiles);
                }
                tiles
            })
            .collect()
    }
}

impl Level {
    /// The tiles as PNG, without those that are level ground at 0 all over.
    fn encode(&self) -> Vec<(TileId, Vec<u8>)> {
        let size = self.tiles.map(|n| n * TILE_PX);
        (0..self.tiles[0] * self.tiles[1])
            .into_par_iter()
            .filter_map(|k| {
                let (tx, ty) = (k % self.tiles[0], k / self.tiles[0]);
                let at = |place: [isize; 2]| {
                    let [i, j] = [(tx, 0), (ty, 1)].map(|(t, a)| {
                        (t * TILE_PX)
                            .saturating_add_signed(place[a])
                            .min(size[a] - 1)
                    });
                    self.heights[j * size[0] + i]
                };
                let id = TileId {
                    zoom: self.zoom,
                    x: self.first[0] + tx as u32,
                    y: self.first[1] + ty as u32,
                };
                encoded_tile(at).map(|tile| (id, tile))
            })
            .collect()
    }

    /// The zoom above: each pixel is the mean of the four under it. Past the tiles there
    /// are the ground is level.
    fn halved(&self) -> Self {
        let first = self.first.map(|v| v / 2);
        let tiles = [0, 1]
            .map(|k| ((self.first[k] as usize + self.tiles[k] - 1) / 2) - first[k] as usize + 1);
        let (width, fine) = (tiles[0] * TILE_PX, self.tiles.map(|n| n * TILE_PX));
        // How far the fine grid starts into the coarse one, in fine pixels.
        let skip = [0, 1].map(|k| (self.first[k] - first[k] * 2) as usize * TILE_PX);
        let at = |i: usize, j: usize| -> f32 {
            match (i.checked_sub(skip[0]), j.checked_sub(skip[1])) {
                (Some(i), Some(j)) if i < fine[0] && j < fine[1] => self.heights[j * fine[0] + i],
                _ => 0.0,
            }
        };
        let mut heights = vec![0.0_f32; width * tiles[1] * TILE_PX];
        heights
            .par_chunks_mut(width)
            .enumerate()
            .for_each(|(j, row)| {
                for (i, out) in row.iter_mut().enumerate() {
                    let (i, j) = (i * 2, j * 2);
                    *out = (at(i, j) + at(i + 1, j) + at(i, j + 1) + at(i + 1, j + 1)) / 4.0;
                }
            });
        Self {
            zoom: self.zoom - 1,
            first,
            tiles,
            heights,
        }
    }
}

/// The heights of one tile of a finer zoom, with [`MARGIN_PX`] round it.
struct Patch {
    id: TileId,
    corner: [f64; 2],
    cell: f64,
    /// Without hills.
    heights: Vec<f32>,
    /// How far each cell is from the known ground, in meters.
    far: Vec<f32>,
}

impl Patch {
    /// The side in pixels.
    const SIZE: usize = TILE_PX + 2 * MARGIN_PX;

    /// The heights of `finer` where there are any on `land`, and between them those of the
    /// zoom `above`, given for a pixel of the patch with how far that is from the known
    /// ground. `None` without any.
    fn new(id: TileId, from: Sources<'_>, above: impl Fn([usize; 2]) -> [f32; 2]) -> Option<Self> {
        let size = Self::SIZE;
        let cell = crate::WORLD_SPAN_M / f64::from(1_u32 << id.zoom) / TILE_PX as f64;
        let (cx, cz) = from.projection.center();
        let half = f64::from(1_u32 << id.zoom) / 2.0;
        // The corner of the first cell, the margin included.
        let corner = [(id.x, cx), (id.y, cz)]
            .map(|(t, c)| c + ((f64::from(t) - half) * TILE_PX as f64 - MARGIN_PX as f64) * cell);
        let end = corner.map(|v| v + size as f64 * cell);
        let mut sum = vec![0.0_f32; size * size];
        let mut count = vec![0_u32; size * size];
        (from.finer)(corner, end, &mut |p| {
            let [i, j] = [0, 1].map(|a| ((p[a] - corner[a]) / cell).floor());
            let inside = |v: f64| (0.0..size as f64).contains(&v);
            if inside(i) && inside(j) && p[2].is_finite() {
                sum[j as usize * size + i as usize] += p[2] as f32;
                count[j as usize * size + i as usize] += 1;
            }
        });
        for (k, count) in (count.iter_mut().enumerate()).filter(|(_, count)| **count > 0) {
            let [x, z] =
                [(k % size, 0), (k / size, 1)].map(|(v, a)| corner[a] + (v as f64 + 0.5) * cell);
            if !from.land.holds(x, z) {
                *count = 0;
            }
        }
        if count.iter().all(|count| *count == 0) {
            return None;
        }
        let (mut heights, mut far): (Vec<f32>, Vec<f32>) = (0..size * size)
            .map(|k| match count[k] {
                0 => above([k % size, k / size]).into(),
                count => (sum[k] / count as f32, 0.0),
            })
            .unzip();
        even_out(&mut heights, size, |k| count[k] == 0);
        // The sea is drawn over its hills, which would only take room.
        let steps = size / SEA_STEP_PX;
        let is_land: Vec<bool> = (0..steps * steps)
            .map(|k| {
                let middle = [k % steps, k / steps].map(|v| (v as f64 + 0.5) * SEA_STEP_PX as f64);
                from.land
                    .holds(corner[0] + middle[0] * cell, corner[1] + middle[1] * cell)
            })
            .collect();
        // Every pixel in a block looks at the same nine samples.
        let near = |at: usize| at.saturating_sub(1)..(at + 2).min(steps);
        for (j, rows) in far.chunks_mut(size * SEA_STEP_PX).enumerate() {
            for i in 0..steps {
                if !near(j).any(|z| near(i).any(|x| is_land[z * steps + x])) {
                    for row in rows.chunks_mut(size) {
                        row[i * SEA_STEP_PX..][..SEA_STEP_PX].fill(0.0);
                    }
                }
            }
        }
        Some(Self {
            id,
            corner,
            cell,
            heights,
            far,
        })
    }

    /// Adds this tile to `tiles`, and those under it of `more` zooms.
    fn encode(&self, more: u8, from: Sources<'_>, tiles: &mut Vec<(TileId, Vec<u8>)>) {
        let mut heights = with_relief(&self.heights, Self::SIZE, self.cell);
        // After that, so that the hills are the same as in the zooms without it.
        from.hills
            .raise(&mut heights, &self.far, Self::SIZE, self.corner, self.cell);
        let at = |place: [isize; 2]| {
            let [i, j] = place.map(|v| MARGIN_PX.saturating_add_signed(v));
            heights[j * Self::SIZE + i]
        };
        tiles.extend(encoded_tile(at).map(|tile| (self.id, tile)));
        if more == 0 {
            return;
        }
        for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let id = TileId {
                zoom: self.id.zoom + 1,
                x: self.id.x * 2 + x,
                y: self.id.y * 2 + y,
            };
            // The margin round this patch is twice as many pixels of the next zoom.
            let above = |at: [usize; 2]| {
                let at =
                    [(x, at[0]), (y, at[1])].map(|(t, at)| t as usize * TILE_PX + MARGIN_PX + at);
                [&self.heights, &self.far].map(|grid| between(grid, [Self::SIZE; 2], at))
            };
            if let Some(patch) = Self::new(id, from, above) {
                patch.encode(more - 1, from, tiles);
            }
        }
    }
}

/// The heights of a grid `width` wide with the small shapes brought out: [`RELIEF`] of what
/// each is above or below the mean of the ground round it is added to it.
fn with_relief(heights: &[f32], width: usize, cell: f64) -> Vec<f32> {
    let deviation = RELIEF_M / cell;
    let reach = (deviation * 3.0).ceil() as usize;
    let weights: Vec<f32> = (0..=reach)
        .map(|k| (-0.5 * (k as f64 / deviation).powi(2)).exp() as f32)
        .collect();
    let all = weights[0] + 2.0 * weights[1..].iter().sum::<f32>();
    let rows = heights.len() / width;
    // Along the rows, then the columns of that.
    let mut along = vec![0.0_f32; heights.len()];
    // Extend the two edge samples once per row. Accumulate one offset at a time
    // across contiguous slices, keeping each pixel's additions in the same order.
    let mut padded = vec![0.0_f32; width + 2 * reach];
    for (out, row) in along.chunks_mut(width).zip(heights.chunks(width)) {
        padded[..reach].fill(row[0]);
        padded[reach..reach + width].copy_from_slice(row);
        padded[reach + width..].fill(row[width - 1]);
        for (k, weight) in weights.iter().enumerate().skip(1) {
            let left = &padded[reach - k..];
            let right = &padded[reach + k..];
            for ((out, a), b) in out.iter_mut().zip(left).zip(right) {
                *out += weight * (a + b);
            }
        }
        for (out, v) in out.iter_mut().zip(row) {
            *out = (weights[0] * v + *out) / all;
        }
    }
    let mut mean = vec![0.0_f32; heights.len()];
    for (j, out) in mean.chunks_mut(width).enumerate() {
        let mut add = |row: usize, weight: f32| {
            for (out, v) in out.iter_mut().zip(&along[row * width..]) {
                *out += v * weight / all;
            }
        };
        add(j, weights[0]);
        for (k, weight) in weights.iter().enumerate().skip(1) {
            add(j.saturating_sub(k), *weight);
            add((j + k).min(rows - 1), *weight);
        }
    }
    for (height, value) in heights.iter().zip(&mut mean) {
        *value = height + RELIEF * (height - *value);
    }
    mean
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use super::*;
    use crate::pmtiles::HeightArchive;
    use crate::webp::tests::decode_rgb;

    /// The width and the pixels of a tile, if there is one.
    type Pixels = Option<(usize, Vec<u8>)>;

    /// The archive, with the tiles read so far: there are many heights in each.
    struct Tiles {
        archive: HeightArchive,
        read: RefCell<HashMap<TileId, Pixels>>,
    }

    impl Tiles {
        fn open(bytes: Vec<u8>) -> Self {
            Self {
                archive: HeightArchive::open(bytes).unwrap(),
                read: RefCell::default(),
            }
        }
    }

    /// The height at a place, from the tile of `zoom` that has it.
    fn height(tiles: &Tiles, projection: &MercatorProjection, at: [f64; 2], zoom: u8) -> f64 {
        let (x, y) = projection.tile_position(at[0], at[1], zoom).unwrap();
        let id = TileId {
            zoom,
            x: x as u32,
            y: y as u32,
        };
        let mut read = tiles.read.borrow_mut();
        let tile = read.entry(id).or_insert_with(|| {
            let tile = tiles.archive.tile(id).unwrap();
            tile.map(|tile| decode_rgb(&tile))
        });
        let Some((width, rgb)) = tile else {
            return 0.0;
        };
        let px = |v: f64| (v.fract() * *width as f64) as usize;
        let k = (px(y) * *width + px(x)) * 3;
        let v = u32::from_be_bytes([0, rgb[k], rgb[k + 1], rgb[k + 2]]);
        -10_000.0 + 0.1 * f64::from(v)
    }

    /// A slope of 1 in 100 toward the east over 40 km, all of it land.
    fn slope() -> (Vec<[f64; 3]>, Land, MercatorProjection) {
        let points: Vec<[f64; 3]> = (0..400 * 400)
            .map(|k| {
                [
                    f64::from(k % 400) * 100.0 + 50.0,
                    f64::from(k / 400) * 100.0 + 50.0,
                ]
            })
            .map(|[x, z]| [x, z, x / 100.0])
            .collect();
        let land = Land::from_sectors(&points, 250.0).unwrap();
        let projection = MercatorProjection::new(-40_000.0, -40_000.0, 120_000.0).unwrap();
        (points, land, projection)
    }

    /// No ground known more finely.
    fn none(_: [f64; 2], _: [f64; 2], _: &mut dyn FnMut([f64; 3])) {}

    #[test]
    fn finer_ground_has_tiles_of_its_own_that_join() {
        let (points, land, projection) = slope();
        // A strip of ground 25 m apart along z = 20 km, 30 m above the slope, and points
        // in the sea and of no height.
        let strip: Vec<[f64; 3]> = (0..1000 * 12)
            .map(|k| {
                [
                    f64::from(k % 1000) * 25.0 + 5000.0,
                    20_000.0 + f64::from(k / 1000) * 25.0,
                ]
            })
            .map(|[x, z]| [x, z, x / 100.0 + 30.0])
            .chain([[-20_000.0, 20_000.0, 500.0], [6000.0, 20_000.0, f64::NAN]])
            .collect();
        let finer = |lo: [f64; 2], hi: [f64; 2], each: &mut dyn FnMut([f64; 3])| {
            let within = |p: &&[f64; 3]| (0..2).all(|k| (lo[k]..hi[k]).contains(&p[k]));
            strip.iter().filter(within).for_each(|p| each(*p));
        };
        let bytes = height_tiles(&points, &finer, &Hills::default(), &land, &projection);
        let archive = Tiles::open(bytes.unwrap().unwrap());
        assert_eq!(
            archive.archive.zooms(),
            (HEIGHTS_MIN_ZOOM, MAX_ZOOM + FINER_ZOOMS)
        );
        for zoom in MAX_ZOOM + 1..=MAX_ZOOM + FINER_ZOOMS {
            check_strip(&|x, z| height(&archive, &projection, [x, z], zoom));
        }
    }

    /// The heights of that map at one of the finer zooms.
    fn check_strip(at: &dyn Fn(f64, f64) -> f64) {
        // On the strip its own height, all along it and so over the edges of the tiles.
        for k in 0..240 {
            let x = 5500.0 + f64::from(k) * 100.0;
            assert!(
                (at(x, 20_150.0) - x / 100.0 - 30.0).abs() < 1.0,
                "{x}: {}",
                at(x, 20_150.0)
            );
        }
        // Away from it that of the slope.
        assert!(
            (at(20_000.0, 24_000.0) - 200.0).abs() < 1.5,
            "{}",
            at(20_000.0, 24_000.0)
        );
        // None where there is no such point, and in the sea.
        assert_eq!(at(20_000.0, 60_000.0), 0.0);
        assert_eq!(at(-20_000.0, 20_000.0), 0.0);
    }

    #[test]
    fn the_hills_beside_the_known_ground_are_the_same_at_every_zoom() {
        let (_, land, projection) = slope();
        // Only a strip along z = 20 km is known. Its waves are 100 m high.
        let strip: Vec<[f64; 3]> = (0..1000 * 12)
            .map(|k| [f64::from(k % 1000) * 25.0 + 5000.0, f64::from(k / 1000)])
            .map(|[x, row]| [x, 20_000.0 + row * 25.0, 50.0 * (x / 300.0).sin()])
            .collect();
        let finer = |lo: [f64; 2], hi: [f64; 2], each: &mut dyn FnMut([f64; 3])| {
            let within = |p: &&[f64; 3]| (0..2).all(|k| (lo[k]..hi[k]).contains(&p[k]));
            strip.iter().filter(within).for_each(|p| each(*p));
        };
        let archive = |hills: &Hills| {
            let bytes = height_tiles(&strip, &finer, hills, &land, &projection);
            Tiles::open(bytes.unwrap().unwrap())
        };
        let (with, without) = (archive(&Hills::new(&strip)), archive(&Hills::default()));
        let at = |archive, x, z, zoom| height(archive, &projection, [x, z], zoom);
        let (mut highest, mut apart) = (0.0_f64, 0.0_f64);
        // Over more than one tile of each zoom, 2 km from the strip.
        for x in (8000..28_000).step_by(100).map(f64::from) {
            let coarse = at(&with, x, 22_000.0, MAX_ZOOM);
            highest = highest.max(coarse - at(&without, x, 22_000.0, MAX_ZOOM));
            for zoom in MAX_ZOOM + 1..=MAX_ZOOM + FINER_ZOOMS {
                apart = apart.max((at(&with, x, 22_000.0, zoom) - coarse).abs());
                // The known ground has none.
                let known = [&with, &without].map(|a| at(a, x, 20_150.0, zoom));
                assert!(
                    (known[0] - known[1]).abs() < 0.15,
                    "zoom {zoom}, {x}: {known:?}"
                );
            }
        }
        assert!(highest > 30.0, "{highest}");
        // What a pixel of 76 m of a steep side makes.
        assert!(apart < 25.0, "{apart}");
    }

    #[test]
    fn every_zoom_has_the_height_of_the_ground() {
        let (points, land, projection) = slope();
        let bytes = height_tiles(&points, &none, &Hills::default(), &land, &projection)
            .unwrap()
            .unwrap();
        let archive = Tiles::open(bytes);
        assert_eq!(archive.archive.zooms(), (HEIGHTS_MIN_ZOOM, MAX_ZOOM));
        for zoom in HEIGHTS_MIN_ZOOM..=MAX_ZOOM {
            for x in [12_000.0, 20_500.0, 31_000.0] {
                let got = height(&archive, &projection, [x, 20_000.0], zoom);
                // Within a pixel of the slope: 1.2 km at zoom 6.
                assert!((got - x / 100.0).abs() < 13.0, "zoom {zoom}, {x}: {got}");
            }
        }
        let got = height(&archive, &projection, [20_500.0, 20_000.0], MAX_ZOOM);
        assert!((got - 205.0).abs() < 1.0, "{got}");
    }

    #[test]
    fn the_slopes_of_tiles_meet_at_their_edges() {
        // Two tiles side by side on ground of uneven height, the second also from below.
        let ground = |x: isize, y: isize| ((x * x * 7 + y * 13 + x * y) % 997) as f32 / 3.0;
        let tile = |tx: isize, ty: isize| {
            let first = [tx, ty].map(|t| t * TILE_PX as isize);
            let tile = encoded_tile(|[i, j]| ground(first[0] + i, first[1] + j)).unwrap();
            let (width, rgb) = decode_rgb(&tile);
            assert_eq!(width, TILE_PX);
            move |i: usize, j: usize| {
                let k = (j * TILE_PX + i) * 3;
                f64::from(u32::from_be_bytes([0, rgb[k], rgb[k + 1], rgb[k + 2]]))
            }
        };
        let (here, east, south) = (tile(3, 5), tile(4, 5), tile(3, 6));
        let last = TILE_PX - 1;
        // In steps of 0.1 m, so a step is rounding.
        for k in 0..TILE_PX {
            let sides = [
                [here(last - 1, k), here(last, k), east(0, k), east(1, k)],
                [here(k, last - 1), here(k, last), south(k, 0), south(k, 1)],
            ];
            for [a, b, c, d] in sides {
                assert!((b - c).abs() <= 1.0, "{k}: {b} {c}");
                assert!(((b - a) - (d - c)).abs() <= 2.0, "{k}: {a} {b} {c} {d}");
            }
        }
        // The rest is the ground as it is.
        let height = here(200, 300) / 10.0 - 10_000.0;
        let (x, y) = (3 * TILE_PX as isize + 200, 5 * TILE_PX as isize + 300);
        assert!((height - f64::from(ground(x, y))).abs() < 0.06);
    }

    #[test]
    fn small_shapes_are_brought_out_and_even_ground_is_kept() {
        let (size, cell) = (120, 19.0);
        let slope = |k: usize| (k % size) as f32 * 2.0 + (k / size) as f32;
        let inside = |k: &usize| [k % size, k / size].iter().all(|v| (20..100).contains(v));
        let plane: Vec<f32> = (0..size * size).map(slope).collect();
        let even = with_relief(&plane, size, cell);
        for k in (0..size * size).filter(inside) {
            assert!((even[k] - plane[k]).abs() < 0.01, "{k}: {}", even[k]);
        }
        // A bank 5 m high and 57 m wide gets half as high again, less what is its own mean.
        let bank = |k: usize| f32::from(u8::from((59..62).contains(&(k % size)))) * 5.0;
        let banked: Vec<f32> = (0..size * size).map(|k| slope(k) + bank(k)).collect();
        let top = size * 60 + 60;
        let raised = with_relief(&banked, size, cell)[top] - plane[top];
        assert!((6.5..7.5).contains(&raised), "{raised}");
    }

    #[test]
    fn the_sea_before_a_steep_coast_is_level() {
        // Sea west of x = 10 km, the coast at 20 m, and behind it a slope of 1 in 10.
        let (nx, cell) = (400, 50.0);
        let is_land: Vec<bool> = (0..nx * nx).map(|k| k % nx >= 200).collect();
        let hill = |k: usize| 20.0 + (k % nx).saturating_sub(200) as f32 * 5.0;
        let mut heights: Vec<f32> = (0..nx * nx).map(hill).collect();
        let before = heights.clone();
        level_the_sea(&mut heights, &is_land, nx, cell);
        for (k, height) in heights.iter().enumerate() {
            if is_land[k] {
                assert_eq!(*height, before[k]);
            } else {
                assert!((0.0..=20.01).contains(height), "{height}");
                let slope = (heights[k + 1] - height).abs() / cell as f32;
                assert!(slope < 0.01, "{slope} at {}", k % nx);
            }
        }
    }

    #[test]
    fn the_bed_of_the_sea_and_points_that_make_no_sense_are_left_out() {
        let (mut points, land, projection) = slope();
        let clean = height_tiles(&points, &none, &Hills::default(), &land, &projection).unwrap();
        points.push([-9_000.0, 20_000.0, -300.0]); // off the land
        points.push([20_000.0, 20_000.0, f64::NAN]);
        points.push([f64::INFINITY, 0.0, 5.0]);
        points.push([1e12, 1e12, 5.0]);
        assert!(
            height_tiles(&points, &none, &Hills::default(), &land, &projection).unwrap() == clean
        );
        let empty = height_tiles(
            &[[-9_000.0, 0.0, 1.0]],
            &none,
            &Hills::default(),
            &land,
            &projection,
        );
        assert!(empty.unwrap().is_none());
    }
}
