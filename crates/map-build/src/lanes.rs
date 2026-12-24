//! The lanes into a junction and where each of them leads, from the navigation
//! curves of its prefab.

use std::collections::HashSet;

use map_route::{Lane, Lanes, Way};
use scs_map::{NavCurve, Node, NodeLanes};

/// Lanes nearer to each other than this across the road are in no known order.
const APART_M: f64 = 0.5;
/// A way out that turns less than this goes straight on. The app draws the line
/// between a turn and a bend at the same angles.
const STRAIGHT_DEG: f64 = 30.0;
const TURN_DEG: f64 = 60.0;
const SHARP_DEG: f64 = 110.0;
const BACK_DEG: f64 = 160.0;
/// Where the road parts in two and both bend at least this much, to either side,
/// neither is the way straight on.
const PARTS_DEG: f64 = 4.0;

type Vector = [f64; 2];

fn sub(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1]]
}

fn wide(p: [f32; 2]) -> Vector {
    p.map(f64::from)
}

/// The turn from direction `a` to `b` in degrees, positive to the right (x east, z south).
fn turn(a: Vector, b: Vector) -> f64 {
    let (cross, dot) = (a[0] * b[1] - a[1] * b[0], a[0] * b[0] + a[1] * b[1]);
    cross.atan2(dot).to_degrees()
}

/// Lanes side by side where they begin or end: the middle of them, the way they
/// run there, and their numbers from left to right.
struct Row {
    middle: Vector,
    heading: Vector,
    order: Vec<usize>,
}

/// The row of `curves` at their start, or at their end. `None` when they do not
/// lie side by side.
fn row(curves: &[&NavCurve], at_end: bool) -> Option<Row> {
    let point = |c: &NavCurve| wide(if at_end { c.end } else { c.start });
    let forward = |c: &NavCurve| {
        let rotation = if at_end {
            c.end_rotation
        } else {
            c.start_rotation
        };
        let node = Node {
            uid: 0,
            position: [0.0; 3],
            rotation,
            flags: 0,
        };
        node.forward()
    };
    let sum = |of: &dyn Fn(&NavCurve) -> Vector| {
        curves.iter().fold([0.0; 2], |sum: Vector, &c| {
            let v = of(c);
            [sum[0] + v[0], sum[1] + v[1]]
        })
    };
    let heading = sum(&forward);
    let length = heading[0].hypot(heading[1]);
    let middle = sum(&point).map(|v| v / curves.len() as f64);
    // Lanes that run against each other have no left and right; neither has a damaged number.
    if length.is_nan()
        || length < 0.5 * curves.len() as f64
        || !middle.iter().all(|v| v.is_finite())
    {
        return None;
    }
    let heading = heading.map(|v| v / length);
    let across = |i: usize| {
        let p = sub(point(curves[i]), middle);
        p[1] * heading[0] - p[0] * heading[1]
    };
    let mut order: Vec<usize> = (0..curves.len()).collect();
    order.sort_by(|&a, &b| across(a).total_cmp(&across(b)));
    order
        .windows(2)
        .all(|w| across(w[1]) - across(w[0]) >= APART_M)
        .then_some(Row {
            middle,
            heading,
            order,
        })
}

/// Every curve traffic can come to from curve `start`, which is one of them; a
/// truck takes none that is for small vehicles only.
fn reach(curves: &[NavCurve], start: u32, truck: bool) -> HashSet<u32> {
    let mut seen = HashSet::new();
    let mut open = vec![start];
    while let Some(c) = open.pop() {
        let Some(curve) = curves.get(c as usize) else {
            continue;
        };
        if (!truck || !curve.small_vehicles_only()) && seen.insert(c) {
            open.extend(&curve.next);
        }
    }
    seen
}

/// The direction of each way out: by how far it turns, and of ways that all go
/// more or less straight on by which side of the others they are on. `turns` has
/// for each how far the road turns, and how far off that and its place together are.
fn ways(turns: &[(f64, f64)]) -> Vec<Way> {
    let ahead = |t: &(f64, f64)| t.0.abs() < STRAIGHT_DEG;
    let straightest = (turns.iter().filter(|t| ahead(t)))
        .map(|t| t.1)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
        .unwrap_or(0.0);
    let parts = straightest.abs() >= PARTS_DEG
        && (turns.iter())
            .any(|t| ahead(t) && t.1.abs() >= PARTS_DEG && (t.1 > 0.0) != (straightest > 0.0));
    let side = |off: f64| {
        if off > 0.0 {
            Way::SlightRight
        } else {
            Way::SlightLeft
        }
    };
    turns
        .iter()
        .map(|t| {
            let (size, right) = (t.0.abs(), t.0 > 0.0);
            if ahead(t) {
                if parts {
                    side(t.1)
                } else if t.1 == straightest {
                    Way::Through
                } else {
                    side(t.1 - straightest)
                }
            } else if size < TURN_DEG {
                side(t.0)
            } else if size < SHARP_DEG {
                if right { Way::Right } else { Way::Left }
            } else if size < BACK_DEG {
                if right {
                    Way::SharpRight
                } else {
                    Way::SharpLeft
                }
            } else {
                Way::UTurn
            }
        })
        .collect()
}

/// The lanes into the prefab at node `enter`, for the way to each of its nodes.
/// `None` for a node no lane leads to, and for all of them when there is one lane
/// only or the lanes do not lie side by side.
pub(crate) fn lanes_from(
    curves: &[NavCurve],
    nodes: &[NodeLanes],
    enter: usize,
) -> Vec<Option<Lanes>> {
    let mut lanes = vec![None; nodes.len()];
    let of = |ids: &[u32]| -> Option<Vec<&NavCurve>> {
        ids.iter().map(|&c| curves.get(c as usize)).collect()
    };
    let inputs = &nodes[enter].inputs;
    if !(2..=Lanes::MAX).contains(&inputs.len()) {
        return lanes;
    }
    let Some(begin) = of(inputs).and_then(|curves| row(&curves, false)) else {
        return lanes;
    };
    // From left to right: whether a truck may take the lane, and the curves it leads to.
    let reached: Vec<(bool, HashSet<u32>)> = (begin.order.iter())
        .map(|&i| {
            let truck = !curves[inputs[i] as usize].small_vehicles_only();
            (truck, reach(curves, inputs[i], truck))
        })
        .collect();
    let exits: Vec<(usize, Row)> = (nodes.iter().enumerate())
        .filter(|(_, node)| {
            (1..=Lanes::MAX).contains(&node.outputs.len())
                && (node.outputs.iter()).any(|o| reached.iter().any(|(_, r)| r.contains(o)))
        })
        .filter_map(|(j, node)| Some((j, row(&of(&node.outputs)?, true)?)))
        .collect();
    let turns: Vec<(f64, f64)> = (exits.iter())
        .map(|(_, end)| {
            let turns = turn(begin.heading, end.heading);
            let toward = turn(begin.heading, sub(end.middle, begin.middle));
            (turns, (turns + toward) / 2.0)
        })
        .collect();
    // The way back is on no arrow but its own: the game has it at junctions where no driver looks for it.
    let onward: Vec<usize> = (0..exits.len()).filter(|&e| exits[e].0 != enter).collect();
    let mut way = vec![Way::UTurn; exits.len()];
    for (e, named) in
        (onward.iter()).zip(ways(&onward.iter().map(|&e| turns[e]).collect::<Vec<_>>()))
    {
        way[*e] = named;
    }
    for (e, (j, end)) in exits.iter().enumerate() {
        let outputs = &nodes[*j].outputs;
        lanes[*j] = Some(Lanes {
            lanes: (reached.iter())
                .map(|(truck, reached)| Lane {
                    ways: (exits.iter().enumerate())
                        .filter(|(o, (other, _))| *other != enter || *o == e)
                        .filter(|(_, (other, _))| {
                            nodes[*other].outputs.iter().any(|c| reached.contains(c))
                        })
                        .fold(0, |ways, (o, _)| ways | way[o].bit()),
                    leads_to: (end.order.iter().enumerate())
                        .filter(|&(_, &c)| *truck && reached.contains(&outputs[c]))
                        .fold(0, |bits, (i, _)| bits | 1 << i),
                })
                .collect(),
            leaving: outputs.len() as u8,
        });
    }
    lanes
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: u32 = 0x60;
    const SMALL: u32 = 0x20;

    /// A curve between two places, each with the way traffic runs there in
    /// degrees clockwise from north.
    fn curve(from: ([f32; 2], f32), to: ([f32; 2], f32), flags: u32, next: &[u32]) -> NavCurve {
        let facing = |degrees: f32| {
            let half = degrees.to_radians() / 2.0;
            [half.cos(), 0.0, -half.sin(), 0.0]
        };
        NavCurve {
            start: from.0,
            end: to.0,
            start_rotation: facing(from.1),
            end_rotation: facing(to.1),
            length: 30.0,
            next: next.to_vec(),
            flags,
            semaphore: None,
        }
    }

    fn node(inputs: &[u32], outputs: &[u32]) -> NodeLanes {
        NodeLanes {
            inputs: inputs.to_vec(),
            outputs: outputs.to_vec(),
        }
    }

    /// The ways and the lanes led to, for each lane from left to right.
    fn told(lanes: &Option<Lanes>) -> Vec<(Vec<Way>, u8)> {
        let lanes = &lanes.as_ref().expect("lanes").lanes;
        (lanes.iter())
            .map(|l| (Way::all_in(l.ways).collect(), l.leads_to))
            .collect()
    }

    /// Two lanes north into a crossing: the left one at x 2 leads on and to the
    /// left, the right one at x 6 leads on and to the right. Each lane has one
    /// curve to choose from. The slots are named from the curb.
    fn crossing(right_lane: u32) -> (Vec<NavCurve>, Vec<NodeLanes>) {
        let (left, right) = (([2.0, 0.0], 0.0), ([6.0, 0.0], 0.0));
        let curves = vec![
            curve(right, ([6.0, -5.0], 0.0), right_lane, &[2, 3]),
            curve(left, ([2.0, -5.0], 0.0), ALL, &[4, 5]),
            curve(([6.0, -5.0], 0.0), ([6.0, -40.0], 0.0), right_lane, &[]),
            curve(([6.0, -5.0], 0.0), ([20.0, -15.0], 90.0), right_lane, &[]),
            curve(([2.0, -5.0], 0.0), ([2.0, -40.0], 0.0), ALL, &[]),
            curve(([2.0, -5.0], 0.0), ([-20.0, -25.0], -90.0), ALL, &[]),
        ];
        let nodes = vec![
            node(&[0, 1], &[]),
            node(&[], &[2, 4]),
            node(&[], &[3]),
            node(&[], &[5]),
        ];
        (curves, nodes)
    }

    #[test]
    fn lanes_are_told_from_left_to_right_with_every_way_they_lead() {
        use Way::{Left, Right, Through};
        let (curves, nodes) = crossing(ALL);
        let lanes = lanes_from(&curves, &nodes, 0);
        assert!(lanes[0].is_none(), "no way back");
        // Straight on from either lane, each into the one ahead of it.
        let ways = [vec![Left, Through], vec![Through, Right]];
        let with = |leads: [u8; 2]| vec![(ways[0].clone(), leads[0]), (ways[1].clone(), leads[1])];
        assert_eq!(told(&lanes[1]), with([1, 2]));
        assert_eq!(told(&lanes[2]), with([0, 1]));
        assert_eq!(told(&lanes[3]), with([1, 0]));
        assert_eq!(lanes[1].as_ref().unwrap().leaving, 2);
        assert_eq!(lanes[2].as_ref().unwrap().leaving, 1);
        // One lane is no choice.
        assert!(lanes_from(&curves, &nodes, 1).iter().all(Option::is_none));
    }

    #[test]
    fn the_order_does_not_depend_on_the_slots_or_on_how_the_prefab_is_turned() {
        let (mut curves, mut nodes) = crossing(ALL);
        let north = lanes_from(&curves, &nodes, 0);
        nodes[0].inputs.reverse();
        nodes[1].outputs.reverse();
        assert_eq!(lanes_from(&curves, &nodes, 0), north);
        // A quarter turn clockwise: north is east.
        for c in &mut curves {
            for p in [&mut c.start, &mut c.end] {
                *p = [-p[1], p[0]];
            }
            for r in [&mut c.start_rotation, &mut c.end_rotation] {
                let half = std::f32::consts::FRAC_PI_4;
                let (w, y) = (r[0], r[2]);
                r[0] = w * half.cos() + y * half.sin();
                r[2] = y * half.cos() - w * half.sin();
            }
        }
        assert_eq!(lanes_from(&curves, &nodes, 0), north);
    }

    #[test]
    fn a_lane_for_small_vehicles_is_drawn_but_leads_a_truck_nowhere() {
        let (curves, nodes) = crossing(SMALL);
        let lanes = lanes_from(&curves, &nodes, 0);
        let right = &lanes[2].as_ref().unwrap().lanes;
        assert!(right.iter().all(|lane| lane.leads_to == 0));
        assert_eq!(right[1].ways, Way::Through.bit() | Way::Right.bit());
        // A truck in the left lane is not sent over a curve for small vehicles either.
        let (mut curves, nodes) = crossing(ALL);
        curves[5].flags = SMALL;
        let lanes = lanes_from(&curves, &nodes, 0);
        assert!(lanes[3].is_none());
        assert_eq!(told(&lanes[1])[0], (vec![Way::Through], 1));
    }

    #[test]
    fn curves_that_go_round_or_point_nowhere_end_the_search() {
        let (mut curves, nodes) = crossing(ALL);
        let sound = lanes_from(&curves, &nodes, 0);
        curves[4].next = vec![1, 4, 999];
        assert_eq!(lanes_from(&curves, &nodes, 0), sound);
        let mut astray = nodes.clone();
        astray[1].outputs.push(999);
        assert!(lanes_from(&curves, &astray, 0)[1].is_none());
        astray[0].inputs.push(999);
        assert!(lanes_from(&curves, &astray, 0).iter().all(Option::is_none));
    }

    #[test]
    fn lanes_on_top_of_each_other_or_against_each_other_are_not_told_of() {
        let (mut curves, nodes) = crossing(ALL);
        curves[0].start = [2.1, -1.0];
        assert!(lanes_from(&curves, &nodes, 0).iter().all(Option::is_none));
        curves[0].start = [f32::NAN, 0.0];
        assert!(lanes_from(&curves, &nodes, 0).iter().all(Option::is_none));
        let (mut curves, nodes) = crossing(ALL);
        curves[0].start_rotation = [0.0, 0.0, 1.0, 0.0];
        assert!(lanes_from(&curves, &nodes, 0).iter().all(Option::is_none));
    }

    #[test]
    fn a_way_back_is_on_its_own_arrow_only() {
        let (mut curves, mut nodes) = crossing(ALL);
        curves[1].next.push(6);
        curves.push(curve(([2.0, -5.0], 0.0), ([-2.0, 0.0], 180.0), ALL, &[]));
        nodes[0].outputs.push(6);
        let lanes = lanes_from(&curves, &nodes, 0);
        assert_eq!(told(&lanes[1])[0].0, [Way::Left, Way::Through]);
        assert_eq!(told(&lanes[0])[0].0, [Way::Left, Way::Through, Way::UTurn]);
        assert_eq!(told(&lanes[0])[1].1, 0);
    }

    #[test]
    fn a_way_out_is_named_by_how_far_it_turns_and_beside_the_way_straight_on() {
        use Way::*;
        // Turns alone.
        let turned = |t: f64| ways(&[(0.0, 0.0), (t, t)])[1];
        let by_turn = [
            (45.0, SlightRight),
            (90.0, Right),
            (-90.0, Left),
            (-130.0, SharpLeft),
            (130.0, SharpRight),
            (175.0, UTurn),
        ];
        for (t, way) in by_turn {
            assert_eq!(turned(t), way, "{t}");
        }
        // An exit beside the motorway that runs on parallel to it, and one off a bend.
        assert_eq!(ways(&[(0.0, 0.5), (0.0, 3.0)]), [Through, SlightRight]);
        assert_eq!(ways(&[(-6.0, -7.0), (-12.0, -14.0)]), [Through, SlightLeft]);
        // The road parts in two.
        assert_eq!(ways(&[(-9.0, -8.0), (8.0, 7.0)]), [SlightLeft, SlightRight]);
        // The only way on is straight on however it bends.
        assert_eq!(ways(&[(20.0, 20.0)]), [Through]);
    }
}
