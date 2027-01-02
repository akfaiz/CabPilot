//! The water on the land: rivers, lakes and canals. Which of the game's water that is;
//! what it looks like is in `shore`.
//!
//! The coast is that of the land (see `coast`) and stays as it is. The game lays its
//! water in broad sheets that go on under the ground beside them. Where the ground is
//! known (see `relief`), water is what lies above it. Far from the roads there is none
//! to read. There a broad sheet is drawn only if nothing says that it is partly under
//! ground: it crosses the coast, or a road or buildings stand on it. A river or a canal
//! is as narrow as it looks, and only buildings on it speak against it.

use super::cut_off::drop_cut_off;
use super::far_water::leave_far_water;
use super::ferries::Channel;
use super::flood::{Doubtful, FAR_CELLS, tidy_coast};
use super::headlands::open_headlands;
use super::heights::Heights;
use super::relief::{Relief, triangles};
use super::shore::{CELL_M, Mask, Shape, cells_in, center, signed_area};
use map_tiles::{Building, Land, LandField};
use rayon::prelude::*;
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
/// A sheet at a slant so far above most of the open roads under it, in meters, is no water.
/// It falls by at least so much: water is level. One over a town of a map mod falls 36 m and
/// hangs 92 m above it, while real water is up to 48 m above roads that are out of sight.
const HIGH_ABOVE_M: f64 = 50.0;
const SLANT_M: f64 = 10.0;
/// So few points of a road do not tell that, and the ground at a road in the open is at
/// most so far from it, in meters.
const HIGH_ABOVE_POINTS: usize = 5;
const OPEN_ROAD_M: f64 = 2.0;
/// Land so near to a building or a road is not taken for a leftover, in meters.
const CLEAR_M: f64 = 30.0;
/// How often the water of a sheet goes on in those beside it.
const ROUNDS: usize = 3;
/// A sheet that ends so near to the sea goes to it, in meters, and every how many cells
/// that is looked at.
const SEA_NEAR_M: f64 = 300.0;
const SEA_STEP_CELLS: i32 = 8;
/// How many cells round a building and round a road on the ground are ground, where that
/// is not known: 45 and 21 m.
const ROUND_BUILDING_CELLS: i32 = 15;
const ROUND_ROAD_CELLS: i32 = 7;
/// A ferry goes under a road so far above the water, in meters.
const ROAD_OVER_FERRY_M: f64 = 8.0;
/// Ground so far above the sea is no sheet of water, in meters.
const KNOWN_M: f64 = 1.0;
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

    /// Where buildings stand inside a quad of water at `level`, and with `roads` where the
    /// points of a road on the ground are.
    fn built_in(&self, ring: &[[f64; 2]; 4], level: f64, roads: bool) -> Vec<Standing> {
        let on_ground = |height: &Option<f64>| {
            height.is_none_or(|height| roads && ROAD_ON_GROUND_M.contains(&(height - level)))
        };
        let mut all = self.standing_in(ring);
        all.retain(|(_, height)| on_ground(height));
        all
    }

    /// All that stands inside a quad.
    fn standing_in(&self, ring: &[[f64; 2]; 4]) -> Vec<Standing> {
        let corner = |pick: fn(f64, f64) -> f64| {
            ground_cell([0, 1].map(|k| ring.iter().map(|p| p[k]).reduce(pick).unwrap_or(0.0)))
        };
        let (low, high) = (corner(f64::min), corner(f64::max));
        // No quad of the game is this big; a damaged file must not cost a long search.
        if high.0.saturating_sub(low.0) > QUAD_CELLS_MOST
            || high.1.saturating_sub(low.1) > QUAD_CELLS_MOST
        {
            return Vec::new();
        }
        (low.0..=high.0)
            .flat_map(|i| (low.1..=high.1).map(move |j| (i, j)))
            .filter_map(|cell| self.0.get(&cell))
            .flatten()
            .filter(|(at, _)| inside(*at, ring))
            .copied()
            .collect()
    }

    /// The points of the roads.
    fn roads(&self) -> impl Iterator<Item = [f64; 2]> + '_ {
        let all = self.0.values().flatten();
        all.filter(|(_, height)| height.is_some())
            .map(|(at, _)| *at)
    }

    /// Whether a building is within `far` meters of a place.
    pub(super) fn has_building(&self, at: [f64; 2], far: f64) -> bool {
        self.has_near(at, far, |height| height.is_none())
    }

    /// Whether a road is within `far` meters of a place, at any height.
    fn has_road(&self, at: [f64; 2], far: f64) -> bool {
        self.has_near(at, far, |height| height.is_some())
    }

    /// Whether a road that no ferry goes under is within `far` meters of a place on water
    /// at `level`.
    pub(super) fn has_low_road(&self, at: [f64; 2], level: f64, far: f64) -> bool {
        let low = ROAD_ON_GROUND_M.start..ROAD_OVER_FERRY_M;
        self.has_near(at, far, |height| {
            height.is_some_and(|height| low.contains(&(height - level)))
        })
    }

    fn has_near(&self, at: [f64; 2], far: f64, is_it: impl Fn(Option<f64>) -> bool) -> bool {
        let (low, high) = (
            ground_cell(at.map(|v| v - far)),
            ground_cell(at.map(|v| v + far)),
        );
        (low.0..=high.0)
            .flat_map(|i| (low.1..=high.1).map(move |j| (i, j)))
            .filter_map(|cell| self.0.get(&cell))
            .flatten()
            .any(|(p, height)| is_it(*height) && (p[0] - at[0]).hypot(p[1] - at[1]) <= far)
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
    /// Surfaces that are drawn, those left out because they are sea, and those of which
    /// nothing is above the ground.
    pub(super) surfaces: usize,
    pub(super) at_sea: usize,
    pub(super) under_ground: usize,
    /// Sheets left out because they hang high above the ground.
    pub(super) high_above: usize,
    /// The ends of ferry lines with water that the game does not have.
    pub(super) channels: usize,
    /// The land of the picture that went from between the sheets of the sea, or that they cut
    /// off, in square meters.
    pub(super) headlands: f64,
    /// The water that went because it is far from the roads on the land of the picture, in
    /// square meters.
    pub(super) far: f64,
}

/// The water of `grids` that lies on `land` and above the ground of `relief`. A quad on
/// the coast is kept whole: past the coast it has the color of the sea. The `channels` go
/// from a ferry terminal to the sea.
pub(super) fn water_on_land(
    grids: &[SurfaceGrid],
    channels: &[Channel],
    land: &Land,
    ground: &Ground,
    relief: &Relief,
    heights: &Heights,
) -> Water {
    let mut out = Water::default();
    // The coast as it is drawn: without the narrowest inlets.
    let coast = land.field(1).smooth();
    let mut mask = Mask::default();
    let mut dry = Mask::default();
    let count = |out: &mut Water, wet: &Mask| {
        if wet.is_empty() {
            out.under_ground += 1;
        } else {
            out.surfaces += 1;
        }
    };
    // The broad ones, which go on in the one beside them.
    let mut sheets = Mask::default();
    let mut left: Vec<(&SurfaceGrid, Mask)> = (grids.par_iter())
        .filter(|grid| !is_high_above(grid, ground, relief))
        .map(|grid| (grid, Mask::default()))
        .collect();
    out.high_above = grids.len() - left.len();
    for round in 0..=ROUNDS {
        // The boxes round the water that is new in this round.
        let mut new: Vec<[f64; 4]> = Vec::new();
        let laid: Vec<_> = left
            .par_iter()
            .map(|(grid, own)| lay(grid, land, &coast, ground, relief, (&sheets, own)))
            .collect();
        let mut again = Vec::new();
        for ((grid, own), laid) in left.into_iter().zip(laid) {
            match laid {
                None => {}
                Some(Laid::AtSea) => out.at_sea += 1,
                Some(Laid::Quads(laid)) => {
                    if laid.is_left && round < ROUNDS {
                        again.push((grid, laid.wet.clone()));
                    } else {
                        count(&mut out, &laid.wet);
                    }
                    if laid.is_sheet && laid.wet != own {
                        new.push(bounds(grid));
                        sheets.join(laid.wet.clone());
                    }
                    mask.join(laid.wet);
                    dry.join(laid.dry);
                }
            }
        }
        // The others have no more water beside them than before.
        let has_new = |grid: &SurfaceGrid| {
            let of = bounds(grid);
            new.iter().any(|other| *other != of && touch(&of, other))
        };
        let (more, done) = again.into_iter().partition(|(grid, _)| has_new(grid));
        left = more;
        for (_, wet) in done {
            count(&mut out, &wet);
        }
    }
    // A dike between two waters is no gap between the pieces of one.
    out.mask = mask.close().without(&dry);
    out.far = leave_far_water(&mut out.mask, &coast, ground.roads(), &|at| {
        let (i, j) = cell_of(at);
        relief.top(i, j).is_some()
    });
    let is_known = |at: [f64; 2], far: f64| {
        let (i, j) = cell_of(at);
        (heights.highest(at, far)).is_some_and(|top| top > KNOWN_M)
            || relief.top(i, j).is_some_and(|top| top > KNOWN_M)
            || ground.has_building(at, far)
            || ground.has_road(at, far)
    };
    out.headlands = open_headlands(&mut out.mask, &coast, &is_known);
    out.headlands += drop_cut_off(&mut out.mask, &coast, &is_known);
    let laid: Vec<Mask> = channels
        .par_iter()
        .filter_map(|channel| channel.lay(&out.mask, &coast, ground, relief))
        .collect();
    out.channels = laid.len();
    laid.into_iter().for_each(|wet| out.mask.join(wet));
    let is_ground = |(i, j): (i32, i32)| {
        let at = center(i, j, CELL_M);
        relief.top(i, j).is_some_and(|top| top > 0.0)
            || ground.has_building(at, CLEAR_M)
            || ground.has_low_road(at, 0.0, CLEAR_M)
    };
    let is_filled = |(i, j): (i32, i32)| {
        let [x, z] = center(i, j, CELL_M);
        land.is_filled(x, z)
    };
    tidy_coast(&mut out.mask, &coast, &is_ground, &is_filled);
    out.shapes = out.mask.shapes(&coast);
    out
}

/// The box round a surface: its least x and z, and its greatest.
fn bounds(grid: &SurfaceGrid) -> [f64; 4] {
    let start = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    grid.corners.iter().fold(start, |b, [x, z]| {
        [b[0].min(*x), b[1].min(*z), b[2].max(*x), b[3].max(*z)]
    })
}

/// Whether two boxes have a cell in common or side by side.
fn touch(a: &[f64; 4], b: &[f64; 4]) -> bool {
    let near = 2.0 * CELL_M;
    (0..2).all(|k| a[k] <= b[k + 2] + near && b[k] <= a[k + 2] + near)
}

/// What a surface of water turns out to be.
enum Laid {
    AtSea,
    Quads(Quads),
}

/// The cells of a surface.
struct Quads {
    /// Those that are drawn, and those that are under the ground.
    wet: Mask,
    dry: Mask,
    is_sheet: bool,
    /// Whether it has more cells that would be water if there were some beside them.
    is_left: bool,
}

/// What of a surface is drawn, or `None` if it is nothing. The water of the sheets that
/// are drawn goes on in it; the second of `sheets` is its own part of that.
fn lay(
    grid: &SurfaceGrid,
    land: &Land,
    coast: &LandField,
    ground: &Ground,
    relief: &Relief,
    (sheets, own): (&Mask, &Mask),
) -> Option<Laid> {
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
        return None;
    }
    if on_land < ON_LAND_SHARE * all {
        return Some(Laid::AtSea);
    }
    let sheet = is_sheet(grid);
    let built: Vec<Standing> = (0..quads.len())
        .filter(|at| grid.wanted[*at])
        .flat_map(|at| {
            let ring = quad(grid, at / grid.cols, at % grid.cols);
            // A low bridge over a river is as near to it as a road on its bank.
            ground.built_in(&ring, grid.height(at / grid.cols, at % grid.cols), sheet)
        })
        .collect();
    let crosses_coast = quads.iter().flatten().any(|(share, _)| *share < 1.0);
    let is_doubtful = built.len() > BUILT_MOST || (sheet && crosses_coast);
    // Of a sheet it is looked at where the water is, too.
    let is_searched = is_doubtful || sheet;
    let (mut wet, mut dry) = (Mask::default(), Mask::default());
    let mut doubtful = Doubtful::default();
    let mut doubtful_sea = Vec::new();
    let is_land = |i, j| {
        let [x, z] = center(i, j, CELL_M);
        coast.holds(x, z)
    };
    // The coast of the picture is rough, so a sheet may end a little way before it.
    let is_by_sea = |i: i32, j: i32| {
        let far = (SEA_NEAR_M / CELL_M) as i32;
        let round = [
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
            (0, -1),
            (1, -1),
        ];
        (1..=3).any(|part| {
            let far = far * part / 3;
            round
                .iter()
                .any(|(di, dj)| !is_land(i + di * far, j + dj * far))
        })
    };
    let beside = |i: i32, j: i32| [(i + 1, j), (i, j + 1), (i - 1, j), (i, j - 1)].into_iter();
    for (at, quad_at) in quads.iter().enumerate() {
        if quad_at.is_none_or(|(share, _)| share <= 0.0) {
            continue;
        }
        for (ring, level) in triangles(grid, at / grid.cols, at % grid.cols) {
            cells_in(&ring, CELL_M, |j, cells| {
                for i in cells {
                    match relief.top(i, j) {
                        Some(top) if top >= level.at(center(i, j, CELL_M)) => {
                            dry.add(i, j);
                            if is_searched {
                                doubtful.dry.push((i, j));
                            }
                        }
                        Some(_) if is_searched => {
                            wet.add(i, j);
                            doubtful.wet.push((i, j));
                        }
                        None if is_searched => {
                            if !is_land(i, j) {
                                doubtful_sea.push((i, j));
                            } else if i % SEA_STEP_CELLS == 0
                                && j % SEA_STEP_CELLS == 0
                                && is_by_sea(i, j)
                            {
                                doubtful.by_sea.push((i, j));
                            }
                            if sheet
                                && beside(i, j).any(|(i, j)| sheets.has(i, j) && !own.has(i, j))
                            {
                                doubtful.beside.push((i, j));
                            }
                            doubtful.unknown.push((i, j));
                        }
                        _ => wet.add(i, j),
                    }
                }
            });
        }
    }
    // Water that nothing speaks against goes on to its edge, but not behind the ground on
    // its shore. If none of it is certain, all of it counts.
    if !is_doubtful && doubtful.wet.is_empty() {
        for (i, j) in doubtful.unknown.drain(..) {
            wet.add(i, j);
        }
    }
    doubtful.by_sea.extend(&doubtful_sea);
    // The sea alone does not tell how far inland a sheet is water.
    if !doubtful.wet.is_empty() || !doubtful.beside.is_empty() {
        doubtful.wet.extend(doubtful_sea);
    }
    if is_doubtful {
        doubtful.built = (built.into_iter())
            .map(|(at, height)| match height {
                None => (cell_of(at), ROUND_BUILDING_CELLS),
                Some(_) => (cell_of(at), ROUND_ROAD_CELLS),
            })
            .collect();
    }
    let most = if is_doubtful { FAR_CELLS } else { u32::MAX };
    for (i, j) in doubtful.water(most) {
        wet.add(i, j);
    }
    let is_left = sheet && is_doubtful && doubtful.unknown.iter().any(|(i, j)| !wet.has(*i, *j));
    Some(Laid::Quads(Quads {
        wet,
        dry,
        is_sheet: sheet,
        is_left,
    }))
}

/// The cell of the mask a place is in.
pub(super) fn cell_of(at: [f64; 2]) -> (i32, i32) {
    let [i, j] = at.map(|v| (v / CELL_M).floor() as i32);
    (i, j)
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

/// Whether a sheet hangs high above the ground. Map mods leave such ones behind, at a slant
/// over a town. Most of the roads under it tell, those with the ground at their height: over
/// a tunnel it is higher.
fn is_high_above(grid: &SurfaceGrid, ground: &Ground, relief: &Relief) -> bool {
    let (low, high) = (grid.heights.iter()).fold((f64::MAX, f64::MIN), |(low, high), h| {
        (low.min(*h), high.max(*h))
    });
    if high - low < SLANT_M || !is_sheet(grid) {
        return false;
    }
    let (mut under, mut all) = (0, 0);
    for at in (0..grid.rows * grid.cols).filter(|at| grid.wanted[*at]) {
        let (row, col) = (at / grid.cols, at % grid.cols);
        let corners = [
            (row, col),
            (row, col + 1),
            (row + 1, col),
            (row + 1, col + 1),
        ];
        let level = (corners.iter())
            .map(|(row, col)| grid.height(*row, *col))
            .fold(f64::MAX, f64::min);
        for (place, height) in ground.standing_in(&quad(grid, row, col)) {
            let Some(height) = height else { continue };
            all += 1;
            let (i, j) = cell_of(place);
            let is_open = (relief.top(i, j)).is_some_and(|top| (top - height).abs() < OPEN_ROAD_M);
            under += usize::from(is_open && level - height > HIGH_ABOVE_M);
        }
    }
    under >= HIGH_ABOVE_POINTS && 2 * under > all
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
    use super::super::ferries::channels;
    use super::*;
    use map_tiles::Route;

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
            heights: vec![0.0; (cols + 1) * (rows + 1)],
        }
    }

    /// The water of `grids` where no ground is known.
    fn alone(grids: &[SurfaceGrid], ground: &Ground) -> Water {
        water_on_land(
            grids,
            &[],
            &land(),
            ground,
            &Relief::default(),
            &Heights::default(),
        )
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
        let water = alone(&[grid(150.0, 150.0, 2, 5)], &empty());
        assert_eq!(
            (water.shapes.len(), water.surfaces, water.at_sea),
            (1, 1, 0)
        );
        assert!((area(&water) / 100_000.0 - 1.0).abs() < 0.1);
    }

    #[test]
    fn water_mostly_at_sea_is_left_out() {
        // A third of it reaches in over the coast at x 1000.
        let water = alone(&[grid(850.0, 150.0, 4, 2)], &empty());
        assert_eq!(
            (water.shapes.len(), water.surfaces, water.at_sea),
            (0, 0, 1)
        );
    }

    #[test]
    fn a_river_mouth_goes_to_the_coast_and_not_on_over_the_sea() {
        // Six quads inland, the seventh across the coast, two past it.
        let water = alone(&[grid(150.0, 350.0, 1, 9)], &empty());
        assert_eq!(water.surfaces, 1);
        let south = water.shapes[0].rings[0]
            .iter()
            .map(|p| p[1])
            .fold(0.0, f64::max);
        // The end of that quad, and the 24 m that close the line of the coast.
        assert!((south - 1074.0).abs() <= 3.0, "{south}");
    }

    #[test]
    fn only_the_quads_with_water_are_drawn() {
        let mut lake = grid(150.0, 150.0, 3, 3);
        // An island in the middle.
        lake.wanted[4] = false;
        let water = alone(&[lake], &empty());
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
            alone(&[grid(150.0, 150.0, 1, 5)], &ground).surfaces
        };
        assert_eq!((drawn(&houses[..2]), drawn(&houses)), (1, 0));
    }

    #[test]
    fn a_road_on_the_ground_speaks_against_a_sheet_and_not_a_river() {
        let road = |height: f64| [200.0, 250.0, 300.0].map(|x| [x, 300.0, height]);
        let left_out = |cols: usize, height: f64| {
            let ground = Ground::new(&[], &road(height));
            alone(&[grid(150.0, 150.0, cols, 4)], &ground).under_ground
        };
        // A tunnel, a road on the ground and a bridge.
        assert_eq!([-9.0, 1.0, 12.0].map(|h| left_out(4, h)), [0, 1, 0]);
        assert_eq!(left_out(2, 1.0), 0);
    }

    #[test]
    fn a_sheet_high_above_a_town_is_no_water() {
        // At a slant, from 60 to 90 m, over ground at 1 m.
        let mut sheet = grid(150.0, 150.0, 5, 4);
        for (at, height) in sheet.heights.iter_mut().enumerate() {
            *height = 60.0 + 5.0 * (at % 6) as f64;
        }
        let mut bottom = grid(150.0, 150.0, 5, 4);
        bottom.heights.fill(1.0);
        let left_out = |sheet: &SurfaceGrid, road: f64, points: usize| {
            let sheets = [sheet.clone()];
            let mut relief = Relief::under(&sheets);
            relief.cover(&bottom);
            let road: Vec<_> = (0..points)
                .map(|at| [200.0 + 20.0 * at as f64, 300.0, road])
                .collect();
            let ground = Ground::new(&[], &road);
            let heights = Heights::default();
            water_on_land(&sheets, &[], &land(), &ground, &relief, &heights).high_above
        };
        assert_eq!(left_out(&sheet, 1.0, 10), 1);
        // A tunnel, and too little of a road to tell.
        assert_eq!(
            (left_out(&sheet, -9.0, 10), left_out(&sheet, 1.0, 4)),
            (0, 0)
        );
        // Level water, water at a slant that is not so high, and a river.
        let mut level = sheet.clone();
        level.heights.fill(90.0);
        let mut low = sheet.clone();
        low.heights.iter_mut().for_each(|height| *height -= 50.0);
        assert_eq!((left_out(&level, 1.0, 10), left_out(&low, 1.0, 10)), (0, 0));
        let mut river = grid(150.0, 150.0, 2, 4);
        for (at, height) in river.heights.iter_mut().enumerate() {
            *height = 60.0 + 10.0 * (at % 3) as f64;
        }
        assert_eq!(left_out(&river, 1.0, 10), 0);
    }

    #[test]
    fn a_sheet_that_crosses_the_coast_is_left_out() {
        let water = alone(&[grid(550.0, 150.0, 5, 4)], &empty());
        assert_eq!(
            (water.surfaces, water.at_sea, water.under_ground),
            (0, 0, 1)
        );
    }

    #[test]
    fn a_harbor_goes_on_from_its_shore_to_the_sea() {
        // It crosses the coast at x 1000. Its bed is known along the shore at its north
        // side, and at its south side the ground above it.
        let harbor = [grid(550.0, 150.0, 5, 4)];
        let mut relief = Relief::under(&harbor);
        for (z, height) in [(150.0, -1.0), (450.0, 1.0)] {
            let mut strip = grid(550.0, z, 5, 1);
            strip.heights.fill(height);
            relief.cover(&strip);
        }
        let water =
            |ground| water_on_land(&harbor, &[], &land(), &ground, &relief, &Heights::default());
        let ends = |water: &Water, k: usize| {
            let points = water.shapes.iter().flat_map(|s| &s.rings[0]);
            // Across the coast only as far as the coast goes.
            let points = points.filter(|p| k == 0 || p[0] < 950.0);
            points.fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(p[k]), h.max(p[k])))
        };
        let open = water(empty());
        assert_eq!((open.surfaces, open.shapes.len()), (1, 1));
        // Up to the ground above it, and out over the coast.
        let south = ends(&open, 1).1;
        assert!((south - 450.0).abs() <= 6.0, "{south}");
        assert!(ends(&open, 0).1 >= 1000.0);
        // Where something stands there is ground round it.
        let house = [600.0, 700.0, 800.0].map(|x| [x, 300.0, 1.0]);
        let built = water(Ground::new(&[], &house));
        assert!(area(&built) < area(&open), "{}", area(&built));
    }

    #[test]
    fn water_goes_on_in_the_sheet_beside_it_and_not_behind_its_shore() {
        let strip = |x: f64, z: f64, height: f64, cols: usize, rows: usize| {
            let mut strip = grid(x, z, cols, rows);
            strip.heights.fill(height);
            strip
        };
        let holds = |sheets: &[SurfaceGrid], known: &[SurfaceGrid], at: [f64; 2]| {
            let mut relief = Relief::under(sheets);
            known.iter().for_each(|strip| relief.cover(strip));
            water_on_land(sheets, &[], &land(), &empty(), &relief, &Heights::default())
                .mask
                .holds(at)
        };
        // Two sheets that cross the coast at x 1000. Only the bed of the first is known.
        let sheets = [grid(550.0, 150.0, 5, 3), grid(550.0, 450.0, 5, 3)];
        let bed = strip(550.0, 150.0, -1.0, 5, 1);
        assert!(holds(&sheets, &[bed], [800.0, 600.0]));
        assert!(!holds(&sheets[1..], &[], [800.0, 600.0]));
        // A lake whose shore at x 450 to 550 is known; its sheet goes on behind that.
        let lake = [grid(150.0, 150.0, 6, 4)];
        let known = [
            strip(150.0, 150.0, -1.0, 1, 4),
            strip(450.0, 150.0, 1.0, 1, 4),
        ];
        assert!(holds(&lake, &known, [350.0, 350.0]));
        assert!(!holds(&lake, &known, [650.0, 350.0]));
        // With nothing known all of it is water.
        assert!(holds(&lake, &[], [650.0, 350.0]));
    }

    #[test]
    fn a_ferry_goes_to_the_sea_over_water() {
        // More land to the west, or all of it would be small enough for a leftover.
        let wide = Land::from_mask([-1000.0, 0.0], 100.0, 20, 10, vec![true; 200]);
        // From a terminal inland to the east, over the coast at x 1000.
        let ferry = |to: f64| Route {
            points: vec![[600.0, 500.0], [to, 500.0]],
            kind: "ferry".into(),
            name: String::new(),
        };
        let drawn = |to: f64, ground: &Ground, relief: &Relief| {
            // Only the end inland: the other is at sea.
            let channels = channels(&[ferry(to)], &[]);
            water_on_land(
                &[],
                &channels[..1],
                &wide,
                ground,
                relief,
                &Heights::default(),
            )
        };
        let known = Relief::default();
        let open = drawn(9000.0, &empty(), &known);
        assert_eq!((open.channels, open.shapes.len()), (1, 1));
        assert!(open.mask.holds([1000.0, 500.0]) && !open.mask.holds([400.0, 500.0]));
        // Between two terminals on the same land it need not reach the sea.
        assert_eq!(drawn(900.0, &empty(), &known).channels, 1);
        // It keeps clear of a building beside it.
        let house = Building {
            ring: vec![
                [860.0, 580.0],
                [870.0, 580.0],
                [870.0, 590.0],
                [860.0, 590.0],
            ],
            height: 5,
        };
        let beside = drawn(9000.0, &Ground::new(&[house], &[]), &known);
        assert_eq!(beside.channels, 1);
        assert!(!beside.mask.holds([865.0, 585.0]));
        // A low bank across its way is opened, and a hill there is gone round.
        let with_bank = |height: f64| {
            let mut bank = grid(825.0, 300.0, 1, 4);
            bank.heights.fill(height);
            let mut relief = Relief::under(&[grid(825.0, 300.0, 1, 4)]);
            relief.cover(&bank);
            drawn(9000.0, &empty(), &relief)
        };
        let (low, high) = (with_bank(2.0), with_bank(60.0));
        assert_eq!((low.shapes.len(), high.shapes.len()), (1, 1));
        assert!(low.mask.holds([875.0, 500.0]) && !high.mask.holds([875.0, 500.0]));
    }

    #[test]
    fn a_ferry_along_the_coast_takes_the_short_way_to_the_sea() {
        // The coast is 200 m to the north, and the line crosses it only 2 km farther.
        let wide = Land::from_mask([0.0, 0.0], 100.0, 60, 10, vec![true; 600]);
        let line = Route {
            points: vec![
                [500.0, 200.0],
                [2500.0, 190.0],
                [2900.0, -3000.0],
                [9000.0, -9000.0],
            ],
            kind: "ferry".into(),
            name: String::new(),
        };
        let channels = channels(&[line], &[]);
        let water = water_on_land(
            &[],
            &channels[..1],
            &wide,
            &empty(),
            &Relief::default(),
            &Heights::default(),
        );
        assert_eq!(water.channels, 1);
        assert!(water.mask.holds([500.0, 50.0]) && !water.mask.holds([1500.0, 195.0]));
    }

    #[test]
    fn a_ferry_far_from_all_sea_makes_no_water() {
        let wide = Land::from_mask([0.0, 0.0], 100.0, 200, 60, vec![true; 12_000]);
        let line = Route {
            points: vec![[7000.0, 3000.0], [13_000.0, 3000.0]],
            kind: "ferry".into(),
            name: String::new(),
        };
        let channels = channels(&[line], &[]);
        let water = water_on_land(
            &[],
            &channels,
            &wide,
            &empty(),
            &Relief::default(),
            &Heights::default(),
        );
        assert_eq!((water.channels, water.shapes.len()), (0, 0));
    }

    #[test]
    fn water_is_what_lies_above_the_ground() {
        // A lake of 400 m, too low a road on it to be sure, and ground on its west half
        // that is higher than it, and on its east half lower.
        let lake = [grid(150.0, 150.0, 4, 4)];
        let road = [200.0, 250.0, 300.0].map(|x| [x, 300.0, 1.0]);
        let ground = Ground::new(&[], &road);
        let mut relief = Relief::under(&lake);
        for (x, height) in [(150.0, 1.0), (350.0, -1.0)] {
            let mut half = grid(x, 150.0, 2, 4);
            half.heights.fill(height);
            relief.cover(&half);
        }
        assert_eq!(alone(&lake, &ground).surfaces, 0);
        let water = water_on_land(&lake, &[], &land(), &ground, &relief, &Heights::default());
        assert_eq!((water.surfaces, water.under_ground), (1, 0));
        let west = (water.shapes[0].rings[0].iter()).fold(f64::MAX, |least, p| least.min(p[0]));
        assert!((west - 350.0).abs() <= 6.0, "{west}");
    }

    #[test]
    fn a_dike_parts_the_water_and_a_gap_does_not() {
        let river = [grid(150.0, 150.0, 1, 5)];
        let mut dike = grid(150.0, 300.0, 1, 1);
        dike.corners = vec![
            [150.0, 300.0],
            [250.0, 300.0],
            [150.0, 312.0],
            [250.0, 312.0],
        ];
        dike.heights.fill(2.0);
        let mut relief = Relief::under(&river);
        relief.cover(&dike);
        let parts = |relief| {
            water_on_land(&river, &[], &land(), &empty(), relief, &Heights::default())
                .shapes
                .len()
        };
        assert_eq!((parts(&relief), parts(&Relief::default())), (2, 1));
    }
}
