//! Made-up hills for the ground the game does not have.
//!
//! The game models its ground along the roads only. What lies between them is an estimate
//! (see [`contour`](crate::contour)), which is smooth: a mountain range with one road
//! through it is a blur beside that road. Here ridges and valleys are added to the
//! estimate, as high as the known ground round them is uneven, so mountains go on as
//! mountains and plains stay plains. They are noise and not a real place, and the known
//! ground is never changed. The same place always gets the same hills.

use rayon::prelude::*;

use crate::contour::{MAX_CELLS, REACH_M, cell_heights, fade};

/// The side of a cell in which the unevenness of the ground is held, in meters.
const CELL_M: f64 = 1000.0;
/// The unevenness counts the ground this many cells each way, [`SPREADS`] times over:
/// a bell with a standard deviation of about 2.5 km.
const SPREAD: usize = 2;
const SPREADS: usize = 3;
/// From the largest ridges to the next in meters.
const RIDGES_M: f64 = 3000.0;
/// How many sizes of ridges there are, each about half of the one before.
const SIZES: u32 = 6;
/// Not quite a half, so that the ridges of two sizes do not lie on one grid.
const NEXT_SIZE: f64 = 2.03;
/// How far the ridges are bent, as a share of [`RIDGES_M`]. More than about 0.2 draws them
/// out into stripes.
const BEND: f64 = 0.12;
/// How high the hills are for ground of an unevenness of 1 m, and how far their feet lie
/// under the estimate. The ridges are 0.52 high in the mean with a standard deviation of
/// 0.19, so the hills are 0.8 times as uneven as the known ground and lie a little above
/// the estimate, which comes from the roads in the valleys.
const HEIGHT: f32 = 5.5;
const FOOT: f32 = 2.3;
/// The mean of the ridges of one size, which stands for those too small for a grid.
const MEAN: f32 = 0.6;
/// The hills have their full height this far from the known ground, in meters.
const FULL_M: f32 = 700.0;
/// The directions a slope of the noise can have.
const DIRECTIONS: usize = 64;

/// How uneven the known ground is, all over a map. The default has no hills.
#[derive(Debug, Default)]
pub struct Hills {
    /// The corner of the first cell.
    origin: [f64; 2],
    size: [usize; 2],
    /// The standard deviation of the heights round each cell in meters, row by row.
    uneven: Vec<f32>,
    directions: Vec<[f32; 2]>,
}

impl Hills {
    /// The hills between the points `[x, z, height]` of the known ground. Points that are
    /// not finite are left out. A map too large for the grid gets none.
    #[must_use]
    pub fn new(points: &[[f64; 3]]) -> Self {
        let points = || points.iter().filter(|p| p.iter().all(|v| v.is_finite()));
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in points() {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if lo[0] > hi[0] {
            return Self::default();
        }
        // On whole cells, so that a point more does not move all of them.
        let origin = lo.map(|v| ((v - REACH_M) / CELL_M).floor() * CELL_M);
        let cells = [0, 1].map(|k| ((hi[k] + REACH_M - origin[k]) / CELL_M).floor() + 1.0);
        if cells[0] * cells[1] > MAX_CELLS as f64 {
            return Self::default();
        }
        let size = cells.map(|n| n as usize);
        // The number of the heights in each cell, their sum and that of their squares.
        let mut sums = vec![[0.0_f64; 3]; size[0] * size[1]];
        for p in points() {
            let [i, j] = [0, 1].map(|k| ((p[k] - origin[k]) / CELL_M) as usize);
            let sums = &mut sums[j * size[0] + i];
            for (sum, v) in sums.iter_mut().zip([1.0, p[2], p[2] * p[2]]) {
                *sum += v;
            }
        }
        for _ in 0..SPREADS {
            sums = spread(&spread(&sums, size, 1), size, size[0]);
        }
        let known: Vec<u32> = sums.iter().map(|s| u32::from(s[0] > 0.5)).collect();
        let uneven: Vec<f32> = (sums.iter().zip(&known))
            .map(|([count, sum, squares], known)| match known {
                0 => 0.0,
                _ => (squares / count - (sum / count).powi(2)).max(0.0).sqrt() as f32,
            })
            .collect();
        let directions = (0..DIRECTIONS)
            .map(|k| std::f32::consts::TAU * k as f32 / DIRECTIONS as f32)
            .map(|angle| [angle.cos(), angle.sin()])
            .collect();
        Self {
            origin,
            size,
            uneven: cell_heights(&uneven, &known, size[0], CELL_M).0,
            directions,
        }
    }

    /// Adds the hills to the heights of a grid `nx` wide with cells of `cell` meters, the
    /// first with its corner at `corner`. `far` is how far each cell is from the known
    /// ground, in meters.
    pub(crate) fn raise(
        &self,
        heights: &mut [f32],
        far: &[f32],
        nx: usize,
        corner: [f64; 2],
        cell: f64,
    ) {
        if self.uneven.is_empty() {
            return;
        }
        let rows = heights.par_chunks_mut(nx).zip(far.par_chunks(nx));
        rows.enumerate().for_each(|(j, (heights, far))| {
            let z = corner[1] + (j as f64 + 0.5) * cell;
            for (i, (height, far)) in heights.iter_mut().zip(far).enumerate() {
                let x = corner[0] + (i as f64 + 0.5) * cell;
                *height += self.at([x, z], *far, cell);
            }
        });
    }

    /// How far the ground at a place is above the estimate, in meters, `far` meters from
    /// the known ground, for a grid of cells of `cell` meters.
    pub(crate) fn at(&self, [x, z]: [f64; 2], far: f32, cell: f64) -> f32 {
        let near = (far / FULL_M).min(1.0);
        let height = self.uneven_at([x, z]) * near * near * (3.0 - 2.0 * near) * fade(far);
        // Less than the 0.1 m of a step of the heights.
        if height <= 0.02 {
            return 0.0;
        }
        height * (HEIGHT * self.ridges([x, z], cell) - FOOT)
    }

    fn uneven_at(&self, at: [f64; 2]) -> f32 {
        let place = |k: usize| {
            let v = (at[k] - self.origin[k]) / CELL_M - 0.5;
            let inside = v >= 0.0 && v < self.size[k].saturating_sub(1) as f64;
            inside.then(|| (v as usize, v.fract() as f32))
        };
        let (Some((i, fx)), Some((j, fz))) = (place(0), place(1)) else {
            return 0.0;
        };
        let row = |j: usize| {
            let k = j * self.size[0] + i;
            self.uneven[k] * (1.0 - fx) + self.uneven[k + 1] * fx
        };
        row(j) * (1.0 - fz) + row(j + 1) * fz
    }

    /// Ridges with valleys between them, from 0 to 1. The small ones are on the sides of
    /// the large ones and not on the floor of a valley. Those a grid of `cell` meters is
    /// too coarse for are left out.
    fn ridges(&self, [x, z]: [f64; 2], cell: f64) -> f32 {
        let bend = |seed: u32| {
            let bent = self.noise([x / RIDGES_M, z / RIDGES_M], seed);
            f64::from(bent) * BEND * RIDGES_M
        };
        let [x, z] = [x + bend(SIZES), z + bend(SIZES + 1)];
        let (mut sum, mut all) = (0.0, 0.0);
        let (mut share, mut on_ridge) = (1.0_f32, 1.0_f32);
        let mut apart = RIDGES_M;
        for size in 0..SIZES {
            let ridge = if apart < 2.0 * cell {
                MEAN
            } else {
                // Each size is turned against the one before.
                let (sin, cos) = (0.6 * f64::from(size)).sin_cos();
                let at = [(x * cos - z * sin) / apart, (x * sin + z * cos) / apart];
                (1.0 - self.noise(at, size).abs()).max(0.0).powi(2)
            };
            sum += share * ridge * on_ridge;
            all += share;
            on_ridge = (ridge * 1.6).min(1.0);
            share /= 2.0;
            apart /= NEXT_SIZE;
        }
        sum / all
    }

    /// Gradient noise: smooth, about -1 to 1, and 0 at each whole number.
    fn noise(&self, at: [f64; 2], seed: u32) -> f32 {
        let first = at.map(f64::floor);
        let [fx, fz] = [0, 1].map(|k| (at[k] - first[k]) as f32);
        let [i, j] = first.map(|v| v as i32);
        let corner = |di: i32, dj: i32| {
            let hash = mix(i.wrapping_add(di), j.wrapping_add(dj), seed);
            let [x, z] = self.directions[hash as usize % DIRECTIONS];
            x * (fx - di as f32) + z * (fz - dj as f32)
        };
        let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let (u, v) = (ease(fx), ease(fz));
        let row = |dj: i32| corner(0, dj) * (1.0 - u) + corner(1, dj) * u;
        1.5 * (row(0) * (1.0 - v) + row(1) * v)
    }
}

/// A number that looks random, the same for the same place and seed.
fn mix(i: i32, j: i32, seed: u32) -> u32 {
    let mut h = (i.cast_unsigned().wrapping_mul(0x9e37_79b1))
        ^ (j.cast_unsigned().wrapping_mul(0x85eb_ca77))
        ^ seed.wrapping_mul(0xc2b2_ae3d);
    for factor in [0x85eb_ca6b_u32, 0xc2b2_ae35] {
        h = (h ^ (h >> 15)).wrapping_mul(factor);
    }
    h ^ (h >> 16)
}

/// For each cell the sums of the cells up to [`SPREAD`] before and after it along one axis,
/// where the next cell is `step` on.
fn spread(sums: &[[f64; 3]], size: [usize; 2], step: usize) -> Vec<[f64; 3]> {
    let axis = usize::from(step != 1);
    let place = |k: usize| [k % size[0], k / size[0]][axis];
    (0..sums.len())
        .map(|k| {
            let before = place(k).min(SPREAD);
            let after = (size[axis] - 1 - place(k)).min(SPREAD);
            let mut all = [0.0; 3];
            for n in 0..=before + after {
                let beside = sums[k - before * step + n * step];
                (0..3).for_each(|v| all[v] += beside[v]);
            }
            all
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ground 20 km wide, known every 100 m, `height` high at `(x, z)`.
    fn ground(height: impl Fn(f64, f64) -> f64) -> Hills {
        let steps = || (0..200).map(|k| f64::from(k) * 100.0);
        let points = steps().flat_map(|z| steps().map(move |x| [x, z]));
        Hills::new(
            &points
                .map(|[x, z]| [x, z, height(x, z)])
                .collect::<Vec<_>>(),
        )
    }

    /// The hills every 97 m over the middle of that ground, as if none of it were known.
    fn over(hills: &Hills, cell: f64) -> Vec<f32> {
        let steps = || (0..100).map(|k| 5000.0 + f64::from(k) * 97.0);
        let places = steps().flat_map(|z| steps().map(move |x| [x, z]));
        places.map(|at| hills.at(at, 5000.0, cell)).collect()
    }

    fn mean_and_deviation(heights: &[f32]) -> (f32, f32) {
        let count = heights.len() as f32;
        let mean = heights.iter().sum::<f32>() / count;
        let squares = heights.iter().map(|h| (h - mean).powi(2)).sum::<f32>();
        (mean, (squares / count).sqrt())
    }

    #[test]
    fn uneven_ground_has_hills_nearly_as_uneven_and_level_ground_none() {
        // Waves with a standard deviation of 50 m.
        let hills = ground(|x, _| 70.7 * (x / 300.0).sin());
        let (mean, deviation) = mean_and_deviation(&over(&hills, 76.0));
        assert!((30.0..50.0).contains(&deviation), "{deviation}");
        assert!((0.0..40.0).contains(&mean), "{mean}");
        assert!(over(&ground(|_, _| 300.0), 76.0).iter().all(|h| *h == 0.0));
        assert!(over(&Hills::default(), 76.0).iter().all(|h| *h == 0.0));
    }

    #[test]
    fn the_hills_begin_at_the_known_ground() {
        let hills = ground(|x, _| 70.7 * (x / 300.0).sin());
        let high = |far: f32| {
            let at = |k: i32| hills.at([9000.0 + f64::from(k) * 50.0, 9000.0], far, 76.0);
            (0..100).map(at).map(f32::abs).fold(0.0, f32::max)
        };
        assert_eq!(high(0.0), 0.0);
        assert!(high(76.0) < high(FULL_M) / 20.0, "{}", high(76.0));
        assert!(high(300.0) < high(FULL_M));
        assert_eq!(high(FULL_M), high(5000.0));
        // And they end where the estimate does.
        assert_eq!(high(REACH_M as f32), 0.0);
    }

    #[test]
    fn a_coarse_grid_has_no_hills_it_cannot_show() {
        let hills = ground(|x, _| 70.7 * (x / 300.0).sin());
        let (fine, coarse) = (over(&hills, 76.0), over(&hills, 4000.0));
        let (low, high) =
            (coarse.iter()).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        // The same height all over, near the mean of the others.
        assert!(high - low < 5.0, "{low} to {high}");
        let (mean, _) = mean_and_deviation(&fine);
        assert!((high - mean).abs() < 25.0, "{high} {mean}");
    }

    #[test]
    fn the_same_ground_has_the_same_hills_and_points_that_make_no_sense_do_not_count() {
        let points = [[0.0, 0.0, 10.0], [500.0, 300.0, 90.0], [900.0, 0.0, 40.0]];
        let mut others = points.to_vec();
        others.extend([[f64::NAN, 0.0, 1.0], [0.0, f64::INFINITY, 1.0]]);
        let (a, b) = (Hills::new(&points), Hills::new(&others));
        for k in 0..50 {
            let at = [f64::from(k) * 211.0 - 5000.0, f64::from(k) * 97.0 - 2000.0];
            assert_eq!(a.at(at, 1000.0, 76.0), b.at(at, 1000.0, 76.0));
        }
        // Points too far apart for any grid give none, and take no memory.
        assert!(Hills::new(&[[0.0; 3], [1e12, 1e12, 5.0]]).uneven.is_empty());
        assert!(Hills::new(&[]).uneven.is_empty());
    }
}
