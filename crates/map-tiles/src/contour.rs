//! Elevation bands: the ground colored by height, as the reference map's
//! "contours" layer.
//!
//! The game has no height map. The only heights it gives are those of the
//! nodes that roads and prefabs hang on, so the surface is estimated from
//! them: the points are averaged per grid cell, every grid corner takes an
//! inverse-distance-weighted mean of the nearby cell averages, and each grid
//! cell is cut into two triangles whose height is linear. Cutting a triangle
//! at the band limits gives convex pieces; a run of cells that lie inside one
//! band is written as one rectangle instead. The bands cover the land:
//! a cell the coast crosses is cut into finer pieces, each clipped to the land,
//! so the bands end on the coast, and ground with no node at all is covered
//! with the heights of its surroundings.

use crate::land::{Cover, LandField};

/// The side of a game sector in meters.
pub const SECTOR_M: f64 = 4000.0;

/// A piece of ground between two heights, in game coordinates (x east, z south).
#[derive(Clone, Debug, PartialEq)]
pub struct ContourBand {
    /// A convex ring, not closed (the first point is not repeated).
    pub ring: Vec<[f64; 2]>,
    /// The lower limit of the band in meters; the band is `interval` high.
    pub elevation: i32,
}

/// The largest grid, in cells; a bigger map gets no bands rather than a
/// gigabyte of memory.
const MAX_CELLS: usize = 40_000_000;

/// Bands for the points `[x, z, height]` over the land of `land`, on a grid of
/// about `cell` meters (a whole number of the field's spacings, at least one)
/// and bands `interval` meters high. Points that are not finite, or that lie off
/// the field, are ignored. A cell the coast crosses is cut into pieces of the
/// field's spacing and each is clipped to the land, so the bands end on the coast.
#[must_use]
pub fn contour_bands(
    points: &[[f64; 3]],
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

    let vertex_width = nx + 1;
    let mut vertices = vec![f32::NAN; vertex_width * (nz + 1)];
    let mut vertex = |i: usize, j: usize| -> f32 {
        let slot = &mut vertices[j * vertex_width + i];
        if slot.is_nan() {
            *slot = estimate(&sum, &count, nx, nz, i, j, cell);
        }
        *slot
    };
    let band_of = |height: f64| (height / interval).floor() as i32;

    let mut out = Vec::new();
    // The band of each cell wholly in one, drawn together with its neighbors below.
    let mut level: Vec<Option<i32>> = vec![None; nx * nz];
    for j in 0..nz {
        for i in 0..nx {
            let cover = land.cover(i * per, j * per, per);
            if cover == Cover::Sea || land.draws(i * per, j * per, per) != Some(true) {
                continue;
            }
            let v = [
                vertex(i, j),
                vertex(i + 1, j),
                vertex(i + 1, j + 1),
                vertex(i, j + 1),
            ];
            if cover == Cover::Land {
                let bands = v.map(|h| band_of(f64::from(h)));
                if bands.iter().all(|b| *b == bands[0]) {
                    level[j * nx + i] = Some(bands[0]);
                    continue;
                }
                let at = |k: usize| -> [f64; 3] {
                    let (di, dj) = [(0, 0), (1, 0), (1, 1), (0, 1)][k];
                    [
                        origin[0] + (i + di) as f64 * cell,
                        origin[1] + (j + dj) as f64 * cell,
                        f64::from(v[k]),
                    ]
                };
                for triangle in [[at(0), at(1), at(2)], [at(0), at(2), at(3)]] {
                    cut_triangle(&triangle, interval, None, &mut out);
                }
                continue;
            }
            // The coast crosses the cell: pieces of the field's spacing, with the
            // height of the cell's corners spread over them, each cut to the land.
            coast_cell(land, [i, j], per, v.map(f64::from), interval, &mut out);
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
/// background. Land far from the coast is a few large squares, found by halving
/// blocks of cells until each is wholly land or sea; a cell the coast crosses is
/// one piece clipped to the land, as the coast layer has it.
#[must_use]
pub fn land_pieces(land: &LandField) -> Vec<ContourBand> {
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
            Some(true) => true,
            Some(false) => continue,
            None => false,
        };
        match land.cover(i, j, size) {
            Cover::Sea => {}
            Cover::Land if whole => {
                let (x0, z0) = (
                    origin[0] + i as f64 * spacing,
                    origin[1] + j as f64 * spacing,
                );
                let side = size as f64 * spacing;
                out.push(ContourBand {
                    ring: vec![
                        [x0, z0],
                        [x0 + side, z0],
                        [x0 + side, z0 + side],
                        [x0, z0 + side],
                    ],
                    elevation: 0,
                });
            }
            Cover::Coast if size == 1 => {
                if let Some(ring) = land.piece(i, j) {
                    out.push(ContourBand { ring, elevation: 0 });
                }
            }
            Cover::Land | Cover::Coast => {
                let half = size / 2;
                for (di, dj) in [(0, 0), (half, 0), (0, half), (half, half)] {
                    if i + di < nx && j + dj < nz {
                        open.push((i + di, j + dj, half));
                    }
                }
            }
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

/// How far from a node the ground takes the heights round it, in meters. Past
/// the first half of it they fade to level ground (0), so that the land the picture
/// draws far beyond the roads is a plain, with no hills the game could tell of,
/// and there is no edge where the estimate stops.
const SEARCH_M: f64 = 12_000.0;

/// The height at grid corner `(i, j)`: a mean of the cell averages around it,
/// weighted by the inverse square of their distance. Rings of cells around the
/// corner are searched outward, up to [`SEARCH_M`]; the first ring with data and
/// the next one are used, fading to 0 as the first lies farther out. 0 with no
/// data within reach.
fn estimate(
    sum: &[f32],
    count: &[u32],
    nx: usize,
    nz: usize,
    i: usize,
    j: usize,
    cell: f64,
) -> f32 {
    // The four cells that touch the corner are `(i-1..=i, j-1..=j)`.
    let (ci, cj) = (i as i64, j as i64);
    let soft = (cell * 0.25) * (cell * 0.25);
    let mut total = 0.0_f64;
    let mut weights = 0.0_f64;
    let mut found_at: Option<i64> = None;
    let limit = ((SEARCH_M / cell).ceil() as i64).max(3);
    let reach = (nx.max(nz) as i64).min(limit);
    for k in 0..=reach {
        if found_at.is_some_and(|f| k > f + 1) {
            break;
        }
        for dj in (-1 - k)..=(k) {
            for di in (-1 - k)..=(k) {
                // Only the border of the square of this ring.
                if di > -1 - k && di < k && dj > -1 - k && dj < k {
                    continue;
                }
                let (x, z) = (ci + di, cj + dj);
                if x < 0 || z < 0 || x >= nx as i64 || z >= nz as i64 {
                    continue;
                }
                let index = z as usize * nx + x as usize;
                if count[index] == 0 {
                    continue;
                }
                let mean = f64::from(sum[index]) / f64::from(count[index]);
                // Distance from the cell's center to the corner, in meters.
                let (dx, dz) = (
                    (x as f64 + 0.5 - ci as f64) * cell,
                    (z as f64 + 0.5 - cj as f64) * cell,
                );
                let w = 1.0 / (dx * dx + dz * dz + soft);
                total += w * mean;
                weights += w;
                found_at.get_or_insert(k);
            }
        }
    }
    let Some(found) = found_at else {
        return 0.0;
    };
    let near = limit / 2;
    let fade = if found <= near {
        1.0
    } else {
        1.0 - (found - near) as f64 / (limit - near) as f64
    };
    (total / weights * fade.max(0.0)) as f32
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
        let bands = contour_bands(&points, &sectors_of(&points, 1), 1000.0, 25.0);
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
        let bands = contour_bands(&points, &land, 500.0, 25.0);
        let mut levels: Vec<i32> = bands.iter().map(|b| b.elevation).collect();
        levels.sort_unstable();
        levels.dedup();
        assert!(
            levels.len() >= 4 && levels[0] <= 0 && *levels.last().unwrap() >= 75,
            "{levels:?}"
        );
        // No gap and no overlap: cut at every 25 m or not cut at all, the pieces
        // cover the same ground.
        let one_band = contour_bands(&points, &land, 500.0, 1e9);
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
    fn nothing_is_made_without_points() {
        let land = sectors_of(&[[0.0, 0.0, 1.0]], 1);
        assert!(contour_bands(&[], &land, 500.0, 25.0).is_empty());
        assert!(contour_bands(&[[f64::NAN, 0.0, 1.0]], &land, 500.0, 25.0).is_empty());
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
            let bands = contour_bands(&points, &land, cell, 25.0);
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
            let one_band = total(&contour_bands(&points, &land, cell, 1e9));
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
        let bands = contour_bands(&points, &land, 1000.0, 25.0);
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
        let bands = contour_bands(&points, &land, 500.0, 25.0);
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
}
