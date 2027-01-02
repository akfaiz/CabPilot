//! The picture the game draws under its map.
//!
//! The game's map screen has a world picture behind the roads: land in a colour,
//! the sea in another, drawn for that map by whoever made it (the base game, a
//! map mod, a background mod). It is the one coast a map follows whatever its
//! shape, so a coast read from it is faithful to the game, to the islands that
//! the game makes broader than they are and to the maps that are not Earth at all.
//!
//! The picture is one texture or four tiles (`map0` to `map3`), stored as game
//! textures or DDS files. Its placement comes from the game definitions and
//! can be refined against the roads.

mod bitmap;
mod drawn_borders;
mod drawn_lines;
mod landmasses;
mod pieces;
mod specks;

use std::ops::Range;

use rayon::prelude::*;

use bitmap::Bitmap;

pub use drawn_borders::DrawnBorders;
pub use landmasses::{Landmass, road_networks};

/// How far from the exact place the picture is searched for the place where the
/// roads sit best on its land, in meters, and the step of the search.
const SEARCH_M: f64 = 4000.0;
const SEARCH_STEP_M: f64 = 250.0;
/// A share of the road points smaller than this is not worth a farther move: a few
/// roads along a coast say little of where a continent lies.
const SHARE_WORTH_A_MOVE: f64 = 1e-3;
/// Maximum difference in any RGB channel for pixels of the same sea color.
const SEA_COLOR_TOLERANCE: u8 = 6;
/// Meters of the world to a degree on the sphere the game uses.
const METERS_PER_DEGREE: f64 = 6_370_997.0 * std::f64::consts::PI / 180.0;

/// Where the picture lies on the map, as the game's definitions give it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The game position of the center of the picture, in meters.
    pub center: [f64; 2],
    /// The width and height of the picture in game meters.
    pub size_m: [f64; 2],
}

impl Placement {
    /// A picture sized in kilometers of the real world, on a map where a game meter stands for
    /// `scale` of its meters.
    #[must_use]
    pub fn from_world(center: [f64; 2], size_km: [f64; 2], scale: f64) -> Self {
        let size_m = size_km.map(|km| km * 1000.0 / scale);
        Self { center, size_m }
    }

    /// The same where the scale of the map is not known, from the climate's `map_factor`, which
    /// gives the south factor first. It is only near: in Europe the picture comes out 1.2 percent
    /// too narrow and 0.4 percent too low.
    #[must_use]
    pub fn from_map_factor(center: [f64; 2], size_km: [f64; 2], map_factor: [f64; 2]) -> Self {
        let size_m =
            [0, 1].map(|k| size_km[k] * 1000.0 / (map_factor[1 - k].abs() * METERS_PER_DEGREE));
        Self { center, size_m }
    }
}

/// The world picture of a map.
#[derive(Debug)]
pub struct Backdrop {
    source: Source,
    width: usize,
    height: usize,
    placement: Placement,
    sea: Option<[u8; 3]>,
}

#[derive(Debug)]
enum Source {
    /// Four bytes a pixel, red first.
    Rgba(Vec<u8>),
    /// A block-compressed DDS: where the blocks start, the bytes of a block and
    /// where its color part lies in it.
    Blocks {
        file: Vec<u8>,
        data: usize,
        bytes: usize,
        colour: usize,
    },
    /// A DDS of BC7 blocks, and where they start. Each is decoded when it is asked for: the
    /// pixels of a picture of the world would take gigabytes.
    Bc7 { file: Vec<u8>, data: usize },
    /// Four quadrants, first column first.
    Tiles(Box<[Backdrop; 4]>),
}

/// The part of the picture under some area of the map, as land and sea.
#[derive(Debug)]
pub struct Window {
    /// The pixel of the picture at the corner of the window.
    first: [i64; 2],
    size: [usize; 2],
    land: Bitmap,
    /// Game meters of a pixel.
    per_pixel: [f64; 2],
    /// The game position that is the center of the picture.
    center: [f64; 2],
    pixels: [f64; 2],
    /// Where the picture is put, in game meters, over where its definitions say.
    shift: [f64; 2],
}

/// How a window sits on the roads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agreement {
    /// How far the picture was moved to sit best on the roads, in meters.
    pub shift_m: [f64; 2],
    /// The share of the road points that lie on land after that, between 0 and 1.
    pub on_land: f64,
}

impl Backdrop {
    /// The picture in `file` (a DDS of BC1, BC3 or BC7 blocks), laid on the map as
    /// `placement` says.
    ///
    /// # Errors
    /// If the file is not such a texture, or is cut short, or the placement is not
    /// a finite one.
    pub fn from_dds(file: Vec<u8>, placement: Placement) -> Result<Self, String> {
        let le = |at: usize| -> Option<u32> {
            file.get(at..at + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        if file.get(..4) != Some(b"DDS ") {
            return Err("the picture is not a DDS file".to_owned());
        }
        let (height, width) = (le(12).unwrap_or(0) as usize, le(16).unwrap_or(0) as usize);
        // The block bytes, and where the colors are in a block.
        let (data, bytes, colour, bc7): (usize, usize, usize, bool) = match file.get(84..88) {
            Some(b"DXT1") => (128, 8, 0, false),
            Some(b"DXT5") => (128, 16, 8, false),
            Some(b"DX10") => match le(128) {
                Some(71 | 72) => (148, 8, 0, false),
                Some(77 | 78) => (148, 16, 8, false),
                Some(98 | 99) => (148, 16, 0, true),
                _ => return Err("the picture is not a BC1, BC3 or BC7 texture".to_owned()),
            },
            _ => return Err("the picture is not a BC1, BC3 or BC7 texture".to_owned()),
        };
        if width < 16 || height < 16 || width % 4 != 0 || height % 4 != 0 {
            return Err(format!("the picture is {width} x {height} pixels"));
        }
        let is_whole = (width / 4)
            .checked_mul(height / 4)
            .and_then(|n| n.checked_mul(bytes)?.checked_add(data))
            .is_some_and(|end| end <= file.len());
        if !is_whole {
            return Err("the picture is cut short".to_owned());
        }
        if bc7 {
            return Self::checked(Source::Bc7 { file, data }, width, height, placement);
        }
        Self::checked(
            Source::Blocks {
                file,
                data,
                bytes,
                colour,
            },
            width,
            height,
            placement,
        )
    }

    /// The picture as `width * height` pixels of four bytes, red first.
    ///
    /// # Errors
    /// If there are not as many bytes as pixels, or the placement is not usable.
    pub fn from_rgba(
        width: usize,
        height: usize,
        rgba: Vec<u8>,
        placement: Placement,
    ) -> Result<Self, String> {
        let size = width.checked_mul(height).and_then(|n| n.checked_mul(4));
        if width < 16 || height < 16 || size != Some(rgba.len()) {
            return Err(format!("the picture is {width} x {height} pixels"));
        }
        Self::checked(Source::Rgba(rgba), width, height, placement)
    }

    /// Joins four equal-sized quadrants, numbered down the left column and
    /// then down the right column. The placement applies to the whole picture.
    ///
    /// # Errors
    /// If the quadrants differ in size or the placement is unusable.
    pub fn from_tiles(tiles: [Self; 4], placement: Placement) -> Result<Self, String> {
        let (w, h) = tiles[0].size();
        if tiles.iter().any(|tile| tile.size() != (w, h)) {
            return Err("the four tiles are not of one size".to_owned());
        }
        Self::checked(Source::Tiles(Box::new(tiles)), w * 2, h * 2, placement)
    }

    /// Painted maps can have land in the top-left corner. Look for a color
    /// shared by a majority of the border, allowing for compression differences
    /// between tiles.
    ///
    /// # Errors
    /// If the border has no consistent sea color.
    pub fn with_border_sea(mut self) -> Result<Self, String> {
        const SAMPLES: usize = 64;
        let mut border = Vec::with_capacity(SAMPLES * 4);
        for i in 0..SAMPLES {
            let x = i * (self.width - 1) / (SAMPLES - 1);
            let y = i * (self.height - 1) / (SAMPLES - 1);
            for (x, y) in [(x, 0), (x, self.height - 1), (0, y), (self.width - 1, y)] {
                border.push(self.pixel(x, y));
            }
        }
        let (color, _) = border
            .iter()
            .copied()
            .map(|color| {
                let count = border.iter().filter(|&&p| same_sea_color(p, color)).count();
                (color, count)
            })
            .max_by_key(|&(_, count)| count)
            .filter(|&(_, count)| count > border.len() / 2)
            .ok_or("the picture has no consistent sea color along its border")?;
        self.sea = Some(color);
        Ok(self)
    }

    fn checked(
        source: Source,
        width: usize,
        height: usize,
        placement: Placement,
    ) -> Result<Self, String> {
        let finite = placement
            .center
            .iter()
            .chain(&placement.size_m)
            .all(|v| v.is_finite());
        if !finite || placement.size_m.iter().any(|v| *v <= 0.0) {
            return Err("the place of the picture on the map is not usable".to_owned());
        }
        Ok(Self {
            source,
            width,
            height,
            placement,
            sea: None,
        })
    }

    /// The size of the picture in pixels.
    #[must_use]
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// Game meters to a pixel of the picture, east and south.
    fn per_pixel(&self) -> [f64; 2] {
        let p = &self.placement;
        [
            p.size_m[0] / self.width as f64,
            p.size_m[1] / self.height as f64,
        ]
    }

    /// The box of the map the picture is under, in game meters.
    #[must_use]
    pub fn bounds(&self) -> crate::Box2 {
        let half = self.placement.size_m.map(|size| size / 2.0);
        let center = self.placement.center;
        (
            [center[0] - half[0], center[1] - half[1]],
            [center[0] + half[0], center[1] + half[1]],
        )
    }

    /// The land under the box `lo..hi` of the map (game meters), `margin` more on
    /// every side, or `None` if that is not on the picture. Colors distinct from
    /// the sea color are land.
    #[must_use]
    pub fn window(&self, lo: [f64; 2], hi: [f64; 2], margin: f64) -> Option<Window> {
        let per = self.per_pixel();
        let pixels = [self.width as f64, self.height as f64];
        let at = |v: f64, axis: usize| {
            pixels[axis] / 2.0 + (v - self.placement.center[axis]) / per[axis]
        };
        let corner = |x: f64, z: f64| {
            (
                (at(x, 0).floor() as i64).max(0),
                (at(z, 1).floor() as i64).max(0),
            )
        };
        let (x0, z0) = corner(lo[0] - margin, lo[1] - margin);
        let (x1, z1) = corner(hi[0] + margin, hi[1] + margin);
        let (x1, z1) = (
            x1.saturating_add(1).min(self.width as i64),
            z1.saturating_add(1).min(self.height as i64),
        );
        if x1 - x0 <= 8 || z1 - z0 <= 8 || !lo.iter().chain(&hi).all(|v| v.is_finite()) {
            return None;
        }
        let (w, h) = ((x1 - x0) as usize, (z1 - z0) as usize);
        let sea = self.sea.unwrap_or_else(|| self.pixel(0, 0));
        let mut land = Bitmap::new(w, h);
        let columns = x0 as usize..x1 as usize;
        land.rows_mut().enumerate().for_each(|(j, row)| {
            let is_land = |color| !same_sea_color(color, sea);
            self.pixels_in_row(z0 as usize + j, columns.clone(), &is_land, row, 0);
        });
        drawn_lines::fill(&mut land, self.width.max(self.height));
        specks::fill(&mut land);
        Some(Window {
            first: [x0, z0],
            size: [w, h],
            land,
            per_pixel: per,
            center: self.placement.center,
            pixels,
            shift: [0.0, 0.0],
        })
    }

    /// Sets the bits of `row`, from bit `at` on, whose pixels in the `columns` of row `y` have
    /// a color that `is_so`. The same as asking for each [`pixel`](Self::pixel), without finding the colors
    /// of its block again.
    fn pixels_in_row(
        &self,
        y: usize,
        columns: Range<usize>,
        is_so: &impl Fn([u8; 3]) -> bool,
        row: &mut [u64],
        at: usize,
    ) {
        let mut put = |x: usize, is_so: bool| {
            let bit = at + x - columns.start;
            row[bit / 64] |= u64::from(is_so) << (bit % 64);
        };
        match &self.source {
            Source::Tiles(tiles) => {
                let (w, h) = tiles[0].size();
                for side in 0..2 {
                    let from = columns.start.max(side * w);
                    let to = columns.end.min((side + 1) * w);
                    if from < to {
                        let inside = from - side * w..to - side * w;
                        let at = at + from - columns.start;
                        tiles[side * 2 + y / h].pixels_in_row(y % h, inside, is_so, row, at);
                    }
                }
            }
            Source::Rgba(_) => {
                for x in columns.clone() {
                    put(x, is_so(self.pixel(x, y)));
                }
            }
            Source::Bc7 { .. } => {
                let mut x = columns.start;
                // Whole stretches of land and of sea have the same blocks.
                let mut last = ([0; 16], [false; 16]);
                let mut known = false;
                while x < columns.end {
                    let block = self.bc7_block(x, y);
                    if !known || *block != last.0 {
                        last = (*block, bc7_colors(block).map(is_so));
                        known = true;
                    }
                    let end = (x / 4 * 4 + 4).min(columns.end);
                    for x in x..end {
                        put(x, last.1[y % 4 * 4 + x % 4]);
                    }
                    x = end;
                }
            }
            Source::Blocks { .. } => {
                let mut x = columns.start;
                // Whole stretches of land and of sea have blocks of the same two colors.
                let mut last = ([0; 4], [false; 4]);
                let mut known = false;
                while x < columns.end {
                    let block = self.block(x, y);
                    if !known || block[..4] != last.0 {
                        last.0.copy_from_slice(&block[..4]);
                        last.1 = self.colors(block).map(is_so);
                        known = true;
                    }
                    let end = (x / 4 * 4 + 4).min(columns.end);
                    for x in x..end {
                        put(x, last.1[color_code(block, x, y)]);
                    }
                    x = end;
                }
            }
        }
    }

    /// The color of the pixel `(x, y)`.
    fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        match &self.source {
            Source::Tiles(tiles) => {
                let (w, h) = tiles[0].size();
                tiles[(x / w) * 2 + y / h].pixel(x % w, y % h)
            }
            Source::Rgba(rgba) => {
                let at = (y * self.width + x) * 4;
                [rgba[at], rgba[at + 1], rgba[at + 2]]
            }
            Source::Bc7 { .. } => bc7_colors(self.bc7_block(x, y))[y % 4 * 4 + x % 4],
            Source::Blocks { .. } => {
                let block = self.block(x, y);
                self.colors(block)[color_code(block, x, y)]
            }
        }
    }

    /// The block the pixel `(x, y)` of a BC7 picture is in.
    fn bc7_block(&self, x: usize, y: usize) -> &[u8; 16] {
        let at = (y / 4) * (self.width / 4) + x / 4;
        match &self.source {
            Source::Bc7 { file, data } => &file[*data..].as_chunks().0[at],
            _ => &[0; 16],
        }
    }

    /// The color part of the block the pixel `(x, y)` of a block-compressed picture is in.
    fn block(&self, x: usize, y: usize) -> &[u8] {
        let Source::Blocks {
            file,
            data,
            bytes,
            colour,
        } = &self.source
        else {
            return &[0; 8];
        };
        let block = data + ((y / 4) * (self.width / 4) + x / 4) * bytes + colour;
        &file[block..block + 8]
    }

    /// The four colors the pixels of a block choose from.
    fn colors(&self, block: &[u8]) -> [[u8; 3]; 4] {
        let rgb = |c: u16| {
            let (r, g, bl) = (
                u32::from(c >> 11) & 31,
                u32::from(c >> 5) & 63,
                u32::from(c) & 31,
            );
            [r * 255 / 31, g * 255 / 63, bl * 255 / 31]
        };
        let (c0, c1) = (
            u16::from_le_bytes([block[0], block[1]]),
            u16::from_le_bytes([block[2], block[3]]),
        );
        let (a, z) = (rgb(c0), rgb(c1));
        let after_alpha = matches!(self.source, Source::Blocks { colour, .. } if colour != 0);
        let mix = |wa: u32, wz: u32, d: u32| [0, 1, 2].map(|i| ((a[i] * wa + z[i] * wz) / d) as u8);
        let (third, fourth) = if after_alpha || c0 > c1 {
            (mix(2, 1, 3), mix(1, 2, 3))
        } else {
            (mix(1, 1, 2), [0, 0, 0])
        };
        [a.map(|v| v as u8), z.map(|v| v as u8), third, fourth]
    }
}

/// The colors of the pixels of a BC7 block, row by row.
fn bc7_colors(block: &[u8; 16]) -> [[u8; 3]; 16] {
    let mut pixels = [0; 64];
    bcdec_rs::bc7(block, &mut pixels, 16);
    std::array::from_fn(|k| [0, 1, 2].map(|c| pixels[k * 4 + c]))
}

/// Which of the colors of its block the pixel `(x, y)` has.
fn color_code(block: &[u8], x: usize, y: usize) -> usize {
    usize::from(block[4 + y % 4] >> (2 * (x % 4)) & 3)
}

fn same_sea_color(a: [u8; 3], b: [u8; 3]) -> bool {
    a.into_iter()
        .zip(b)
        .all(|(a, b)| a.abs_diff(b) <= SEA_COLOR_TOLERANCE)
}

impl Window {
    /// The ground the window covers, `(low, high)` corners in game meters, with
    /// the picture put where it was moved to.
    #[must_use]
    pub fn bounds(&self) -> ([f64; 2], [f64; 2]) {
        let low = [0, 1].map(|k| {
            self.center[k]
                + self.shift[k]
                + (self.first[k] as f64 - self.pixels[k] / 2.0) * self.per_pixel[k]
        });
        let high = [0, 1].map(|k| low[k] + self.size[k] as f64 * self.per_pixel[k]);
        (low, high)
    }

    /// The pixel (as a fraction) under a game position.
    fn pixel_of(&self, x: f64, z: f64) -> (f64, f64) {
        (
            self.pixels[0] / 2.0 + (x - self.shift[0] - self.center[0]) / self.per_pixel[0]
                - self.first[0] as f64,
            self.pixels[1] / 2.0 + (z - self.shift[1] - self.center[1]) / self.per_pixel[1]
                - self.first[1] as f64,
        )
    }

    fn is_land(&self, px: i64, pz: i64) -> Option<bool> {
        (px >= 0 && pz >= 0 && px < self.size[0] as i64 && pz < self.size[1] as i64)
            .then(|| self.land.get(px as usize, pz as usize))
    }

    /// Whether the game position is on land (the picture has no land off itself).
    #[must_use]
    pub fn land_at(&self, x: f64, z: f64) -> bool {
        let (px, pz) = self.pixel_of(x, z);
        self.is_land(px.floor() as i64, pz.floor() as i64)
            .unwrap_or(false)
    }

    /// How much land there is round a game position, between 0 and 1: the four
    /// pixels nearest to it, by how near they are, so that the coast read at
    /// a finer spacing than a pixel runs smooth.
    #[must_use]
    pub fn cover_at(&self, x: f64, z: f64) -> f32 {
        let (px, pz) = self.pixel_of(x, z);
        let (px, pz) = (px - 0.5, pz - 0.5);
        let (i, j) = (px.floor(), pz.floor());
        let (fx, fz) = ((px - i) as f32, (pz - j) as f32);
        let at = |di: i64, dj: i64| {
            if self.is_land(i as i64 + di, j as i64 + dj).unwrap_or(false) {
                1.0
            } else {
                0.0
            }
        };
        at(0, 0) * (1.0 - fx) * (1.0 - fz)
            + at(1, 0) * fx * (1.0 - fz)
            + at(0, 1) * (1.0 - fx) * fz
            + at(1, 1) * fx * fz
    }

    /// Moves the picture to where the road points `points` lie most on its land,
    /// within a few kilometers of where it is. A hand-made picture is not exactly
    /// where its definitions say.
    pub fn align(&mut self, points: &[[f64; 2]]) -> Agreement {
        let step = (points.len() / 40_000).max(1);
        let sample: Vec<[f64; 2]> = points.iter().step_by(step).copied().collect();
        let share = |window: &mut Self, shift: [f64; 2]| {
            window.shift = shift;
            if sample.is_empty() {
                return 0.0;
            }
            let on = sample.iter().filter(|p| window.land_at(p[0], p[1])).count();
            on as f64 / sample.len() as f64
        };
        let steps = (SEARCH_M / SEARCH_STEP_M) as i64;
        let mut tried = Vec::new();
        for i in -steps..=steps {
            for j in -steps..=steps {
                let shift = [i as f64 * SEARCH_STEP_M, j as f64 * SEARCH_STEP_M];
                tried.push((share(self, shift), shift));
            }
        }
        // Of those about as good as the best the smallest move, and of equal moves the
        // better one.
        let most = tried.iter().map(|t| t.0).fold(0.0, f64::max);
        let moved = |shift: [f64; 2]| shift[0].hypot(shift[1]);
        let best = tried
            .into_iter()
            .filter(|t| t.0 >= most - SHARE_WORTH_A_MOVE)
            .min_by(|a, b| moved(a.1).total_cmp(&moved(b.1)).then(b.0.total_cmp(&a.0)))
            .unwrap_or_default();
        self.shift = best.1;
        Agreement {
            shift_m: best.1,
            on_land: best.0,
        }
    }

    /// The share of the window that is land, between 0 and 1.
    #[must_use]
    pub fn land_share(&self) -> f64 {
        self.land.count() as f64 / (self.size[0] * self.size[1]).max(1) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A BC1 file of `w` x `h` pixels whose land is where `land(x, z)` says: the
    /// land is a grey, the sea is black.
    fn picture(w: usize, h: usize, land: impl Fn(usize, usize) -> bool) -> Vec<u8> {
        let mut file = vec![0_u8; 128];
        file[..4].copy_from_slice(b"DDS ");
        file[12..16].copy_from_slice(&(h as u32).to_le_bytes());
        file[16..20].copy_from_slice(&(w as u32).to_le_bytes());
        file[84..88].copy_from_slice(b"DXT1");
        let grey: u16 = (10 << 11) | (20 << 5) | 10;
        for by in 0..h / 4 {
            for bx in 0..w / 4 {
                // Colors: grey and black; pixels pick one of the two.
                file.extend_from_slice(&grey.to_le_bytes());
                file.extend_from_slice(&0_u16.to_le_bytes());
                let mut bits = 0_u32;
                for k in 0..16 {
                    let (x, z) = (bx * 4 + k % 4, by * 4 + k / 4);
                    if !land(x, z) {
                        bits |= 1 << (2 * k);
                    }
                }
                file.extend_from_slice(&bits.to_le_bytes());
            }
        }
        file
    }

    fn placement() -> Placement {
        // 400 pixels of 100 m on a side: 40 km, the center at the origin.
        Placement::from_world([0.0, 0.0], [40.0 * 19.0, 40.0 * 19.0], 19.0)
    }

    #[test]
    fn a_picture_sized_in_the_real_world_is_laid_out_by_the_scale_of_the_map() {
        let exact = Placement::from_world([260_450.0, 43_850.0], [17_495.28, 17_138.67], 19.0);
        assert_eq!(exact.center, [260_450.0, 43_850.0]);
        assert!((exact.size_m[0] - 920_804.2).abs() < 0.1);
        assert!((exact.size_m[1] - 902_035.3).abs() < 0.1);
        // What the climate of Europe gives instead.
        let near = Placement::from_map_factor(
            exact.center,
            [17_495.28, 17_138.67],
            [-1.715_708_75e-4, 1.729_241_463e-4],
        );
        assert!((exact.size_m[0] / near.size_m[0] - 1.0120).abs() < 1e-4);
        assert!((exact.size_m[1] / near.size_m[1] - 1.0041).abs() < 1e-4);
    }

    #[test]
    fn the_colors_of_a_block_depend_on_their_order_unless_alpha_comes_first() {
        // Red 31 and blue 31, a pixel of each code in the first row.
        let block = |first: u16, second: u16| {
            let mut block = [first.to_le_bytes(), second.to_le_bytes()].concat();
            block.extend([0b11_10_01_00, 0, 0, 0]);
            block
        };
        let colors = |format: &[u8], first: u16, second: u16| {
            let mut file = picture(16, 16, |_, _| true)[..128].to_vec();
            file[84..88].copy_from_slice(format);
            for _ in 0..16 {
                file.extend(vec![0; if format == b"DXT5" { 8 } else { 0 }]);
                file.extend(block(first, second));
            }
            let picture = Backdrop::from_dds(file, placement()).unwrap();
            [4, 5, 6, 7].map(|x| picture.pixel(x, 8))
        };
        let (red, blue) = ([255, 0, 0], [0, 0, 255]);
        let four = [red, blue, [170, 0, 85], [85, 0, 170]];
        assert_eq!(colors(b"DXT1", 31 << 11, 31), four);
        assert_eq!(
            colors(b"DXT1", 31, 31 << 11),
            [blue, red, [127, 0, 127], [0; 3]]
        );
        assert_eq!(
            colors(b"DXT5", 31, 31 << 11),
            [blue, red, [85, 0, 170], [170, 0, 85]]
        );
    }

    #[test]
    fn a_row_at_once_has_the_land_that_its_pixels_have() {
        let mut seed = 5_u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as u8
        };
        let mut blocks = |format: &[u8]| {
            let mut file = picture(80, 16, |_, _| true)[..128].to_vec();
            file[84..88].copy_from_slice(format);
            // Dark colors, near that of the sea, some of them the same in a few blocks.
            for _ in 0..80 {
                file.extend(vec![0; if format == b"DXT5" { 8 } else { 0 }]);
                file.extend([random() & 33, 0, random() & 32, 0]);
                file.extend([random(), random(), random(), random()]);
            }
            Backdrop::from_dds(file, placement()).unwrap()
        };
        // BC7 blocks of any mode, a few of them the same.
        let mut file = blocks(b"DXT5");
        let bc7 = {
            let Source::Blocks { file, .. } = &mut file.source else {
                unreachable!()
            };
            let mut bytes = file[..128].to_vec();
            bytes[84..88].copy_from_slice(b"DX10");
            bytes.extend([98, 0, 0, 0].into_iter().chain([0; 16]));
            bytes.extend((0..80 * 16_u32).map(|k| (k / 32 * 89 + k % 16 * 57) as u8));
            Backdrop::from_dds(bytes, placement()).unwrap()
        };
        let quarters = [
            blocks(b"DXT1"),
            blocks(b"DXT5"),
            Backdrop::from_rgba(
                80,
                16,
                (0..5120).map(|k| (k % 13) as u8).collect(),
                placement(),
            )
            .unwrap(),
            bc7,
        ];
        let picture = Backdrop::from_tiles(quarters, placement()).unwrap();
        let sea = [2, 2, 2];
        for (y, columns) in (0..32).flat_map(|y| [0..160, 3..82, 77..81, 81..146].map(|c| (y, c))) {
            let mut row = [0; 3];
            picture.pixels_in_row(
                y,
                columns.clone(),
                &|c| !same_sea_color(c, sea),
                &mut row,
                0,
            );
            for (bit, x) in columns.clone().enumerate() {
                let is_land = row[bit / 64] >> (bit % 64) & 1 == 1;
                assert_eq!(
                    is_land,
                    !same_sea_color(picture.pixel(x, y), sea),
                    "{x}, {y}"
                );
            }
            assert_eq!(row[2] >> 1 >> (columns.len().max(129) - 129), 0);
        }
    }

    #[test]
    fn the_window_tells_land_from_sea_where_the_definitions_put_the_picture() {
        // Land is the east half.
        let file = picture(400, 400, |x, _| x >= 200);
        let backdrop = Backdrop::from_dds(file, placement()).unwrap();
        assert_eq!(backdrop.size(), (400, 400));
        let window = backdrop
            .window([-5000.0, -5000.0], [5000.0, 5000.0], 1000.0)
            .unwrap();
        assert!(window.land_at(3000.0, 0.0));
        assert!(!window.land_at(-3000.0, 0.0));
        // Smooth across the coast.
        assert!(window.cover_at(0.0, 0.0) > 0.3 && window.cover_at(0.0, 0.0) < 0.7);
        assert!(window.cover_at(3000.0, 0.0) > 0.99);
    }

    #[test]
    fn a_picture_a_kilometer_off_is_put_back_by_the_roads() {
        // The land is the east half, from x = +1 km; the roads run along its inside.
        let file = picture(400, 400, |x, _| x >= 210);
        let backdrop = Backdrop::from_dds(file, placement()).unwrap();
        let mut window = backdrop
            .window([-8000.0, -8000.0], [8000.0, 8000.0], 6000.0)
            .unwrap();
        // Roads from the true coast (x = 0) eastwards: a picture that is right would
        // have them on land only from x = 1000, so the picture must move by 1 km.
        let roads: Vec<[f64; 2]> = (0..2000)
            .map(|k| {
                [
                    f64::from(k % 40) * 100.0 + 50.0,
                    f64::from(k / 40) * 100.0 - 2500.0,
                ]
            })
            .collect();
        let agreement = window.align(&roads);
        assert!(
            (agreement.shift_m[0] + 1000.0).abs() <= 250.0,
            "{agreement:?}"
        );
        assert!(agreement.on_land > 0.95);
    }

    #[test]
    fn a_few_roads_off_the_coast_do_not_move_a_picture() {
        // Land from x = 0 on, and one road point in 2000 that is 1 km out at sea.
        let file = picture(400, 400, |x, _| x >= 200);
        let backdrop = Backdrop::from_dds(file, placement()).unwrap();
        let mut window = backdrop
            .window([-8000.0, -8000.0], [8000.0, 8000.0], 6000.0)
            .unwrap();
        let mut roads: Vec<[f64; 2]> = (0..1999)
            .map(|k| [f64::from(k % 40) * 100.0 + 50.0, f64::from(k / 40) * 100.0])
            .collect();
        roads.push([-1000.0, 0.0]);
        assert_eq!(window.align(&roads).shift_m, [0.0, 0.0]);
    }

    #[test]
    fn specks_of_the_painting_are_not_lakes() {
        // A pond of 3 x 3 pixels inland and a lake of 40 x 40.
        let file = picture(400, 400, |x, z| {
            let pond = (100..103).contains(&x) && (100..103).contains(&z);
            let lake = (250..290).contains(&x) && (250..290).contains(&z);
            !(pond || lake) && x >= 20
        });
        let backdrop = Backdrop::from_dds(file, placement()).unwrap();
        let window = backdrop
            .window([-15000.0, -15000.0], [15000.0, 15000.0], 0.0)
            .unwrap();
        assert!(window.land_at(-9850.0, -9850.0), "the pond is filled");
        assert!(!window.land_at(7000.0, 7000.0), "the lake stays");
    }

    #[test]
    fn a_speck_has_fewer_than_speck_pixels() {
        // Inland ponds of 9 x 7 = 63 pixels and of 8 x 8 = 64.
        let file = picture(400, 400, |x, z| {
            let speck = (100..109).contains(&x) && (100..107).contains(&z);
            let pond = (250..258).contains(&x) && (250..258).contains(&z);
            !(speck || pond) && x >= 20
        });
        let backdrop = Backdrop::from_dds(file, placement()).unwrap();
        let window = backdrop
            .window([-15000.0, -15000.0], [15000.0, 15000.0], 0.0)
            .unwrap();
        assert!(window.land_at(-9550.0, -9650.0), "63 pixels are filled");
        assert!(!window.land_at(5450.0, 5450.0), "64 pixels stay");
    }

    #[test]
    fn a_bc3_picture_has_its_colors_after_the_alpha_block() {
        let bc1 = picture(400, 400, |x, _| x >= 200);
        let mut file = bc1[..128].to_vec();
        file[84..88].copy_from_slice(b"DXT5");
        for block in bc1[128..].chunks(8) {
            file.extend([0xff; 8]);
            file.extend(block);
        }
        let backdrop = Backdrop::from_dds(file, placement()).unwrap();
        let window = backdrop
            .window([-5000.0, -5000.0], [5000.0, 5000.0], 1000.0)
            .unwrap();
        assert!(window.land_at(3000.0, 0.0));
        assert!(!window.land_at(-3000.0, 0.0));
    }

    #[test]
    fn the_sea_can_have_slightly_different_colors_across_quadrants() {
        let placement = Placement {
            center: [0.0, 0.0],
            size_m: [3200.0, 3200.0],
        };
        let tile = |land: fn(usize) -> bool| {
            let mut file = vec![0; 148];
            file[..4].copy_from_slice(b"DDS ");
            file[12..16].copy_from_slice(&16_u32.to_le_bytes());
            file[16..20].copy_from_slice(&16_u32.to_le_bytes());
            file[84..88].copy_from_slice(b"DX10");
            file[128..132].copy_from_slice(&99_u32.to_le_bytes());
            // BC7 mode 6, indices zero, both endpoints either white or black.
            let white = [
                0xc0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 1, 0, 0, 0, 0, 0, 0, 0,
            ];
            let black = [0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            for i in 0..16 {
                file.extend(if land(i) { white } else { black });
            }
            Backdrop::from_dds(file, placement).unwrap()
        };
        let slightly_lighter_sea =
            || Backdrop::from_rgba(16, 16, [2, 2, 2, 255].repeat(16 * 16), placement).unwrap();
        let backdrop = Backdrop::from_tiles(
            [
                tile(|_| true),
                tile(|block| block / 4 < 2 && block % 4 < 2),
                slightly_lighter_sea(),
                slightly_lighter_sea(),
            ],
            placement,
        )
        .unwrap()
        .with_border_sea()
        .unwrap();
        let window = backdrop.window([-1600.0; 2], [1600.0; 2], 0.0).unwrap();
        assert!(window.land_at(-1200.0, -1200.0));
        assert!(window.land_at(-1200.0, 400.0));
        assert!(!window.land_at(-1200.0, 1200.0));
        assert!(!window.land_at(1200.0, -1200.0));
    }

    #[test]
    fn an_rgba_picture_is_land_where_it_is_not_the_color_of_its_corner() {
        let mut rgba = Vec::new();
        for z in 0..64 {
            for x in 0..64 {
                let land = (16..48).contains(&x) && (16..48).contains(&z);
                rgba.extend(if land {
                    [51, 51, 51, 255]
                } else {
                    [156, 156, 155, 255]
                });
            }
        }
        let placement = Placement {
            center: [0.0, 0.0],
            size_m: [64_000.0, 64_000.0],
        };
        let backdrop = Backdrop::from_rgba(64, 64, rgba.clone(), placement).unwrap();
        let window = backdrop
            .window([-30_000.0, -30_000.0], [30_000.0, 30_000.0], 0.0)
            .unwrap();
        assert!(window.land_at(0.0, 0.0));
        assert!(!window.land_at(-28_000.0, 0.0));
        assert!(Backdrop::from_rgba(64, 64, rgba[..100].to_vec(), placement).is_err());
    }

    #[test]
    fn what_is_not_a_bc1_picture_is_an_error() {
        let bad = |file: Vec<u8>| Backdrop::from_dds(file, placement()).is_err();
        assert!(bad(vec![0; 10]));
        let mut file = picture(64, 64, |_, _| true);
        file[84..88].copy_from_slice(b"DXT5");
        assert!(bad(file));
        let mut cut = picture(64, 64, |_, _| true);
        cut.truncate(200);
        assert!(bad(cut));
        let mut bad_placement = placement();
        bad_placement.size_m[0] = f64::NAN;
        assert!(Backdrop::from_dds(picture(64, 64, |_, _| true), bad_placement).is_err());
    }
}
