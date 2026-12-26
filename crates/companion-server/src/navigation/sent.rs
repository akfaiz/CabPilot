//! A route as it is told to the devices: a thinned line, and what lies on it.

use cabpilot_protocol::messages::{
    Destination, ForkSide, LaneWay, RouteFork, RouteLane, RouteLanes, RouteStatus, RouteStretch,
    RouteUpdate, RouteVia, StretchKind,
};
use map_route::{EdgeKind, LaneArrow, LineKind, Route, Side, simplify_keeping};

use super::want::Want;

/// The line sent to devices stays within this many meters of the route, and has
/// at most this many points.
const LINE_TOLERANCE_M: f32 = 2.0;
const LINE_MAX_POINTS: usize = 6000;
/// Two points of a line this close are one: the end of a leg and the start of the next.
const SAME_POINT_M: f32 = 0.02;

/// What to tell of `want` before anything is known of the way there.
pub(super) fn update(status: RouteStatus, want: &Want) -> RouteUpdate {
    let vias = want.vias.iter().map(|via| RouteVia {
        id: via.id,
        x: f64::from(via.point[0]),
        z: f64::from(via.point[1]),
        label: via.label.clone(),
        kind: via.kind,
        point: None,
    });
    RouteUpdate {
        status,
        destination: Some(destination(want)),
        vias: vias.collect(),
        ..RouteUpdate::idle(0)
    }
}

fn destination(want: &Want) -> Destination {
    Destination {
        x: f64::from(want.point[0]),
        z: f64::from(want.point[1]),
        source: want.source,
        label: want.label.clone(),
    }
}

/// The route to `want`: `legs` to each stop and to the destination. There is at least one.
pub(super) fn ready(want: &Want, legs: &[Route]) -> RouteUpdate {
    let mut update = update(RouteStatus::Ready, want);
    let (mut line, mut stretches): (Vec<[f32; 2]>, _) = (Vec::new(), Vec::new());
    for (i, leg) in legs.iter().enumerate() {
        let sent = sent_line(leg, LINE_MAX_POINTS / legs.len());
        // A leg begins at the point the last one ended on: it is sent once.
        let shared = match (line.last(), sent.line.first()) {
            (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]) < SAME_POINT_M,
            _ => false,
        };
        let before = line.len() - usize::from(shared);
        line.extend(sent.line.into_iter().skip(usize::from(shared)));
        let at = |point: u32| point + before as u32;
        stretches.extend(sent.stretches.into_iter().map(|s| RouteStretch {
            first_point: at(s.first_point),
            last_point: at(s.last_point),
            ..s
        }));
        update
            .forks
            .extend(sent.forks.into_iter().map(|f| RouteFork {
                point: at(f.point),
                ..f
            }));
        update.lights.extend(sent.lights.into_iter().map(at));
        update
            .lanes
            .extend(sent.lanes.into_iter().map(|l| RouteLanes {
                point: at(l.point),
                ..l
            }));
        if let Some(via) = update.vias.get_mut(i) {
            via.point = Some(line.len().saturating_sub(1) as u32);
        }
    }
    update.line = line.iter().flatten().copied().collect();
    update.length_m = Some(legs.iter().map(|leg| leg.length_m).sum());
    update.ferry_length_m = Some(legs.iter().map(Route::ferry_m).sum());
    update.train_length_m = (legs.iter()).try_fold(0.0, |sum, leg| Some(sum + leg.train_m()?));
    update.time_s = Some(legs.iter().map(|leg| leg.time_s).sum());
    update.stretches = stretches;
    update
}

/// A route as it is sent: its thinned line, and what lies on it by the indices
/// of the points of that line.
struct Sent {
    line: Vec<[f32; 2]>,
    stretches: Vec<RouteStretch>,
    forks: Vec<RouteFork>,
    lights: Vec<u32>,
    lanes: Vec<RouteLanes>,
}

fn sent_lane(lane: &LaneArrow) -> RouteLane {
    let way = |way| match way {
        map_route::Way::SharpLeft => LaneWay::SharpLeft,
        map_route::Way::Left => LaneWay::Left,
        map_route::Way::SlightLeft => LaneWay::SlightLeft,
        map_route::Way::Through => LaneWay::Through,
        map_route::Way::SlightRight => LaneWay::SlightRight,
        map_route::Way::Right => LaneWay::Right,
        map_route::Way::SharpRight => LaneWay::SharpRight,
        map_route::Way::UTurn => LaneWay::UTurn,
    };
    RouteLane {
        ways: map_route::Way::all_in(lane.ways).map(way).collect(),
        used: lane.used,
    }
}

/// The line to send: the route's points thinned to within
/// [`LINE_TOLERANCE_M`] (further while it has more than `max_points`), with the ends
/// of every junction, roundabout, line and turn round kept and every split,
/// traffic light and junction whose lanes are named, and those by the indices
/// of their points in the thinned line.
fn sent_line(route: &Route, max_points: usize) -> Sent {
    // Meters along the route at each point; a stretch end is the point nearest to it.
    let mut along = Vec::with_capacity(route.points.len());
    let mut at = 0.0_f32;
    for (i, p) in route.points.iter().enumerate() {
        if i > 0 {
            let q = route.points[i - 1];
            at += (p[0] - q[0]).hypot(p[1] - q[1]);
        }
        along.push(at);
    }
    let nearest = |m: f32| {
        let after = along
            .partition_point(|&a| a < m)
            .min(along.len().saturating_sub(1));
        match after.checked_sub(1) {
            Some(before) if (m - along[before]).abs() < (along[after] - m).abs() => before,
            _ => after,
        }
    };
    let keep: Vec<usize> = route
        .stretches
        .iter()
        .flat_map(|s| [nearest(s.from_m), nearest(s.to_m)])
        .chain(route.forks.iter().map(|f| nearest(f.at_m)))
        .chain(route.lights_m.iter().map(|&m| nearest(m)))
        .chain(route.lanes.iter().map(|hint| nearest(hint.at_m)))
        .collect();
    let mut tolerance = LINE_TOLERANCE_M;
    let (mut line, mut mapped) = simplify_keeping(&route.points, tolerance, &keep);
    while line.len() > max_points && tolerance < 500.0 {
        tolerance *= 2.0;
        (line, mapped) = simplify_keeping(&route.points, tolerance, &keep);
    }
    let stretches = route
        .stretches
        .iter()
        .enumerate()
        .filter_map(|(k, s)| {
            let kind = match s.kind {
                EdgeKind::Road => return None,
                EdgeKind::Junction => StretchKind::Junction,
                EdgeKind::Roundabout | EdgeKind::Ring => StretchKind::Roundabout,
                EdgeKind::Line => StretchKind::Line,
                EdgeKind::UTurn => StretchKind::UTurn,
            };
            Some(RouteStretch {
                kind,
                first_point: mapped[2 * k] as u32,
                last_point: mapped[2 * k + 1] as u32,
                exit: s.exit,
                bend_rad: s.bend_deg.map(f32::to_radians),
                train: s.line.map(|line| line == LineKind::Train),
            })
        })
        .collect();
    let forks = route
        .forks
        .iter()
        .zip(&mapped[2 * route.stretches.len()..])
        .map(|(fork, &point)| RouteFork {
            point: point as u32,
            side: match fork.side {
                Side::Left => ForkSide::Left,
                Side::Right => ForkSide::Right,
                Side::Straight => ForkSide::Straight,
            },
            exit: fork.exit,
        })
        .collect();
    let before = 2 * route.stretches.len() + route.forks.len();
    let (lights, lanes) = mapped[before..].split_at(route.lights_m.len());
    Sent {
        lights: lights.iter().map(|&p| p as u32).collect(),
        lanes: (route.lanes.iter().zip(lanes))
            .map(|(hint, &point)| RouteLanes {
                point: point as u32,
                lanes: hint.lanes.iter().map(sent_lane).collect(),
            })
            .collect(),
        line,
        stretches,
        forks,
    }
}
