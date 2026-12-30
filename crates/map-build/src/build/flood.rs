//! Where water goes on over places whose ground is not known, and the tidying of the land
//! that is left between it and the sea.

use super::shore::{CELL_M, Mask, center};
use map_tiles::LandField;
use std::collections::{HashSet, VecDeque};

/// Water goes at most so many cells on from where it is certain: 500 m. That is half of
/// the widest fjords.
const FAR_CELLS: u32 = 167;
/// It does not go through a gap in the known ground narrower than twice so many cells.
const GAP_CELLS: u8 = 3;
/// A surface is searched in up to so many cells: a damaged file must not fill the memory.
const CELLS_MOST: usize = 40_000_000;
/// Land up to twice so many cells wide between water and the sea is a leftover: 60 m.
const THIN_CELLS: usize = 10;
/// So is a piece of land that nothing is known of with fewer cells: 0.1 square kilometers.
const PIECE_CELLS: usize = 11_000;

/// Water goes on so many cells past the coast: 24 m.
const OVER_CELLS: usize = 8;

type Cell = (i32, i32);

/// The cells of a surface of water that may partly be under ground which is not known.
#[derive(Default)]
pub(super) struct Doubtful {
    pub(super) unknown: Vec<Cell>,
    /// Those that are water for certain, or sea.
    pub(super) wet: Vec<Cell>,
    /// Those with ground above the water.
    pub(super) dry: Vec<Cell>,
    /// What stands on the ground, and how many cells round it are ground too.
    pub(super) built: Vec<(Cell, i32)>,
}

const OUTSIDE: u8 = 0;
const UNKNOWN: u8 = 1;
const DRY: u8 = 2;
const WET: u8 = 3;

impl Doubtful {
    /// The unknown cells that are water. The shore of a harbor is known, as the player
    /// drives along it. So water goes on from where it is certain until it comes to ground,
    /// and what lies behind that ground stays dry.
    pub(super) fn water(&self) -> Vec<Cell> {
        let cells = || self.unknown.iter().chain(&self.wet).chain(&self.dry);
        let least = cells().fold((i32::MAX, i32::MAX), |l, c| (l.0.min(c.0), l.1.min(c.1)));
        let most = cells().fold((i32::MIN, i32::MIN), |m, c| (m.0.max(c.0), m.1.max(c.1)));
        if self.wet.is_empty() || self.unknown.is_empty() {
            return Vec::new();
        }
        // With an edge round it, so that every cell has all its neighbors.
        let wide = (i64::from(most.0) - i64::from(least.0) + 3) as usize;
        let high = (i64::from(most.1) - i64::from(least.1) + 3) as usize;
        if wide.saturating_mul(high) > CELLS_MOST {
            return Vec::new();
        }
        let index = |(i, j): Cell| (j - least.1 + 1) as usize * wide + (i - least.0 + 1) as usize;
        let mut state = vec![OUTSIDE; wide * high];
        for (cells, is) in [(&self.unknown, UNKNOWN), (&self.wet, WET), (&self.dry, DRY)] {
            cells.iter().for_each(|cell| state[index(*cell)] = is);
        }
        for ((i, j), round) in &self.built {
            for (di, dj) in disc(*round) {
                let at = (i + di, j + dj);
                let is_inside =
                    (least.0..=most.0).contains(&at.0) && (least.1..=most.1).contains(&at.1);
                if is_inside && state[index(at)] == UNKNOWN {
                    state[index(at)] = DRY;
                }
            }
        }
        let beside = |at: usize| [at + 1, at + wide, at - 1, at - wide];
        // How near the ground is, up to the width of a gap.
        let mut near = vec![u8::MAX; state.len()];
        let mut edge: Vec<usize> = (0..state.len()).filter(|at| state[*at] == DRY).collect();
        edge.iter().for_each(|at| near[*at] = 0);
        for far in 1..=GAP_CELLS {
            let mut next = Vec::new();
            for at in edge.into_iter().flat_map(beside) {
                if near[at] == u8::MAX && matches!(state[at], UNKNOWN | WET) {
                    near[at] = far;
                    next.push(at);
                }
            }
            edge = next;
        }
        let mut water = Vec::new();
        let mut open: VecDeque<(usize, u32)> = (0..state.len())
            .filter(|at| state[*at] == WET)
            .map(|at| (at, 0))
            .collect();
        while let Some((at, far)) = open.pop_front() {
            if far == FAR_CELLS {
                break;
            }
            for next in beside(at) {
                if state[next] == UNKNOWN && near[next] == u8::MAX {
                    state[next] = WET;
                    water.push(next);
                    open.push_back((next, far + 1));
                }
            }
        }
        // Up to the ground, now that it is known on which side.
        let mut edge: Vec<usize> = (0..state.len()).filter(|at| state[*at] == WET).collect();
        for _ in 0..GAP_CELLS {
            let mut next = Vec::new();
            for at in edge.into_iter().flat_map(beside) {
                if state[at] == UNKNOWN {
                    state[at] = WET;
                    next.push(at);
                }
            }
            water.extend(&next);
            edge = next;
        }
        let cell = |at: usize| {
            let (i, j) = ((at % wide) as i32, (at / wide) as i32);
            (i - 1 + least.0, j - 1 + least.1)
        };
        water.into_iter().map(cell).collect()
    }
}

/// The steps to all cells at most so far away.
fn disc(round: i32) -> impl Iterator<Item = Cell> {
    let all = (-round..=round).flat_map(move |i| (-round..=round).map(move |j| (i, j)));
    all.filter(move |(i, j)| i * i + j * j <= round * round)
}

/// Adds to `water` the land that is left between it and the sea past the `coast`: thin
/// strips, and small pieces cut off from the rest. `is_ground` tells land that is there
/// for certain. The coast of the picture is rough, so such land is nowhere in the game.
pub(super) fn tidy_coast(
    water: &mut Mask,
    coast: &LandField,
    is_ground: &(dyn Fn(Cell) -> bool + Sync),
) {
    let is_sea = |(i, j): Cell| {
        let [x, z] = center(i, j, CELL_M);
        !coast.holds(x, z)
    };
    let sea = water.round(|i, j| is_sea((i, j)));
    if sea.is_empty() {
        return;
    }
    // Only what is near the sea: most water is far inland.
    let by_the_sea = sea.clone().grow(2 * THIN_CELLS);
    let mut near = water.in_blocks_of(&by_the_sea);
    near.join(sea.clone());
    let closed = near.clone().close_by(THIN_CELLS);
    for cell in closed.without(&near).within(&by_the_sea).cells() {
        if !is_ground(cell) {
            water.add(cell.0, cell.1);
            near.add(cell.0, cell.1);
        }
    }
    // The pieces beside the water; those that go on far are land.
    let mut land: HashSet<Cell> = HashSet::new();
    let mut left: HashSet<Cell> = HashSet::new();
    let beside = |(i, j): Cell| [(i + 1, j), (i, j + 1), (i - 1, j), (i, j - 1)];
    // The land beside the water where the sea is near.
    let by_water = water.in_blocks_of(&by_the_sea).grow(1);
    let starts = by_water.without(&near).within(&by_the_sea);
    for start in starts.cells() {
        if land.contains(&start) || left.contains(&start) {
            continue;
        }
        let mut piece = HashSet::from([start]);
        let mut open = vec![start];
        let (mut is_land, mut by_sea) = (false, false);
        while let Some(at) = open.pop() {
            if piece.len() > PIECE_CELLS || land.contains(&at) || is_ground(at) {
                is_land = true;
                break;
            }
            for next in beside(at) {
                if is_sea(next) {
                    by_sea = true;
                } else if !water.has(next.0, next.1) && piece.insert(next) {
                    open.push(next);
                }
            }
        }
        if is_land || !by_sea {
            land.extend(piece);
        } else {
            left.extend(piece);
        }
    }
    for (i, j) in left {
        water.add(i, j);
    }
    // Out over the coast, or a line of it would stay between the two.
    let over = water.in_blocks_of(&by_the_sea).grow(OVER_CELLS);
    water.join(over.within(&sea));
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_tiles::Land;

    /// The cells of a rectangle.
    fn cells(i: std::ops::Range<i32>, j: std::ops::Range<i32>) -> Vec<Cell> {
        i.flat_map(|i| j.clone().map(move |j| (i, j))).collect()
    }

    #[test]
    fn a_harbor_fills_up_to_its_shore_without_stripes() {
        // Certain water at the west end, a shore to the south with a step in it.
        let mut dry = cells(0..100, 50..52);
        dry.extend(cells(60..61, 49..50));
        let step = |cell: &Cell| !(cell.0 == 60 && cell.1 == 49);
        let doubtful = Doubtful {
            unknown: cells(5..100, 0..50).into_iter().filter(step).collect(),
            wet: cells(0..5, 0..50),
            dry,
            built: Vec::new(),
        };
        assert_eq!(doubtful.water().len(), doubtful.unknown.len());
    }

    #[test]
    fn water_stops_at_ground_and_does_not_go_through_a_gap_in_it() {
        let shore = |gap: i32| Doubtful {
            unknown: cells(5..100, 0..50)
                .into_iter()
                .filter(|c| c.0 != 40 || (20..20 + gap).contains(&c.1))
                .collect(),
            wet: cells(0..5, 0..50),
            dry: cells(40..41, 0..50)
                .into_iter()
                .filter(|c| !(20..20 + gap).contains(&c.1))
                .collect(),
            built: vec![((20, 25), 4)],
        };
        let water = shore(4).water();
        assert!(water.iter().all(|c| c.0 <= 43), "a gap of 12 m");
        assert!(
            water.contains(&(39, 5)) && !water.contains(&(20, 27)),
            "a house"
        );
        assert!(shore(20).water().contains(&(90, 25)), "a wide mouth");
        // From nothing that is certain nothing goes on.
        let mut none = shore(4);
        none.wet.clear();
        assert!(none.water().is_empty());
    }

    #[test]
    fn land_left_over_at_the_coast_goes_and_an_island_that_is_known_stays() {
        // Land 1200 m wide, with sea to the north of z 0.
        let land = Land::from_mask([0.0, 0.0], 100.0, 12, 12, vec![true; 144]);
        let coast = land.field(1);
        let water = |from: i32| {
            // A bay 600 m wide that ends short of the coast.
            let mut water = Mask::default();
            cells(100..300, from..200)
                .iter()
                .for_each(|c| water.add(c.0, c.1));
            water
        };
        let holds = |water: &Mask, z: f64| water.holds([600.0, z]);
        let mut thin = water(15);
        tidy_coast(&mut thin, &coast, &|_| false);
        assert!(holds(&thin, 20.0) && holds(&thin, -20.0) && !holds(&thin, -40.0));
        let mut known = water(15);
        tidy_coast(&mut known, &coast, &|_| true);
        assert!(!holds(&known, 20.0));
        let mut wide = water(60);
        tidy_coast(&mut wide, &coast, &|_| false);
        assert!(!holds(&wide, 90.0));
        // A piece of land with water on all sides but that of the sea.
        let mut cut = water(60);
        for c in cells(100..110, 0..60).iter().chain(&cells(170..300, 0..60)) {
            cut.add(c.0, c.1);
        }
        let mut island = cut.clone();
        tidy_coast(&mut cut, &coast, &|_| false);
        assert!(cut.holds([420.0, 90.0]));
        tidy_coast(&mut island, &coast, &|c| c == (140, 30));
        assert!(!island.holds([420.0, 90.0]));
    }
}
