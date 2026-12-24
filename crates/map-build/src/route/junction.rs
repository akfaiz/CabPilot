//! The ways through a prefab, by the navigation curves the game's own traffic follows.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use map_route::{EdgeKind, Lanes};
use scs_map::{Node, NodeLanes, Placement, PrefabDescriptor, road_curve};
use scs_world::PlacedPrefab;

use super::{HIDDEN_PENALTY, thin};
use crate::lanes::lanes_from;

/// Prefabs with spawn points are depots, stations and parkings: a destination,
/// not a way through.
const SERVICE_PENALTY: f32 = 4.0;
/// A way through a junction that has lanes for small vehicles only: a truck can
/// drive it, but the game sends no truck there.
const SMALL_LANE_PENALTY: f32 = 10.0;
/// Added to the length of a lane for small vehicles when a chain is chosen, so
/// one is taken only when no lane for trucks leads there.
const SMALL_LANE_AVOID_M: f32 = 100_000.0;

/// A way through a prefab, from one of its nodes to another.
pub(super) struct Turn {
    pub(super) enter: u64,
    pub(super) leave: u64,
    pub(super) shape: Vec<[f32; 2]>,
    pub(super) penalty: f32,
    pub(super) kind: EdgeKind,
    /// For a roundabout, the exit this turn takes; 0 when not known.
    pub(super) exit: u8,
    /// The points of `shape` where the way waits at a traffic light.
    pub(super) lights: Vec<u32>,
    /// The lanes it begins with, where there is more than one. None in a roundabout.
    pub(super) lanes: Option<Lanes>,
}

/// One edge per ordered pair of the prefab's nodes that traffic can drive
/// between: enter at one, leave at the other, along the cheapest chain of
/// navigation curves. The pair may be one node twice: a yard with one gate has
/// lanes that lead in and lanes that lead out, and that is its way to turn round.
pub(super) fn prefab_turns(
    descriptor: &PrefabDescriptor,
    placement: &Placement,
    prefab: &PlacedPrefab,
    uid_of: &impl Fn(usize) -> u64,
    roundabout: bool,
    lights: &HashSet<u32>,
) -> Vec<Turn> {
    let curves = &descriptor.curves;
    let penalty = if prefab.hidden {
        HIDDEN_PENALTY
    } else if descriptor.spawn_points.is_empty() {
        1.0
    } else {
        SERVICE_PENALTY
    };
    let mut turns: Vec<Turn> = Vec::new();
    for (k, from) in descriptor.node_lanes.iter().enumerate() {
        if from.inputs.is_empty() {
            continue;
        }
        let lengths = curves.iter().map(truck_length).collect();
        let (dist, via) = shortest(lengths, curves, from);
        let mut lanes = lanes_from(curves, &descriptor.node_lanes, k, roundabout);
        for (j, to) in descriptor.node_lanes.iter().enumerate() {
            // The cheapest of the lanes that end at node j.
            let Some(&end) = to
                .outputs
                .iter()
                .filter(|&&c| dist[c as usize].is_finite())
                .min_by(|&&a, &&b| dist[a as usize].total_cmp(&dist[b as usize]))
            else {
                continue;
            };
            // Walk back along the chain of curves.
            let mut chain = vec![end as usize];
            while let Some(prev) = via[*chain.last().expect("not empty")] {
                chain.push(prev);
            }
            chain.reverse();
            let small_only = chain.iter().any(|&c| curves[c].small_vehicles_only());
            let (shape, lights) = chain_shape(descriptor, placement, &chain, lights);
            turns.push(Turn {
                enter: uid_of(k),
                leave: uid_of(j),
                shape,
                penalty: if small_only {
                    penalty.max(SMALL_LANE_PENALTY)
                } else {
                    penalty
                },
                kind: if roundabout {
                    EdgeKind::Roundabout
                } else {
                    EdgeKind::Junction
                },
                exit: 0,
                lights,
                lanes: lanes.get_mut(j).and_then(Option::take),
            });
        }
    }
    if roundabout {
        number_exits(&mut turns);
    }
    turns
}

/// Gives each turn of a roundabout the number of the exit it takes: 1 is the
/// first exit after the entry, going the way traffic circulates. The nodes sit
/// where their turns start or end; they are put in order by their angle round
/// the middle of them, and the way round is the way the turns sweep (so it is
/// the same in left-hand traffic without being told). A turn that leaves where
/// it entered (turning round) passes every other exit and takes the one after.
fn number_exits(turns: &mut [Turn]) {
    let mut at: HashMap<u64, [f32; 2]> = HashMap::new();
    for t in turns.iter() {
        if let (Some(&a), Some(&b)) = (t.shape.first(), t.shape.last()) {
            at.entry(t.enter).or_insert(a);
            at.entry(t.leave).or_insert(b);
        }
    }
    if at.len() < 3 {
        return;
    }
    let count = at.len() as f32;
    let middle = [
        at.values().map(|p| p[0]).sum::<f32>() / count,
        at.values().map(|p| p[1]).sum::<f32>() / count,
    ];
    let angle = |p: [f32; 2]| (p[1] - middle[1]).atan2(p[0] - middle[0]);
    let tau = std::f32::consts::TAU;
    let wrap = |a: f32| {
        let a = a.rem_euclid(tau);
        if a > tau / 2.0 { a - tau } else { a }
    };
    let sweep: f32 = turns
        .iter()
        .filter(|t| t.enter != t.leave)
        .flat_map(|t| t.shape.windows(2))
        .map(|w| wrap(angle(w[1]) - angle(w[0])))
        .sum();
    if sweep == 0.0 {
        return;
    }
    let way = sweep.signum();
    let mut exits: Vec<u64> = turns.iter().map(|t| t.leave).collect();
    exits.sort_unstable();
    exits.dedup();
    // How far round from `from` to `to`, in the direction of traffic, in (0, tau).
    let ahead = |from: u64, to: u64| (way * (angle(at[&to]) - angle(at[&from]))).rem_euclid(tau);
    for t in turns.iter_mut() {
        // Back where it came in is a whole way round, not none of it.
        let target = if t.enter == t.leave {
            std::f32::consts::TAU
        } else {
            ahead(t.enter, t.leave)
        };
        let before = exits
            .iter()
            .filter(|&&e| e != t.enter && ahead(t.enter, e) < target)
            .count();
        t.exit = (before + 1).min(255) as u8;
    }
}

/// The length of a lane as a truck's chain of lanes weighs it.
fn truck_length(curve: &scs_map::NavCurve) -> f32 {
    if curve.small_vehicles_only() {
        curve.length + SMALL_LANE_AVOID_M
    } else {
        curve.length
    }
}

/// Cheapest cost to the end of each curve, starting at any curve in
/// `from.inputs`, and the curve before it on that path.
fn shortest(
    lengths: Vec<f32>,
    curves: &[scs_map::NavCurve],
    from: &NodeLanes,
) -> (Vec<f32>, Vec<Option<usize>>) {
    let n = curves.len();
    let mut dist = vec![f32::INFINITY; n];
    let mut via: Vec<Option<usize>> = vec![None; n];
    let mut heap = BinaryHeap::new();
    // Non-negative floats order like their bits.
    let key = |d: f32| Reverse(d.to_bits());
    for &c in &from.inputs {
        let c = c as usize;
        dist[c] = lengths[c];
        heap.push((key(dist[c]), c));
    }
    while let Some((Reverse(bits), c)) = heap.pop() {
        if f32::from_bits(bits) > dist[c] {
            continue;
        }
        for &next in &curves[c].next {
            let next = next as usize;
            let d = dist[c] + lengths[next];
            if d < dist[next] {
                dist[next] = d;
                via[next] = Some(c);
                heap.push((key(d), next));
            }
        }
    }
    (dist, via)
}

/// The world points of a chain of curves, each drawn as a small Hermite curve,
/// and which of them are where a curve with one of the `lights` begins.
fn chain_shape(
    descriptor: &PrefabDescriptor,
    placement: &Placement,
    chain: &[usize],
    lights: &HashSet<u32>,
) -> (Vec<[f32; 2]>, Vec<u32>) {
    let node = |position: [f32; 2], rotation: [f32; 4]| Node {
        uid: 0,
        position: [f64::from(position[0]), 0.0, f64::from(position[1])],
        rotation,
        flags: 0,
    };
    let mut shape: Vec<[f64; 2]> = Vec::new();
    let mut stops: Vec<usize> = Vec::new();
    let mut obeyed = None;
    for &c in chain {
        let curve = &descriptor.curves[c];
        let light = curve.semaphore.filter(|id| lights.contains(id));
        if light.is_some() && light != obeyed {
            stops.push(shape.len().saturating_sub(1));
        }
        obeyed = light;
        let segments = if curve.length > 12.0 { 6 } else { 2 };
        let points = road_curve(
            &node(curve.start, curve.start_rotation),
            &node(curve.end, curve.end_rotation),
            segments,
        );
        for p in points {
            let world = placement.apply([p[0] as f32, p[1] as f32]);
            if shape.last() != Some(&world) {
                shape.push(world);
            }
        }
    }
    // Thinned from light to light, so the points of the lights stay.
    let mut out = Vec::new();
    let mut points = Vec::new();
    let mut from = 0;
    for stop in stops {
        out.extend(thin(&shape[from..=stop]));
        points.push(out.len() as u32 - 1);
        out.pop();
        from = stop;
    }
    out.extend(thin(&shape[from..]));
    (out, points)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lane_for_small_vehicles_is_taken_only_when_no_other_leads_there() {
        let curve = |length, flags, next: &[u32]| scs_map::NavCurve {
            start: [0.0, 0.0],
            end: [0.0, 0.0],
            start_rotation: [1.0, 0.0, 0.0, 0.0],
            end_rotation: [1.0, 0.0, 0.0, 0.0],
            length,
            next: next.to_vec(),
            flags,
            semaphore: None,
        };
        // From curve 0 to curve 3: a short lane for small vehicles, a long one for all.
        let mut curves = [
            curve(10.0, 0x60, &[1, 2]),
            curve(5.0, 0x20, &[3]),
            curve(50.0, 0x60, &[3]),
            curve(10.0, 0x60, &[]),
        ];
        let from = scs_map::NodeLanes {
            inputs: vec![0],
            outputs: Vec::new(),
        };
        let lengths = curves.iter().map(truck_length).collect();
        assert_eq!(shortest(lengths, &curves, &from).1[3], Some(2));
        // With the other lane gone there is still a way.
        curves[0].next = vec![1];
        let lengths = curves.iter().map(truck_length).collect();
        assert_eq!(shortest(lengths, &curves, &from).1[3], Some(1));
    }

    #[test]
    fn a_way_keeps_the_points_where_it_waits_at_a_light() {
        // Five lanes in a row, 10 m each: lights 1, 1 (the same one), none, a barrier (9), 2.
        let mut descriptor = PrefabDescriptor::parse(&{
            let mut bytes = vec![0_u8; 0x60];
            bytes[0] = 25;
            bytes
        })
        .expect("an empty descriptor");
        let along = [1.0, 0.0, 0.0, 0.0];
        for (i, semaphore) in [Some(1), Some(1), None, Some(9), Some(2)]
            .into_iter()
            .enumerate()
        {
            let z = -10.0 * i as f32;
            descriptor.curves.push(scs_map::NavCurve {
                start: [0.0, z],
                end: [0.0, z - 10.0],
                start_rotation: along,
                end_rotation: along,
                length: 10.0,
                next: Vec::new(),
                flags: 0,
                semaphore,
            });
        }
        let here = scs_map::PrefabNode {
            position: [0.0, 0.0],
            direction: [0.0, -1.0],
            lanes: 1,
        };
        let world = Node {
            uid: 0,
            position: [0.0; 3],
            rotation: along,
            flags: 0,
        };
        let placement = Placement::pin(&here, &world, false);
        let chain = [0, 1, 2, 3, 4];
        let way = |lights: &[u32]| {
            let lights = lights.iter().copied().collect();
            let (shape, stops) = chain_shape(&descriptor, &placement, &chain, &lights);
            let stops: Vec<f32> = stops.iter().map(|&i| shape[i as usize][1]).collect();
            (shape.len(), stops)
        };
        assert_eq!(way(&[]), (2, vec![]), "a straight way is its ends");
        assert_eq!(way(&[1, 2]), (3, vec![0.0, -40.0]));
        assert_eq!(way(&[2]), (3, vec![-40.0]));
    }

    /// A four-arm roundabout of radius 20 m: arms at 0, 90, 180 and 270
    /// degrees, a turn from every arm to every other going round the island by
    /// `way` (+1 or -1 along the angle).
    fn island(way: f32) -> Vec<Turn> {
        let on = |deg: f32| {
            let a = deg.to_radians();
            [20.0 * a.cos(), 20.0 * a.sin()]
        };
        let mut turns = Vec::new();
        for enter in 0..4_u64 {
            for leave in 0..4_u64 {
                let mut shape = vec![on(enter as f32 * 90.0)];
                if enter != leave {
                    // Round the island in steps of 10 degrees until the leaving arm.
                    let steps =
                        (((leave as f32 - enter as f32) * way).rem_euclid(4.0) * 9.0) as i32;
                    for i in 1..=steps {
                        shape.push(on(enter as f32 * 90.0 + way * 10.0 * i as f32));
                    }
                } else {
                    shape.push(on(enter as f32 * 90.0));
                }
                turns.push(Turn {
                    enter,
                    leave,
                    shape,
                    penalty: 1.0,
                    kind: EdgeKind::Roundabout,
                    exit: 0,
                    lights: Vec::new(),
                    lanes: None,
                });
            }
        }
        turns
    }

    fn exit(turns: &[Turn], enter: u64, leave: u64) -> u8 {
        turns
            .iter()
            .find(|t| t.enter == enter && t.leave == leave)
            .expect("a turn")
            .exit
    }

    #[test]
    fn exits_are_counted_from_the_entry_in_the_way_traffic_goes_round() {
        for way in [1.0_f32, -1.0] {
            let mut turns = island(way);
            number_exits(&mut turns);
            // Entering at arm 0, the next arm the way round is the first exit.
            let next = |k: u64| ((0.0 + k as f32 * way).rem_euclid(4.0)) as u64;
            assert_eq!(exit(&turns, 0, next(1)), 1, "way {way}");
            assert_eq!(exit(&turns, 0, next(2)), 2, "way {way}");
            assert_eq!(exit(&turns, 0, next(3)), 3, "way {way}");
            // The same from another entry.
            assert_eq!(exit(&turns, 2, (2 + (way as i32)).rem_euclid(4) as u64), 1);
            // Turning round passes the other three and leaves by the fourth.
            assert_eq!(exit(&turns, 1, 1), 4);
        }
    }

    #[test]
    fn an_arm_nobody_leaves_by_is_not_counted_as_an_exit() {
        // Arm 1 only enters: take away every turn that leaves by it.
        let mut turns = island(1.0);
        turns.retain(|t| t.leave != 1);
        number_exits(&mut turns);
        // From arm 0 the way round is 1, 2, 3: with 1 gone, arm 2 is the first exit.
        assert_eq!(exit(&turns, 0, 2), 1);
        assert_eq!(exit(&turns, 0, 3), 2);
    }

    #[test]
    fn a_roundabout_with_too_few_arms_is_left_unnumbered() {
        let mut turns = island(1.0);
        turns.retain(|t| t.enter < 2 && t.leave < 2);
        number_exits(&mut turns);
        assert!(turns.iter().all(|t| t.exit == 0));
    }
}
