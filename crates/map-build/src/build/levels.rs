//! Which road passes over which: a bridge, a viaduct or a ramp over another road.
//!
//! The game's roads carry a height at each end. Two roads that cross on the
//! map without sharing a node are not a junction; if their heights differ they
//! are one over the other. The one above gets a level, so the style can draw it
//! over the one below with a shadow, as a driver sees it.

use std::collections::HashMap;
use std::collections::HashSet;

use map_tiles::MAX_ROAD_LEVEL;

/// The least height difference (meters) at a crossing for one road to be over
/// the other. Real crossings of unconnected roads in the base game are almost
/// all 6 to 12 m apart.
const MIN_GAP_M: f64 = 4.0;

/// Side of a grid cell (meters), about the length of a road piece.
const CELL_M: f64 = 64.0;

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

/// The level of every piece: 0 on the ground, 1 over a road on the ground, 2
/// over a road of level 1 (never above [`MAX_ROAD_LEVEL`]). `nodes[item]` are
/// the node uids the item hangs on: items that share one meet in a junction
/// and are never over each other.
pub(super) fn levels(pieces: &[Piece], nodes: &[Vec<u64>]) -> Vec<u8> {
    let usable = |p: &Piece| {
        [p.height_a, p.height_b]
            .iter()
            .all(|h| HEIGHT_RANGE_M.contains(h))
            && p.a.iter().chain(&p.b).all(|v| v.is_finite())
    };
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

    // (over, under): the pair of pieces where one passes over the other.
    let mut over: Vec<(u32, u32)> = Vec::new();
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
                over.push(if height_p > height_q { (i, j) } else { (j, i) });
            }
        }
    }
    // Two items that share a node are one junction, even where they cross twice.
    over.retain(|&(i, j)| {
        let key = (
            pieces[i as usize].item.min(pieces[j as usize].item),
            pieces[i as usize].item.max(pieces[j as usize].item),
        );
        !joined.contains(&key)
    });

    let mut level = vec![0u8; pieces.len()];
    // A road over a road of level 1 is level 2: settle by repeating, one step
    // of height at a time.
    for _ in 0..=MAX_ROAD_LEVEL {
        let mut changed = false;
        for &(top, under) in &over {
            let want = (level[under as usize] + 1).min(MAX_ROAD_LEVEL);
            if level[top as usize] < want {
                level[top as usize] = want;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }

    // A ramp does not start at the crossing: the pieces beside one that is over
    // another road, on the same item, are over it too (the bridge reaches a
    // little way past the crossing).
    let before = level.clone();
    for i in 0..pieces.len() {
        for next in [i.wrapping_sub(1), i + 1] {
            if next < pieces.len() && pieces[next].item == pieces[i].item && level[i] < before[next]
            {
                level[i] = before[next];
            }
        }
    }
    level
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

    /// One piece per item, the items hanging on nodes of their own.
    fn single(pieces: &[Piece]) -> Vec<u8> {
        let nodes: Vec<Vec<u64>> = (0..pieces.len() as u64)
            .map(|i| vec![i * 2, i * 2 + 1])
            .collect();
        levels(pieces, &nodes)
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
    fn a_road_over_a_bridge_is_level_two_and_no_higher() {
        let ground = piece([-50.0, 0.0], [50.0, 0.0], 100.0, 0);
        let bridge = piece([0.0, -50.0], [0.0, 50.0], 108.0, 1);
        let high = piece([-50.0, -50.0], [50.0, 50.0], 116.0, 2);
        let higher = piece([-50.0, 50.0], [50.0, -50.0], 124.0, 3);
        // `high` crosses `ground` and `bridge`; `higher` crosses them and `high`.
        assert_eq!(
            single(&[ground, bridge, high, higher]),
            [0, 1, 2, MAX_ROAD_LEVEL]
        );
    }

    #[test]
    fn the_pieces_beside_a_crossing_of_the_same_road_are_over_too() {
        let ground = piece([-10.0, 0.0], [10.0, 0.0], 100.0, 0);
        // One road in three pieces, the middle one over the ground road.
        let road = [
            piece([-200.0, -10.0], [-100.0, -10.0], 108.0, 1),
            piece([-100.0, -10.0], [-10.0, -10.0], 108.0, 1),
            piece([0.0, -50.0], [0.0, 50.0], 108.0, 1),
            piece([0.0, 50.0], [100.0, 60.0], 108.0, 1),
            piece([100.0, 60.0], [200.0, 70.0], 108.0, 1),
        ];
        let mut all = vec![ground];
        all.extend(road);
        let nodes = vec![vec![1, 2], vec![3, 4]];
        // Only the crossing piece and its two neighbours.
        assert_eq!(levels(&all, &nodes), [0, 0, 1, 1, 1, 0]);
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
