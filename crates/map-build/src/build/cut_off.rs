//! The land of the picture that the sheets of the sea cut off from the rest.
//!
//! A sheet beside a road can be narrower than the land of the picture there. What is left of
//! that land between the sheet and the sea then is an island with one straight side, which
//! neither the game nor its map has.

use super::far_water::{beside, pieces};
use super::headlands::{SIDE, SIDE_M, sheets_of_the_sea};
use super::shore::{Mask, center};
use map_tiles::LandField;

/// Land narrower than twice so many cells joins nothing: 140 m.
const NECK_CELLS: usize = 3;
/// Land that goes on so many cells past the sheets is no piece that was cut off: 2 km.
const ROUND_CELLS: usize = 84;
/// Larger pieces stay, in square meters.
const MOST_M2: f64 = 5.0e6;
/// So much of the shore of a piece is at the sheets at least.
const SHEET_SHARE: f64 = 0.33;

/// Adds to `water` the pieces of land that its sheets cut off from the rest, where the land
/// of the `coast` is one. `is_known` tells whether the game has something within so many
/// meters of a place. Gives the area in square meters.
pub(super) fn drop_cut_off(
    water: &mut Mask,
    coast: &LandField,
    is_known: &(dyn Fn([f64; 2], f64) -> bool + Sync),
) -> f64 {
    let is_sea = |i: i32, j: i32| {
        let [x, z] = center(i, j, SIDE_M);
        !coast.holds(x, z)
    };
    let wet = water.coarse(SIDE);
    let sheets = sheets_of_the_sea(&wet, &wet.round(is_sea));
    if sheets.is_empty() {
        return 0.0;
    }
    // The land of the picture round the sheets, and what the water leaves of it.
    let region = sheets.clone().grow_round(ROUND_CELLS);
    let sea = region.round(is_sea);
    let picture = region.clone().without(&sea);
    let land = picture.clone().without(&wet);
    let goes_on = |piece: &[(i32, i32)]| {
        (piece.iter().flat_map(|at| beside(*at)))
            .any(|(i, j)| !region.has(i, j) && !sea.has(i, j) && !wet.has(i, j))
    };
    let mut main = Mask::default();
    let firm = picture.open_round(NECK_CELLS);
    for piece in pieces(firm.cells(), &|(i, j)| firm.has(i, j)) {
        if goes_on(&piece) {
            piece.into_iter().for_each(|(i, j)| main.add(i, j));
        }
    }
    let firm = land.clone().open_round(NECK_CELLS).within(&land);
    let mut gone = Mask::default();
    for piece in pieces(firm.cells(), &|(i, j)| firm.has(i, j)) {
        let area = piece.len() as f64 * SIDE_M * SIDE_M;
        if area > MOST_M2 || goes_on(&piece) {
            continue;
        }
        let was_joined = piece.iter().any(|(i, j)| main.has(*i, *j));
        let (mut by_sheet, mut by_sea) = (0_usize, 0_usize);
        for (i, j) in piece.iter().flat_map(|at| beside(*at)) {
            by_sheet += usize::from(sheets.has(i, j));
            by_sea += usize::from(sea.has(i, j));
        }
        let known = piece
            .iter()
            .any(|(i, j)| is_known(center(*i, *j, SIDE_M), SIDE_M / 2.0));
        let share = by_sheet as f64 / (by_sheet + by_sea).max(1) as f64;
        if was_joined && !known && by_sea > 0 && share >= SHEET_SHARE {
            piece.into_iter().for_each(|(i, j)| gone.add(i, j));
        }
    }
    // With the necks and the points beside them.
    let thin = land.clone().without(&firm);
    let ends = thin.connected_to(&gone).cells().collect::<Vec<_>>();
    for (i, j) in ends {
        if !is_known(center(i, j, SIDE_M), SIDE_M / 2.0) {
            gone.add(i, j);
        }
    }
    let area = gone.cells().count() as f64 * SIDE_M * SIDE_M;
    let rest = land.without(&gone);
    water.join(gone.grow_round(1).without(&rest).fine(SIDE));
    area
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_tiles::Land;

    /// Land west of x 6000 with sea past it, in cells of 100 m, and in `is_sea` too.
    fn coast(is_sea: fn(usize, usize) -> bool) -> LandField {
        let is_land = |at: usize| at % 80 < 60 && !is_sea(at % 80, at / 80);
        let mask = (0..80 * 160).map(is_land).collect();
        Land::from_mask([0.0, 0.0], 100.0, 80, 160, mask).field(1)
    }

    /// Water in rectangles: from and to which x and z.
    fn water(sheets: &[[i32; 4]]) -> Mask {
        let mut water = Mask::default();
        for [west, east, north, south] in sheets.iter().map(|sheet| sheet.map(|v| v / 3)) {
            for (i, j) in (west..east).flat_map(|i| (north..south).map(move |j| (i, j))) {
                water.add(i, j);
            }
        }
        water
    }

    /// A sheet along the coast that is open to the sea at both of its ends. The land past it
    /// is 800 by 4000 m.
    const ROUND: [[i32; 4]; 3] = [
        [4000, 5200, 3000, 9000],
        [5200, 6000, 3000, 4000],
        [5200, 6000, 8000, 9000],
    ];
    const LEFT: [f64; 2] = [5600.0, 6000.0];

    #[test]
    fn land_that_a_sheet_cuts_off_goes_if_the_game_has_nothing_on_it() {
        let coast = coast(|_, _| false);
        let mut open = water(&ROUND);
        let area = drop_cut_off(&mut open, &coast, &|_, _| false);
        assert!(open.holds(LEFT) && !open.holds([3900.0, 6000.0]));
        assert!((3.0e6..3.5e6).contains(&area), "{area}");
        let house = |at: [f64; 2], far: f64| (0..2).all(|k| (at[k] - LEFT[k]).abs() <= far);
        let mut built = water(&ROUND);
        assert!(drop_cut_off(&mut built, &coast, &house) == 0.0 && !built.holds(LEFT));
    }

    #[test]
    fn a_neck_of_land_goes_with_the_piece_it_joins() {
        // Land 90 m wide across the water at the north end.
        let neck = water(&[[5499, 5589, 3000, 4000]]);
        let mut open = water(&ROUND).without(&neck);
        drop_cut_off(&mut open, &coast(|_, _| false), &|_, _| false);
        assert!(open.holds(LEFT) && open.holds([5545.0, 3600.0]));
        // Land 300 m wide holds it.
        let neck = water(&[[5400, 5700, 3000, 4000]]);
        let mut held = water(&ROUND).without(&neck);
        assert!(drop_cut_off(&mut held, &coast(|_, _| false), &|_, _| false) == 0.0);
    }

    #[test]
    fn a_cape_and_an_island_of_the_picture_stay() {
        // Open to the sea at one end only.
        let mut cape = water(&ROUND[..2]);
        assert!(drop_cut_off(&mut cape, &coast(|_, _| false), &|_, _| false) == 0.0);
        // The picture has water there too, and the sheet only covers the shore.
        let island = coast(|i, j| {
            (40..50).contains(&i) && (30..90).contains(&j)
                || (50..60).contains(&i) && ((30..40).contains(&j) || (80..90).contains(&j))
        });
        let mut shore = water(&[[4980, 5300, 4000, 8000]]);
        assert!(drop_cut_off(&mut shore, &island, &|_, _| false) == 0.0);
        assert!(!shore.holds(LEFT));
    }
}
