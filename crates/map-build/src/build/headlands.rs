//! The land of the picture that is left between the sheets of the sea.
//!
//! The game lays the sea beside its roads in broad sheets, and only where one sees it. The
//! coast of the picture can be a kilometer farther out. Between two sheets its land then
//! stands out into the sea with straight sides, where the game has nothing.

use super::shore::{CELL_M, Mask, center};
use map_tiles::LandField;
use rayon::prelude::*;

/// Cells of the water along the side of a cell here, and that in meters: 24 m.
pub(super) const SIDE: i32 = 8;
pub(super) const SIDE_M: f64 = SIDE as f64 * CELL_M;
/// Water narrower than twice so many cells is no sheet of the sea but a river: 190 m.
const BROAD_CELLS: usize = 4;
/// Land up to twice so many cells wide between the sheets goes, and the corners of wider
/// land are cut as round: 1 km.
const ROUND_CELLS: usize = 42;
/// What the coast of the picture has narrower than twice so many cells is rough, and no
/// cape: 140 m.
const CAPE_CELLS: usize = 3;
/// The land stays so many cells round what is known to be there: 96 m.
const KEPT_CELLS: usize = 4;

/// Adds to `water` the land that is left between its sheets and the sea past the `coast`.
/// `is_known` tells whether the game has something within so many meters of a place.
/// Gives the area in square meters.
pub(super) fn open_headlands(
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
    // What is as narrow on the picture is a cape, a spit or an island, and was drawn there.
    let sea = (sheets.clone().grow_round(2 * ROUND_CELLS)).round(is_sea);
    let mut open = sea.clone();
    open.join(sheets.clone());
    let (drawn, left) = rayon::join(
        || sea.close_round(ROUND_CELLS),
        || open.clone().close_round(ROUND_CELLS),
    );
    let left = left.without(&open).without(&wet).without(&drawn);
    // Nor is such a cape cut off: what joins it to the rest stays with it.
    let capes = (drawn.without(&open).without(&wet)).open_round(CAPE_CELLS);
    let joins = left.connected_to(&capes);
    let left = left.without(&joins);
    let known: Vec<(i32, i32)> = (left.clone().grow_round(KEPT_CELLS).cells())
        .collect::<Vec<_>>()
        .into_par_iter()
        .filter(|(i, j)| is_known(center(*i, *j, SIDE_M), SIDE_M / 2.0))
        .collect();
    let mut kept = Mask::default();
    known.iter().for_each(|(i, j)| kept.add(*i, *j));
    // Only what a sheet is beside: a cape or an island of the picture away from them stays.
    let gone = left
        .without(&kept.clone().grow_round(KEPT_CELLS))
        .connected_to(&sheets);
    let area = gone.cells().count() as f64 * SIDE_M * SIDE_M;
    // Up to the sides of the sheets, which are finer.
    water.join(gone.grow_round(1).without(&kept).fine(SIDE));
    area
}

/// The sheets of the water that are open to the `sea`, in cells of `SIDE`. A river at its
/// mouth is too narrow.
pub(super) fn sheets_of_the_sea(wet: &Mask, sea: &Mask) -> Mask {
    let mut all = wet.clone();
    all.join(sea.clone());
    let broad = all.open_round(BROAD_CELLS).without(sea);
    broad.connected_to(sea)
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_tiles::Land;

    /// Land west of x 6000 with sea past it, but for a cape 600 m wide at z 10000, in cells of
    /// 100 m.
    fn coast() -> LandField {
        let is_land = |at: usize| {
            let (i, j) = (at % 80, at / 80);
            i < 60 || (97..103).contains(&j)
        };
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

    /// A road along z at x 4900, and the sheets of the sea beside it.
    const SHEETS: [[i32; 4]; 2] = [[5000, 6000, 3000, 4500], [5000, 6000, 6000, 7500]];

    fn road(at: [f64; 2], far: f64) -> bool {
        (at[0] - 4900.0).abs() <= far
    }

    #[test]
    fn land_between_two_sheets_of_the_sea_goes_up_to_what_is_known() {
        let mut open = water(&SHEETS);
        let area = open_headlands(&mut open, &coast(), &road);
        assert!(open.holds([5500.0, 5250.0]) && open.holds([5950.0, 5250.0]));
        assert!(!open.holds([4950.0, 5250.0]) && !open.holds([4000.0, 5250.0]));
        // Most of 1000 by 1500 m, and the corners past the two sheets.
        assert!((1.2e6..2.2e6).contains(&area), "{area}");
        // The game has something there.
        let mut town = water(&SHEETS);
        let known = |at: [f64; 2], far: f64| road(at, far) || (4500.0..6000.0).contains(&at[1]);
        open_headlands(&mut town, &coast(), &known);
        assert!(!town.holds([5500.0, 5250.0]));
    }

    #[test]
    fn the_corner_past_a_single_sheet_is_cut_and_the_coast_stays() {
        let mut open = water(&SHEETS[..1]);
        open_headlands(&mut open, &coast(), &road);
        assert!(open.holds([5900.0, 4600.0]));
        assert!(!open.holds([5900.0, 6000.0]) && !open.holds([5200.0, 4900.0]));
    }

    #[test]
    fn a_river_and_a_lake_open_nothing() {
        // Mouths 90 m wide, and lakes that do not go to the sea.
        for narrow in [
            [[5000, 6000, 4000, 4090], [5000, 6000, 5000, 5090]],
            [[4000, 5400, 3000, 4500], [4000, 5400, 5000, 6500]],
        ] {
            let mut same = water(&narrow);
            let area = open_headlands(&mut same, &coast(), &|_, _| false);
            assert!(area == 0.0 && same == water(&narrow));
        }
    }

    #[test]
    fn a_cape_of_the_picture_stays_with_what_joins_it_to_the_land() {
        let sheets = [[5000, 6000, 8200, 9700], [5000, 6000, 10300, 11800]];
        let mut open = water(&sheets);
        open_headlands(&mut open, &coast(), &road);
        for x in [5200.0, 5800.0, 6500.0] {
            assert!(!open.holds([x, 10000.0]), "{x}");
        }
    }
}
