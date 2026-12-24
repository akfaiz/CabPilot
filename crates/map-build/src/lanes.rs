//! The lanes into a junction and where each of them leads, from the navigation
//! curves of its prefab.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use map_route::{AGAIN, Lane, Lanes, Way};
use scs_map::{NavCurve, Node, NodeLanes};

/// Lanes nearer to each other than this across the road are in no known order.
const APART_M: f64 = 0.5;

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

/// Every curve traffic can come to from curve `start`, which is one of them, and
/// how far its end is; a truck takes none that is for small vehicles only.
fn reach(curves: &[NavCurve], start: u32, truck: bool) -> HashMap<u32, f32> {
    let mut ends: HashMap<u32, f32> = HashMap::new();
    // Non-negative floats order like their bits.
    let mut open = BinaryHeap::from([(Reverse(0_u32), start)]);
    while let Some((Reverse(before), c)) = open.pop() {
        let Some(curve) = curves.get(c as usize) else {
            continue;
        };
        if ends.contains_key(&c) || truck && curve.small_vehicles_only() {
            continue;
        }
        let end = f32::from_bits(before) + curve.length.max(0.0);
        ends.insert(c, end);
        open.extend(
            curve
                .next
                .iter()
                .map(|&next| (Reverse(end.to_bits()), next)),
        );
    }
    ends
}

/// The lanes into the prefab at node `enter`, for the way to each of its nodes.
/// `None` for a node no lane leads to, and for all of them when the lanes do not
/// lie side by side. In a roundabout (`round`) every lane comes to every way out
/// it does not miss by going round again, which does not count.
pub(crate) fn lanes_from(
    curves: &[NavCurve],
    nodes: &[NodeLanes],
    enter: usize,
    round: bool,
) -> Vec<Option<Lanes>> {
    let mut lanes = vec![None; nodes.len()];
    let of = |ids: &[u32]| -> Option<Vec<&NavCurve>> {
        ids.iter().map(|&c| curves.get(c as usize)).collect()
    };
    let inputs = &nodes[enter].inputs;
    if !(1..=Lanes::MAX).contains(&inputs.len()) {
        return lanes;
    }
    let Some(begin) = of(inputs).and_then(|curves| row(&curves, false)) else {
        return lanes;
    };
    // From left to right: whether a truck may take the lane, and the curves it leads to.
    let mut reached: Vec<(bool, HashMap<u32, f32>)> = (begin.order.iter())
        .map(|&i| {
            let truck = !curves[inputs[i] as usize].small_vehicles_only();
            (truck, reach(curves, inputs[i], truck))
        })
        .collect();
    if round {
        for node in nodes {
            let ends = |lane: &HashMap<u32, f32>| -> f32 {
                (node.outputs.iter().filter_map(|o| lane.get(o)))
                    .fold(f32::INFINITY, |a, &b| a.min(b))
            };
            let nearest = (reached.iter()).fold(f32::INFINITY, |m, (_, lane)| m.min(ends(lane)));
            for (_, lane) in &mut reached {
                lane.retain(|c, end| *end <= nearest * AGAIN || !node.outputs.contains(c));
            }
        }
    }
    let exits: Vec<(usize, Row)> = (nodes.iter().enumerate())
        .filter(|(_, node)| {
            (1..=Lanes::MAX).contains(&node.outputs.len())
                && (node.outputs.iter()).any(|o| reached.iter().any(|(_, r)| r.contains_key(o)))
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
    for (e, named) in (onward.iter()).zip(Way::of_exits(
        &onward.iter().map(|&e| turns[e]).collect::<Vec<_>>(),
    )) {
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
                            nodes[*other]
                                .outputs
                                .iter()
                                .any(|c| reached.contains_key(c))
                        })
                        .fold(0, |ways, (o, _)| ways | way[o].bit()),
                    leads_to: (end.order.iter().enumerate())
                        .filter(|&(_, &c)| *truck && reached.contains_key(&outputs[c]))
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
        let lanes = lanes_from(&curves, &nodes, 0, false);
        assert!(lanes[0].is_none(), "no way back");
        // Straight on from either lane, each into the one ahead of it.
        let ways = [vec![Left, Through], vec![Through, Right]];
        let with = |leads: [u8; 2]| vec![(ways[0].clone(), leads[0]), (ways[1].clone(), leads[1])];
        assert_eq!(told(&lanes[1]), with([1, 2]));
        assert_eq!(told(&lanes[2]), with([0, 1]));
        assert_eq!(told(&lanes[3]), with([1, 0]));
        assert_eq!(lanes[1].as_ref().unwrap().leaving, 2);
        assert_eq!(lanes[2].as_ref().unwrap().leaving, 1);
    }

    #[test]
    fn the_order_does_not_depend_on_the_slots_or_on_how_the_prefab_is_turned() {
        let (mut curves, mut nodes) = crossing(ALL);
        let north = lanes_from(&curves, &nodes, 0, false);
        nodes[0].inputs.reverse();
        nodes[1].outputs.reverse();
        assert_eq!(lanes_from(&curves, &nodes, 0, false), north);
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
        assert_eq!(lanes_from(&curves, &nodes, 0, false), north);
    }

    #[test]
    fn a_lane_for_small_vehicles_is_drawn_but_leads_a_truck_nowhere() {
        let (curves, nodes) = crossing(SMALL);
        let lanes = lanes_from(&curves, &nodes, 0, false);
        let right = &lanes[2].as_ref().unwrap().lanes;
        assert!(right.iter().all(|lane| lane.leads_to == 0));
        assert_eq!(right[1].ways, Way::Through.bit() | Way::Right.bit());
        // A truck in the left lane is not sent over a curve for small vehicles either.
        let (mut curves, nodes) = crossing(ALL);
        curves[5].flags = SMALL;
        let lanes = lanes_from(&curves, &nodes, 0, false);
        assert!(lanes[3].is_none());
        assert_eq!(told(&lanes[1])[0], (vec![Way::Through], 1));
    }

    #[test]
    fn curves_that_go_round_or_point_nowhere_end_the_search() {
        let (mut curves, nodes) = crossing(ALL);
        let sound = lanes_from(&curves, &nodes, 0, false);
        curves[4].next = vec![1, 4, 999];
        assert_eq!(lanes_from(&curves, &nodes, 0, false), sound);
        let mut astray = nodes.clone();
        astray[1].outputs.push(999);
        assert!(lanes_from(&curves, &astray, 0, false)[1].is_none());
        astray[0].inputs.push(999);
        assert!(
            lanes_from(&curves, &astray, 0, false)
                .iter()
                .all(Option::is_none)
        );
    }

    #[test]
    fn lanes_on_top_of_each_other_or_against_each_other_are_not_told_of() {
        let (mut curves, nodes) = crossing(ALL);
        curves[0].start = [2.1, -1.0];
        assert!(
            lanes_from(&curves, &nodes, 0, false)
                .iter()
                .all(Option::is_none)
        );
        curves[0].start = [f32::NAN, 0.0];
        assert!(
            lanes_from(&curves, &nodes, 0, false)
                .iter()
                .all(Option::is_none)
        );
        let (mut curves, nodes) = crossing(ALL);
        curves[0].start_rotation = [0.0, 0.0, 1.0, 0.0];
        assert!(
            lanes_from(&curves, &nodes, 0, false)
                .iter()
                .all(Option::is_none)
        );
    }

    /// A roundabout driven anticlockwise with arms to the south, east and north. The outer of two lanes in leads off
    /// everywhere; from the inner one the first way off is reached only by going round again.
    #[test]
    fn a_lane_that_has_to_go_round_again_does_not_lead_to_a_way_out() {
        use Way::{Right, Through};
        let onward = |next: &[u32]| curve(([0.0, 0.0], 0.0), ([0.0, -20.0], 0.0), ALL, next);
        let curves = vec![
            // The lanes in, the inner one first.
            curve(([2.0, 20.0], 0.0), ([2.0, 10.0], 0.0), ALL, &[3]),
            curve(([6.0, 20.0], 0.0), ([6.0, 10.0], 0.0), ALL, &[2]),
            // The outer way round: the east, then the north.
            onward(&[5, 4]),
            // The inner way round: past the east to the north and round.
            onward(&[4]),
            onward(&[6, 7]),
            curve(([10.0, 0.0], 0.0), ([20.0, 0.0], 90.0), ALL, &[]),
            curve(([2.0, -10.0], 0.0), ([2.0, -20.0], 0.0), ALL, &[]),
            onward(&[8]),
            onward(&[2]),
        ];
        let nodes = vec![node(&[0, 1], &[]), node(&[], &[5]), node(&[], &[6])];
        let first = |round| told(&lanes_from(&curves, &nodes, 0, round)[1]);
        assert_eq!(first(true), [(vec![Through], 0), (vec![Through, Right], 1)]);
        // In a junction that way counts.
        assert_eq!(first(false)[0], (vec![Through, Right], 1));
        let north = lanes_from(&curves, &nodes, 0, true);
        assert!(told(&north[2]).iter().all(|lane| lane.1 == 1));
    }

    #[test]
    fn a_way_back_is_on_its_own_arrow_only() {
        let (mut curves, mut nodes) = crossing(ALL);
        curves[1].next.push(6);
        curves.push(curve(([2.0, -5.0], 0.0), ([-2.0, 0.0], 180.0), ALL, &[]));
        nodes[0].outputs.push(6);
        let lanes = lanes_from(&curves, &nodes, 0, false);
        assert_eq!(told(&lanes[1])[0].0, [Way::Left, Way::Through]);
        assert_eq!(told(&lanes[0])[0].0, [Way::Left, Way::Through, Way::UTurn]);
        assert_eq!(told(&lanes[0])[1].1, 0);
    }

    #[test]
    fn a_way_out_is_named_by_how_far_it_turns_and_beside_the_way_straight_on() {
        use Way::*;
        // Turns alone.
        let turned = |t: f64| Way::of_exits(&[(0.0, 0.0), (t, t)])[1];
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
        assert_eq!(
            Way::of_exits(&[(0.0, 0.5), (0.0, 3.0)]),
            [Through, SlightRight]
        );
        assert_eq!(
            Way::of_exits(&[(-6.0, -7.0), (-12.0, -14.0)]),
            [Through, SlightLeft]
        );
        // The road parts in two.
        assert_eq!(
            Way::of_exits(&[(-9.0, -8.0), (8.0, 7.0)]),
            [SlightLeft, SlightRight]
        );
        // The only way on is straight on however it bends.
        assert_eq!(Way::of_exits(&[(20.0, 20.0)]), [Through]);
    }
}
