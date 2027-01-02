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

use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::backdrop::Window;
use crate::contour::SECTOR_M;
use crate::vtiler::Line;
use crate::world::WorldLand;

/// The side of a land cell in meters (a divisor of the sector).
pub const LAND_CELL_M: f64 = 250.0;

/// The largest grid, in cells.
const MAX_CELLS: usize = 40_000_000;

/// How far inside the picture's edge its coast starts to turn into the coast of
/// the real world, in meters: the two are a little apart, and the coast has no
/// step where one follows the other.
const WORLD_BLEND_M: f64 = 8000.0;

/// Built-up ground: this much of it (see [`Built`]) in a cell and the eight round it
/// makes land of the sea.
const TOWN: f32 = 4.0;
/// The most one place counts for, so that it takes some more to make a town of a pier.
const TOWN_MOST: f32 = 4.0;
/// How far from a road built-up ground may be to count, in meters.
const TOWN_ROAD_M: f64 = 500.0;

/// Something built on the ground: a sign that there is land, where the picture has sea.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Built {
    pub position: [f64; 2],
    /// How much it tells: 1 for a building, and 1 for each hectare of paved ground.
    pub weight: f32,
}

/// A box on the plane, `(low, high)` corners in game meters.
pub type Box2 = ([f64; 2], [f64; 2]);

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
    /// The cells that are sea on the picture and land here, for a road or a town at its
    /// coast, by their place from the middle of the map.
    filled: HashSet<[i32; 2]>,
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
    /// Whether there is room for the land of a box in cells of `cell` meters.
    #[must_use]
    pub fn has_room_for((lo, hi): Box2, cell: f64) -> bool {
        grid_for(lo, hi, cell, 1).is_some()
    }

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
            filled: HashSet::new(),
        })
    }

    /// The land from the picture the game draws under its map, with optional land
    /// round the roads in case the picture is a little off. The picture goes on
    /// past where the map ends (Africa, Russia), and so does the land. How well the
    /// roads and the picture agree is told in the [`GeoFit`].
    ///
    /// A town the picture has in the sea gets ground, by what is `built` there; a bridge
    /// or a tunnel has next to nothing built along it and stays over the sea.
    ///
    /// With a `world` the land does not stop where the picture does, at the edge of
    /// the box given with it: near it the picture's coast turns into the coast of
    /// the world, which goes on to the edge of the grid.
    #[must_use]
    pub fn from_backdrop(
        lines: &[Line],
        picture: &Window,
        settings: &LandSettings,
        world: Option<(&WorldLand, Box2)>,
        built: &[Built],
    ) -> Option<(Self, GeoFit)> {
        // Which cells of a grid the picture covers with land.
        let pictured = |origin: [f64; 2], cell: f64, nx: usize, nz: usize| -> Vec<bool> {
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
        let edge = world.map(|(world, trusted)| {
            let real = pictured(origin, cell, nx, nz);
            PictureEdge::new(world, trusted, &real, origin, cell, (nx, nz))
        });
        let real_at = |origin: [f64; 2], cell: f64, nx: usize, nz: usize| -> Vec<bool> {
            let mut mask = pictured(origin, cell, nx, nz);
            if let Some(edge) = &edge {
                edge.extend(&mut mask, origin, cell, (nx, nz));
            }
            mask
        };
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

        // Only the roads at the picture's coast give land round them: a road over the
        // sea (a bridge) leaves the strait it crosses open. What is built off the coast
        // gives the rest.
        let ground = (settings.geo_reach > 0.0).then(|| {
            let attach = settings.geo_attach / cell;
            let attached: Vec<bool> = marks
                .iter()
                .zip(&from_real)
                .map(|(m, d)| *m && *d <= attach * attach + 1e-9)
                .collect();
            let by_marks = within(&attached, nx, nz, settings.geo_reach / cell);
            let coast: Vec<bool> = real.iter().zip(&by_marks).map(|(r, m)| *r || *m).collect();
            let towns = town_ground(&coast, &marks, built, origin, cell, (nx, nz));
            (by_marks, towns)
        });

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
        let mut filled = HashSet::new();
        if let Some((by_marks, towns)) = ground {
            let first = origin.map(|v| (v / cell_fine).round() as i32);
            for (k, land) in mask.iter_mut().enumerate().filter(|(_, land)| !**land) {
                let (i, j) = (k % nx_fine, k / nx_fine);
                let at = |n: usize| (n as f64 + 0.5) / refine as f64 - 0.5;
                *land = by_marks[(j / refine) * nx + i / refine]
                    || towns
                        .as_ref()
                        .is_some_and(|towns| between(towns, (nx, nz), at(i), at(j)) >= 0.5);
                if *land {
                    filled.insert([first[0] + i as i32, first[1] + j as i32]);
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
                filled,
            },
            fit,
        ))
    }

    /// The land of the world in cells of `cell` meters, or `None` if it has none
    /// or is too big for a grid.
    #[must_use]
    pub fn from_world(world: &WorldLand, cell: f64) -> Option<Self> {
        let (lo, hi) = world.bounds()?;
        let (origin, cell, nx, nz) = grid_for(lo, hi, cell, 1)?;
        Some(Self {
            origin,
            cell,
            nx,
            nz,
            mask: world.cells(origin, cell, nx, nz),
            filled: HashSet::new(),
        })
    }

    /// All the land of a picture, in cells of `cell` meters or as much larger ones as there is
    /// room for.
    #[must_use]
    pub fn from_picture(picture: &Window, cell: f64) -> Option<Self> {
        let (lo, hi) = picture.bounds();
        let cells = std::iter::successors(Some(cell), |cell| Some(cell * 2.0));
        let mut fitting = (cells.take_while(|cell| *cell <= SECTOR_M))
            .filter_map(|cell| grid_for(lo, hi, cell, 1));
        let (origin, cell, nx, nz) = fitting.next()?;
        let at = |k: usize, n: usize| origin[k] + (n as f64 + 0.5) * cell;
        let mask = (0..nx * nz)
            .map(|k| picture.cover_at(at(0, k % nx), at(1, k / nx)) >= 0.5)
            .collect();
        Some(Self {
            origin,
            cell,
            nx,
            nz,
            mask,
            filled: HashSet::new(),
        })
    }

    /// This land with that of `other` added to it, such as the island of a map apart
    /// from the world. The grid grows to hold it if it may (`grow`) and that fits;
    /// what lies outside the grid is left out.
    #[must_use]
    pub fn with(mut self, other: &Self, grow: bool) -> Self {
        let Some((lo, hi)) = other.land_bounds() else {
            return self;
        };
        let (own_lo, own_hi) = self.inner_box();
        let holds = (0..2).all(|k| own_lo[k] <= lo[k] && hi[k] <= own_hi[k]);
        if grow && !holds {
            self = self.grown((
                [0, 1].map(|k| own_lo[k].min(lo[k])),
                [0, 1].map(|k| own_hi[k].max(hi[k])),
            ));
        }
        let cells = |v: f64, k: usize, most: usize| {
            ((v - self.origin[k]) / self.cell).clamp(0.0, most as f64) as usize
        };
        for j in cells(lo[1], 1, self.nz)..cells(hi[1], 1, self.nz) {
            let z = self.origin[1] + (j as f64 + 0.5) * self.cell;
            for i in cells(lo[0], 0, self.nx)..cells(hi[0], 0, self.nx) {
                let x = self.origin[0] + (i as f64 + 0.5) * self.cell;
                if other.holds(x, z) {
                    self.mask[j * self.nx + i] = true;
                }
            }
        }
        self
    }

    /// Whether the place is on land.
    #[must_use]
    pub fn holds(&self, x: f64, z: f64) -> bool {
        let i = ((x - self.origin[0]) / self.cell).floor();
        let j = ((z - self.origin[1]) / self.cell).floor();
        i >= 0.0
            && j >= 0.0
            && (i as usize) < self.nx
            && (j as usize) < self.nz
            && self.mask[j as usize * self.nx + i as usize]
    }

    /// Whether the place is land here and sea on the picture.
    #[must_use]
    pub fn is_filled(&self, x: f64, z: f64) -> bool {
        let cell = [x, z].map(|v| (v / self.cell).floor() as i32);
        self.filled.contains(&cell)
    }

    /// The same land on a grid that holds the box with a sector of sea round it, or
    /// as it is if that is too big.
    fn grown(self, (lo, hi): Box2) -> Self {
        // A corner on a sector line is inside the box, not in the next sector.
        let inside = [hi[0] - self.cell / 2.0, hi[1] - self.cell / 2.0];
        let Some((origin, cell, nx, nz)) = grid_for(lo, inside, self.cell, 1) else {
            return self;
        };
        let by = [0, 1].map(|k| ((self.origin[k] - origin[k]) / cell).round() as usize);
        let mut mask = vec![false; nx * nz];
        for (j, row) in self.mask.chunks_exact(self.nx).enumerate() {
            let at = (j + by[1]) * nx + by[0];
            mask[at..at + self.nx].copy_from_slice(row);
        }
        Self {
            origin,
            cell,
            nx,
            nz,
            mask,
            filled: self.filled,
        }
    }

    /// The grid without the sector at its border, `(low, high)` in game meters:
    /// its corners are sector corners, and land read from a coarser field is not
    /// bent there by the end of the grid.
    #[must_use]
    pub fn inner_box(&self) -> Box2 {
        let size = [self.nx as f64 * self.cell, self.nz as f64 * self.cell];
        (
            self.origin.map(|v| v + SECTOR_M),
            [0, 1].map(|k| self.origin[k] + size[k] - SECTOR_M),
        )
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
            filled: HashSet::new(),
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
            filled: HashSet::new(),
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
            part: None,
        }
    }
}

/// The value at `(x, z)`, in cells from the middle of the first, from the four cells
/// nearest to it.
fn between(values: &[f32], (nx, nz): (usize, usize), x: f64, z: f64) -> f32 {
    let at = |v: f64, n: usize| {
        let v = v.clamp(0.0, (n - 1) as f64);
        let low = (v.floor() as usize).min(n.saturating_sub(2));
        (low, (low + 1).min(n - 1), (v - low as f64) as f32)
    };
    let ((i0, i1, u), (j0, j1, w)) = (at(x, nx), at(z, nz));
    let of = |i: usize, j: usize| values[j * nx + i];
    (of(i0, j0) * (1.0 - u) + of(i1, j0) * u) * (1.0 - w)
        + (of(i0, j1) * (1.0 - u) + of(i1, j1) * u) * w
}

/// The ground of towns that `real` has in the sea, 1 where there is some, or `None`
/// if there are none. `marks` are the cells that roads cross. The ground grows from the
/// coast and never cuts the sea in two: a strait or a gulf with a town on it stays open.
fn town_ground(
    real: &[bool],
    marks: &[bool],
    built: &[Built],
    origin: [f64; 2],
    cell: f64,
    (nx, nz): (usize, usize),
) -> Option<Vec<f32>> {
    let mut weight = vec![0.0_f32; nx * nz];
    for b in built {
        let [i, j] = [0, 1].map(|k| ((b.position[k] - origin[k]) / cell).floor());
        if i >= 0.0 && j >= 0.0 && i < nx as f64 && j < nz as f64 {
            weight[j as usize * nx + i as usize] += b.weight.clamp(0.0, TOWN_MOST);
        }
    }
    let by_road = within(marks, nx, nz, TOWN_ROAD_M / cell);
    let town: Vec<bool> = (0..nx * nz)
        .map(|k| {
            if real[k] || !by_road[k] || !(marks[k] || weight[k] > 0.0) {
                return false;
            }
            let (i, j) = (k % nx, k / nx);
            let around: f32 = (j.saturating_sub(1)..(j + 2).min(nz))
                .flat_map(|j| &weight[j * nx + i.saturating_sub(1)..j * nx + (i + 2).min(nx)])
                .sum();
            around >= TOWN
        })
        .collect();
    if !town.contains(&true) {
        return None;
    }
    // A cell of ground round it, and no slits of sea in it or between it and the coast.
    let ground = within(&town, nx, nz, 1.0);
    let sea_to_be: Vec<bool> = within(
        &ground
            .iter()
            .zip(real)
            .map(|(g, r)| *g || *r)
            .collect::<Vec<_>>(),
        nx,
        nz,
        1.0,
    )
    .iter()
    .map(|land| !land)
    .collect();
    let sea = within(&sea_to_be, nx, nz, 1.0);
    let from_town = distance_squared(&town, nx, nz);
    let wanted: Vec<bool> = (0..nx * nz)
        .map(|k| !real[k] && (ground[k] || (from_town[k] <= 4.0 && !sea[k])))
        .collect();

    // Nearest to the town first, each cell next to land there is; then the towns with
    // no land near, as islands.
    let mut land = real.to_vec();
    let mut queue = BinaryHeap::new();
    let push = |queue: &mut BinaryHeap<_>, land: &[bool], k: usize| {
        if wanted[k] && !land[k] {
            queue.push(Reverse((from_town[k] as u32, k)));
        }
    };
    let beside = |k: usize| {
        let (i, j) = (k % nx, k / nx);
        [
            (i > 0).then(|| k - 1),
            (i + 1 < nx).then(|| k + 1),
            (j > 0).then(|| k - nx),
            (j + 1 < nz).then(|| k + nx),
        ]
        .into_iter()
        .flatten()
    };
    for k in (0..nx * nz).filter(|k| wanted[*k]) {
        if beside(k).any(|n| land[n]) {
            push(&mut queue, &land, k);
        }
    }
    let mut islands = (0..nx * nz).filter(|k| town[*k]);
    loop {
        while let Some(Reverse((_, k))) = queue.pop() {
            if !land[k] && !cuts_sea(&land, (nx, nz), k) {
                land[k] = true;
                beside(k).for_each(|n| push(&mut queue, &land, n));
            }
        }
        let Some(k) = islands.find(|k| !land[*k] && !beside(*k).any(|n| land[n])) else {
            break;
        };
        push(&mut queue, &land, k);
    }
    Some(
        land.iter()
            .zip(real)
            .map(|(land, real)| f32::from(*land && !real))
            .collect(),
    )
}

/// Whether the sea round the cell `k` falls into parts that only `k` joins.
fn cuts_sea(land: &[bool], (nx, nz): (usize, usize), k: usize) -> bool {
    // The eight cells round it in order, sides at the even places.
    const ROUND: [(i64, i64); 8] = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    let (i, j) = ((k % nx) as i64, (k / nx) as i64);
    let sea = ROUND.map(|(di, dj)| {
        let (i, j) = (i + di, j + dj);
        i < 0 || j < 0 || i >= nx as i64 || j >= nz as i64 || !land[j as usize * nx + i as usize]
    });
    let sides = (0..8).step_by(2).filter(|n| sea[*n]).count();
    // Sides with sea all the way to the next one are of the same part.
    let joined = (0..8)
        .step_by(2)
        .filter(|n| sea[*n] && sea[n + 1] && sea[(n + 2) % 8])
        .count();
    sides > joined + 1
}

/// Where the picture ends and the land of the world goes on.
struct PictureEdge<'a> {
    world: &'a WorldLand,
    picture: Box2,
    origin: [f64; 2],
    cell: f64,
    nx: usize,
    nz: usize,
    /// How far each cell is from the coast in cells, above 0 on land: of the
    /// picture and of the world, mixed by how near the edge is.
    depth: Vec<f32>,
}

impl<'a> PictureEdge<'a> {
    fn new(
        world: &'a WorldLand,
        picture: Box2,
        pictured: &[bool],
        origin: [f64; 2],
        cell: f64,
        (nx, nz): (usize, usize),
    ) -> Self {
        let mut edge = Self {
            world,
            picture,
            origin,
            cell,
            nx,
            nz,
            depth: Vec::new(),
        };
        let real = world.cells(origin, cell, nx, nz);
        let share: Vec<f64> = (0..nx * nz)
            .map(|k| edge.world_share(edge.middle(k)))
            .collect();
        // Past the edge the picture has the land of the world, or its own land
        // would seem to have a coast along the edge.
        let drawn: Vec<bool> = (0..nx * nz)
            .map(|k| {
                if share[k] >= 1.0 {
                    real[k]
                } else {
                    pictured[k]
                }
            })
            .collect();
        let depth = |land: &[bool]| -> Vec<f64> {
            let sea: Vec<bool> = land.iter().map(|c| !c).collect();
            distance_squared(&sea, nx, nz)
                .iter()
                .zip(distance_squared(land, nx, nz))
                .map(|(to_sea, to_land)| to_sea.sqrt() - to_land.sqrt())
                .collect()
        };
        let (of_picture, of_world) = (depth(&drawn), depth(&real));
        edge.depth = (0..nx * nz)
            .map(|k| (of_picture[k] * (1.0 - share[k]) + of_world[k] * share[k]) as f32)
            .collect();
        edge
    }

    fn middle(&self, k: usize) -> [f64; 2] {
        [
            self.origin[0] + ((k % self.nx) as f64 + 0.5) * self.cell,
            self.origin[1] + ((k / self.nx) as f64 + 0.5) * self.cell,
        ]
    }

    /// How much of the coast at a place is the world's: 0 well inside the
    /// picture, 1 past its edge.
    fn world_share(&self, p: [f64; 2]) -> f64 {
        let (lo, hi) = self.picture;
        let inside = (0..2)
            .map(|k| (p[k] - lo[k]).min(hi[k] - p[k]))
            .fold(f64::MAX, f64::min);
        (1.0 - inside / WORLD_BLEND_M).clamp(0.0, 1.0)
    }

    /// The mixed depth at a place, from the four cells nearest to it.
    fn depth_at(&self, p: [f64; 2]) -> f32 {
        let at = |axis: usize| (p[axis] - self.origin[axis]) / self.cell - 0.5;
        between(&self.depth, (self.nx, self.nz), at(0), at(1))
    }

    /// Puts the world into a mask of the picture, on any grid over the same ground.
    fn extend(&self, mask: &mut [bool], origin: [f64; 2], cell: f64, (nx, nz): (usize, usize)) {
        let real = self.world.cells(origin, cell, nx, nz);
        for (k, land) in mask.iter_mut().enumerate() {
            let p = [
                origin[0] + ((k % nx) as f64 + 0.5) * cell,
                origin[1] + ((k / nx) as f64 + 0.5) * cell,
            ];
            let share = self.world_share(p);
            if share >= 1.0 {
                *land = real[k];
            } else if share > 0.0 {
                *land = self.depth_at(p) > 0.0;
            }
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
    debug_assert_eq!(mask.len(), nx * nz);
    let mut d: Vec<f64> = mask.iter().map(|m| if *m { 0.0 } else { FAR }).collect();
    let distances = |line: &mut [f64]| {
        let from = line.to_vec();
        let (mut v, mut z) = (vec![0_usize; from.len()], vec![0.0_f64; from.len() + 1]);
        distance_line(&from, line, &mut v, &mut z);
    };
    each_column(&mut d, nx, distances);
    each_row(&mut d, nx, distances);
    d
}

/// Changes each row of a grid `nx` wide, on all cores.
fn each_row<T: Send>(values: &mut [T], nx: usize, change: impl Fn(&mut [T]) + Send + Sync) {
    if nx > 0 {
        values.par_chunks_mut(nx).for_each(change);
    }
}

/// Changes each column of a grid `nx` wide, on all cores.
fn each_column<T: Copy + Default + Send + Sync>(
    values: &mut [T],
    nx: usize,
    change: impl Fn(&mut [T]) + Sync,
) {
    if nx == 0 || values.is_empty() {
        return;
    }
    let nz = values.len() / nx;
    let mut columns = vec![T::default(); values.len()];
    let from = &*values;
    columns
        .par_chunks_mut(nz)
        .enumerate()
        .for_each(|(i, column)| {
            for (j, value) in column.iter_mut().enumerate() {
                *value = from[j * nx + i];
            }
            change(column);
        });
    values.par_chunks_mut(nx).enumerate().for_each(|(j, row)| {
        for (i, value) in row.iter_mut().enumerate() {
            *value = columns[i * nz + j];
        }
    });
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

/// How far a smooth coast looks round each corner, in cells: a bell of this deviation.
const SMOOTH_CELLS: f64 = 2.0;
/// The same on land or water so narrow that no square of [`NARROW_CORNERS`] corners fits
/// in it: more would draw it to a line.
const SMOOTH_NARROW_CELLS: f64 = 0.8;
const NARROW_CORNERS: usize = 4;
/// Fewer corners than this on the end of something broad are the tip of a cape or of a
/// bay, which may get rounder.
const NARROW_LEAST: usize = 8;
/// How much the nearness to a narrow place counts: at this, a single corner of one is
/// felt some three cells away.
const NARROW_REACH: f32 = 25.0;
/// How far from one half a value is kept, so that a corner lies on its side of the coast.
const SMOOTH_MARGIN: f32 = 0.002;

/// The values with each replaced by the mean of those round it, weighted by a bell of
/// `sigma` cells: three running means along each axis. The edge goes on as it is.
fn blurred(values: &[f32], nx: usize, sigma: f64) -> Vec<f32> {
    let half = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as isize;
    let blur = |out: &mut [f32]| {
        let count = out.len() as isize;
        for _ in 0..3 {
            let line = out.to_vec();
            let at = |k: isize| f64::from(line[k.clamp(0, count - 1) as usize]);
            let mut sum: f64 = (-half..=half).map(at).sum();
            for (value, k) in out.iter_mut().zip(0..) {
                *value = (sum / (2 * half + 1) as f64) as f32;
                sum += at(k + half + 1) - at(k - half);
            }
        }
    };
    let mut out = values.to_vec();
    each_row(&mut out, nx, blur);
    each_column(&mut out, nx, blur);
    out
}

/// The corners of `mask` that no square of `side` corners inside it covers.
fn narrow(mask: &[bool], (nx, nz): (usize, usize), side: usize) -> Vec<bool> {
    // Where such a square begins, and then the corners of all of them, by axis.
    let mut fits = mask.to_vec();
    let begins = |line: &mut [bool]| {
        for k in 0..line.len() {
            line[k] = (k..k + side).all(|k| k < line.len() && line[k]);
        }
    };
    each_row(&mut fits, nx, begins);
    each_column(&mut fits, nx, begins);
    let covers = |line: &mut [bool]| {
        for k in (0..line.len()).rev() {
            line[k] = (k.saturating_sub(side - 1)..=k).any(|k| line[k]);
        }
    };
    each_row(&mut fits, nx, covers);
    each_column(&mut fits, nx, covers);
    let mut narrow: Vec<bool> = mask
        .iter()
        .zip(&fits)
        .map(|(is, fits)| *is && !fits)
        .collect();
    drop_tips(&mut narrow, &fits, (nx, nz));
    narrow
}

/// Takes the pieces of `narrow` away that are small and touch the `broad` corners.
fn drop_tips(narrow: &mut [bool], broad: &[bool], (nx, nz): (usize, usize)) {
    let mut seen = vec![false; narrow.len()];
    let mut piece = Vec::new();
    for first in 0..narrow.len() {
        if !narrow[first] || seen[first] {
            continue;
        }
        piece.clear();
        piece.push(first);
        seen[first] = true;
        let (mut touches, mut next) = (false, 0);
        while let Some(&at) = piece.get(next) {
            next += 1;
            let (i, j) = (at % nx, at / nx);
            for j in j.saturating_sub(1)..=(j + 1).min(nz - 1) {
                for i in i.saturating_sub(1)..=(i + 1).min(nx - 1) {
                    let beside = j * nx + i;
                    touches |= broad[beside];
                    if narrow[beside] && !seen[beside] {
                        seen[beside] = true;
                        piece.push(beside);
                    }
                }
            }
        }
        if touches && piece.len() < NARROW_LEAST {
            for at in &piece {
                narrow[*at] = false;
            }
        }
    }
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
    /// The part of it that is drawn, or `None` for all.
    part: Option<Part>,
}

/// The cells of a field that lie in a box, or all but those: first column and
/// row, and the column and row after the last.
#[derive(Clone, Copy, Debug)]
struct Part {
    low: [usize; 2],
    high: [usize; 2],
    within: bool,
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
    /// Draws only the cells inside the box, or with `within` false only those
    /// outside it, so that two fields can share the ground with no seam and no
    /// overlap. The box's corners are to be sector corners. A coast that crosses
    /// its border is cut there and is an open line.
    #[must_use]
    pub fn only(mut self, (lo, hi): Box2, within: bool) -> Self {
        let most = [self.nx, self.nz];
        let at = |v: f64, k: usize| {
            ((v - self.origin[k]) / self.spacing)
                .round()
                .clamp(0.0, most[k] as f64) as usize
        };
        self.part = Some(Part {
            low: [at(lo[0], 0), at(lo[1], 1)],
            high: [at(hi[0], 0), at(hi[1], 1)],
            within,
        });
        self
    }

    /// The same coast without the steps of the grid. No island goes and no strait closes:
    /// a corner changes sides only where that joins and parts nothing.
    #[must_use]
    pub fn smooth(mut self) -> Self {
        let (width, height) = (self.nx + 1, self.nz + 1);
        let size = (width, height);
        let sea: Vec<bool> = self.inside.iter().map(|land| !land).collect();
        let mut near_narrow: Vec<f32> = narrow(&self.inside, size, NARROW_CORNERS)
            .into_iter()
            .zip(narrow(&sea, size, NARROW_CORNERS))
            .map(|(land, sea)| if land || sea { 1.0 } else { 0.0 })
            .collect();
        // Not only there but round it too, and less and less away from it.
        near_narrow = blurred(&near_narrow, width, SMOOTH_CELLS);
        let mut values = blurred(&self.values, width, SMOOTH_CELLS);
        let little = blurred(&self.values, width, SMOOTH_NARROW_CELLS);
        for ((value, little), near) in values.iter_mut().zip(little).zip(&mut near_narrow) {
            *near = (*near * NARROW_REACH).min(1.0);
            *value += (little - *value) * *near;
        }
        // Twice, since a corner may have to wait for the one beside it.
        for _ in 0..2 {
            for j in 1..self.nz {
                for i in 1..self.nx {
                    let at = j * width + i;
                    let land = values[at] >= 0.5;
                    if land != self.inside[at] && near_narrow[at] < 1.0 && self.may_change(i, j) {
                        self.inside[at] = land;
                    }
                }
            }
        }
        for (value, land) in values.iter_mut().zip(&self.inside) {
            *value = if *land {
                value.max(0.5 + SMOOTH_MARGIN)
            } else {
                value.min(0.5 - SMOOTH_MARGIN)
            };
        }
        self.values = values;
        self
    }

    /// Whether a place is on the land side of the coast.
    #[must_use]
    pub fn holds(&self, x: f64, z: f64) -> bool {
        let at = [
            (x - self.origin[0]) / self.spacing,
            (z - self.origin[1]) / self.spacing,
        ];
        let size = (self.nx + 1, self.nz + 1);
        let inside = |v: f64, n: usize| (0.0..=n as f64).contains(&v);
        inside(at[0], self.nx)
            && inside(at[1], self.nz)
            && between(&self.values, size, at[0], at[1]) >= 0.5
    }

    /// Whether the corner `(i, j)`, not on the edge of the grid, can change sides with
    /// as many pieces of land and of sea as before. Land goes on over a cell's diagonal
    /// and the sea does not (see `walk`); this is Yokoi's connectivity number for that.
    fn may_change(&self, i: usize, j: usize) -> bool {
        let sea = [
            (i + 1, j),
            (i + 1, j - 1),
            (i, j - 1),
            (i - 1, j - 1),
            (i - 1, j),
            (i - 1, j + 1),
            (i, j + 1),
            (i + 1, j + 1),
        ]
        .map(|(i, j)| u8::from(!self.is_land(i, j)));
        let number: u8 = (0..8)
            .step_by(2)
            .map(|k| sea[k] - sea[k] * sea[k + 1] * sea[(k + 2) % 8])
            .sum();
        number == 1
    }

    /// Whether the square of `size` cells from the cell `(i, j)` is drawn, or
    /// `None` if only a part of it is.
    #[must_use]
    pub fn draws(&self, i: usize, j: usize, size: usize) -> Option<bool> {
        let Some(part) = self.part else {
            return Some(true);
        };
        let from = [i, j];
        if (0..2).all(|k| from[k] >= part.low[k] && from[k] + size <= part.high[k]) {
            Some(part.within)
        } else if (0..2).any(|k| from[k] + size <= part.low[k] || from[k] >= part.high[k]) {
            Some(!part.within)
        } else {
            None
        }
    }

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

    /// The sea part of the cell `(i, j)`, which the coast crosses: what
    /// [`piece`](Self::piece) leaves of it, with the same points on the coast.
    #[must_use]
    pub fn sea_pieces(&self, i: usize, j: usize) -> Vec<Vec<[f64; 2]>> {
        let land = self.corners(i, j);
        let at = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
        let leaves = (0..4).filter(|&k| land[k] && !land[(k + 1) % 4]);
        leaves
            .map(|k| {
                let mut ring = vec![self.crossing(at[k], at[(k + 1) % 4]).1];
                // There is land to come to: at the latest the corner it began at.
                let mut m = (k + 1) % 4;
                while !land[m] {
                    ring.push(self.corner_position(at[m].0, at[m].1));
                    m = (m + 1) % 4;
                }
                ring.push(self.crossing(at[(m + 3) % 4], at[m]).1);
                ring
            })
            .collect()
    }

    /// The coast as closed rings (the first point repeated at the end), every
    /// one with the land on the same side of its walk. Where only a part of the
    /// field is drawn, the coast that leaves it is an open line.
    #[must_use]
    pub fn coast(&self) -> Vec<Vec<[f64; 2]>> {
        let mut cuts: Vec<Cut> = Vec::new();
        for j in 0..self.nz {
            for i in 0..self.nx {
                let land = self.corners(i, j);
                if land.iter().all(|c| *c)
                    || !land.iter().any(|c| *c)
                    || self.draws(i, j, 1) != Some(true)
                {
                    continue;
                }
                if let Some((_, found)) = self.walk(i, j) {
                    cuts.extend(found);
                }
            }
        }
        let by_start: HashMap<u64, usize> =
            cuts.iter().enumerate().map(|(n, c)| (c.from, n)).collect();
        // The open lines first, each from its start, then the rings.
        let ends: HashSet<u64> = cuts.iter().map(|c| c.to).collect();
        let (mut order, closed): (Vec<usize>, Vec<usize>) =
            (0..cuts.len()).partition(|&n| !ends.contains(&cuts[n].from));
        order.extend(closed);
        let mut used = vec![false; cuts.len()];
        let mut rings = Vec::new();
        for first in order {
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
            let closed = ring.first() == ring.last();
            if ring.len() >= if closed { 4 } else { 2 } {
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
    use crate::{Backdrop, Placement};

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
    fn rows_and_columns_of_a_grid_change_in_place() {
        // Three wide and two high; every line gets its own running sum.
        let sums = |line: &mut [i32]| {
            for k in 1..line.len() {
                line[k] += line[k - 1];
            }
        };
        let mut grid = [1, 2, 3, 4, 5, 6];
        each_row(&mut grid, 3, sums);
        assert_eq!(grid, [1, 3, 6, 4, 9, 15]);
        each_column(&mut grid, 3, sums);
        assert_eq!(grid, [1, 3, 6, 5, 12, 21]);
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
    fn a_map_apart_from_the_world_gets_land_and_the_grid_grows_only_if_it_may() {
        let settings = LandSettings::default();
        let land = |lines: &[Line]| Land::from_lines(lines, &[], &settings).unwrap();
        let world = land(&loop_of_road(0.0, 0.0, 20_000.0, 20_000.0));
        let island = land(&loop_of_road(-90_000.0, 70_000.0, -88_000.0, 72_000.0));
        let both = world.clone().with(&island, true);
        assert_eq!(both.land_cells(), world.land_cells() + island.land_cells());
        assert!(land_at(&both, 10_000.0, 10_000.0) && land_at(&both, -89_000.0, 71_000.0));
        assert!(!land_at(&both, -40_000.0, 40_000.0));
        let (lo, hi) = both.inner_box();
        assert!(lo[0] <= -91_000.0 && hi[1] >= 73_000.0, "{lo:?} {hi:?}");
        // The grid of the world stays as it is where it may not grow, or has room.
        assert_eq!(world.clone().with(&island, false).mask, world.mask);
        let near = land(&loop_of_road(24_000.0, 0.0, 24_100.0, 100.0));
        let same = both.clone().with(&near, false);
        assert_eq!((same.nx, same.nz), (both.nx, both.nz));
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

    /// How sharply a line turns at its points, in degrees: the most, and the mean.
    fn turns(ring: &[[f64; 2]]) -> (f64, f64) {
        let found: Vec<f64> = ring
            .windows(3)
            .map(|p| {
                let way = |a: [f64; 2], b: [f64; 2]| (b[1] - a[1]).atan2(b[0] - a[0]);
                let turn = (way(p[1], p[2]) - way(p[0], p[1])).to_degrees();
                (turn + 540.0).rem_euclid(360.0) - 180.0
            })
            .map(f64::abs)
            .collect();
        let sum: f64 = found.iter().sum();
        (
            found.iter().copied().fold(0.0, f64::max),
            sum / found.len() as f64,
        )
    }

    fn round_island(n: usize, radius: f64) -> Land {
        let middle = n as f64 / 2.0;
        let mask = (0..n * n)
            .map(|k| {
                let (i, j) = ((k % n) as f64 + 0.5, (k / n) as f64 + 0.5);
                (i - middle).hypot(j - middle) < radius
            })
            .collect();
        Land::from_mask([0.0, 0.0], 100.0, n, n, mask)
    }

    #[test]
    fn a_smooth_coast_has_no_steps_and_keeps_its_place() {
        let field = round_island(64, 20.0).field(1);
        let (steps, smooth) = (field.coast(), field.smooth().coast());
        assert_eq!((steps.len(), smooth.len()), (1, 1));
        let (before, after) = (turns(&steps[0]), turns(&smooth[0]));
        assert!(before.0 > 40.0, "{before:?}");
        assert!(after.0 < 15.0, "{after:?}");
        assert!(after.1 < before.1 / 3.0, "{after:?} {before:?}");
        for p in &smooth[0] {
            let radius = (p[0] - 3200.0).hypot(p[1] - 3200.0);
            assert!((1920.0..2050.0).contains(&radius), "{radius}");
        }
    }

    #[test]
    fn a_channel_across_the_land_stays_as_wide_as_it_is() {
        // Two and a half cells wide, on a slant.
        let n = 60;
        let mask = (0..n * n)
            .map(|k| {
                let (i, j) = ((k % n) as f64, (k / n) as f64);
                let channel = (8.0..52.0).contains(&i) && (j - 20.0 - i * 0.3).abs() < 1.3;
                (3.0..57.0).contains(&i) && (3.0..57.0).contains(&j) && !channel
            })
            .collect();
        let field = Land::from_mask([0.0, 0.0], 100.0, n, n, mask).field(1);
        let size = |rings: Vec<Vec<[f64; 2]>>| {
            let areas = rings.iter().map(|r| area(r).abs());
            areas.fold(f64::MAX, f64::min)
        };
        let before = size(field.coast());
        let after = size(field.smooth().coast());
        assert!((0.8..1.25).contains(&(after / before)), "{before} {after}");
    }

    #[test]
    fn no_island_goes_and_no_strait_closes_when_the_coast_is_smooth() {
        // Two lands with a strait of 2 cells, a lake of 3, an island of 2 and a spit of 2.
        let n = 48;
        let mask = (0..n * n)
            .map(|k| {
                let (i, j) = (k % n, k / n);
                let lake = (30..33).contains(&i) && (20..23).contains(&j);
                let main = (6..42).contains(&i) && (6..30).contains(&j) && !(18..20).contains(&i);
                let spit = (30..32).contains(&i) && (30..40).contains(&j);
                let island = (10..12).contains(&i) && (38..40).contains(&j);
                (main && !lake) || spit || island
            })
            .collect();
        let field = Land::from_mask([0.0, 0.0], 100.0, n, n, mask).field(1);
        let before = field.coast();
        let after = field.smooth().coast();
        assert_eq!(before.len(), 4, "two lands, a lake and an island");
        assert_eq!(after.len(), 4);
        let south = after.iter().flatten().map(|p| p[1]).fold(0.0, f64::max);
        assert!(south > 3800.0, "the spit is as long as it was: {south}");
        let sizes = |rings: &[Vec<[f64; 2]>]| -> Vec<f64> {
            let mut sizes: Vec<f64> = rings.iter().map(|r| area(r).abs()).collect();
            sizes.sort_by(f64::total_cmp);
            sizes
        };
        for (before, after) in sizes(&before).into_iter().zip(sizes(&after)) {
            assert!((0.75..1.3).contains(&(after / before)), "{before} {after}");
        }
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
        let (land, fit) =
            Land::from_backdrop(&lines, &picture, &LandSettings::default(), None, &[]).unwrap();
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
            let (land, _) = Land::from_backdrop(&lines, &picture, &exact, None, &[]).unwrap();
            assert!(land_at(&land, 3000.0, 12_000.0));
            assert!(!land_at(&land, 26_000.0, 12_000.0), "water under the road");
        }
    }

    #[test]
    fn the_worlds_coast_goes_on_from_the_pictures_with_no_coast_where_they_meet() {
        use crate::world::{World, WorldPlacement, WorldProjection};
        // Land south of latitude 50: its coast goes through the picture from west to
        // east. The picture has it 1.5 km too far south.
        let projection = WorldProjection::new(WorldPlacement {
            parallels: [37.0, 65.0],
            origin: [50.0, 15.0],
            offset: [0.0; 2],
            factor: [-1.71570875e-4, 1.729241463e-4],
        })
        .unwrap();
        let square = vec![[0.0, 35.0], [30.0, 35.0], [30.0, 50.0], [0.0, 50.0]];
        let world = World {
            land: vec![vec![square]],
            lakes: vec![],
            borders: vec![],
        }
        .on(&projection);
        let shifted = world.cells([-20_000.0, -21_500.0], 100.0, 400, 400);
        let cell = |v: f64| ((v + 20_000.0) / 100.0) as usize;
        let picture = picture_of(|x, z| shifted[cell(z) * 400 + cell(x)], [0.0, 0.0]);
        let edge = picture.bounds();
        let lines = loop_of_road(-10_000.0, 5000.0, 10_000.0, 15_000.0);
        let settings = LandSettings::default();
        let (land, _) =
            Land::from_backdrop(&lines, &picture, &settings, Some((&world, edge)), &[]).unwrap();
        // The picture's coast in its middle, the world's at its edge and past it.
        assert!(!land_at(&land, 0.0, 1000.0));
        assert!(land_at(&land, 0.0, 2000.0));
        let coast_at = |x: f64| {
            let lon = 15.0 + x / 3750.0;
            projection.project(lon, 50.0)
        };
        let [x, z] = coast_at(20_500.0);
        assert!(!land_at(&land, x, z - 400.0) && land_at(&land, x, z + 400.0));

        let whole = Land::from_world(&world, LAND_CELL_M).unwrap();
        let seam = land.inner_box();
        let inner = land.field(4).only(seam, true);
        let outer = whole.field(1).only(seam, false);
        let (near, far) = (inner.coast(), outer.coast());
        let open = |lines: &[Vec<[f64; 2]>]| -> Vec<[f64; 2]> {
            let open = lines.iter().filter(|l| l.first() != l.last());
            open.flat_map(|l| [l[0], l[l.len() - 1]]).collect()
        };
        // One line inside, one outside, and their ends meet on the seam.
        let (ends, others) = (open(&near), open(&far));
        assert_eq!((near.len(), far.len()), (1, 1));
        assert_eq!((ends.len(), others.len()), (2, 2));
        for end in &ends {
            let gap = others
                .iter()
                .map(|o| (o[0] - end[0]).hypot(o[1] - end[1]))
                .fold(f64::MAX, f64::min);
            assert!(gap < LAND_CELL_M, "{end:?} is {gap} m from {others:?}");
        }
        // No coast but at the shore, however the grids and the picture end.
        for p in &near[0] {
            let z = coast_at(p[0])[1];
            assert!((-600.0..2100.0).contains(&(p[1] - z)), "{p:?}, not {z}");
        }
        // Each keeps to its own ground.
        let inside = |p: [f64; 2]| (0..2).all(|k| p[k] > seam.0[k] && p[k] < seam.1[k]);
        for piece in crate::land_pieces(&inner) {
            assert!(
                piece
                    .ring
                    .iter()
                    .all(|p| (0..2).all(|k| (seam.0[k]..=seam.1[k]).contains(&p[k])))
            );
        }
        let (mut together, mut middle) = (0.0, [0.0; 2]);
        for piece in crate::land_pieces(&outer) {
            for k in 0..2 {
                middle[k] = piece.ring.iter().map(|p| p[k]).sum::<f64>() / piece.ring.len() as f64;
            }
            assert!(!inside(middle), "{:?}", piece.ring);
            together += area(&piece.ring).abs();
        }
        together += crate::land_pieces(&inner)
            .iter()
            .map(|p| area(&p.ring).abs())
            .sum::<f64>();
        let all: f64 = crate::land_pieces(&whole.field(1))
            .iter()
            .map(|p| area(&p.ring).abs())
            .sum();
        // The picture has a strip less, 1.5 km by about 30 km.
        assert!(
            (20.0e6..60.0e6).contains(&(all - together)),
            "{}",
            all - together
        );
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
        let (land, _) =
            Land::from_backdrop(&lines, &picture, &LandSettings::default(), None, &[]).unwrap();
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
    fn a_town_the_picture_has_at_sea_gets_ground_and_a_bridge_does_not() {
        // Land west of x = 10 km; a road goes 8 km out to sea, to a town at its end.
        let picture = picture_of(|x, _| (1000.0..10_000.0).contains(&x), [12_000.0, 12_000.0]);
        let mut lines = loop_of_road(3000.0, 6000.0, 8000.0, 18_000.0);
        lines.push(road([8000.0, 12_000.0], [18_000.0, 12_000.0]));
        let town: Vec<Built> = (0..40)
            .map(|k| Built {
                position: [
                    17_000.0 + f64::from(k % 8) * 150.0,
                    11_600.0 + f64::from(k / 8) * 200.0,
                ],
                weight: 1.0,
            })
            .collect();
        // One house on the bridge, and a lot of them with no road near.
        let mut built = town.clone();
        built.push(Built {
            position: [13_000.0, 12_050.0],
            weight: 1.0,
        });
        built.extend(town.iter().map(|b| Built {
            position: [b.position[0], b.position[1] + 6000.0],
            ..*b
        }));
        let settings = LandSettings::default();
        let (without, _) = Land::from_backdrop(&lines, &picture, &settings, None, &[]).unwrap();
        assert!(!land_at(&without, 17_500.0, 12_000.0));
        let (land, _) = Land::from_backdrop(&lines, &picture, &settings, None, &built).unwrap();
        for b in &town {
            assert!(land_at(&land, b.position[0], b.position[1]), "{b:?}");
        }
        assert!(!land_at(&land, 13_000.0, 12_000.0), "the bridge");
        assert!(!land_at(&land, 17_500.0, 18_000.0), "no road there");
        assert!(!land_at(&land, 17_500.0, 14_000.0), "past the town");
    }

    #[test]
    fn a_town_on_a_strait_does_not_close_it() {
        // A strait 1 km wide at x = 10 to 11 km, with a town on the shore and in it.
        let picture = picture_of(
            |x, _| (1000.0..10_000.0).contains(&x) || (11_000.0..20_000.0).contains(&x),
            [12_000.0, 12_000.0],
        );
        let mut lines = loop_of_road(3000.0, 6000.0, 8000.0, 18_000.0);
        lines.push(road([8000.0, 12_000.0], [10_600.0, 12_000.0]));
        let built: Vec<Built> = (0..60)
            .map(|k| Built {
                position: [
                    10_100.0 + f64::from(k % 4) * 150.0,
                    11_500.0 + f64::from(k / 4) * 80.0,
                ],
                weight: 1.0,
            })
            .collect();
        let settings = LandSettings::default();
        let (land, _) = Land::from_backdrop(&lines, &picture, &settings, None, &built).unwrap();
        assert!(land_at(&land, 10_150.0, 12_000.0), "the town has ground");
        for z in 0..40 {
            let z = 10_000.0 + f64::from(z) * 100.0;
            assert!(
                (0..20).any(|k| !land_at(&land, 10_025.0 + f64::from(k) * 50.0, z)),
                "the strait is closed at z = {z}"
            );
        }
    }

    #[test]
    fn a_cell_that_joins_two_waters_is_not_filled() {
        // Land above and below the middle: a channel. Land on one side: a shore.
        let channel = [true, true, true, false, false, false, true, true, true];
        let shore = [true, true, true, false, false, false, false, false, false];
        let bay = [true, true, true, true, false, false, true, true, true];
        assert!(cuts_sea(&channel, (3, 3), 4));
        assert!(!cuts_sea(&shore, (3, 3), 4));
        assert!(!cuts_sea(&bay, (3, 3), 4));
        assert!(!cuts_sea(&[false; 9], (3, 3), 4));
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
        let (land, _) =
            Land::from_backdrop(&lines, &picture, &LandSettings::default(), None, &[]).unwrap();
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
        let (land, fit) =
            Land::from_backdrop(&lines, &window, &LandSettings::default(), None, &[]).unwrap();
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

    #[test]
    fn a_picture_too_large_for_a_cell_gets_larger_ones() {
        let rgba = (0..400 * 400)
            .flat_map(|k| {
                if k % 400 < 200 {
                    [0, 0, 0, 255]
                } else {
                    [60, 60, 60, 255]
                }
            })
            .collect();
        let placement = Placement {
            center: [0.0; 2],
            size_m: [4_000_000.0; 2],
        };
        let picture = Backdrop::from_rgba(400, 400, rgba, placement).unwrap();
        assert!(!Land::has_room_for(picture.bounds(), 250.0));
        assert!(Land::has_room_for(picture.bounds(), 1000.0));
        let window = picture.window([0.0; 2], [1.0; 2], 1.0e7).unwrap();
        let land = Land::from_picture(&window, 250.0).unwrap();
        assert!(land.cell > 250.0 && land.cell <= 1000.0, "{}", land.cell);
        assert!(land.holds(1.0e6, 0.0) && !land.holds(-1.0e6, 0.0));
    }
}
