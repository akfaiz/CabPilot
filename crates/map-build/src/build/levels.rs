//! Which road passes over which: a bridge, a viaduct or a ramp over another road.
//!
//! The game's roads carry a height at each end. Two roads that cross on the
//! map without sharing a node are not a junction; if their heights differ they
//! are one over the other. The one above gets a level, so the style can draw it
//! over the one below. Both get a rise, which fades out along the road on either
//! side of the crossing, so the one below can sink away gently in the style.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use map_tiles::{MAX_ROAD_LEVEL, MAX_ROAD_RISE};
use rayon::prelude::*;

/// The least height difference (meters) at a crossing for one road to be over
/// the other. Real crossings of unconnected roads in the base game are almost
/// all 6 to 12 m apart.
const MIN_GAP_M: f64 = 4.0;

/// Side of a grid cell (meters), about the length of a road piece.
const CELL_M: f64 = 64.0;

/// How far along the road (meters) a level goes on past the crossing. Beyond it the
/// two roads no longer cover each other, also where they cross at a sharp angle.
const LEVEL_REACH_M: f64 = 60.0;

/// How much farther along the road (meters) it is drawn at that level without its casing.
/// Of two carriageways side by side one can leave the level a little before the other;
/// its casing must not run over the other one there.
const SKIRT_M: f64 = 25.0;

/// Pieces less than this apart (meters), about the width of a road, that run the same
/// way at the same height are drawn over each other, and so are to look alike.
const BESIDE_M: f64 = 14.0;
/// Side of the cells (meters) in which they are looked for: more than the middles of two
/// such pieces can be apart.
const BESIDE_CELL_M: f64 = 32.0;
/// The least cosine of the turn between two pieces that run the same way.
const BESIDE_COS: f64 = 0.9;

/// How far from a crossing (meters) the road below still lies under the one above:
/// here it is never at the level of that one.
const COVER_M: f64 = 20.0;

/// How far along the road (meters) a rise is at its full, and where it has faded out.
const RISE_FULL_M: f64 = 15.0;
const RISE_REACH_M: f64 = 180.0;

/// How much more the crossing counts where the road passes under, and how far from it
/// (meters) that ends: where three roads cross in one place the middle one is to look lower
/// than the upper one, not like any road.
const UNDER_MORE: f64 = 2.0;
const UNDER_MORE_REACH_M: f64 = 40.0;

/// Nearer to a crossing than about this (meters) is at it.
const NEAR_M: f64 = 3.0;

/// Ends of pieces this near to each other (meters, on the map and in height) are one
/// point of the road network: a prefab's roads end near its nodes, not exactly on them.
const JOIN_M: f64 = 4.0;
const JOIN_HEIGHT_M: f64 = 3.0;

/// The heights the game's terrain can have; others are placeholders.
const HEIGHT_RANGE_M: std::ops::Range<f64> = -500.0..5000.0;

/// One straight piece of a drawn road or prefab road, with its height at both
/// ends.
#[derive(Clone, Copy, Debug)]
pub(super) struct Piece {
    pub(super) a: [f64; 2],
    pub(super) b: [f64; 2],
    pub(super) height_a: f64,
    pub(super) height_b: f64,
    /// The road or prefab it is a piece of. The pieces of one item are listed
    /// together, in order along it.
    pub(super) item: u32,
}

/// Where segment `a`-`b` crosses `c`-`d`, as how far along each (0 to 1).
fn crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<(f64, f64)> {
    let r = [b[0] - a[0], b[1] - a[1]];
    let s = [d[0] - c[0], d[1] - c[1]];
    let denominator = r[0] * s[1] - r[1] * s[0];
    if denominator.abs() < 1e-9 {
        return None;
    }
    let q = [c[0] - a[0], c[1] - a[1]];
    let t = (q[0] * s[1] - q[1] * s[0]) / denominator;
    let u = (q[0] * r[1] - q[1] * r[0]) / denominator;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// A place on a piece: its index, and how far along it (0 to 1).
type Spot = (u32, f64);

/// Where one piece passes over another.
#[derive(Clone, Copy, Debug)]
struct Crossing {
    top: Spot,
    under: Spot,
    /// The height of the upper one there.
    height: f64,
}

/// How a piece lies to the roads it crosses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Standing {
    /// 0 on the ground, 1 over a road on the ground, 2 over a road of level 1 and so on
    /// (never above [`MAX_ROAD_LEVEL`]).
    pub(super) level: u8,
    /// As `level`, but going on a little farther: here the road is drawn without its casing.
    pub(super) skirt: u8,
    /// Up to [`MAX_ROAD_RISE`] where it passes over a road, down to minus that where
    /// it passes under one, and fading to 0 along the road from there.
    pub(super) rise: i8,
}

fn usable(p: &Piece) -> bool {
    [p.height_a, p.height_b]
        .iter()
        .all(|h| HEIGHT_RANGE_M.contains(h))
        && p.a.iter().chain(&p.b).all(|v| v.is_finite())
}

/// Every place where a piece passes over one of another item, the highest first. `nodes[item]` are
/// the node uids the item hangs on: items that share one meet in a junction
/// and are never over each other.
fn crossings(pieces: &[Piece], nodes: &[Vec<u64>]) -> Vec<Crossing> {
    let bounds = |p: &Piece| {
        (
            p.a[0].min(p.b[0]),
            p.a[1].min(p.b[1]),
            p.a[0].max(p.b[0]),
            p.a[1].max(p.b[1]),
        )
    };
    let cell = |v: f64| (v / CELL_M).floor() as i32;
    let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (i, piece) in pieces.iter().enumerate().filter(|(_, p)| usable(p)) {
        let (x0, z0, x1, z1) = bounds(piece);
        for gx in cell(x0)..=cell(x1) {
            for gz in cell(z0)..=cell(z1) {
                grid.entry((gx, gz)).or_default().push(i as u32);
            }
        }
    }

    let mut over: Vec<Crossing> = Vec::new();
    let mut joined: HashSet<(u32, u32)> = HashSet::new();
    for (&(gx, gz), members) in &grid {
        for (n, &i) in members.iter().enumerate() {
            for &j in &members[n + 1..] {
                let (p, q) = (&pieces[i as usize], &pieces[j as usize]);
                if p.item == q.item {
                    continue;
                }
                // A pair is looked at once: in the cell where both boxes begin.
                let (bp, bq) = (bounds(p), bounds(q));
                if (cell(bp.0.max(bq.0)), cell(bp.1.max(bq.1))) != (gx, gz) {
                    continue;
                }
                if bp.0 > bq.2 || bq.0 > bp.2 || bp.1 > bq.3 || bq.1 > bp.3 {
                    continue;
                }
                let Some((t, u)) = crossing(p.a, p.b, q.a, q.b) else {
                    continue;
                };
                let height_p = p.height_a + (p.height_b - p.height_a) * t;
                let height_q = q.height_a + (q.height_b - q.height_a) * u;
                if (height_p - height_q).abs() < MIN_GAP_M {
                    continue;
                }
                let key = (p.item.min(q.item), p.item.max(q.item));
                let meet = nodes[p.item as usize]
                    .iter()
                    .any(|n| nodes[q.item as usize].contains(n));
                if meet {
                    joined.insert(key);
                    continue;
                }
                let (p, q) = ((i, t), (j, u));
                let (top, under) = if height_p > height_q { (p, q) } else { (q, p) };
                over.push(Crossing {
                    top,
                    under,
                    height: height_p.max(height_q),
                });
            }
        }
    }
    // Two items that share a node are one junction, even where they cross twice.
    over.retain(|crossing| {
        let (i, j) = (
            pieces[crossing.top.0 as usize].item,
            pieces[crossing.under.0 as usize].item,
        );
        !joined.contains(&(i.min(j), i.max(j)))
    });
    // The highest first, and the same input in the same order.
    over.sort_unstable_by(|a, b| {
        let key = |c: &Crossing| (c.top.0, c.under.0);
        b.height.total_cmp(&a.height).then(key(a).cmp(&key(b)))
    });
    over
}

/// A point of the network: its number, and its place with the height last.
type Point = (u32, [f64; 3]);

/// The pieces as a network: which points each one joins.
struct Network {
    ends: Vec<[u32; 2]>,
    lengths: Vec<f64>,
    /// The pieces at each point.
    at: Vec<Vec<u32>>,
}

impl Network {
    fn new(pieces: &[Piece]) -> Self {
        let mut at: Vec<Vec<u32>> = Vec::new();
        let mut known: HashMap<(i64, i64), Vec<Point>> = HashMap::new();
        let mut point = |p: [f64; 2], height: f64, piece: u32| -> u32 {
            let cell = [0, 1].map(|axis| (p[axis] / JOIN_M).floor() as i64);
            let near = (-1..=1)
                .flat_map(|dx| (-1..=1).map(move |dz| (cell[0] + dx, cell[1] + dz)))
                .filter_map(|key| known.get(&key))
                .flatten()
                .filter(|(_, q)| (q[2] - height).abs() <= JOIN_HEIGHT_M)
                .map(|(id, q)| (*id, (q[0] - p[0]).hypot(q[1] - p[1])))
                .filter(|(_, far)| *far <= JOIN_M)
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            let id = near.map_or(at.len() as u32, |(id, _)| id);
            if id as usize == at.len() {
                at.push(Vec::new());
                known
                    .entry((cell[0], cell[1]))
                    .or_default()
                    .push((id, [p[0], p[1], height]));
            }
            at[id as usize].push(piece);
            id
        };
        let ends = pieces
            .iter()
            .enumerate()
            .map(|(i, p)| {
                if usable(p) {
                    [(p.a, p.height_a), (p.b, p.height_b)].map(|(q, h)| point(q, h, i as u32))
                } else {
                    [u32::MAX; 2]
                }
            })
            .collect();
        let lengths = pieces
            .iter()
            .map(|p| (p.b[0] - p.a[0]).hypot(p.b[1] - p.a[1]))
            .collect();
        Self { ends, lengths, at }
    }

    /// How far the middle of each piece is, along the roads, from the nearest of `spots`;
    /// those farther than `reach` are left out. A piece with a spot on it is at 0.
    fn distances(&self, spots: impl Iterator<Item = Spot>, reach: f64) -> HashMap<u32, f64> {
        // Distances in whole centimeters, which can be ordered.
        let whole = |m: f64| (m * 100.0) as u64;
        let mut from: HashMap<u32, u64> = HashMap::new();
        let mut pieces: HashMap<u32, f64> = HashMap::new();
        let mut queue = BinaryHeap::new();
        for (piece, along) in spots {
            pieces.insert(piece, 0.0);
            let length = self.lengths[piece as usize];
            let [a, b] = self.ends[piece as usize];
            queue.push(Reverse((whole(length * along), a)));
            queue.push(Reverse((whole(length * (1.0 - along)), b)));
        }
        while let Some(Reverse((far, point))) = queue.pop() {
            if far > whole(reach) || from.get(&point).is_some_and(|&known| known <= far) {
                continue;
            }
            from.insert(point, far);
            for &piece in &self.at[point as usize] {
                let length = self.lengths[piece as usize];
                let middle = far as f64 / 100.0 + length / 2.0;
                if middle <= reach {
                    let known = pieces.entry(piece).or_insert(middle);
                    *known = known.min(middle);
                }
                let [a, b] = self.ends[piece as usize];
                let next = if a == point { b } else { a };
                queue.push(Reverse((far + whole(length), next)));
            }
        }
        pieces
    }
}

/// For each of `near` and what lies beside it, the pieces beside it, with how far off they are
/// (see [`BESIDE_M`]).
fn beside(pieces: &[Piece], near: impl Iterator<Item = u32>) -> HashMap<u32, Vec<(u32, f64)>> {
    let middle = |p: &Piece| [0, 1].map(|axis| (p.a[axis] + p.b[axis]) / 2.0);
    let cell = |p: [f64; 2]| p.map(|v| (v / BESIDE_CELL_M).floor() as i64);
    let mut found: HashMap<u32, Vec<(u32, f64)>> = near.map(|piece| (piece, Vec::new())).collect();
    let mut grid: HashMap<[i64; 2], Vec<u32>> = HashMap::new();
    for &i in found.keys() {
        let at = cell(middle(&pieces[i as usize]));
        for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz))) {
            grid.entry([at[0] + dx, at[1] + dz]).or_default().push(i);
        }
    }
    let height = |p: &Piece| (p.height_a + p.height_b) / 2.0;
    let far_beside = |p: &Piece, q: &Piece| -> Option<f64> {
        let (along, other) = (
            [0, 1].map(|k| p.b[k] - p.a[k]),
            [0, 1].map(|k| q.b[k] - q.a[k]),
        );
        let lengths = along[0].hypot(along[1]) * other[0].hypot(other[1]);
        let cosine = (along[0] * other[0] + along[1] * other[1]).abs() / lengths;
        if lengths <= 0.0 || cosine < BESIDE_COS || (height(p) - height(q)).abs() > JOIN_HEIGHT_M {
            return None;
        }
        let far = off(middle(p), q).min(off(middle(q), p));
        (far < BESIDE_M).then_some(far)
    };
    let pairs: Vec<(u32, u32, f64)> = (0..pieces.len() as u32)
        .into_par_iter()
        .filter(|&j| usable(&pieces[j as usize]))
        .flat_map_iter(|j| {
            let q = &pieces[j as usize];
            let members = grid.get(&cell(middle(q))).map_or(&[][..], Vec::as_slice);
            (members.iter().filter(move |&&i| i != j))
                .filter_map(move |&i| Some((i, j, far_beside(&pieces[i as usize], q)?)))
        })
        .collect();
    for (i, j, far) in pairs {
        found.entry(i).or_default().push((j, far));
        found.entry(j).or_default().push((i, far));
    }
    for others in found.values_mut() {
        others.sort_unstable_by_key(|(other, _)| *other);
        others.dedup_by_key(|(other, _)| *other);
    }
    found
}

/// How far `p` is from the piece.
fn off(p: [f64; 2], piece: &Piece) -> f64 {
    let way = [piece.b[0] - piece.a[0], piece.b[1] - piece.a[1]];
    let from = [p[0] - piece.a[0], p[1] - piece.a[1]];
    let t = (from[0] * way[0] + from[1] * way[1]) / (way[0] * way[0] + way[1] * way[1]);
    let t = t.clamp(0.0, 1.0);
    (from[0] - way[0] * t).hypot(from[1] - way[1] * t)
}

/// 1 at a crossing, 0 from [`RISE_REACH_M`] on, with no corner between.
fn fade(far: f64) -> f64 {
    let t = ((far - RISE_FULL_M) / (RISE_REACH_M - RISE_FULL_M)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// How far a piece is up (to 1) or down (to -1) that is this far from the nearest road it
/// passes over and from the nearest it passes under. The middle one of three roads does
/// both within a few steps: there it is the nearer crossing that counts, or the two would
/// cancel out and it would not sink away under the highest.
fn rise(from_top: f64, from_under: f64) -> f64 {
    // By the inverse of the distance it goes evenly from the one to the other.
    let pull = |far: f64| fade(far) / (far + NEAR_M);
    let more = UNDER_MORE * (1.0 - from_under / UNDER_MORE_REACH_M).max(0.0);
    let (up, down) = (pull(from_top), (1.0 + more) * pull(from_under));
    if up + down <= 0.0 {
        return 0.0;
    }
    fade(from_top.min(from_under)) * (up - down) / (up + down)
}

/// The levels of the pieces at the crossings (`own`) carried `reach` meters along the roads,
/// and over to the pieces `beside` them.
fn spread(
    network: &Network,
    over: &[Crossing],
    own: &HashMap<u32, u8>,
    beside: &HashMap<u32, Vec<(u32, f64)>>,
    reach: f64,
) -> HashMap<u32, u8> {
    let mut levels: HashMap<u32, u8> = HashMap::new();
    for level in 1..=MAX_ROAD_LEVEL {
        let spots = over.iter().map(|c| c.top);
        let spots = spots.filter(|(piece, _)| own.get(piece).is_some_and(|own| *own >= level));
        for piece in network.distances(spots, reach).into_keys() {
            levels.insert(piece, level);
        }
    }
    let mut wide = levels.clone();
    for (piece, others) in beside {
        let most = others
            .iter()
            .filter_map(|(other, _)| levels.get(other))
            .max();
        if let Some(&most) = most {
            let level = wide.entry(*piece).or_default();
            *level = most.max(*level);
        }
    }
    wide
}

/// Side of the cells (meters) in which the roads near a crossing are looked for: more than
/// a rise reaches with a piece at its end and what lies beside that.
const NEAR_CELL_M: f64 = RISE_REACH_M + 70.0;

/// The pieces that are near enough to a crossing to be changed by it, and maybe a few more.
fn near(pieces: &[Piece], over: &[Crossing]) -> Vec<u32> {
    let cell = |p: [f64; 2]| p.map(|v| (v / NEAR_CELL_M).floor() as i32);
    let mut cells: HashSet<[i32; 2]> = HashSet::new();
    for crossing in over {
        let at = cell(pieces[crossing.top.0 as usize].a);
        for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz))) {
            cells.insert([at[0] + dx, at[1] + dz]);
        }
    }
    (0..pieces.len() as u32)
        .filter(|&i| {
            let piece = &pieces[i as usize];
            cells.contains(&cell(piece.a)) || cells.contains(&cell(piece.b))
        })
        .collect()
}

/// How every piece lies to the roads it crosses. `nodes[item]` are the node uids
/// the item hangs on.
pub(super) fn standings(pieces: &[Piece], nodes: &[Vec<u64>]) -> Vec<Standing> {
    let mut over = crossings(pieces, nodes);
    // Most of the map is far from any crossing: only the rest is looked at.
    let near = near(pieces, &over);
    let some: Vec<Piece> = near.iter().map(|&i| pieces[i as usize]).collect();
    for spot in over.iter_mut().flat_map(|c| [&mut c.top, &mut c.under]) {
        // Both pieces of a crossing are near it.
        spot.0 = near.partition_point(|&i| i < spot.0) as u32;
    }
    let mut found = vec![Standing::default(); pieces.len()];
    for (i, standing) in near.into_iter().zip(standings_near(&some, &over)) {
        found[i as usize] = standing;
    }
    found
}

/// [`standings`] of the pieces near the crossings.
fn standings_near(pieces: &[Piece], over: &[Crossing]) -> Vec<Standing> {
    let network = Network::new(pieces);
    let from_top = network.distances(over.iter().map(|c| c.top), RISE_REACH_M);
    let from_under = network.distances(over.iter().map(|c| c.under), RISE_REACH_M);
    let rise: HashMap<u32, f64> = (from_top.keys().chain(from_under.keys()))
        .map(|piece| {
            let far = |from: &HashMap<u32, f64>| from.get(piece).copied().unwrap_or(RISE_REACH_M);
            (*piece, rise(far(&from_top), far(&from_under)))
        })
        .collect();
    let beside = beside(pieces, rise.keys().copied());

    // Every piece that is over another, one level higher than that one, and with it the
    // road a little way on, over every branch. That can lift a road that is itself under
    // others, so it goes on until all agree.
    let mut own: HashMap<u32, u8> = HashMap::new();
    let mut skirts: HashMap<u32, u8> = HashMap::new();
    for _ in 0..=MAX_ROAD_LEVEL {
        let mut changed = false;
        for crossing in over {
            let under = skirts.get(&crossing.under.0).copied().unwrap_or_default();
            let level = own.entry(crossing.top.0).or_default();
            let want = (under + 1).min(MAX_ROAD_LEVEL);
            changed |= *level < want;
            *level = want.max(*level);
        }
        if !changed {
            break;
        }
        skirts = spread(&network, over, &own, &beside, LEVEL_REACH_M + SKIRT_M);
    }
    let mut levels = spread(&network, over, &own, &beside, LEVEL_REACH_M);
    // Where the levels ran out, or two roads pass over each other in turns, the lower one
    // gives way at the crossing.
    for crossing in over {
        let most = levels.get(&crossing.top.0).map_or(0, |level| level - 1);
        let covered = network.distances(std::iter::once(crossing.under), COVER_M);
        for piece in covered.into_keys() {
            for levels in [&mut levels, &mut skirts] {
                if let Some(level) = levels.get_mut(&piece) {
                    *level = most.min(*level);
                }
            }
        }
    }

    let mut found = vec![Standing::default(); pieces.len()];
    for (piece, level) in levels {
        found[piece as usize].level = level;
    }
    for (piece, level) in skirts {
        found[piece as usize].skirt = level;
    }
    for (&piece, others) in &beside {
        let of = |piece: &u32| rise.get(piece).copied().unwrap_or_default();
        let (mut sum, mut weights) = (of(&piece), 1.0);
        for (other, far) in others {
            let weight = 1.0 - far / BESIDE_M;
            sum += of(other) * weight;
            weights += weight;
        }
        found[piece as usize].rise = (sum / weights * f64::from(MAX_ROAD_RISE)).round() as i8;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(a: [f64; 2], b: [f64; 2], height: f64, item: u32) -> Piece {
        Piece {
            a,
            b,
            height_a: height,
            height_b: height,
            item,
        }
    }

    fn levels(pieces: &[Piece], nodes: &[Vec<u64>]) -> Vec<u8> {
        standings(pieces, nodes).iter().map(|s| s.level).collect()
    }

    /// Every piece an item that hangs on nodes of its own.
    fn single(pieces: &[Piece]) -> Vec<u8> {
        levels(pieces, &apart(pieces.len()))
    }

    fn apart(items: usize) -> Vec<Vec<u64>> {
        (0..items as u64).map(|i| vec![i * 2, i * 2 + 1]).collect()
    }

    /// A straight road from `a` to `b` in pieces of 10 m.
    fn road(a: [f64; 2], b: [f64; 2], height: f64, item: u32) -> Vec<Piece> {
        let parts = ((b[0] - a[0]).hypot(b[1] - a[1]) / 10.0).round();
        let at = |k: f64| [0, 1].map(|axis| a[axis] + (b[axis] - a[axis]) * k / parts);
        (0..parts as u32)
            .map(|k| piece(at(f64::from(k)), at(f64::from(k) + 1.0), height, item))
            .collect()
    }

    /// How the pieces of each road stand, the roads being items on nodes of their own.
    fn stand(roads: &[Vec<Piece>]) -> Vec<Vec<Standing>> {
        let mut found = standings(&roads.concat(), &apart(roads.len())).into_iter();
        (roads.iter())
            .map(|road| found.by_ref().take(road.len()).collect())
            .collect()
    }

    #[test]
    fn a_road_over_another_by_a_bridge_height_is_level_one() {
        let ground = piece([-50.0, 0.0], [50.0, 0.0], 100.0, 0);
        let bridge = piece([0.0, -50.0], [0.0, 50.0], 108.0, 1);
        assert_eq!(single(&[ground, bridge]), [0, 1]);
        assert_eq!(single(&[bridge, ground]), [1, 0], "whatever the order");
    }

    #[test]
    fn roads_at_nearly_one_height_are_not_over_each_other() {
        let a = piece([-50.0, 0.0], [50.0, 0.0], 100.0, 0);
        let b = piece([0.0, -50.0], [0.0, 50.0], 102.5, 1);
        assert_eq!(single(&[a, b]), [0, 0]);
    }

    #[test]
    fn roads_that_do_not_cross_are_untouched() {
        let a = piece([-50.0, 0.0], [50.0, 0.0], 100.0, 0);
        let b = piece([-50.0, 10.0], [50.0, 10.0], 120.0, 1);
        assert_eq!(single(&[a, b]), [0, 0]);
    }

    #[test]
    fn roads_that_share_a_node_are_a_junction_not_a_bridge() {
        let a = piece([-50.0, 0.0], [50.0, 0.0], 100.0, 0);
        let b = piece([0.0, -50.0], [0.0, 50.0], 110.0, 1);
        let nodes = vec![vec![1, 2], vec![2, 3]];
        assert_eq!(levels(&[a, b], &nodes), [0, 0]);
    }

    #[test]
    fn a_road_over_a_bridge_is_level_two_and_one_over_that_three() {
        let ground = piece([-50.0, 0.0], [50.0, 0.0], 100.0, 0);
        let bridge = piece([0.0, -50.0], [0.0, 50.0], 108.0, 1);
        let high = piece([-50.0, -50.0], [50.0, 50.0], 116.0, 2);
        let higher = piece([-50.0, 50.0], [50.0, -50.0], 124.0, 3);
        // `high` crosses `ground` and `bridge`; `higher` crosses them and `high`.
        assert_eq!(single(&[ground, bridge, high, higher]), [0, 1, 2, 3]);
    }

    #[test]
    fn a_level_goes_on_past_the_crossing_and_its_skirt_a_little_farther() {
        let found = stand(&[
            road([-300.0, 5.0], [300.0, 5.0], 100.0, 0),
            road([5.0, -300.0], [5.0, 300.0], 108.0, 1),
        ]);
        assert!(found[0].iter().all(|s| (s.level, s.skirt) == (0, 0)));
        let reach = |level: fn(&Standing) -> u8| {
            let raised: Vec<usize> = (0..60).filter(|&k| level(&found[1][k]) > 0).collect();
            assert_eq!(
                raised.len(),
                raised[raised.len() - 1] - raised[0] + 1,
                "no gap"
            );
            raised.len()
        };
        // The piece of the crossing, then 60 m and 85 m to each side in whole pieces, and
        // one more at each end that lies beside the last.
        assert_eq!(reach(|s| s.level), 1 + 2 * (6 + 1));
        assert_eq!(reach(|s| s.skirt), 1 + 2 * (8 + 1));
    }

    #[test]
    fn a_road_sinks_and_rises_gently_along_its_way_to_a_crossing() {
        let found = stand(&[
            road([-300.0, 0.0], [300.0, 0.0], 100.0, 0),
            road([5.0, -300.0], [5.0, 300.0], 108.0, 1),
        ]);
        for (road, sign) in [(&found[0], -1), (&found[1], 1)] {
            let rise: Vec<i8> = road.iter().map(|s| s.rise * sign).collect();
            assert_eq!(rise.iter().max(), Some(&MAX_ROAD_RISE), "{rise:?}");
            assert_eq!((rise[0], rise[59]), (0, 0), "{rise:?}");
            let steepest = rise.windows(2).map(|w| (w[1] - w[0]).abs()).max();
            assert!(steepest <= Some(2), "{rise:?}");
        }
    }

    /// The roundabout of an interchange: over one motorway, and a little on under the other.
    #[test]
    fn a_road_between_two_others_is_up_at_the_one_and_down_at_the_other() {
        let found = stand(&[
            road([0.0, -300.0], [0.0, 300.0], 100.0, 0),
            road([-300.0, 5.0], [300.0, 5.0], 108.0, 1),
            road([50.0, -300.0], [50.0, 300.0], 116.0, 2),
        ]);
        let rise: Vec<i8> = found[1].iter().map(|s| s.rise).collect();
        // Over the first at x = 0 and under the other at x = 50.
        assert!(rise[29..=30].iter().all(|&r| r >= 12), "{rise:?}");
        assert!(rise[34..=35].iter().all(|&r| r <= -12), "{rise:?}");
        assert!(rise[30..=34].is_sorted_by(|a, b| a >= b), "{rise:?}");
        // Where all three cross in one place, the middle one is a shade lower.
        let stacked = stand(&[
            road([0.0, -300.0], [0.0, 300.0], 100.0, 0),
            road([-300.0, 5.0], [300.0, 5.0], 108.0, 1),
            road([5.0, -300.0], [5.0, 300.0], 116.0, 2),
        ]);
        assert!((-12..=-4).contains(&stacked[1][30].rise), "{stacked:?}");
        // On either side it goes on from the crossing there, and out.
        assert!(rise[20] > 0 && rise[45] < 0, "{rise:?}");
        assert_eq!((rise[0], rise[59]), (0, 0));
    }

    #[test]
    fn a_level_spreads_over_the_next_road_but_not_onto_one_at_another_height() {
        let found = stand(&[
            road([-300.0, 0.0], [300.0, 0.0], 100.0, 0),
            road([5.0, -300.0], [5.0, 10.0], 108.0, 1),
            // It goes on in another item, and just under that joint a third begins.
            road([5.0, 10.0], [5.0, 300.0], 108.0, 2),
            road([7.0, 10.0], [300.0, 300.0], 100.0, 3),
        ]);
        assert_eq!((found[2][0].level, found[2][28].level), (1, 0));
        assert!(found[3].iter().all(|s| (s.level, s.rise) == (0, 0)));
    }

    /// The bridge over the first road reaches as far as the crossing with the second,
    /// which is to be over it there too.
    #[test]
    fn a_road_over_the_far_end_of_a_bridge_is_over_it_too() {
        let found = stand(&[
            road([-300.0, 0.0], [300.0, 0.0], 100.0, 0),
            road([5.0, -300.0], [5.0, 300.0], 108.0, 1),
            road([-300.0, 45.0], [300.0, 45.0], 116.0, 2),
        ]);
        assert_eq!((found[1][30].level, found[1][34].level), (1, 1));
        assert_eq!(found[2][30].level, 2);
    }

    /// Two roads that weave: no level can hold for all of either, but at each crossing the
    /// right one is above.
    #[test]
    fn of_two_roads_over_each_other_in_turns_the_higher_is_above_at_each_crossing() {
        let mut climbing = road([5.0, -300.0], [5.0, 300.0], 100.0, 1);
        for (k, piece) in climbing.iter_mut().enumerate() {
            piece.height_a = 80.0 + 40.0 * k as f64 / 60.0;
            piece.height_b = 80.0 + 40.0 * (k + 1) as f64 / 60.0;
        }
        // Level at 100, over the other at z = -95 and under it at z = 95.
        let mut bow = road([-200.0, -95.0], [40.0, -95.0], 100.0, 0);
        bow.extend(road([40.0, -95.0], [40.0, 95.0], 100.0, 0));
        bow.extend(road([40.0, 95.0], [-200.0, 95.0], 100.0, 0));
        let found = stand(&[bow, climbing]);
        assert!(found[0][20].level > found[1][20].level);
        assert!(found[0][46].level < found[1][39].level);
    }

    #[test]
    fn two_carriageways_drawn_over_each_other_stand_alike() {
        let found = stand(&[
            road([-300.0, 0.0], [300.0, 0.0], 100.0, 0),
            road([5.0, -300.0], [5.0, 300.0], 108.0, 1),
            // Beside it, from past the crossing on: over nothing itself.
            road([12.0, 20.0], [12.0, 300.0], 108.0, 2),
        ]);
        assert_eq!((found[1][33].level, found[2][1].level), (1, 1));
    }

    #[test]
    fn a_height_that_is_a_placeholder_is_ignored() {
        let ground = piece([-50.0, 0.0], [50.0, 0.0], 100.0, 0);
        let odd = piece([0.0, -50.0], [0.0, 50.0], 9999.0, 1);
        assert_eq!(single(&[ground, odd]), [0, 0]);
    }

    #[test]
    fn a_slope_is_judged_where_the_roads_cross() {
        // Climbs 20 m over 100 m: at the crossing (the middle) it is at 110.
        let ramp = Piece {
            height_b: 120.0,
            ..piece([0.0, -50.0], [0.0, 50.0], 100.0, 1)
        };
        let ground = piece([-50.0, 0.0], [50.0, 0.0], 100.0, 0);
        assert_eq!(single(&[ground, ramp]), [0, 1]);
        let low = Piece {
            height_b: 102.0,
            ..ramp
        };
        assert_eq!(single(&[ground, low]), [0, 0]);
    }
}
