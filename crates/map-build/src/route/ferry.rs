//! Ferry and train lines: where their terminals meet the road, and the line between them.

use std::collections::{BTreeSet, HashMap};

use map_route::{Crossing, EdgeKind, LineKind};
use scs_map::FerryConnection;
use scs_world::{Library, Sectors};

use super::network::Network;
use super::{RouteStats, point};

/// A ferry or train line is driven at this speed in the route's time: a crossing
/// is taken when it saves a good part of the way round, not for a few minutes.
const FERRY_MPS: f32 = 20.0;
/// A terminal that sits on no node of the road network joins the nearest one
/// within this many meters.
const TERMINAL_SNAP_M: f64 = 250.0;

/// Where a ferry or train line starts or ends on the road network.
pub(super) struct Terminal {
    /// Vertices traffic arrives at the terminal's node on.
    arrivals: Vec<u32>,
    /// Vertices traffic leaves it from.
    departures: Vec<u32>,
    /// The node of the road network the terminal is joined to.
    position: [f32; 2],
    /// The terminal itself, where the game draws its lines from (a pier end, not on a road).
    berth: [f64; 2],
    kind: LineKind,
}

/// A berth within this many meters of a pier's line stands on that pier.
const PIER_REACH_M: f64 = 30.0;

/// Where a point lies from the line between two points: the distance to the nearest point of it.
fn distance_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dz * dz;
    let t = if len2 < 1e-9 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / len2).clamp(0.0, 1.0)
    };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dz))
}

/// The node a berth is reached from: the pier it stands on (within [`PIER_REACH_M`] of the
/// line between the pier's two nodes), at the end that the network reaches. With both ends
/// reached it is the nearer one.
fn pier_end(
    berth: [f64; 2],
    piers: &[([u64; 2], [[f64; 2]; 2])],
    reached: impl Fn(u64) -> bool,
) -> Option<u64> {
    piers
        .iter()
        .filter(|(nodes, _)| nodes.iter().any(|&n| reached(n)))
        .map(|(nodes, at)| (nodes, at, distance_to_segment(berth, at[0], at[1])))
        .filter(|&(_, _, d)| d <= PIER_REACH_M)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .and_then(|(nodes, at, _)| {
            (0..2)
                .filter(|&i| reached(nodes[i]))
                .min_by(|&i, &j| {
                    let d = |k: usize| (at[k][0] - berth[0]).hypot(at[k][1] - berth[1]);
                    d(i).total_cmp(&d(j))
                })
                .map(|i| nodes[i])
        })
}

/// Nodes this much farther than the nearest are as near as it is.
const SAME_DISTANCE_M: f64 = 0.01;

/// Every node nearest to `at`, within [`TERMINAL_SNAP_M`], in the order given. Items often
/// end in nodes of their own at one spot, and only some of those lead on: taking one of
/// them would cut a terminal off, or not, by chance.
fn nearest_nodes(at: [f64; 2], nodes: impl Iterator<Item = (u64, [f64; 2])>) -> Vec<u64> {
    let near: Vec<(u64, f64)> = nodes
        .map(|(uid, p)| (uid, (p[0] - at[0]).hypot(p[1] - at[1])))
        .filter(|&(_, d)| d <= TERMINAL_SNAP_M)
        .collect();
    let nearest = near.iter().map(|&(_, d)| d).fold(f64::INFINITY, f64::min);
    near.into_iter()
        .filter(|&(_, d)| d <= nearest + SAME_DISTANCE_M)
        .map(|(uid, _)| uid)
        .collect()
}

/// The game's figures of a line, in meters and seconds; `None` unless it gives both.
fn crossing_of(line: &FerryConnection) -> Option<Crossing> {
    Some(Crossing {
        distance_m: line.distance_km? * 1000.0,
        time_s: line.time_min? * 60.0,
    })
}

/// The line of a ferry or train between two terminals, the way the game draws it: a smooth
/// curve from one terminal through the points between them, passing each in its direction.
pub fn ferry_curve(from: [f64; 2], to: [f64; 2], via: &[([f64; 2], [f64; 2])]) -> Vec<[f64; 2]> {
    let unit = |v: [f64; 2]| {
        let length = v[0].hypot(v[1]);
        if length < 1e-9 {
            [0.0, 0.0]
        } else {
            [v[0] / length, v[1] / length]
        }
    };
    let mut control: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let first = via.first().map_or(to, |v| v.0);
    control.push((from, unit([first[0] - from[0], first[1] - from[1]])));
    control.extend(via.iter().map(|(p, d)| (*p, unit(*d))));
    let last = via.last().map_or(from, |v| v.0);
    control.push((to, unit([to[0] - last[0], to[1] - last[1]])));
    let mut points = vec![control[0].0];
    for pair in control.windows(2) {
        let ((p0, d0), (p1, d1)) = (pair[0], pair[1]);
        let chord = (p1[0] - p0[0]).hypot(p1[1] - p0[1]);
        const STEPS: usize = 16;
        for i in 1..=STEPS {
            let t = i as f64 / STEPS as f64;
            let (t2, t3) = (t * t, t * t * t);
            let (h00, h10, h01, h11) = (
                2.0 * t3 - 3.0 * t2 + 1.0,
                t3 - 2.0 * t2 + t,
                -2.0 * t3 + 3.0 * t2,
                t3 - t2,
            );
            points.push([
                h00 * p0[0] + h10 * d0[0] * chord + h01 * p1[0] + h11 * d1[0] * chord,
                h00 * p0[1] + h10 * d0[1] * chord + h01 * p1[1] + h11 * d1[1] * chord,
            ]);
        }
    }
    points
}

/// The terminals of the map by their port, each joined to the road network.
pub(super) fn terminals(
    network: &Network,
    sectors: &Sectors,
    piers: &[[u64; 2]],
    stats: &mut RouteStats,
) -> HashMap<u64, Terminal> {
    let place_of = |uid: &u64| {
        let node = sectors.nodes.get(uid)?;
        Some([node.position[0], node.position[2]])
    };
    let piers: Vec<([u64; 2], [[f64; 2]; 2])> = piers
        .iter()
        .filter_map(|[a, b]| Some(([*a, *b], [place_of(a)?, place_of(b)?])))
        .collect();
    let mut terminals: HashMap<u64, Terminal> = HashMap::new();
    for ferry in &sectors.ferries {
        let at = [f64::from(ferry.position[0]), f64::from(ferry.position[2])];
        let berth = place_of(&ferry.node).unwrap_or(at);
        let own = network.has_node(ferry.node).then_some(ferry.node);
        // The way to the berth is the pier it stands on, if it stands on one: the end of
        // the pier the road reaches, then along the pier.
        let on_pier = if own.is_none() {
            pier_end(berth, &piers, |uid| network.has_node(uid))
        } else {
            None
        };
        let nodes = match own.or(on_pier) {
            Some(uid) => vec![uid],
            None => nearest_nodes(
                at,
                network
                    .nodes()
                    .filter_map(|uid| Some((uid, place_of(&uid)?))),
            ),
        };
        let Some(position) = nodes.first().and_then(place_of).map(point) else {
            continue;
        };
        if on_pier.is_some() {
            stats.ferry_terminals_on_pier += 1;
        } else if own.is_none() {
            stats.ferry_terminals_snapped += 1;
        }
        let terminal = terminals.entry(ferry.port).or_insert_with(|| Terminal {
            arrivals: Vec::new(),
            departures: Vec::new(),
            position,
            berth,
            kind: if ferry.train {
                LineKind::Train
            } else {
                LineKind::Ferry
            },
        });
        for uid in nodes {
            for (enter, leave) in network.ports_at(uid) {
                terminal.arrivals.push(leave);
                terminal.departures.push(enter);
            }
        }
    }
    stats.ferry_terminals = terminals.len();
    terminals
}

/// Adds the lines: from where traffic arrives at one terminal to where it leaves from the
/// other. A line is listed for each way, or once for both.
pub(super) fn add_lines(
    network: &mut Network,
    library: &Library,
    terminals: &HashMap<u64, Terminal>,
    stats: &mut RouteStats,
) {
    let listed = |from: u64, to: u64| {
        let mut lines = library.ferry_connections.iter();
        lines.find(|c| (c.from, c.to) == (from, to))
    };
    let lines: BTreeSet<(u64, u64)> = library
        .ferry_connections
        .iter()
        .flat_map(|c| [(c.from, c.to), (c.to, c.from)])
        .collect();
    for (from, to) in lines {
        let (Some(a), Some(b)) = (terminals.get(&from), terminals.get(&to)) else {
            continue;
        };
        // The way the game draws it, if it has one for this direction or the other (then
        // walked backwards), from the terminals' berths; the road is joined at both ends.
        let (own, other) = (listed(from, to), listed(to, from));
        let curve = match own {
            Some(c) => ferry_curve(a.berth, b.berth, &c.via),
            None => {
                let mut curve = ferry_curve(b.berth, a.berth, other.map_or(&[][..], |c| &c.via));
                curve.reverse();
                curve
            }
        };
        let mut shape = vec![a.position];
        shape.extend(curve.into_iter().map(point));
        shape.push(b.position);
        // A line that is listed one way only is as long and as far the other way.
        let crossing = own.or(other).and_then(crossing_of);
        let graph = &mut network.graph;
        let mut added = false;
        for &arrive in &a.arrivals {
            for &depart in &b.departures {
                added |= graph.add_edge_of(
                    EdgeKind::Line,
                    0,
                    arrive,
                    depart,
                    shape.clone(),
                    FERRY_MPS,
                    1.0,
                );
                if let Some(crossing) = crossing {
                    graph.set_crossing(arrive, depart, crossing);
                }
                graph.set_line_kind(arrive, depart, a.kind);
            }
        }
        stats.ferry_lines += usize::from(added);
    }
}

#[cfg(test)]
mod tests {
    use super::{TERMINAL_SNAP_M, ferry_curve, nearest_nodes, pier_end};

    #[test]
    fn a_terminal_joins_every_node_that_is_nearest_to_it() {
        let nodes = [
            (1, [20.0, 0.0]),
            (2, [10.0, 0.0]),
            (3, [10.0, 0.0]),
            (4, [TERMINAL_SNAP_M + 1.0, 0.0]),
        ];
        assert_eq!(nearest_nodes([0.0, 0.0], nodes.into_iter()), [2, 3]);
        assert!(nearest_nodes([0.0, 0.0], nodes[3..].iter().copied()).is_empty());
    }

    #[test]
    fn a_ferry_curve_runs_from_berth_to_berth_through_the_points_between() {
        let via = [([1000.0, 500.0], [1.0, 0.0])];
        let curve = ferry_curve([0.0, 0.0], [2000.0, 0.0], &via);
        assert_eq!(curve.first(), Some(&[0.0, 0.0]));
        let end = curve.last().unwrap();
        assert!((end[0] - 2000.0).abs() < 1e-9 && end[1].abs() < 1e-9);
        // It goes through the point between (the end of the first stretch)...
        assert!(
            curve
                .iter()
                .any(|p| (p[0] - 1000.0).hypot(p[1] - 500.0) < 1e-6)
        );
        // ...so it is no straight line from end to end.
        assert!(curve.iter().any(|p| p[1] > 300.0));
    }

    #[test]
    fn without_points_between_a_ferry_curve_is_straight() {
        let curve = ferry_curve([0.0, 0.0], [900.0, 400.0], &[]);
        for p in &curve {
            // On the line from (0, 0) to (900, 400).
            assert!((p[1] * 900.0 - p[0] * 400.0).abs() < 1e-6, "{p:?}");
        }
    }

    #[test]
    fn a_berth_on_a_pier_is_reached_from_the_end_of_the_pier_the_road_meets() {
        // A pier from (0, 0) to (0, 150); the berth is on it near the far end.
        let pier = ([1, 2], [[0.0, 0.0], [0.0, 150.0]]);
        let elsewhere = ([3, 4], [[500.0, 0.0], [500.0, 150.0]]);
        let piers = [elsewhere, pier];
        // Only the near end (1) has a road: the way is by it, along the pier.
        assert_eq!(pier_end([4.0, 110.0], &piers, |n| n == 1), Some(1));
        // Only the far end (2) has one.
        assert_eq!(pier_end([4.0, 110.0], &piers, |n| n == 2), Some(2));
        // Both: the end nearer the berth.
        assert_eq!(pier_end([4.0, 110.0], &piers, |_| true), Some(2));
        // No road at either end, or a berth that is not on the pier: not a pier berth.
        assert_eq!(pier_end([4.0, 110.0], &piers, |_| false), None);
        assert_eq!(pier_end([100.0, 110.0], &piers, |n| n == 1), None);
    }
}
