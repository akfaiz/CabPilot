//! Where the ground is: the land of the map and its coast.
//!
//! The game has no coast line. What it has is roads, and roads lie on land, so
//! the land is estimated from them: the cells a road crosses are marked, grown
//! by a reach, closed across small gaps, and every empty region that is not
//! connected to the outside of the map (a lake, a forest with no road, a
//! sector the builder had no node for) is land too. A strait or a gulf is
//! connected to the outside and stays sea.
//!
//! The result is a grid of cells ([`Land`]). A [`LandField`] is that grid seen
//! at a coarser spacing as a field of coverage between 0 and 1 at the grid's
//! corners; where the coverage crosses one half is the coast, which marching
//! squares turns into curves (not steps) and into one convex piece of land
//! for every cell the coast crosses.

use std::collections::HashMap;

use crate::backdrop::Window;
use crate::contour::SECTOR_M;
use crate::vtiler::Line;

/// The side of a land cell in meters (a divisor of the sector).
pub const LAND_CELL_M: f64 = 250.0;

/// The largest grid, in cells.
const MAX_CELLS: usize = 40_000_000;

/// How the land is estimated from the roads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LandSettings {
    /// The side of a cell in meters (rounded to a divisor of the sector).
    pub cell: f64,
    /// How far from a road the ground is taken to go, in meters.
    pub reach: f64,
    /// Gaps between land narrower than twice this are closed, in meters.
    pub close: f64,
    /// With a picture: how much land to add around roads, in meters; half a
    /// cell is the cells the roads are in. Zero keeps the shoreline exactly as
    /// the picture supplies it.
    pub geo_reach: f64,
    /// With a picture: only a road within this far of the picture's land gets
    /// the land of `geo_reach` round it, in meters. A road farther out is a
    /// bridge, not a road the picture misplaced, and the sea under it stays.
    pub geo_attach: f64,
    /// With a picture: how many times finer than `cell` the real coast is
    /// drawn; where the roads decide, the land stays in cells of `cell`.
    pub refine: u32,
    /// A ferry line is sea from this far from its ends, in meters.
    pub ferry_ends: f64,
    /// A ferry line is sea this far to each side, in meters.
    pub ferry_width: f64,
}

impl Default for LandSettings {
    fn default() -> Self {
        Self {
            cell: LAND_CELL_M,
            reach: 750.0,
            close: 1500.0,
            geo_reach: 125.0,
            geo_attach: 250.0,
            refine: 4,
            ferry_ends: 3000.0,
            ferry_width: 750.0,
        }
    }
}

/// The land of the map on a grid of square cells that starts at a sector corner.
#[derive(Clone, Debug)]
pub struct Land {
    origin: [f64; 2],
    cell: f64,
    nx: usize,
    nz: usize,
    mask: Vec<bool>,
}

/// How well a real coast fits the roads of the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeoFit {
    /// Cells that a road crosses.
    pub road_cells: usize,
    /// Of them, the ones that are not on the real land.
    pub off_land_cells: usize,
    /// How far the farthest 5 percent of those are from the real land, in meters.
    pub off_land_p95_m: f64,
}

/// The grid round the roads and the cells they cross.
struct Marked {
    origin: [f64; 2],
    cell: f64,
    nx: usize,
    nz: usize,
    marks: Vec<bool>,
}

/// The grid that holds the box `lo..hi` with `pad` sectors of sea around it: its
/// origin, its cell side and its size in cells.
fn grid_for(
    lo: [f64; 2],
    hi: [f64; 2],
    cell: f64,
    pad: i64,
) -> Option<([f64; 2], f64, usize, usize)> {
    if cell.is_nan() || cell <= 0.0 || !lo.iter().chain(&hi).all(|v| v.is_finite()) {
        return None;
    }
    let per_sector = (SECTOR_M / cell.min(SECTOR_M)).round().max(1.0);
    let cell = SECTOR_M / per_sector;
    let sector = |v: f64| (v / SECTOR_M).floor() as i64;
    let (x0, x1) = (sector(lo[0]) - pad, sector(hi[0]) + pad);
    let (z0, z1) = (sector(lo[1]) - pad, sector(hi[1]) + pad);
    let per_sector = per_sector as i64;
    let nx = ((x1 - x0 + 1) * per_sector) as usize;
    let nz = ((z1 - z0 + 1) * per_sector) as usize;
    if nx.saturating_mul(nz) > MAX_CELLS {
        return None;
    }
    Some(([x0 as f64 * SECTOR_M, z0 as f64 * SECTOR_M], cell, nx, nz))
}

impl Land {
    /// The grid round the road lines, with the cells that roads cross marked.
    fn marked(
        lines: &[Line],
        cell: f64,
        beyond: f64,
        also: Option<([f64; 2], [f64; 2])>,
    ) -> Option<Marked> {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        if let Some((low, high)) = also {
            for k in 0..2 {
                lo[k] = lo[k].min(low[k]);
                hi[k] = hi[k].max(high[k]);
            }
        }
        for line in lines {
            for p in [line.a, line.b] {
                if p.iter().all(|v| v.is_finite()) {
                    for k in 0..2 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
            }
        }
        if lo[0] > hi[0] {
            return None;
        }
        // A sector of sea round everything, and room for what is drawn beyond the roads.
        let pad = 1 + (beyond / SECTOR_M).ceil() as i64;
        let (origin, cell, nx, nz) = grid_for(lo, hi, cell, pad)?;
        let mut marks = vec![false; nx * nz];
        let cell_of = |v: f64, axis: usize| ((v - origin[axis]) / cell).floor() as i64;
        for line in lines {
            if !line.a.iter().chain(&line.b).all(|v| v.is_finite()) {
                continue;
            }
            let (dx, dz) = (line.b[0] - line.a[0], line.b[1] - line.a[1]);
            // A step of half a cell leaves no cell of the line unmarked.
            let steps = (dx.hypot(dz) / (cell * 0.5)).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let t = k as f64 / steps as f64;
                let (i, j) = (
                    cell_of(line.a[0] + dx * t, 0),
                    cell_of(line.a[1] + dz * t, 1),
                );
                if i >= 0 && j >= 0 && (i as usize) < nx && (j as usize) < nz {
                    marks[j as usize * nx + i as usize] = true;
                }
            }
        }
        Some(Marked {
            origin,
            cell,
            nx,
            nz,
            marks,
        })
    }

    /// The land around the road lines, or `None` if there are none (or the map
    /// is too big for a grid). `ferries` are lines over the water: the sea is
    /// kept open along them, so a narrow strait that roads on both sides would
    /// close stays a strait.
    #[must_use]
    pub fn from_lines(
        lines: &[Line],
        ferries: &[Vec<[f64; 2]>],
        settings: &LandSettings,
    ) -> Option<Self> {
        let Marked {
            origin,
            cell,
            nx,
            nz,
            marks,
        } = Self::marked(lines, settings.cell, settings.reach + settings.close, None)?;
        let mask = shape(&marks, nx, nz, cell, settings, Some((origin, ferries)));
        Some(Self {
            origin,
            cell,
            nx,
            nz,
            mask,
        })
    }

    /// The land from the picture the game draws under its map, with optional land
    /// round the roads in case the picture is a little off. The picture goes on
    /// past where the map ends (Africa, Russia), and so does the land. How well the
    /// roads and the picture agree is told in the [`GeoFit`].
    #[must_use]
    pub fn from_backdrop(
        lines: &[Line],
        picture: &Window,
        settings: &LandSettings,
    ) -> Option<(Self, GeoFit)> {
        // Which cells of a grid the picture covers with land.
        let real_at = |origin: [f64; 2], cell: f64, nx: usize, nz: usize| -> Vec<bool> {
            let mut mask = Vec::with_capacity(nx * nz);
            for j in 0..nz {
                let z = origin[1] + (j as f64 + 0.5) * cell;
                for i in 0..nx {
                    let x = origin[0] + (i as f64 + 0.5) * cell;
                    mask.push(picture.cover_at(x, z) >= 0.5);
                }
            }
            mask
        };
        let Marked {
            origin,
            cell,
            nx,
            nz,
            marks,
        } = Self::marked(
            lines,
            settings.cell,
            settings.geo_reach,
            Some(picture.bounds()),
        )?;
        let real = real_at(origin, cell, nx, nz);

        // Roads off the picture's land: how many cells, and how far.
        let from_real = distance_squared(&real, nx, nz);
        let mut off: Vec<f64> = marks
            .iter()
            .zip(&from_real)
            .filter(|(m, d)| **m && **d > 0.0)
            .map(|(_, d)| d.sqrt() * cell)
            .collect();
        off.sort_by(f64::total_cmp);
        let road_cells = marks.iter().filter(|m| **m).count();
        let fit = GeoFit {
            road_cells,
            off_land_cells: off.len(),
            off_land_p95_m: off.get(off.len() * 95 / 100).copied().unwrap_or(0.0),
        };

        // Do not fill enclosed water: the picture supplies the lakes and sea.
        // The picture is finer than the roads: the island straits of the real world
        // are a fraction of a cell at the scale of the game. As fine as fits.
        let wanted = (settings.refine.max(1) as usize).min(8);
        let refine = (1..=wanted)
            .rev()
            .find(|r| nx.saturating_mul(nz).saturating_mul(r * r) <= MAX_CELLS)
            .unwrap_or(1);
        let (cell_fine, nx_fine, nz_fine) = (cell / refine as f64, nx * refine, nz * refine);
        let mut mask = if refine > 1 {
            real_at(origin, cell_fine, nx_fine, nz_fine)
        } else {
            real
        };
        if settings.geo_reach > 0.0 {
            // Only the roads at the picture's coast give land round them: a road
            // over the sea (a bridge) leaves the strait it crosses open.
            let attach = settings.geo_attach / cell;
            let attached: Vec<bool> = marks
                .iter()
                .zip(&from_real)
                .map(|(m, d)| *m && *d <= attach * attach + 1e-9)
                .collect();
            let by_marks = within(&attached, nx, nz, settings.geo_reach / cell);
            for (j, row) in mask.chunks_exact_mut(nx_fine).enumerate() {
                for (i, land) in row.iter_mut().enumerate() {
                    *land |= by_marks[(j / refine) * nx + i / refine];
                }
            }
        }
        Some((
            Self {
                origin,
                cell: cell_fine,
                nx: nx_fine,
                nz: nz_fine,
                mask,
            },
            fit,
        ))
    }

    /// The box round the land, `(low, high)` in game meters, or `None` with no land.
    #[must_use]
    pub fn land_bounds(&self) -> Option<([f64; 2], [f64; 2])> {
        let (mut lo, mut hi) = ([usize::MAX; 2], [0_usize; 2]);
        for j in 0..self.nz {
            for i in 0..self.nx {
                if self.mask[j * self.nx + i] {
                    lo = [lo[0].min(i), lo[1].min(j)];
                    hi = [hi[0].max(i), hi[1].max(j)];
                }
            }
        }
        (lo[0] != usize::MAX).then(|| {
            let at = |v: usize, k: usize| self.origin[k] + v as f64 * self.cell;
            (
                [at(lo[0], 0), at(lo[1], 1)],
                [at(hi[0] + 1, 0), at(hi[1] + 1, 1)],
            )
        })
    }

    /// The land as given: `mask[j * nx + i]` is whether the cell `(i, j)`, whose
    /// corner is at `origin + (i, j) * cell`, is land.
    ///
    /// # Panics
    /// If `mask` does not hold `nx * nz` cells.
    #[must_use]
    pub fn from_mask(origin: [f64; 2], cell: f64, nx: usize, nz: usize, mask: Vec<bool>) -> Self {
        assert_eq!(mask.len(), nx * nz, "a mask of {nx} x {nz} cells");
        Self {
            origin,
            cell,
            nx,
            nz,
            mask,
        }
    }

    /// The sectors that hold a point are land, nothing else: what the elevation
    /// bands covered before there was a coast (a coast of straight sector edges).
    #[must_use]
    pub fn from_sectors(points: &[[f64; 3]], cell: f64) -> Option<Self> {
        let points: Vec<&[f64; 3]> = points
            .iter()
            .filter(|p| p.iter().all(|v| v.is_finite()))
            .collect();
        if points.is_empty() {
            return None;
        }
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &points {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let (origin, cell, nx, nz) = grid_for(lo, hi, cell, 1)?;
        let mut mask = vec![false; nx * nz];
        let per_sector = (SECTOR_M / cell).round() as usize;
        for p in &points {
            let sx = ((p[0] - origin[0]) / SECTOR_M).floor() as usize;
            let sz = ((p[1] - origin[1]) / SECTOR_M).floor() as usize;
            for j in sz * per_sector..(sz + 1) * per_sector {
                for i in sx * per_sector..(sx + 1) * per_sector {
                    mask[j * nx + i] = true;
                }
            }
        }
        Some(Self {
            origin,
            cell,
            nx,
            nz,
            mask,
        })
    }

    /// The side of a cell in meters.
    #[must_use]
    pub fn cell(&self) -> f64 {
        self.cell
    }

    /// The number of land cells.
    #[must_use]
    pub fn land_cells(&self) -> usize {
        self.mask.iter().filter(|c| **c).count()
    }

    /// The land seen at a spacing of `factor` cells: the coverage at every
    /// corner of the coarser grid, over a window of two spacings across.
    #[must_use]
    pub fn field(&self, factor: u32) -> LandField {
        let k = (factor.max(1)) as usize;
        // Sums of the cells over the rectangles [0, x) x [0, z).
        let width = self.nx + 1;
        let mut sums = vec![0_u32; width * (self.nz + 1)];
        for j in 0..self.nz {
            let mut row = 0_u32;
            for i in 0..self.nx {
                row += u32::from(self.mask[j * self.nx + i]);
                sums[(j + 1) * width + i + 1] = sums[j * width + i + 1] + row;
            }
        }
        let (nx, nz) = (self.nx.div_ceil(k), self.nz.div_ceil(k));
        let window = (4 * k * k) as f32;
        let mut values = Vec::with_capacity((nx + 1) * (nz + 1));
        let mut inside = Vec::with_capacity((nx + 1) * (nz + 1));
        for j in 0..=nz {
            let (z0, z1) = ((j * k).saturating_sub(k), (j * k + k).min(self.nz));
            for i in 0..=nx {
                let (x0, x1) = ((i * k).saturating_sub(k), (i * k + k).min(self.nx));
                let sum = if x0 < x1 && z0 < z1 {
                    sums[z1 * width + x1] + sums[z0 * width + x0]
                        - sums[z0 * width + x1]
                        - sums[z1 * width + x0]
                } else {
                    0
                };
                values.push(sum as f32 / window);
                // Half or more: compared as integers, so a straight coast that
                // follows the cells lies exactly on the corners.
                inside.push(2 * sum as usize >= 4 * k * k);
            }
        }
        LandField {
            origin: self.origin,
            spacing: self.cell * k as f64,
            nx,
            nz,
            values,
            inside,
        }
    }
}

/// Ferry lines and the origin of the grid they are carved on.
type Ferries<'a> = ([f64; 2], &'a [Vec<[f64; 2]>]);

/// From the cells that roads cross to the land: grow by the reach, close the
/// small gaps, and take every region that the sea does not reach. The sea is
/// what the border of the grid reaches, and what the ferry lines (with the grid's
/// origin) open: a gulf that only ferries cross is sea, not a lake.
fn shape(
    roads: &[bool],
    nx: usize,
    nz: usize,
    cell: f64,
    settings: &LandSettings,
    ferries: Option<Ferries<'_>>,
) -> Vec<bool> {
    let mut land = within(roads, nx, nz, settings.reach / cell);
    if settings.close > 0.0 {
        let radius = settings.close / cell;
        let grown = within(&land, nx, nz, radius);
        let gaps: Vec<bool> = grown.iter().map(|c| !c).collect();
        // What the grown land leaves empty and is not within the radius of
        // another empty cell is what the closing keeps empty.
        land = within(&gaps, nx, nz, radius).iter().map(|c| !c).collect();
    }
    let opened = match ferries {
        Some((origin, lines)) => carve_ferries(&mut land, origin, cell, (nx, nz), lines, settings),
        None => Vec::new(),
    };
    let sea = reached_from_border(&land, nx, nz, &opened);
    sea.iter().map(|c| !c).collect()
}

/// The cells with a marked cell at most `radius` cells away.
fn within(mask: &[bool], nx: usize, nz: usize, radius: f64) -> Vec<bool> {
    let limit = radius * radius + 1e-9;
    distance_squared(mask, nx, nz)
        .iter()
        .map(|v| *v <= limit)
        .collect()
}

/// For every cell, the squared distance in cells to the nearest marked cell
/// (huge if there is none).
pub(crate) fn distance_squared(mask: &[bool], nx: usize, nz: usize) -> Vec<f64> {
    const FAR: f64 = 1e20;
    let mut d: Vec<f64> = mask.iter().map(|m| if *m { 0.0 } else { FAR }).collect();
    let longest = nx.max(nz);
    let (mut v, mut z) = (vec![0_usize; longest], vec![0.0_f64; longest + 1]);
    let (mut line, mut out) = (vec![0.0_f64; longest], vec![0.0_f64; longest]);
    for i in 0..nx {
        for j in 0..nz {
            line[j] = d[j * nx + i];
        }
        distance_line(&line[..nz], &mut out[..nz], &mut v, &mut z);
        for j in 0..nz {
            d[j * nx + i] = out[j];
        }
    }
    for j in 0..nz {
        distance_line(&d[j * nx..(j + 1) * nx], &mut out[..nx], &mut v, &mut z);
        d[j * nx..(j + 1) * nx].copy_from_slice(&out[..nx]);
    }
    d
}

/// Opens the sea along the middle of every ferry line; gives the cells opened.
fn carve_ferries(
    mask: &mut [bool],
    origin: [f64; 2],
    cell: f64,
    (nx, nz): (usize, usize),
    ferries: &[Vec<[f64; 2]>],
    settings: &LandSettings,
) -> Vec<usize> {
    let mut opened = Vec::new();
    let radius = (settings.ferry_width / cell).ceil() as i64;
    for line in ferries {
        let total: f64 = line
            .windows(2)
            .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
            .sum();
        let mut walked = 0.0;
        for pair in line.windows(2) {
            let (dx, dz) = (pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]);
            let length = dx.hypot(dz);
            if !length.is_finite() || length == 0.0 {
                continue;
            }
            let steps = (length / (cell * 0.5)).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let at = walked + length * k as f64 / steps as f64;
                if at < settings.ferry_ends || total - at < settings.ferry_ends {
                    continue;
                }
                let t = k as f64 / steps as f64;
                let (ci, cj) = (
                    ((pair[0][0] + dx * t - origin[0]) / cell).floor() as i64,
                    ((pair[0][1] + dz * t - origin[1]) / cell).floor() as i64,
                );
                for j in cj - radius..=cj + radius {
                    for i in ci - radius..=ci + radius {
                        let reach = ((i - ci).pow(2) + (j - cj).pow(2)) as f64;
                        if i >= 0
                            && j >= 0
                            && (i as usize) < nx
                            && (j as usize) < nz
                            && reach <= (radius * radius) as f64
                        {
                            let at = j as usize * nx + i as usize;
                            mask[at] = false;
                            opened.push(at);
                        }
                    }
                }
            }
            walked += length;
        }
    }
    opened
}

/// One pass of the squared Euclidean distance transform (Felzenszwalb and
/// Huttenlocher): `out[q] = min over p of f[p] + (q - p)^2`.
fn distance_line(f: &[f64], out: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let cut = |q: usize, p: usize| -> f64 {
        ((f[q] + (q * q) as f64) - (f[p] + (p * p) as f64)) / (2.0 * (q as f64 - p as f64))
    };
    let mut k = 0;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        let mut s = cut(q, v[k]);
        while s <= z[k] {
            k -= 1;
            s = cut(q, v[k]);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f64::INFINITY;
    }
    k = 0;
    for (q, slot) in out.iter_mut().enumerate().take(n) {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let d = q as f64 - v[k] as f64;
        *slot = d * d + f[v[k]];
    }
}

/// The empty cells that the border of the grid, and the `seeds`, reach over empty cells.
fn reached_from_border(land: &[bool], nx: usize, nz: usize, seeds: &[usize]) -> Vec<bool> {
    let mut sea = vec![false; nx * nz];
    let mut stack: Vec<usize> = Vec::new();
    let push = |i: usize, j: usize, stack: &mut Vec<usize>, sea: &mut Vec<bool>| {
        let at = j * nx + i;
        if !land[at] && !sea[at] {
            sea[at] = true;
            stack.push(at);
        }
    };
    for i in 0..nx {
        push(i, 0, &mut stack, &mut sea);
        push(i, nz - 1, &mut stack, &mut sea);
    }
    for j in 0..nz {
        push(0, j, &mut stack, &mut sea);
        push(nx - 1, j, &mut stack, &mut sea);
    }
    for at in seeds {
        if !land[*at] && !sea[*at] {
            sea[*at] = true;
            stack.push(*at);
        }
    }
    while let Some(at) = stack.pop() {
        let (i, j) = (at % nx, at / nx);
        if i > 0 {
            push(i - 1, j, &mut stack, &mut sea);
        }
        if i + 1 < nx {
            push(i + 1, j, &mut stack, &mut sea);
        }
        if j > 0 {
            push(i, j - 1, &mut stack, &mut sea);
        }
        if j + 1 < nz {
            push(i, j + 1, &mut stack, &mut sea);
        }
    }
    sea
}

/// What a grid cell holds of the land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// No corner is land.
    Sea,
    /// Every corner is land.
    Land,
    /// The coast crosses it.
    Coast,
}

/// The coverage of the land at the corners of a grid, and from it the coast.
#[derive(Clone, Debug)]
pub struct LandField {
    origin: [f64; 2],
    spacing: f64,
    /// Cells across and down; there is a corner more each way.
    nx: usize,
    nz: usize,
    values: Vec<f32>,
    inside: Vec<bool>,
}

/// A piece of the coast inside one cell, from where the walk round the cell's
/// corners leaves the land to where it enters it again.
struct Cut {
    from: u64,
    to: u64,
    a: [f64; 2],
    b: [f64; 2],
}

impl LandField {
    /// The distance between corners in meters.
    #[must_use]
    pub fn spacing(&self) -> f64 {
        self.spacing
    }

    /// The position of the corner `(0, 0)`.
    #[must_use]
    pub fn origin(&self) -> [f64; 2] {
        self.origin
    }

    /// The grid size in cells.
    #[must_use]
    pub fn cells(&self) -> (usize, usize) {
        (self.nx, self.nz)
    }

    /// Whether there is no land at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.inside.iter().any(|c| *c)
    }

    fn is_land(&self, i: usize, j: usize) -> bool {
        i <= self.nx && j <= self.nz && self.inside[j * (self.nx + 1) + i]
    }

    /// Which of the corners of the cell `(i, j)` are land, going round it from
    /// its own corner: `(i, j)`, `(i + 1, j)`, `(i + 1, j + 1)`, `(i, j + 1)`.
    #[must_use]
    pub fn corners(&self, i: usize, j: usize) -> [bool; 4] {
        [
            self.is_land(i, j),
            self.is_land(i + 1, j),
            self.is_land(i + 1, j + 1),
            self.is_land(i, j + 1),
        ]
    }

    /// What the square of `size` by `size` cells from the cell `(i, j)` holds.
    #[must_use]
    pub fn cover(&self, i: usize, j: usize, size: usize) -> Cover {
        let (mut land, mut count) = (0, 0);
        for dj in 0..=size {
            for di in 0..=size {
                count += 1;
                land += usize::from(self.is_land(i + di, j + dj));
            }
        }
        match land {
            0 => Cover::Sea,
            n if n == count => Cover::Land,
            _ => Cover::Coast,
        }
    }

    fn corner_position(&self, i: usize, j: usize) -> [f64; 2] {
        [
            self.origin[0] + i as f64 * self.spacing,
            self.origin[1] + j as f64 * self.spacing,
        ]
    }

    fn value(&self, i: usize, j: usize) -> f32 {
        self.values[j * (self.nx + 1) + i]
    }

    /// Where the coast crosses the edge between two corners, and the edge's name.
    /// The same answer whichever corner is named first, so neighbors agree to the bit.
    fn crossing(&self, a: (usize, usize), b: (usize, usize)) -> (u64, [f64; 2]) {
        let (lo, hi) = if (a.1, a.0) <= (b.1, b.0) {
            (a, b)
        } else {
            (b, a)
        };
        let (va, vb) = (self.value(lo.0, lo.1), self.value(hi.0, hi.1));
        let t = if (vb - va).abs() > f32::EPSILON {
            f64::from((0.5 - va) / (vb - va)).clamp(0.0, 1.0)
        } else {
            0.5
        };
        let (pa, pb) = (
            self.corner_position(lo.0, lo.1),
            self.corner_position(hi.0, hi.1),
        );
        let axis = u64::from(lo.0 == hi.0);
        let key = ((lo.1 * (self.nx + 1) + lo.0) as u64) * 2 + axis;
        (
            key,
            [pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t],
        )
    }

    /// Walks round the corners of the cell: the land part of it as a convex
    /// polygon, and the cuts that the coast makes through it. `None` if no
    /// corner is land.
    fn walk(&self, i: usize, j: usize) -> Option<(Vec<[f64; 2]>, Vec<Cut>)> {
        let land = self.corners(i, j);
        if !land.iter().any(|c| *c) {
            return None;
        }
        let at = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
        let mut polygon = Vec::with_capacity(8);
        // The crossings in walking order, and whether the walk leaves the land there.
        let mut crossings: Vec<(u64, [f64; 2], bool)> = Vec::new();
        for k in 0..4 {
            let next = (k + 1) % 4;
            if land[k] {
                polygon.push(self.corner_position(at[k].0, at[k].1));
            }
            if land[k] != land[next] {
                let (key, point) = self.crossing(at[k], at[next]);
                polygon.push(point);
                crossings.push((key, point, land[k]));
            }
        }
        let mut cuts = Vec::new();
        for (m, (key, point, leaving)) in crossings.iter().enumerate() {
            if *leaving {
                let (to, b, _) = crossings[(m + 1) % crossings.len()];
                cuts.push(Cut {
                    from: *key,
                    to,
                    a: *point,
                    b,
                });
            }
        }
        Some((polygon, cuts))
    }

    /// The land part of the cell `(i, j)` as a convex polygon (the whole cell if
    /// every corner is land), or `None` if there is none or it is a line (a coast
    /// along the cell's edge leaves corners that are land and no ground).
    #[must_use]
    pub fn piece(&self, i: usize, j: usize) -> Option<Vec<[f64; 2]>> {
        let (polygon, _) = self.walk(i, j)?;
        let n = polygon.len();
        let twice: f64 = (0..n)
            .map(|k| {
                let (a, b) = (polygon[k], polygon[(k + 1) % n]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        (n >= 3 && twice.abs() > 1e-6 * self.spacing * self.spacing).then_some(polygon)
    }

    /// The coast as closed rings (the first point repeated at the end), every
    /// one with the land on the same side of its walk.
    #[must_use]
    pub fn coast(&self) -> Vec<Vec<[f64; 2]>> {
        let mut cuts: Vec<Cut> = Vec::new();
        for j in 0..self.nz {
            for i in 0..self.nx {
                let land = self.corners(i, j);
                if land.iter().all(|c| *c) || !land.iter().any(|c| *c) {
                    continue;
                }
                if let Some((_, found)) = self.walk(i, j) {
                    cuts.extend(found);
                }
            }
        }
        let by_start: HashMap<u64, usize> =
            cuts.iter().enumerate().map(|(n, c)| (c.from, n)).collect();
        let mut used = vec![false; cuts.len()];
        let mut rings = Vec::new();
        for first in 0..cuts.len() {
            if used[first] {
                continue;
            }
            let mut ring = Vec::new();
            let mut at = first;
            loop {
                used[at] = true;
                ring.push(cuts[at].a);
                match by_start.get(&cuts[at].to) {
                    Some(&next) if next == first => {
                        ring.push(cuts[first].a);
                        break;
                    }
                    Some(&next) if !used[next] => at = next,
                    _ => {
                        ring.push(cuts[at].b);
                        break;
                    }
                }
            }
            if ring.len() >= 4 {
                rings.push(ring);
            }
        }
        rings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::road::RoadClass;

    fn road(a: [f64; 2], b: [f64; 2]) -> Line {
        Line {
            a,
            b,
            class: RoadClass::Local,
            secret: false,
            level: 0,
        }
    }

    /// A closed loop of road round the square `[x0, x1] x [z0, z1]`.
    fn loop_of_road(x0: f64, z0: f64, x1: f64, z1: f64) -> Vec<Line> {
        vec![
            road([x0, z0], [x1, z0]),
            road([x1, z0], [x1, z1]),
            road([x1, z1], [x0, z1]),
            road([x0, z1], [x0, z0]),
        ]
    }

    fn area(ring: &[[f64; 2]]) -> f64 {
        let n = ring.len();
        (0..n)
            .map(|i| ring[i][0] * ring[(i + 1) % n][1] - ring[(i + 1) % n][0] * ring[i][1])
            .sum::<f64>()
            / 2.0
    }

    fn land_at(land: &Land, x: f64, z: f64) -> bool {
        let i = ((x - land.origin[0]) / land.cell).floor() as usize;
        let j = ((z - land.origin[1]) / land.cell).floor() as usize;
        land.mask[j * land.nx + i]
    }

    #[test]
    fn a_lake_with_no_road_inside_a_ring_of_roads_is_land() {
        // Roads round 20 km x 20 km with nothing inside: no road at the middle, still ground.
        let land = Land::from_lines(
            &loop_of_road(1000.0, 1000.0, 21_000.0, 21_000.0),
            &[],
            &LandSettings::default(),
        )
        .unwrap();
        assert!(land_at(&land, 11_000.0, 11_000.0), "the empty middle");
        assert!(land_at(&land, 1000.0, 11_000.0), "the road");
        assert!(!land_at(&land, 30_000.0, 11_000.0), "the sea outside");
    }

    #[test]
    fn a_strait_between_two_coasts_stays_sea_and_an_island_stays_apart() {
        // Two land masses 16 km apart, each a loop of road, and a small island between them.
        let mut lines = loop_of_road(0.0, 0.0, 20_000.0, 20_000.0);
        lines.extend(loop_of_road(36_000.0, 0.0, 56_000.0, 20_000.0));
        lines.extend(loop_of_road(26_000.0, 8000.0, 28_000.0, 10_000.0));
        let land = Land::from_lines(&lines, &[], &LandSettings::default()).unwrap();
        assert!(land_at(&land, 10_000.0, 10_000.0));
        assert!(land_at(&land, 46_000.0, 10_000.0));
        assert!(land_at(&land, 27_000.0, 9000.0), "the island");
        assert!(!land_at(&land, 23_000.0, 4000.0), "the strait");
        assert!(
            !land_at(&land, 23_000.0, 9000.0),
            "the water between island and coast"
        );
        let coast = land.field(1).coast();
        assert_eq!(coast.len(), 3, "three coasts: {}", coast.len());
    }

    #[test]
    fn a_gap_of_two_cells_between_roads_is_closed() {
        let mut lines = vec![road([0.0, 5000.0], [9000.0, 5000.0])];
        lines.push(road([0.0, 6000.0], [9000.0, 6000.0]));
        let land = Land::from_lines(&lines, &[], &LandSettings::default()).unwrap();
        assert!(land_at(&land, 4500.0, 5500.0));
    }

    #[test]
    fn the_coast_of_a_square_of_land_is_a_ring_round_it() {
        // 8 x 8 cells of land inside a 5 x 5 sector grid.
        let (nx, nz) = (80, 80);
        let mut mask = vec![false; nx * nz];
        for j in 30..38 {
            for i in 30..38 {
                mask[j * nx + i] = true;
            }
        }
        let land = Land::from_mask([0.0, 0.0], 250.0, nx, nz, mask);
        assert_eq!(land.land_cells(), 64);
        let rings = land.field(1).coast();
        assert_eq!(rings.len(), 1, "{rings:?}");
        let ring = &rings[0];
        assert_eq!(ring.first(), ring.last(), "closed");
        // About the square (2000 m by 2000 m), a little less at the chamfered corners.
        let a = area(&ring[..ring.len() - 1]).abs();
        assert!((3.8e6..4.01e6).contains(&a), "{a}");
        // Every point is on the square's outline, give or take the chamfer.
        for p in ring {
            let (dx, dz) = (p[0] - 7500.0, p[1] - 7500.0);
            assert!(
                (-1e-6..=2000.0 + 1e-6).contains(&dx) && (-1e-6..=2000.0 + 1e-6).contains(&dz),
                "{p:?}"
            );
        }
    }

    #[test]
    fn a_coarser_field_has_the_same_coast_with_fewer_points() {
        let (nx, nz) = (160, 160);
        let mut mask = vec![false; nx * nz];
        for j in 40..120 {
            for i in 40..120 {
                let (dx, dz) = (i as f64 - 80.0, j as f64 - 80.0);
                mask[j * nx + i] = dx * dx + dz * dz < 36.0 * 36.0;
            }
        }
        let land = Land::from_mask([0.0, 0.0], 250.0, nx, nz, mask);
        let fine = land.field(1).coast();
        let coarse = land.field(4).coast();
        assert_eq!((fine.len(), coarse.len()), (1, 1));
        assert!(coarse[0].len() < fine[0].len());
        let (af, ac) = (area(&fine[0]).abs(), area(&coarse[0]).abs());
        assert!((af - ac).abs() / af < 0.03, "{af} {ac}");
    }

    #[test]
    fn the_pieces_of_land_add_up_to_what_the_coast_encloses() {
        let (nx, nz) = (96, 96);
        let mut mask = vec![false; nx * nz];
        for j in 0..nz {
            for i in 0..nx {
                let (dx, dz) = (i as f64 - 48.0, j as f64 - 48.0);
                mask[j * nx + i] = dx * dx + dz * dz < 30.0 * 30.0;
            }
        }
        let land = Land::from_mask([0.0, 0.0], 250.0, nx, nz, mask);
        let field = land.field(1);
        let (cx, cz) = field.cells();
        let mut sum = 0.0;
        for j in 0..cz {
            for i in 0..cx {
                if let Some(piece) = field.piece(i, j) {
                    sum += area(&piece).abs();
                }
            }
        }
        let enclosed = area(&field.coast()[0]).abs();
        assert!((sum - enclosed).abs() < 1.0, "{sum} {enclosed}");
    }

    #[test]
    fn a_ferry_keeps_a_narrow_strait_open_that_the_roads_would_close() {
        // Two coasts 3 km apart: too close to stay apart on the roads alone.
        let mut lines = loop_of_road(0.0, 0.0, 10_000.0, 10_000.0);
        lines.extend(loop_of_road(13_000.0, 0.0, 23_000.0, 10_000.0));
        let closed = Land::from_lines(&lines, &[], &LandSettings::default()).unwrap();
        assert!(land_at(&closed, 11_500.0, 8000.0), "bridged");
        // A ferry from a terminal on one coast, out to sea and back to the other.
        let ferry = vec![vec![
            [10_000.0, 5000.0],
            [11_500.0, 5000.0],
            [11_500.0, 14_000.0],
            [13_000.0, 14_000.0],
            [13_000.0, 5000.0],
        ]];
        let open = Land::from_lines(&lines, &ferry, &LandSettings::default()).unwrap();
        assert!(
            !land_at(&open, 11_500.0, 8000.0),
            "the strait along the ferry"
        );
        assert!(
            land_at(&open, 11_500.0, 1000.0),
            "but not where it does not go"
        );
        assert!(land_at(&open, 5000.0, 5000.0), "and the coasts are land");
    }

    #[test]
    fn a_gulf_that_only_ferries_cross_is_sea_not_a_lake() {
        // A ring of land 40 km across with nothing in it: a lake, unless a ferry crosses it.
        let lines = loop_of_road(0.0, 0.0, 40_000.0, 40_000.0);
        let lake = Land::from_lines(&lines, &[], &LandSettings::default()).unwrap();
        assert!(land_at(&lake, 20_000.0, 20_000.0));
        let ferry = vec![vec![[2000.0, 20_000.0], [38_000.0, 20_000.0]]];
        let gulf = Land::from_lines(&lines, &ferry, &LandSettings::default()).unwrap();
        assert!(!land_at(&gulf, 20_000.0, 30_000.0), "the whole gulf is sea");
        assert!(land_at(&gulf, 20_000.0, 0.0), "its shore is land");
    }

    /// A picture of 400 x 400 pixels of 100 m with its center at `center`, whose
    /// land is where `land(x, z)` says (game meters): the land dark, the sea light,
    /// as the game paints them; as a window over all of it.
    fn picture_of(land: impl Fn(f64, f64) -> bool, center: [f64; 2]) -> crate::Window {
        let mut rgba = Vec::new();
        for pz in 0..400 {
            for px in 0..400 {
                let x = center[0] + (f64::from(px) + 0.5 - 200.0) * 100.0;
                let z = center[1] + (f64::from(pz) + 0.5 - 200.0) * 100.0;
                rgba.extend(if land(x, z) {
                    [51, 51, 51, 255]
                } else {
                    [156, 156, 155, 255]
                });
            }
        }
        let placement = crate::Placement {
            center,
            size_m: [40_000.0, 40_000.0],
        };
        let backdrop = crate::Backdrop::from_rgba(400, 400, rgba, placement).unwrap();
        backdrop
            .window(
                [center[0] - 20_000.0, center[1] - 20_000.0],
                [center[0] + 20_000.0, center[1] + 20_000.0],
                0.0,
            )
            .unwrap()
    }

    #[test]
    fn a_picture_gives_the_land_up_to_its_coast_and_tells_how_far_roads_are_off_it() {
        // The land is a square 20 km wide; the roads run inside it, and one road
        // goes 5 km out of it.
        let picture = picture_of(
            |x, z| (2000.0..22_000.0).contains(&x) && (2000.0..22_000.0).contains(&z),
            [12_000.0, 12_000.0],
        );
        let mut lines = loop_of_road(4000.0, 4000.0, 20_000.0, 20_000.0);
        lines.push(road([12_000.0, 12_000.0], [27_000.0, 12_000.0]));
        let (land, fit) = Land::from_backdrop(&lines, &picture, &LandSettings::default()).unwrap();
        // Between the roads and the coast: land, though no road is near.
        assert!(land_at(&land, 3000.0, 12_000.0));
        // Past the coast, away from roads: sea.
        assert!(!land_at(&land, 24_000.0, 20_000.0));
        // The road that leaves the land is a bridge: it has ground round it only
        // where it is at the coast, and the sea under the rest of it stays.
        assert!(land_at(&land, 22_100.0, 12_000.0), "at the coast");
        assert!(!land_at(&land, 26_000.0, 12_000.0), "over the sea");
        assert!(
            fit.off_land_cells > 0 && fit.off_land_cells < fit.road_cells / 2,
            "{fit:?}"
        );
        assert!((4000.0..5600.0).contains(&fit.off_land_p95_m), "{fit:?}");
        for refine in [1, 4] {
            let exact = LandSettings {
                geo_reach: 0.0,
                refine,
                ..LandSettings::default()
            };
            let (land, _) = Land::from_backdrop(&lines, &picture, &exact).unwrap();
            assert!(land_at(&land, 3000.0, 12_000.0));
            assert!(!land_at(&land, 26_000.0, 12_000.0), "water under the road");
        }
    }

    #[test]
    fn a_road_over_a_strait_leaves_the_strait_open_but_a_road_off_the_coast_keeps_its_ground() {
        // Two lands, 1 km of sea between them (x 12 to 13 km); a road across the
        // strait (a bridge), and a road along the coast 200 m out to sea.
        let picture = picture_of(
            |x, z| {
                (2000.0..22_000.0).contains(&z)
                    && ((2000.0..12_000.0).contains(&x) || (13_000.0..22_000.0).contains(&x))
            },
            [12_000.0, 12_000.0],
        );
        let mut lines = vec![road([6000.0, 12_000.0], [18_000.0, 12_000.0])];
        lines.push(road([13_200.0, 4000.0], [13_200.0, 8000.0]));
        let (land, _) = Land::from_backdrop(&lines, &picture, &LandSettings::default()).unwrap();
        assert!(land_at(&land, 8000.0, 12_000.0));
        assert!(
            !land_at(&land, 12_500.0, 12_000.0),
            "the strait under the bridge"
        );
        assert!(
            land_at(&land, 13_200.0, 6000.0),
            "the road that sits 200 m out to sea"
        );
    }

    #[test]
    fn a_sea_inside_the_picture_stays_sea_when_no_road_is_near() {
        // Land 30 km square with a sea 10 km square in it, roads round the outside.
        let picture = picture_of(
            |x, z| {
                let inside = |v: f64| (2000.0..32_000.0).contains(&v);
                let hole = |v: f64| (12_000.0..22_000.0).contains(&v);
                inside(x) && inside(z) && !(hole(x) && hole(z))
            },
            [17_000.0, 17_000.0],
        );
        let lines = loop_of_road(4000.0, 4000.0, 30_000.0, 30_000.0);
        let (land, _) = Land::from_backdrop(&lines, &picture, &LandSettings::default()).unwrap();
        assert!(!land_at(&land, 17_000.0, 17_000.0), "the sea in the middle");
        assert!(land_at(&land, 8000.0, 17_000.0), "land round it");
    }

    #[test]
    fn the_games_picture_gives_all_its_land_up_to_its_coast_far_past_the_roads_too() {
        use crate::{Backdrop, Placement};
        // A picture of 400 x 400 pixels of 100 m: land in the middle 200 columns,
        // sea (light) either side, as the game paints it.
        let mut rgba = Vec::new();
        for _ in 0..400 {
            for x in 0..400 {
                rgba.extend(if (100..300).contains(&x) {
                    [51, 51, 51, 255]
                } else {
                    [156, 156, 155, 255]
                });
            }
        }
        let placement = Placement {
            center: [0.0, 0.0],
            size_m: [40_000.0, 40_000.0],
        };
        let backdrop = Backdrop::from_rgba(400, 400, rgba, placement).unwrap();
        let lines = loop_of_road(-5000.0, -5000.0, 5000.0, 5000.0);
        let window = backdrop
            .window([-5000.0, -5000.0], [5000.0, 5000.0], 1.0e7)
            .unwrap();
        let (land, fit) = Land::from_backdrop(&lines, &window, &LandSettings::default()).unwrap();
        assert!(land_at(&land, 0.0, 0.0));
        assert!(
            land_at(&land, 8000.0, 0.0),
            "the picture's land beside the roads"
        );
        assert!(!land_at(&land, 12_000.0, 0.0), "the picture's sea");
        assert!(land_at(&land, 0.0, -18_000.0), "land far from every road");
        assert!(land_at(&land, 0.0, 18_000.0), "land far from every road");
        assert!(
            !land_at(&land, 12_000.0, -18_000.0),
            "the picture's sea, far off"
        );
        assert!(
            !land_at(&land, 0.0, -30_000.0),
            "past the picture there is none"
        );
        assert_eq!(fit.off_land_cells, 0);
    }
}
