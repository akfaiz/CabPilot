//! What stands between the truck and the destination of its job: the time to deliver, the time to
//! the sleep or the fuel does not last to it.
//!
//! Judged by the game's own figures to the destination, and silent about whatever the game does not
//! say. A ferry or train counts for the deadline only: it takes no fuel, and the driver rests aboard.

use cabpilot_protocol::messages::{
    DestinationSource, RouteProgress, RouteStatus, RouteUpdate, StopKind, StretchKind,
    TelemetrySnapshot, TripWarning,
};

/// Farther than this from its line the truck has left the route.
const OFF_ROUTE_M: f32 = 40.0;
/// The route leads to the gate of a company's yard, which can be a yard's length from where the load
/// is left: this near to it the truck is there.
const JOB_ARRIVED_M: f32 = 60.0;

/// A length and the time it takes, as the game counts them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Figures {
    distance_m: f32,
    time_s: f32,
}

/// What to warn of on `route`, the one the devices have; `snapshot` has its progress along it already.
pub(super) fn trip_warnings(snapshot: &TelemetrySnapshot, route: &RouteUpdate) -> Vec<TripWarning> {
    // The game leads to the job's destination, not to a chosen point.
    let to_job = (route.destination.as_ref()).is_some_and(|to| to.source == DestinationSource::Job);
    if route.status != RouteStatus::Ready || !to_job {
        return Vec::new();
    }
    let progress = (snapshot.route.as_ref()).filter(|p| p.revision == route.revision);
    if progress.is_some_and(|p| route.vias.is_empty() && is_there(p)) {
        return Vec::new();
    }
    let (Some(distance_m), Some(time_s)) = (
        snapshot.navigation.remaining_distance_m,
        snapshot.navigation.remaining_time_s,
    ) else {
        return Vec::new();
    };
    if !(distance_m > 0.0 && time_s > 0.0) {
        return Vec::new();
    }
    let all = Figures { distance_m, time_s };
    let road = by_road(all, route, progress);
    let stops_for = |kind| route.vias.iter().any(|via| via.kind == Some(kind));

    let due = (snapshot.job.as_ref()).and_then(|job| job.delivery_time_minutes);
    let late = (snapshot.game_time_minutes.zip(due))
        .is_some_and(|(now, due)| f64::from(now) + minutes(all) > f64::from(due));
    let tired = (road.zip(snapshot.vehicle.rest_stop_minutes))
        .is_some_and(|(road, left)| minutes(road) > f64::from(left));
    let dry = (road.zip(snapshot.vehicle.fuel_range_km))
        .is_some_and(|(road, range)| range > 0.0 && road.distance_m / 1000.0 > range);
    [
        (TripWarning::Deadline, late),
        // A stop on the way sees to it.
        (TripWarning::Sleep, tired && !stops_for(StopKind::Rest)),
        (TripWarning::Fuel, dry && !stops_for(StopKind::Fuel)),
    ]
    .into_iter()
    .filter_map(|(warning, holds)| holds.then_some(warning))
    .collect()
}

fn minutes(figures: Figures) -> f64 {
    f64::from(figures.time_s) / 60.0
}

fn is_there(progress: &RouteProgress) -> bool {
    progress.arrived
        || (progress.off_route_m <= OFF_ROUTE_M && progress.remaining_distance_m <= JOB_ARRIVED_M)
}

/// `all` less the ferries and trains ahead. Not known when the route has one and the route data does
/// not say what it takes, or when they are more than all that is left: the game then goes another way.
fn by_road(all: Figures, route: &RouteUpdate, progress: Option<&RouteProgress>) -> Option<Figures> {
    let crossing = progress.and_then(|p| p.crossing_distance_m.zip(p.crossing_time_s));
    let Some((distance_m, time_s)) = crossing else {
        let crosses = (route.stretches.iter()).any(|s| s.kind == StretchKind::Line);
        return (!crosses).then_some(all);
    };
    let road = Figures {
        distance_m: all.distance_m - distance_m,
        time_s: all.time_s - time_s,
    };
    (road.distance_m >= 0.0 && road.time_s >= 0.0).then_some(road)
}

#[cfg(test)]
mod tests {
    use cabpilot_protocol::messages::{Destination, JobPlaces, RouteStretch, RouteVia};

    use super::*;
    use crate::telemetry::disconnected_snapshot;

    use TripWarning::{Deadline, Fuel, Sleep};

    const ALL: [TripWarning; 3] = [Deadline, Sleep, Fuel];

    fn to_job() -> RouteUpdate {
        RouteUpdate {
            revision: 7,
            status: RouteStatus::Ready,
            destination: Some(Destination {
                x: 0.0,
                z: 0.0,
                source: DestinationSource::Job,
                label: None,
            }),
            ..RouteUpdate::idle(7)
        }
    }

    /// The game's figures to the destination, and what there is until each of the three is up.
    fn told(
        (distance_m, time_s): (f32, f32),
        clock: Option<u32>,
        due: Option<u32>,
        sleep: Option<i32>,
        range_km: Option<f32>,
    ) -> TelemetrySnapshot {
        let mut s = disconnected_snapshot(1);
        s.navigation.remaining_distance_m = Some(distance_m);
        s.navigation.remaining_time_s = Some(time_s);
        s.game_time_minutes = clock;
        s.job = Some(JobPlaces {
            delivery_time_minutes: due,
            ..JobPlaces::default()
        });
        s.vehicle.rest_stop_minutes = sleep;
        s.vehicle.fuel_range_km = range_km;
        s
    }

    /// 100 km and 2 h of game time to go, and not enough of anything.
    fn short() -> TelemetrySnapshot {
        told(
            (100_000.0, 7_200.0),
            Some(1_000),
            Some(1_119),
            Some(119),
            Some(99.0),
        )
    }

    fn progress(remaining_m: f32) -> RouteProgress {
        RouteProgress {
            revision: 7,
            remaining_distance_m: remaining_m,
            ferry_distance_m: 0.0,
            train_distance_m: None,
            remaining_time_s: 10.0,
            off_route_m: 2.0,
            crossing_distance_m: Some(0.0),
            crossing_time_s: Some(0.0),
            via_distance_m: None,
            via_ferry_distance_m: None,
            via_train_distance_m: None,
            via_time_s: None,
            arrived: false,
        }
    }

    fn via(kind: StopKind) -> RouteVia {
        RouteVia {
            id: 4,
            x: 100.0,
            z: 5.0,
            label: None,
            kind: Some(kind),
            point: Some(1),
        }
    }

    #[test]
    fn a_trip_is_warned_about_only_when_the_game_figures_show_it() {
        let way = (100_000.0, 7_200.0);
        let warned = |clock, due, sleep, range| {
            trip_warnings(&told(way, clock, due, sleep, range), &to_job())
        };
        let enough = warned(Some(1_000), Some(1_120), Some(120), Some(100.0));
        assert_eq!(enough, [], "just enough of each");
        assert_eq!(trip_warnings(&short(), &to_job()), ALL);
        assert_eq!(warned(None, Some(1), None, None), [], "not guessed");
        assert_eq!(warned(Some(1_000), None, None, Some(0.0)), []);
        let mut silent = short();
        silent.navigation.remaining_time_s = None;
        assert_eq!(trip_warnings(&silent, &to_job()), [], "no figures");
        silent.navigation.remaining_time_s = Some(0.0);
        assert_eq!(trip_warnings(&silent, &to_job()), []);
    }

    #[test]
    fn a_ferry_counts_for_the_deadline_but_not_for_sleep_or_fuel() {
        // 1,050 km and 58 h aboard, 4 km and 11 minutes on the road.
        let warned = |crossing: Option<(f32, f32)>, clock, due, sleep, range| {
            let mut s = told((1_054_419.0, 209_486.0), clock, due, sleep, range);
            s.route = Some(RouteProgress {
                crossing_distance_m: crossing.map(|c| c.0),
                crossing_time_s: crossing.map(|c| c.1),
                ..progress(9_000.0)
            });
            let mut route = to_job();
            route.stretches.push(RouteStretch {
                kind: StretchKind::Line,
                first_point: 1,
                last_point: 2,
                exit: 0,
                off_point: None,
                bend_rad: None,
                train: None,
            });
            trip_warnings(&s, &route)
        };
        let aboard = Some((1_050_000.0, 208_800.0));
        let clock = Some(325_530);
        let (sleep, range) = (Some(655), Some(448.0));
        assert_eq!(warned(aboard, clock, Some(332_009), sleep, range), []);
        let late = Some(329_000);
        assert_eq!(warned(aboard, clock, late, sleep, range), [Deadline]);
        let little = warned(aboard, None, None, Some(11), Some(4.0));
        assert_eq!(little, [Sleep, Fuel]);
        let unknown = warned(None, clock, late, Some(1), Some(1.0));
        assert_eq!(unknown, [Deadline], "a line of unknown length");
        let more = Some((1_060_000.0, 208_800.0));
        let elsewhere = warned(more, clock, late, Some(1), Some(1.0));
        assert_eq!(elsewhere, [Deadline], "the game goes another way");
    }

    #[test]
    fn a_stop_on_the_way_sees_to_what_it_is_for() {
        let with = |kind| {
            let mut route = to_job();
            route.vias.push(via(kind));
            trip_warnings(&short(), &route)
        };
        assert_eq!(with(StopKind::Fuel), [Deadline, Sleep]);
        assert_eq!(with(StopKind::Rest), [Deadline, Fuel]);
        assert_eq!(with(StopKind::Repair), ALL);
    }

    #[test]
    fn only_the_way_to_the_job_is_judged_and_not_once_there() {
        let mut chosen = to_job();
        chosen.destination.as_mut().unwrap().source = DestinationSource::User;
        assert_eq!(trip_warnings(&short(), &chosen), []);
        assert_eq!(trip_warnings(&short(), &RouteUpdate::idle(7)), []);

        let at = |progress: RouteProgress, route: &RouteUpdate| {
            let mut s = short();
            s.route = Some(progress);
            trip_warnings(&s, route)
        };
        let near = progress(60.0);
        assert_eq!(at(near, &to_job()), []);
        assert_eq!(at(progress(61.0), &to_job()), ALL);
        let beside = RouteProgress {
            off_route_m: 41.0,
            ..near
        };
        assert_eq!(at(beside, &to_job()), ALL, "beside the route, not on it");
        let arrived = RouteProgress {
            arrived: true,
            ..beside
        };
        assert_eq!(at(arrived, &to_job()), []);
        let of_another = RouteProgress {
            revision: 6,
            ..near
        };
        assert_eq!(at(of_another, &to_job()), ALL, "progress of another route");
        let mut by_way_of = to_job();
        by_way_of.vias.push(via(StopKind::Repair));
        assert_eq!(at(near, &by_way_of), ALL, "a stop is still ahead");
    }
}
