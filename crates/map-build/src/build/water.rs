//! The water on the land: rivers, lakes and canals. Which of the game's water that is;
//! what it looks like is in `shore`.
//!
//! The coast is that of the land (see `coast`) and stays as it is. The game lays its
//! water in broad sheets that go on under the ground beside them, and the ground over
//! them is not read. So a broad sheet is drawn only if nothing says that it is partly
//! under ground: it crosses the coast, or a road or buildings stand on it. A river or a
//! canal is as narrow as it looks, and only buildings on it speak against it.

use super::shore::{Mask, Shape, signed_area};
use map_tiles::{Building, Land};
use scs_map::SurfaceGrid;
use std::collections::HashMap;

/// How much of the water of a surface has to lie on the land for it to be drawn.
const ON_LAND_SHARE: f64 = 0.5;
/// A surface at least this wide from the line between its nodes is a sheet, in meters.
/// The rivers of Germany are up to about 250 m wide in the game.
const SHEET_M: f64 = 300.0;
/// Unless it is shorter than this along that line: then it is a canal laid crosswise.
const SHEET_LENGTH_M: f64 = 100.0;
/// Up to so many things built on a surface are a pier or a boat house.
const BUILT_MOST: usize = 2;
/// A road from so far below the water to so far above it, in meters, is on ground
/// beside it: lower is a tunnel, higher a bridge.
const ROAD_ON_GROUND_M: std::ops::Range<f64> = -2.0..3.0;
/// The side of a cell of [`Ground`] in meters.
const GROUND_CELL_M: f64 = 100.0;
/// The most cells a quad is searched in along each side.
const QUAD_CELLS_MOST: i64 = 64;

/// The place of a building, or that of a point of a road and its height.
type Standing = ([f64; 2], Option<f64>);

/// Where there is ground for certain: what stands on it, by cell.
pub(super) struct Ground(HashMap<(i64, i64), Vec<Standing>>);

impl Ground {
    /// `roads` are points along the roads, `[x, z, height]`.
    pub(super) fn new(buildings: &[Building], roads: &[[f64; 3]]) -> Self {
        let mut cells: HashMap<_, Vec<_>> = HashMap::new();
        let houses = buildings.iter().map(|b| {
            let corners = b.ring.len().max(1) as f64;
            let middle = [0, 1].map(|k| b.ring.iter().map(|p| p[k]).sum::<f64>() / corners);
            (middle, None)
        });
        let roads = roads.iter().map(|[x, z, height]| ([*x, *z], Some(*height)));
        for (at, height) in houses.chain(roads) {
            cells.entry(ground_cell(at)).or_default().push((at, height));
        }
        Self(cells)
    }

    /// How many buildings stand inside a quad of water at `level`, and with `roads` how
    /// many points of a road on the ground.
    fn built_in(&self, ring: &[[f64; 2]; 4], level: f64, roads: bool) -> usize {
        let corner = |pick: fn(f64, f64) -> f64| {
            ground_cell([0, 1].map(|k| ring.iter().map(|p| p[k]).reduce(pick).unwrap_or(0.0)))
        };
        let (low, high) = (corner(f64::min), corner(f64::max));
        let on_ground = |height: &Option<f64>| {
            height.is_none_or(|height| roads && ROAD_ON_GROUND_M.contains(&(height - level)))
        };
        // No quad of the game is this big; a damaged file must not cost a long search.
        if high.0.saturating_sub(low.0) > QUAD_CELLS_MOST
            || high.1.saturating_sub(low.1) > QUAD_CELLS_MOST
        {
            return 0;
        }
        (low.0..=high.0)
            .flat_map(|i| (low.1..=high.1).map(move |j| (i, j)))
            .filter_map(|cell| self.0.get(&cell))
            .flatten()
            .filter(|(at, height)| on_ground(height) && inside(*at, ring))
            .count()
    }
}

fn ground_cell(at: [f64; 2]) -> (i64, i64) {
    let [i, j] = at.map(|v| (v / GROUND_CELL_M).floor() as i64);
    (i, j)
}

/// Whether a point is inside a ring that is closed implicitly.
pub(super) fn inside(at: [f64; 2], ring: &[[f64; 2]]) -> bool {
    let next = ring.iter().cycle().skip(1);
    ring.iter()
        .zip(next)
        .filter(|(a, b)| {
            (a[1] > at[1]) != (b[1] > at[1])
                && at[0] < (b[0] - a[0]) * (at[1] - a[1]) / (b[1] - a[1]) + a[0]
        })
        .count()
        % 2
        == 1
}

/// The water on the land, and what was left out.
#[derive(Debug, Default)]
pub(super) struct Water {
    pub(super) mask: Mask,
    pub(super) shapes: Vec<Shape>,
    /// Surfaces that are drawn, those left out because they are sea, and the sheets
    /// left out because they go on under the ground.
    pub(super) surfaces: usize,
    pub(super) at_sea: usize,
    pub(super) under_ground: usize,
}

/// The water of `grids` that lies on `land`. A quad on the coast is kept whole: past
/// the coast it has the color of the sea.
pub(super) fn water_on_land(grids: &[SurfaceGrid], land: &Land, ground: &Ground) -> Water {
    let mut out = Water::default();
    let mut mask = Mask::default();
    for grid in grids {
        // The part of each quad that is on land, and its area.
        let quads: Vec<Option<(f64, f64)>> = (0..grid.rows * grid.cols)
            .map(|at| {
                grid.wanted[at].then(|| {
                    let ring = quad(grid, at / grid.cols, at % grid.cols);
                    (share_on_land(&ring, land), signed_area(&ring).abs())
                })
            })
            .collect();
        let (mut on_land, mut all) = (0.0, 0.0);
        for (share, area) in quads.iter().flatten() {
            on_land += share * area;
            all += area;
        }
        if all <= 0.0 {
            continue;
        }
        if on_land < ON_LAND_SHARE * all {
            out.at_sea += 1;
            continue;
        }
        let sheet = is_sheet(grid);
        let built: usize = (0..quads.len())
            .filter(|at| grid.wanted[*at])
            .map(|at| {
                let ring = quad(grid, at / grid.cols, at % grid.cols);
                // A low bridge over a river is as near to it as a road on its bank.
                ground.built_in(&ring, grid.height, sheet)
            })
            .sum();
        let crosses_coast = quads.iter().flatten().any(|(share, _)| *share < 1.0);
        if built > BUILT_MOST || (sheet && crosses_coast) {
            out.under_ground += 1;
            continue;
        }
        out.surfaces += 1;
        for (at, quad_at) in quads.iter().enumerate() {
            if quad_at.is_some_and(|(share, _)| share > 0.0) {
                let ring = quad(grid, at / grid.cols, at % grid.cols);
                mask.fill(&ring);
            }
        }
    }
    out.mask = mask.close();
    // The coast as it is drawn.
    out.shapes = out.mask.shapes(&land.field(1).smooth());
    out
}

/// Whether a surface is broad, unlike a river or a canal. In a bend it is long on one
/// side only, so the longer side counts.
fn is_sheet(grid: &SurfaceGrid) -> bool {
    let step = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let across = |row| -> f64 {
        (0..grid.cols)
            .map(|col| step(grid.corner(row, col), grid.corner(row, col + 1)))
            .sum()
    };
    let along = |col| -> f64 {
        (0..grid.rows)
            .map(|row| step(grid.corner(row, col), grid.corner(row + 1, col)))
            .sum()
    };
    across(0).max(across(grid.rows)) >= SHEET_M && along(0).max(along(grid.cols)) >= SHEET_LENGTH_M
}

/// The corners of a quad, going round it.
fn quad(grid: &SurfaceGrid, row: usize, col: usize) -> [[f64; 2]; 4] {
    [
        grid.corner(row, col),
        grid.corner(row, col + 1),
        grid.corner(row + 1, col + 1),
        grid.corner(row + 1, col),
    ]
}

/// How much of a quad is land, from its corners and its middle.
fn share_on_land(ring: &[[f64; 2]; 4], land: &Land) -> f64 {
    let middle = [0, 1].map(|k| ring.iter().map(|p| p[k]).sum::<f64>() / 4.0);
    let on_land = ring
        .iter()
        .chain([&middle])
        .filter(|p| land.holds(p[0], p[1]))
        .count();
    on_land as f64 / 5.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Land from x 0 to 1000 and z 0 to 1000, in cells of 100 m; sea elsewhere.
    fn land() -> Land {
        Land::from_mask([0.0, 0.0], 100.0, 10, 10, vec![true; 100])
    }

    /// Quads of 100 m from `(x, z)`.
    fn grid(x: f64, z: f64, cols: usize, rows: usize) -> SurfaceGrid {
        let corners = (0..=rows)
            .flat_map(|r| (0..=cols).map(move |c| [x + 100.0 * c as f64, z + 100.0 * r as f64]))
            .collect();
        SurfaceGrid {
            cols,
            rows,
            corners,
            wanted: vec![true; cols * rows],
            height: 0.0,
        }
    }

    fn empty() -> Ground {
        Ground::new(&[], &[])
    }

    fn area(water: &Water) -> f64 {
        let rings = water.shapes.iter().flat_map(|s| &s.rings);
        rings.map(|r| signed_area(r)).sum()
    }

    #[test]
    fn a_river_on_the_land_is_one_shape() {
        let water = water_on_land(&[grid(150.0, 150.0, 2, 5)], &land(), &empty());
        assert_eq!(
            (water.shapes.len(), water.surfaces, water.at_sea),
            (1, 1, 0)
        );
        assert!((area(&water) / 100_000.0 - 1.0).abs() < 0.1);
    }

    #[test]
    fn water_mostly_at_sea_is_left_out() {
        // A third of it reaches in over the coast at x 1000.
        let water = water_on_land(&[grid(850.0, 150.0, 4, 2)], &land(), &empty());
        assert_eq!(
            (water.shapes.len(), water.surfaces, water.at_sea),
            (0, 0, 1)
        );
    }

    #[test]
    fn a_river_mouth_goes_to_the_coast_and_not_on_over_the_sea() {
        // Six quads inland, the seventh across the coast, two past it.
        let water = water_on_land(&[grid(150.0, 350.0, 1, 9)], &land(), &empty());
        assert_eq!(water.surfaces, 1);
        let south = water.shapes[0].rings[0]
            .iter()
            .map(|p| p[1])
            .fold(0.0, f64::max);
        assert!((south - 1050.0).abs() <= 3.0, "{south}");
    }

    #[test]
    fn only_the_quads_with_water_are_drawn() {
        let mut lake = grid(150.0, 150.0, 3, 3);
        // An island in the middle.
        lake.wanted[4] = false;
        let water = water_on_land(&[lake], &land(), &empty());
        assert_eq!(water.shapes.len(), 1);
        assert_eq!(water.shapes[0].rings.len(), 2, "the lake and its island");
        assert!((area(&water) / 80_000.0 - 1.0).abs() < 0.1);
    }

    #[test]
    fn water_with_buildings_on_it_is_left_out_but_for_a_pier_or_two() {
        let house = |x: f64| Building {
            ring: vec![[x, 300.0], [x + 10.0, 300.0], [x + 10.0, 310.0], [x, 310.0]],
            height: 5,
        };
        let houses = [house(160.0), house(180.0), house(200.0)];
        let drawn = |houses: &[Building]| {
            let ground = Ground::new(houses, &[]);
            water_on_land(&[grid(150.0, 150.0, 1, 5)], &land(), &ground).surfaces
        };
        assert_eq!((drawn(&houses[..2]), drawn(&houses)), (1, 0));
    }

    #[test]
    fn a_road_on_the_ground_speaks_against_a_sheet_and_not_a_river() {
        let road = |height: f64| [200.0, 250.0, 300.0].map(|x| [x, 300.0, height]);
        let left_out = |cols: usize, height: f64| {
            let ground = Ground::new(&[], &road(height));
            water_on_land(&[grid(150.0, 150.0, cols, 4)], &land(), &ground).under_ground
        };
        // A tunnel, a road on the ground and a bridge.
        assert_eq!([-9.0, 1.0, 12.0].map(|h| left_out(4, h)), [0, 1, 0]);
        assert_eq!(left_out(2, 1.0), 0);
    }

    #[test]
    fn a_sheet_that_crosses_the_coast_is_left_out() {
        let water = water_on_land(&[grid(550.0, 150.0, 5, 4)], &land(), &empty());
        assert_eq!(
            (water.surfaces, water.at_sea, water.under_ground),
            (0, 0, 1)
        );
    }
}
