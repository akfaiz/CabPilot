//! Where water goes on over places whose ground is not known, and the tidying of the land
//! that is left between it and the sea.

use super::shore::{CELL_M, Mask, center};
use map_tiles::LandField;
use std::collections::{BTreeSet, HashSet, VecDeque};

/// Water goes at most so many cells on from where it is certain, but for the way to the
/// sea: 500 m. That is half of the widest fjords.
pub(super) const FAR_CELLS: u32 = 167;
/// It does not go through a gap in the known ground narrower than twice so many cells.
const GAP_CELLS: u8 = 3;
/// On the way to the sea it spreads sideways where the sea is as near, to so many cells.
const BAND_CELLS: u16 = 10;
/// A surface is searched in up to so many cells: a damaged file must not fill the memory.
const CELLS_MOST: usize = 40_000_000;
/// Land up to twice so many cells wide between water and the sea is a leftover: 60 m.
const THIN_CELLS: usize = 10;
/// Where the picture has sea, and the land was only made for a town near it, up to twice so
/// many: 300 m.
const FILLED_CELLS: usize = 50;
/// So is a piece of land that nothing is known of, up to 1 square kilometer. It is looked
/// for in squares of so many cells a side, 12 m.
const PIECE_SIDE: i32 = 4;
const PIECE_SQUARES: usize = 6_900;

/// Water goes on so many cells past the coast: 24 m.
const OVER_CELLS: usize = 8;

type Cell = (i32, i32);

/// The cells of a surface of water that may partly be under ground which is not known.
#[derive(Default)]
pub(super) struct Doubtful {
    pub(super) unknown: Vec<Cell>,
    /// Those that are water for certain, or sea.
    pub(super) wet: Vec<Cell>,
    /// The unknown ones beside water that is drawn already.
    pub(super) beside: Vec<Cell>,
    /// The unknown ones that are at the sea.
    pub(super) by_sea: Vec<Cell>,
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
    /// and what lies behind that ground stays dry. Towards the sea it goes on however far
    /// that is, since there is only water between a shore and the sea.
    ///
    /// Elsewhere it goes on for at most `reach` cells, and then over what is left with water
    /// and ground on all sides, such as the middle of a lake.
    pub(super) fn water(&self, reach: u32) -> Vec<Cell> {
        let cells = || self.unknown.iter().chain(&self.wet).chain(&self.dry);
        let least = cells().fold((i32::MAX, i32::MAX), |l, c| (l.0.min(c.0), l.1.min(c.1)));
        let most = cells().fold((i32::MIN, i32::MIN), |m, c| (m.0.max(c.0), m.1.max(c.1)));
        if (self.wet.is_empty() && self.beside.is_empty()) || self.unknown.is_empty() {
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
        for at in self.beside.iter().map(|cell| index(*cell)) {
            if state[at] == UNKNOWN && near[at] == u8::MAX {
                state[at] = WET;
                water.push(at);
            }
        }
        let is_free = |at: usize| state[at] != OUTSIDE && near[at] == u8::MAX;
        // How far the sea is.
        let mut to_sea = vec![u16::MAX; state.len()];
        let mut open: VecDeque<usize> = VecDeque::new();
        for at in self.by_sea.iter().map(|cell| index(*cell)) {
            if is_free(at) && to_sea[at] != 0 {
                to_sea[at] = 0;
                open.push_back(at);
            }
        }
        while let Some(at) = open.pop_front() {
            let far = to_sea[at].saturating_add(1);
            for next in beside(at) {
                if to_sea[next] == u16::MAX && far < u16::MAX && is_free(next) {
                    to_sea[next] = far;
                    open.push_back(next);
                }
            }
        }
        let mut open: Vec<usize> = (0..state.len())
            .filter(|at| state[*at] == WET && to_sea[*at] != u16::MAX)
            .collect();
        while let Some(at) = open.pop() {
            for next in beside(at) {
                if state[next] == UNKNOWN
                    && near[next] == u8::MAX
                    && to_sea[next] / BAND_CELLS <= to_sea[at] / BAND_CELLS
                {
                    state[next] = WET;
                    water.push(next);
                    open.push(next);
                }
            }
        }
        let mut open: VecDeque<(usize, u32)> = (0..state.len())
            .filter(|at| state[*at] == WET)
            .map(|at| (at, 0))
            .collect();
        while let Some((at, far)) = open.pop_front() {
            if far == reach {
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
        // What is left in the middle: the pieces that do not go to the edge.
        let mut seen = vec![false; state.len()];
        for start in 0..state.len() {
            if state[start] != UNKNOWN || near[start] != u8::MAX || seen[start] {
                continue;
            }
            seen[start] = true;
            let (mut piece, mut next_at) = (vec![start], 0);
            let (mut at_edge, mut by_water) = (false, false);
            while let Some(at) = piece.get(next_at).copied() {
                next_at += 1;
                for next in beside(at) {
                    match state[next] {
                        OUTSIDE => at_edge = true,
                        WET => by_water = true,
                        UNKNOWN if near[next] == u8::MAX && !seen[next] => {
                            seen[next] = true;
                            piece.push(next);
                        }
                        _ => {}
                    }
                }
            }
            if by_water && !at_edge {
                piece.iter().for_each(|at| state[*at] = WET);
                water.extend(piece);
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
/// for certain, `is_filled` land that is sea on the picture. The coast of the picture is rough, so such land is nowhere in the game.
pub(super) fn tidy_coast(
    water: &mut Mask,
    coast: &LandField,
    is_ground: &(dyn Fn(Cell) -> bool + Sync),
    is_filled: &(dyn Fn(Cell) -> bool + Sync),
) {
    let is_sea = |(i, j): Cell| {
        let [x, z] = center(i, j, CELL_M);
        !coast.holds(x, z)
    };
    let sea = water.round(|i, j| is_sea((i, j)));
    if sea.is_empty() {
        return;
    }
    // What was made land for a town, over the sea of the picture, parts no water from it.
    let filled = water.round(|i, j| is_filled((i, j)) && !is_sea((i, j)));
    if !filled.is_empty() {
        let mut near = water.in_blocks_of(&filled);
        near.join(sea.in_blocks_of(&filled));
        for cell in near.close_by(FILLED_CELLS).within(&filled).cells() {
            if !is_ground(cell) {
                water.add(cell.0, cell.1);
            }
        }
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
    // The pieces beside the water where the sea is near; those that go on far are land.
    let mut land: HashSet<Cell> = HashSet::new();
    let mut left: HashSet<Cell> = HashSet::new();
    let beside = |(i, j): Cell| [(i + 1, j), (i, j + 1), (i - 1, j), (i, j - 1)];
    let middle = |(i, j): Cell| [i, j].map(|v| v * PIECE_SIDE + PIECE_SIDE / 2);
    let is_wet = |square: Cell| {
        let [i, j] = middle(square);
        water.has(i, j)
    };
    let by_water = water
        .in_blocks_of(&by_the_sea)
        .grow(PIECE_SIDE as usize)
        .without(&near)
        .within(&by_the_sea);
    let starts: BTreeSet<Cell> = by_water
        .cells()
        .map(|(i, j)| (i.div_euclid(PIECE_SIDE), j.div_euclid(PIECE_SIDE)))
        .collect();
    for start in starts {
        if land.contains(&start) || left.contains(&start) || is_wet(start) {
            continue;
        }
        let mut piece = HashSet::from([start]);
        let mut open = vec![start];
        let (mut is_land, mut by_sea) = (false, false);
        while let Some(at) = open.pop() {
            if piece.len() > PIECE_SQUARES || land.contains(&at) || is_ground(middle(at).into()) {
                is_land = true;
                break;
            }
            for next in beside(at) {
                if is_sea(middle(next).into()) {
                    by_sea = true;
                } else if !is_wet(next) && piece.insert(next) {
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
    let mut gone = Mask::default();
    for (i, j) in left {
        for at in 0..PIECE_SIDE * PIECE_SIDE {
            gone.add(
                i * PIECE_SIDE + at % PIECE_SIDE,
                j * PIECE_SIDE + at / PIECE_SIDE,
            );
        }
    }
    // With its rim, where the middle of a square is not on it.
    let gone = gone.grow(PIECE_SIDE as usize);
    // The far side of such a piece has a coast too.
    let mut sea = sea;
    sea.join(gone.round(|i, j| is_sea((i, j))));
    water.join(gone);
    // Out over the coast, or a line of it would stay between the two.
    let over = water.in_blocks_of(&sea).grow(OVER_CELLS);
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
            ..Default::default()
        };
        assert_eq!(doubtful.water(FAR_CELLS).len(), doubtful.unknown.len());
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
            ..Default::default()
        };
        let water = shore(4).water(FAR_CELLS);
        assert!(water.iter().all(|c| c.0 <= 43), "a gap of 12 m");
        assert!(
            water.contains(&(39, 5)) && !water.contains(&(20, 27)),
            "a house"
        );
        assert!(
            shore(20).water(FAR_CELLS).contains(&(90, 25)),
            "a wide mouth"
        );
        // From nothing that is certain nothing goes on.
        let mut none = shore(4);
        none.wet.clear();
        assert!(none.water(FAR_CELLS).is_empty());
    }

    #[test]
    fn water_goes_on_to_the_sea_however_far_and_not_inland() {
        // The shore is known at i 600, the sea is at i 0, and inland nothing is known.
        let coast = |by_sea| Doubtful {
            unknown: cells(0..1200, 0..50)
                .into_iter()
                .filter(|c| c.0 != 600)
                .collect(),
            wet: cells(600..601, 0..50),
            by_sea,
            ..Default::default()
        };
        let has = |water: &[Cell], i: i32| water.contains(&(i, 25));
        let water = coast(cells(0..1, 0..50)).water(FAR_CELLS);
        assert!(has(&water, 0) && has(&water, 300));
        assert!(has(&water, 700) && !has(&water, 800));
        // With no sea to go to it ends on both sides.
        let water = coast(Vec::new()).water(FAR_CELLS);
        assert!(!has(&water, 300) && has(&water, 500));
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
        tidy_coast(&mut thin, &coast, &|_| false, &|_| false);
        assert!(holds(&thin, 20.0) && holds(&thin, -20.0) && !holds(&thin, -40.0));
        let mut known = water(15);
        tidy_coast(&mut known, &coast, &|_| true, &|_| false);
        assert!(!holds(&known, 20.0));
        let mut wide = water(60);
        tidy_coast(&mut wide, &coast, &|_| false, &|_| false);
        assert!(!holds(&wide, 90.0));
        // Land that was only made for a town, over the sea of the picture.
        let mut filled = water(60);
        tidy_coast(&mut filled, &coast, &|_| false, &|_| true);
        assert!(holds(&filled, 90.0));
        let mut town = water(60);
        tidy_coast(&mut town, &coast, &|_| true, &|_| true);
        assert!(!holds(&town, 90.0));
        let mut far = water(120);
        tidy_coast(&mut far, &coast, &|_| false, &|_| true);
        assert!(!holds(&far, 180.0));
        // A piece of land with water on all sides but that of the sea.
        let mut cut = water(60);
        for c in cells(100..110, 0..60).iter().chain(&cells(170..300, 0..60)) {
            cut.add(c.0, c.1);
        }
        let mut island = cut.clone();
        tidy_coast(&mut cut, &coast, &|_| false, &|_| false);
        assert!(cut.holds([420.0, 90.0]));
        tidy_coast(
            &mut island,
            &coast,
            &|(i, j)| i / 4 == 35 && j / 4 == 7,
            &|_| false,
        );
        assert!(!island.holds([420.0, 90.0]));
    }
}
