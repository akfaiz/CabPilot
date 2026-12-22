//! Whether a prefab is a whole roundabout. The file name alone misleads both
//! ways: a fork or a corner can have `round` in it (`un_fork_..._round_50m`),
//! and whole roundabouts lie in folders that name them while their files do
//! not (`roundabout/road2_med_4a`). So the lanes decide, with the name as a
//! hint.

use std::collections::BinaryHeap;

use crate::geometry::road_curve;
use crate::prefab::{NavCurve, PrefabDescriptor};
use crate::prefab_def::descriptor_is_roundabout;
use crate::sector::Node;

/// Descriptors with more curves than this are not searched for a loop.
const MAX_CURVES: usize = 1024;
/// Longest way round a loop, meters.
const MAX_AROUND_M: f32 = 400.0;
const MIN_AROUND_M: f32 = 30.0;
/// `4 pi area / length^2` (1 for a circle) and the nearest point of the loop to
/// its middle as a share of the farthest. A prefab the file name calls a
/// roundabout may be less round than one found by shape alone.
const NAMED_ROUNDNESS: f32 = 0.8;
const MIN_ROUNDNESS: f32 = 0.85;
const MIN_EVENNESS: f32 = 0.6;
/// A roundabout joins at least this many ways.
const MIN_ARMS: usize = 3;

impl PrefabDescriptor {
    /// Whether the prefab at `path` is a whole roundabout.
    ///
    /// Named so by its file, it must also have a round closed lane, or lanes
    /// from (nearly) every way in to every way out (turbo and tram roundabouts
    /// have no closed lane). Not named so, it must have a round closed lane,
    /// at least three arms and no spawn points (a gas station's loop is none).
    pub fn is_roundabout(&self, path: &str) -> bool {
        if descriptor_is_roundabout(path) {
            return self.has_loop(NAMED_ROUNDNESS, 0.0) || self.joins_all_ways();
        }
        self.spawn_points.is_empty()
            && self.arms() >= MIN_ARMS
            && self.has_loop(MIN_ROUNDNESS, MIN_EVENNESS)
    }

    /// Nodes traffic can enter or leave through.
    fn arms(&self) -> usize {
        self.node_lanes
            .iter()
            .filter(|l| !l.inputs.is_empty() || !l.outputs.is_empty())
            .count()
    }

    /// At least three ways in and three out, and no more than one way out per
    /// way in (turning back) is missing.
    fn joins_all_ways(&self) -> bool {
        let ins = self.node_lanes.iter().filter(|l| !l.inputs.is_empty());
        let outs: Vec<_> = self
            .node_lanes
            .iter()
            .filter(|l| !l.outputs.is_empty())
            .collect();
        let (mut entries, mut turns) = (0, 0);
        for from in ins {
            entries += 1;
            let mut seen = vec![false; self.curves.len()];
            let mut work: Vec<usize> = from.inputs.iter().map(|&c| c as usize).collect();
            while let Some(c) = work.pop() {
                if let Some(seen) = seen.get_mut(c)
                    && !std::mem::replace(seen, true)
                {
                    work.extend(self.curves[c].next.iter().map(|&n| n as usize));
                }
            }
            turns += outs
                .iter()
                .filter(|to| {
                    to.outputs
                        .iter()
                        .any(|&c| seen.get(c as usize) == Some(&true))
                })
                .count();
        }
        entries >= MIN_ARMS && outs.len() >= MIN_ARMS && turns >= entries * outs.len() - entries
    }

    /// Whether the shortest loop through some curve is round enough.
    fn has_loop(&self, roundness: f32, evenness: f32) -> bool {
        let curves = &self.curves;
        if curves.len() > MAX_CURVES {
            return false;
        }
        (0..curves.len()).any(|start| {
            shortest_loop(curves, start)
                .is_some_and(|chain| is_round(curves, &chain, roundness, evenness))
        })
    }
}

/// The curves of the shortest way from the end of `start` back to it, `start`
/// first; none when there is no such way within [`MAX_AROUND_M`].
fn shortest_loop(curves: &[NavCurve], start: usize) -> Option<Vec<usize>> {
    let mut dist = vec![f32::INFINITY; curves.len()];
    let mut via = vec![start; curves.len()];
    let mut heap = BinaryHeap::new();
    // Non-negative floats order like their bits.
    let key = |d: f32| std::cmp::Reverse(d.to_bits());
    dist[start] = 0.0;
    heap.push((key(0.0), start));
    while let Some((std::cmp::Reverse(bits), c)) = heap.pop() {
        if f32::from_bits(bits) > dist[c] {
            continue;
        }
        for &next in &curves[c].next {
            let next = next as usize;
            if next == start {
                let mut chain = vec![c];
                let mut at = c;
                while at != start {
                    at = via[at];
                    chain.push(at);
                }
                chain.reverse();
                return Some(chain);
            }
            let Some(curve) = curves.get(next) else {
                continue;
            };
            let d = dist[c] + curve.length;
            if d < dist[next] && d <= MAX_AROUND_M {
                dist[next] = d;
                via[next] = c;
                heap.push((key(d), next));
            }
        }
    }
    None
}

fn is_round(curves: &[NavCurve], chain: &[usize], roundness: f32, evenness: f32) -> bool {
    let node = |position: [f32; 2], rotation: [f32; 4]| Node {
        uid: 0,
        position: [f64::from(position[0]), 0.0, f64::from(position[1])],
        rotation,
        flags: 0,
    };
    let mut points: Vec<[f32; 2]> = Vec::new();
    for &c in chain {
        let curve = &curves[c];
        let segments = if curve.length > 12.0 { 6 } else { 2 };
        let shape = road_curve(
            &node(curve.start, curve.start_rotation),
            &node(curve.end, curve.end_rotation),
            segments,
        );
        points.extend(shape.into_iter().map(|p| [p[0] as f32, p[1] as f32]));
    }
    points.dedup();
    let Some(&origin) = points.first() else {
        return false;
    };
    let (mut around, mut twice_area, mut sum) = (0.0_f32, 0.0_f32, [0.0_f32; 2]);
    for (i, &p) in points.iter().enumerate() {
        let q = points[(i + 1) % points.len()];
        let step = (p[0] - q[0]).hypot(p[1] - q[1]);
        let (a, b) = (
            [p[0] - origin[0], p[1] - origin[1]],
            [q[0] - origin[0], q[1] - origin[1]],
        );
        around += step;
        twice_area += a[0] * b[1] - a[1] * b[0];
        sum[0] += (a[0] + b[0]) / 2.0 * step;
        sum[1] += (a[1] + b[1]) / 2.0 * step;
    }
    if !(MIN_AROUND_M..=MAX_AROUND_M).contains(&around)
        || std::f32::consts::TAU * twice_area.abs() / (around * around) < roundness
    {
        return false;
    }
    let middle = [origin[0] + sum[0] / around, origin[1] + sum[1] / around];
    let (near, far) = points
        .iter()
        .map(|p| (p[0] - middle[0]).hypot(p[1] - middle[1]))
        .fold((f32::MAX, 0.0_f32), |(n, f), r| (n.min(r), f.max(r)));
    near >= far * evenness
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefab::NodeLanes;
    use std::f32::consts::{FRAC_PI_2, TAU};

    /// A curve from `a` to `b`, each heading `yaw` radians (0 is north).
    fn curve(a: [f32; 2], yaw_a: f32, b: [f32; 2], yaw_b: f32, next: &[u32]) -> NavCurve {
        let rotation = |yaw: f32| [(yaw / 2.0).cos(), 0.0, (yaw / 2.0).sin(), 0.0];
        NavCurve {
            start: a,
            end: b,
            start_rotation: rotation(yaw_a),
            end_rotation: rotation(yaw_b),
            length: (a[0] - b[0]).hypot(a[1] - b[1]) * 1.11,
            next: next.to_vec(),
            flags: 0,
            semaphore: None,
        }
    }

    fn descriptor(curves: Vec<NavCurve>, node_lanes: Vec<NodeLanes>) -> PrefabDescriptor {
        PrefabDescriptor {
            version: 24,
            nodes: Vec::new(),
            map_points: Vec::new(),
            nav_curves: curves.len(),
            curves,
            node_lanes,
            spawn_points: Vec::new(),
            trigger_points: Vec::new(),
            semaphores: Vec::new(),
        }
    }

    /// A ring of four quarter circles of radius 20, turning one way, with a
    /// way in and out at `arms` of its corners.
    fn ring(arms: usize) -> PrefabDescriptor {
        let corner = |i: usize| {
            let a = TAU * i as f32 / 4.0;
            [20.0 * a.cos(), 20.0 * a.sin()]
        };
        // Heading along the ring at angle a (x east, z south), as a yaw.
        let yaw = |i: usize| -FRAC_PI_2 * i as f32 + std::f32::consts::PI;
        let curves = (0..4)
            .map(|i| {
                curve(
                    corner(i),
                    yaw(i),
                    corner(i + 1),
                    yaw(i + 1),
                    &[((i + 1) % 4) as u32],
                )
            })
            .collect();
        let lanes = (0..arms)
            .map(|i| NodeLanes {
                inputs: vec![i as u32],
                outputs: vec![((i + 3) % 4) as u32],
            })
            .collect();
        descriptor(curves, lanes)
    }

    #[test]
    fn a_round_closed_lane_with_three_arms_is_a_roundabout_whatever_its_name() {
        assert!(ring(4).is_roundabout("prefab2/roundabout/road2_med_4a.ppd"));
        assert!(ring(3).is_roundabout("prefab2/cross_temp/road2_t_3a.ppd"));
        assert!(!ring(2).is_roundabout("prefab2/cross_temp/road2_bend.ppd"));
    }

    #[test]
    fn a_fork_named_round_is_no_roundabout() {
        // In at node 0, on to node 1 or node 2.
        let fork = descriptor(
            vec![
                curve([0.0, 0.0], 0.0, [0.0, -30.0], 0.0, &[1, 2]),
                curve([0.0, -30.0], 0.0, [0.0, -60.0], 0.0, &[]),
                curve([0.0, -30.0], 0.0, [20.0, -55.0], -0.8, &[]),
            ],
            vec![
                NodeLanes {
                    inputs: vec![0],
                    outputs: vec![],
                },
                NodeLanes {
                    inputs: vec![],
                    outputs: vec![1],
                },
                NodeLanes {
                    inputs: vec![],
                    outputs: vec![2],
                },
            ],
        );
        assert!(!fork.is_roundabout("prefab2/fork_temp/un_fork_round_50m.ppd"));
    }

    #[test]
    fn without_a_closed_lane_the_name_needs_every_way_in_to_reach_the_ways_out() {
        // Three arms; each way in leads to the two other ways out.
        let lane = |next: &[u32]| curve([0.0, 0.0], 0.0, [0.0, -10.0], 0.0, next);
        let curves = vec![
            lane(&[4, 5]),
            lane(&[3, 5]),
            lane(&[3, 4]),
            lane(&[]),
            lane(&[]),
            lane(&[]),
        ];
        let lanes = (0..3)
            .map(|i| NodeLanes {
                inputs: vec![i],
                outputs: vec![i + 3],
            })
            .collect();
        let turbo = descriptor(curves, lanes);
        assert!(turbo.is_roundabout("prefab2/round_temp/round_turbo.ppd"));
        assert!(!turbo.is_roundabout("prefab2/cross_temp/cross_3.ppd"));
    }
}
