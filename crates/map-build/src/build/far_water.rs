//! Water that the game has only in its files: sheets of the sea that go on over the land of
//! the picture, far from every road.
//!
//! A map mod can lay the sea in sheets of many kilometers, past the far shore of a gulf or
//! behind a town on the coast. Nobody sees them there from a road, and the map of the game has
//! land there.

use super::shore::{CELL_M, Mask, center};
use map_tiles::LandField;
use std::collections::HashSet;

/// Cells of the water along the side of a cell here, and that in meters: 24 m.
const SIDE: i32 = 8;
const SIDE_M: f64 = SIDE as f64 * CELL_M;
/// Water is far from the roads past so many cells: 1 km. Behind a road, where the sea is
/// farther than from the road itself, it is past so many: 300 m.
const FAR_CELLS: u32 = 42;
const BEHIND_CELLS: u32 = 12;
/// Water narrower than twice so many cells is no sheet but a canal or a river: 190 m.
const BROAD_CELLS: usize = 4;
/// Less far water than this is left as it is, in square meters.
const LEAST_M2: f64 = 50_000.0;
/// On its way to the sea water spreads sideways where the sea is as near, to about so many
/// cells: 100 m.
const BAND_CELLS: u32 = 4;
/// A pool that is cut off from the sea goes too if it was cut along so much of its shore.
const CUT_SHARE: f64 = 0.25;
/// A piece is looked at in a box of up to so many cells: a damaged file must not fill the
/// memory.
const CELLS_MOST: usize = 20_000_000;
/// The steps to a neighbor at the side and at the corner, in distances.
const STEP: u32 = 5;
const DIAGONAL: u32 = 7;

type Cell = (i32, i32);

/// Takes from `water` the sheets that are on the land of the `coast`, far from all `roads` and
/// open to the sea. What is on the way from the water before a road to the sea stays, and so
/// does what ends for the most part at other water or at ground that `is_known`, as the head
/// of a bay. Without any road nothing goes. Gives the area in square meters.
pub(super) fn leave_far_water(
    water: &mut Mask,
    coast: &LandField,
    roads: impl Iterator<Item = [f64; 2]>,
    is_known: &dyn Fn([f64; 2]) -> bool,
) -> f64 {
    let is_sea = |(i, j): Cell| {
        let [x, z] = center(i, j, SIDE_M);
        !coast.holds(x, z)
    };
    let mut near = Mask::default();
    for at in roads {
        let [i, j] = at.map(|v| (v / SIDE_M).floor() as i32);
        near.add(i, j);
    }
    if near.is_empty() {
        return 0.0;
    }
    let wet = water.coarse(SIDE);
    let sea = wet.round(|i, j| is_sea((i, j)));
    let by_roads = near.clone().grow_round(BEHIND_CELLS as usize);
    let far = wet.clone().without(&by_roads).without(&sea);
    let mut gone = Mask::default();
    for piece in pieces(far.cells(), &|(i, j)| far.has(i, j)) {
        if piece.len() as f64 * SIDE_M * SIDE_M < LEAST_M2 {
            continue;
        }
        // Lakes stay: the map of the game often leaves them out.
        if !piece.iter().flat_map(|at| beside(*at)).any(is_sea) {
            continue;
        }
        let left = off_the_way(&piece, &wet, &near, &is_sea);
        let broad = left.clone().open_round(BROAD_CELLS);
        for part in pieces(left.cells(), &|(i, j)| left.has(i, j)) {
            if !part.iter().any(|(i, j)| broad.has(*i, *j)) {
                continue;
            }
            let (mut held, mut open) = (0_usize, 0_usize);
            for (i, j) in part.iter().flat_map(|at| beside(*at)) {
                if is_sea((i, j)) || left.has(i, j) {
                    continue;
                }
                if wet.has(i, j) || is_known(center(i, j, SIDE_M)) {
                    held += 1;
                } else {
                    open += 1;
                }
            }
            let area = part.len() as f64 * SIDE_M * SIDE_M;
            if area >= LEAST_M2 && open > held {
                part.into_iter().for_each(|(i, j)| gone.add(i, j));
            }
        }
    }
    // What is cut off from the sea by that was the end of the same sheet.
    let rest = wet.clone().without(&gone).without(&sea);
    for piece in pieces(rest.connected_to(&gone).cells(), &|(i, j)| rest.has(i, j)) {
        let (mut cut, mut shore, mut by_sea) = (0_usize, 0_usize, false);
        for (i, j) in piece.iter().flat_map(|at| beside(*at)) {
            by_sea |= is_sea((i, j));
            cut += usize::from(gone.has(i, j));
            shore += usize::from(!wet.has(i, j));
        }
        if !by_sea && CUT_SHARE * shore as f64 <= cut as f64 {
            piece.into_iter().for_each(|(i, j)| gone.add(i, j));
        }
    }
    let area = gone.cells().count() as f64 * SIDE_M * SIDE_M;
    // With its rim, where less than half of a cell is water.
    let rest = wet.without(&gone);
    *water = std::mem::take(water).without(&gone.grow(1).without(&rest).fine(SIDE));
    area
}

pub(super) fn beside((i, j): Cell) -> [Cell; 4] {
    [(i + 1, j), (i, j + 1), (i - 1, j), (i, j - 1)]
}

/// The pieces that some cells make with their neighbors.
pub(super) fn pieces(
    cells: impl Iterator<Item = Cell>,
    is_part: &dyn Fn(Cell) -> bool,
) -> Vec<Vec<Cell>> {
    let mut seen: HashSet<Cell> = HashSet::new();
    let mut all = Vec::new();
    for start in cells {
        if !seen.insert(start) {
            continue;
        }
        let (mut piece, mut next) = (vec![start], 0);
        while let Some(at) = piece.get(next).copied() {
            next += 1;
            for at in beside(at) {
                if is_part(at) && seen.insert(at) {
                    piece.push(at);
                }
            }
        }
        all.push(piece);
    }
    all
}

/// The cells of a piece of water that are far from the `roads` and not on the way from the
/// water before a road to the sea: on the way the sea comes nearer all the time.
fn off_the_way(piece: &[Cell], wet: &Mask, roads: &Mask, is_sea: &dyn Fn(Cell) -> bool) -> Mask {
    let round = FAR_CELLS as i32 + 1;
    let least = |pick: fn(&Cell) -> i32| piece.iter().map(pick).min().unwrap_or(0) - round;
    let most = |pick: fn(&Cell) -> i32| piece.iter().map(pick).max().unwrap_or(0) + round;
    let low = (least(|c| c.0), least(|c| c.1));
    let wide = (i64::from(most(|c| c.0)) - i64::from(low.0) + 1) as usize;
    let tall = (i64::from(most(|c| c.1)) - i64::from(low.1) + 1) as usize;
    let mut left = Mask::default();
    if wide.saturating_mul(tall) > CELLS_MOST {
        return left;
    }
    let cell = |at: usize| ((at % wide) as i32 + low.0, (at / wide) as i32 + low.1);
    let (to_sea, _) = distances((0..wide * tall).map(|at| is_sea(cell(at))), wide);
    let is_road = |at| {
        let (i, j) = cell(at);
        roads.has(i, j)
    };
    let (to_road, road) = distances((0..wide * tall).map(is_road), wide);
    let is_behind = |at: usize| to_sea[at] > to_sea[road[at] as usize] + STEP * BAND_CELLS;
    let band = |at: usize| to_sea[at] / (STEP * BAND_CELLS);

    let mut is_left = vec![false; wide * tall];
    let mut open = Vec::new();
    for at in 0..wide * tall {
        let (i, j) = cell(at);
        if !wet.has(i, j) || is_sea((i, j)) {
            continue;
        }
        let far = if is_behind(at) {
            BEHIND_CELLS
        } else {
            FAR_CELLS
        };
        if to_road[at] > STEP * far {
            is_left[at] = true;
        } else if !is_behind(at) {
            open.push(at);
        }
    }
    while let Some(at) = open.pop() {
        // At the sea the way ends: it does not go on along the coast.
        if band(at) == 0 {
            continue;
        }
        let (x, y) = (at % wide, at / wide);
        let next = [
            (x > 0).then(|| at - 1),
            (x + 1 < wide).then(|| at + 1),
            (y > 0).then(|| at - wide),
            (y + 1 < tall).then(|| at + wide),
        ];
        for next in next.into_iter().flatten() {
            if is_left[next] && band(next) <= band(at) {
                is_left[next] = false;
                open.push(next);
            }
        }
    }
    for (i, j) in piece {
        let at = (j - low.1) as usize * wide + (i - low.0) as usize;
        if is_left[at] {
            left.add(*i, *j);
        }
    }
    left
}

/// How far each cell of a grid is from the nearest of some, and which that is.
fn distances(from: impl Iterator<Item = bool>, wide: usize) -> (Vec<u32>, Vec<u32>) {
    let mut far: Vec<u32> = from.map(|is| if is { 0 } else { u32::MAX / 2 }).collect();
    let mut nearest: Vec<u32> = (0..far.len() as u32).collect();
    let (columns, rows) = (wide as isize, (far.len() / wide) as isize);
    // Down the grid with the neighbors before a cell, then up with those after it.
    for side in [-1, 1] {
        for n in 0..far.len() {
            let at = if side < 0 { n } else { far.len() - 1 - n };
            let (x, y) = (at as isize % columns, at as isize / columns);
            for (dx, dy, step) in [
                (side, 0, STEP),
                (0, side, STEP),
                (-1, side, DIAGONAL),
                (1, side, DIAGONAL),
            ] {
                if !(0..columns).contains(&(x + dx)) || !(0..rows).contains(&(y + dy)) {
                    continue;
                }
                let by = ((y + dy) * columns + x + dx) as usize;
                if far[by] + step < far[at] {
                    far[at] = far[by] + step;
                    nearest[at] = nearest[by];
                }
            }
        }
    }
    (far, nearest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_tiles::Land;

    /// Sea from x 3000 to `east`, with land on both sides, in cells of 100 m.
    fn coast(east: usize) -> LandField {
        let is_land = |at: usize| !(30..east / 100).contains(&(at % 160));
        let mask = (0..160 * 160).map(is_land).collect();
        Land::from_mask([0.0, 0.0], 100.0, 160, 160, mask).field(1)
    }

    /// Water in a rectangle: from and to which x and z.
    fn sheet(west: i32, east: i32, north: i32, south: i32) -> Mask {
        let mut water = Mask::default();
        for i in west / 3..east / 3 {
            (north / 3..south / 3).for_each(|j| water.add(i, j));
        }
        water
    }

    /// A road from a place to another.
    fn road(from: [f64; 2], to: [f64; 2]) -> impl Iterator<Item = [f64; 2]> {
        (0..=1000).map(move |n| {
            let part = f64::from(n) / 1000.0;
            [0, 1].map(|k| from[k] + (to[k] - from[k]) * part)
        })
    }

    fn nothing(_: [f64; 2]) -> bool {
        false
    }

    #[test]
    fn a_sheet_ends_at_the_far_shore_of_a_gulf() {
        let mut water = sheet(2400, 10_000, 6000, 9000);
        let road = road([2000.0, 0.0], [2000.0, 16_000.0]);
        let area = leave_far_water(&mut water, &coast(6000), road, &nothing);
        assert!(water.holds([2600.0, 7500.0]));
        for x in [6200.0, 8000.0, 9900.0] {
            assert!(!water.holds([x, 7500.0]), "{x}");
        }
        // 4000 by 3000 m.
        assert!((11.0e6..13.0e6).contains(&area), "{area}");
    }

    #[test]
    fn a_sheet_does_not_go_round_behind_a_town_on_the_coast() {
        // The sea is east of the town, and the sheet goes round the land it stands on.
        let around = || sheet(200, 3000, 4000, 11_000).without(&sheet(2100, 2800, 5500, 8500));
        let town = || road([2500.0, 6000.0], [2500.0, 8000.0]);
        let mut water = around();
        leave_far_water(&mut water, &coast(16_000), town(), &nothing);
        assert!(water.holds([2900.0, 7000.0]));
        assert!(!water.holds([2000.0, 7000.0]) && !water.holds([500.0, 7000.0]));
        // Water that only the road parts from the sea is a lagoon.
        let lagoon = || sheet(200, 3000, 6000, 8000);
        let mut water = lagoon();
        leave_far_water(&mut water, &coast(16_000), town(), &nothing);
        assert!(water == lagoon());
    }

    #[test]
    fn a_bay_with_a_road_at_its_head_stays_up_to_the_sea() {
        let bay = || sheet(6000, 12_000, 7000, 7600);
        let mut water = bay();
        let road = road([12_200.0, 6000.0], [12_200.0, 9000.0]);
        let area = leave_far_water(&mut water, &coast(6000), road, &nothing);
        assert!(area == 0.0 && water == bay(), "{area}");
    }

    #[test]
    fn a_canal_a_lake_and_water_with_known_ground_round_it_stay() {
        let cases = [
            (sheet(6000, 12_000, 7000, 7100), false),
            (sheet(8000, 12_000, 6000, 9000), false),
            (sheet(6000, 12_000, 6000, 9000), true),
        ];
        for (n, (mut water, is_known)) in cases.into_iter().enumerate() {
            let road = road([2000.0, 0.0], [2000.0, 16_000.0]);
            let area = leave_far_water(&mut water, &coast(6000), road, &|_| is_known);
            assert!(area == 0.0, "{n}: {area}");
        }
    }

    #[test]
    fn without_roads_nothing_goes() {
        let mut water = sheet(2400, 10_000, 6000, 9000);
        let area = leave_far_water(&mut water, &coast(6000), std::iter::empty(), &nothing);
        assert!(area == 0.0 && water.holds([9000.0, 7500.0]));
    }

    #[test]
    fn distances_lead_to_the_nearest() {
        let (far, nearest) = distances((0..25).map(|at| at == 0 || at == 24), 5);
        assert_eq!((far[2], nearest[2]), (2 * STEP, 0));
        assert_eq!((far[18], nearest[18]), (DIAGONAL, 24));
    }
}
