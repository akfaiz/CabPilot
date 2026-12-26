//! The trip a route is a part of: how much of it has been driven. It outlasts the routes to its
//! destination, so that a new route does not begin it anew.

use cabpilot_protocol::messages::{
    DestinationSource, JobPlaces, RouteProgress, TelemetrySnapshot, Trip,
};

use super::want::Want;

/// A job of which the game says that this much is behind was under way when it was first seen. Less
/// can be the game's plan and its GPS going different ways.
const UNDER_WAY: f32 = 0.1;

/// A trip on its way.
#[derive(Clone, Debug, PartialEq)]
struct Begun {
    /// What it is for; another one is another trip.
    purpose: String,
    /// Meters on the map driven until now.
    done_m: f32,
    /// Its start has been compared with what the game says is behind.
    compared: bool,
}

/// What the game says of the way of a job, in its own meters.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Figures {
    /// All of the way, without ferries and trains.
    planned_m: f32,
    /// What is left, with them.
    left_m: f32,
}

/// The trips under way.
#[derive(Debug, Default)]
pub(super) struct Trips {
    /// That of the job waits here while a chosen point is led to.
    job: Option<Begun>,
    user: Option<Begun>,
    /// What had been driven when the route in use began, and how long that is.
    route: Option<(f32, f32)>,
    figures: Option<Figures>,
    /// The game's clock when it was last seen.
    clock: Option<u32>,
}

impl Trips {
    /// Takes what the game says now. True when its clock went back: another saved game was loaded, and
    /// what was driven since is not.
    pub(super) fn see(&mut self, snapshot: &TelemetrySnapshot) -> bool {
        self.figures = figures(snapshot);
        let Some(now) = snapshot.game_time_minutes else {
            return false;
        };
        let back = self.clock.replace(now).is_some_and(|before| now < before);
        if back {
            self.job = None;
            self.user = None;
        }
        back
    }

    /// The truck is on its way to `want`: goes on with the trip there, or begins one and says so.
    pub(super) fn set_out(&mut self, want: &Want, job: Option<&JobPlaces>) -> bool {
        let purpose = match want.source {
            DestinationSource::Job => job.map(purpose_of).unwrap_or_default(),
            DestinationSource::User => format!("{},{}", want.point[0], want.point[1]),
        };
        if want.source == DestinationSource::Job {
            self.user = None;
        }
        let trip = self.slot(want.source);
        let goes_on = trip.as_ref().is_some_and(|t| t.purpose == purpose);
        if !goes_on {
            *trip = Some(Begun {
                purpose,
                done_m: 0.0,
                compared: false,
            });
        }
        !goes_on
    }

    /// No destination, so a chosen point is done with.
    pub(super) fn stand_still(&mut self) {
        self.user = None;
    }

    /// The trip to tell of with a new route of `length_m`.
    pub(super) fn on_route(&mut self, source: DestinationSource, length_m: f32) -> Option<Trip> {
        let done_m = self.slot(source).as_ref()?.done_m;
        self.route = Some((done_m, length_m));
        Some(Trip { done_m })
    }

    /// The truck is at `progress` on the route in use. Gives the trip to tell of instead of the one
    /// told with that route, once, when the job turns out to have been under way before it was seen.
    pub(super) fn drive(
        &mut self,
        source: DestinationSource,
        progress: &RouteProgress,
    ) -> Option<Trip> {
        let (before_m, length_m) = self.route?;
        let figures = self.figures.filter(|_| source == DestinationSource::Job);
        let trip = self.slot(source).as_mut()?;
        let on_route_m = (length_m - progress.remaining_distance_m).max(0.0);
        trip.done_m = before_m + on_route_m;
        if trip.compared {
            return None;
        }
        let behind_m = behind(figures?, progress)?;
        trip.compared = true;
        if behind_m <= trip.done_m {
            return None;
        }
        trip.done_m = behind_m;
        let before_m = behind_m - on_route_m;
        self.route = Some((before_m, length_m));
        Some(Trip { done_m: before_m })
    }

    fn slot(&mut self, source: DestinationSource) -> &mut Option<Begun> {
        match source {
            DestinationSource::Job => &mut self.job,
            DestinationSource::User => &mut self.user,
        }
    }
}

/// How far the job had been driven, in meters on the map: the game's own count, by the scale of the
/// road that is left. 0 when it has only begun; `None` when that cannot be told.
fn behind(figures: Figures, progress: &RouteProgress) -> Option<f32> {
    let road_left_m = figures.left_m - progress.crossing_distance_m?;
    let drawn_m = progress.remaining_distance_m - progress.ferry_distance_m;
    if road_left_m <= 0.0 || drawn_m <= 0.0 {
        return None;
    }
    let driven_m = figures.planned_m - road_left_m;
    if driven_m <= figures.planned_m * UNDER_WAY {
        return Some(0.0);
    }
    Some(driven_m / road_left_m * drawn_m).filter(|m| m.is_finite())
}

/// `None` where the game's figures are not of the way with the load.
fn figures(snapshot: &TelemetrySnapshot) -> Option<Figures> {
    let job = (snapshot.job.as_ref())
        .filter(|job| job.coach.is_none() && job.cargo_loaded != Some(false))?;
    let planned_km = job.planned_distance_km.filter(|km| *km > 0)?;
    let left_m =
        (snapshot.navigation.remaining_distance_m).filter(|m| m.is_finite() && *m > 0.0)?;
    Some(Figures {
        planned_m: planned_km as f32 * 1000.0,
        left_m,
    })
}

/// What tells one job from the next, and the way to a load from the way with it.
fn purpose_of(job: &JobPlaces) -> String {
    let mut parts = Vec::new();
    if let Some(coach) = &job.coach {
        parts.push(format!("coach {}", coach.next));
        parts.extend(coach.stops.iter().map(|s| s.id.clone().unwrap_or_default()));
    } else {
        let to_pick_up = job.cargo_loaded == Some(false);
        parts.push(if to_pick_up { "pick up" } else { "deliver" }.to_owned());
        let places = [
            &job.source_city,
            &job.source_company,
            &job.destination_city,
            &job.destination_company,
        ];
        parts.extend(places.map(|place| place.clone().unwrap_or_default()));
        parts.extend(job.delivery_time_minutes.map(|due| due.to_string()));
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    use DestinationSource::{Job, User};
    use cabpilot_protocol::messages::NavigationMode;

    use super::*;
    use crate::telemetry::disconnected_snapshot;

    fn to(source: DestinationSource, x: f32) -> Want {
        Want {
            mode: NavigationMode::Best,
            vias: Vec::new(),
            source,
            point: [x, 0.0],
            label: None,
        }
    }

    fn job(due: u32, loaded: bool) -> JobPlaces {
        JobPlaces {
            destination_city: Some("lyon".into()),
            delivery_time_minutes: Some(due),
            planned_distance_km: Some(100),
            cargo_loaded: Some(loaded),
            ..JobPlaces::default()
        }
    }

    /// `left_m` of the route is left, `ferry_m` of it on a ferry that is 40 km by the game's count.
    fn at(left_m: f32, ferry_m: f32) -> RouteProgress {
        RouteProgress {
            remaining_distance_m: left_m,
            ferry_distance_m: ferry_m,
            crossing_distance_m: Some(if ferry_m > 0.0 { 40_000.0 } else { 0.0 }),
            revision: 1,
            train_distance_m: None,
            remaining_time_s: 0.0,
            off_route_m: 0.0,
            crossing_time_s: None,
            via_distance_m: None,
            via_ferry_distance_m: None,
            via_train_distance_m: None,
            via_time_s: None,
            arrived: false,
        }
    }

    /// The game says `left_m` of the way of `job` is left, at `clock`.
    fn seen(job: JobPlaces, left_m: Option<f32>, clock: u32) -> TelemetrySnapshot {
        let mut s = disconnected_snapshot(1);
        s.job = Some(job);
        s.navigation.remaining_distance_m = left_m;
        s.game_time_minutes = Some(clock);
        s
    }

    #[test]
    fn a_trip_goes_on_over_new_routes_and_past_a_chosen_point() {
        let mut trips = Trips::default();
        let load = job(900, true);
        assert!(trips.set_out(&to(Job, 1.0), Some(&load)));
        assert_eq!(trips.on_route(Job, 1000.0).unwrap().done_m, 0.0);
        trips.drive(Job, &at(600.0, 0.0));

        // Off the route: another one, longer than what was left.
        assert_eq!(trips.on_route(Job, 800.0).unwrap().done_m, 400.0);
        trips.drive(Job, &at(700.0, 0.0));

        // Fuel first, and then on with the job.
        assert!(trips.set_out(&to(User, 5.0), Some(&load)));
        assert_eq!(trips.on_route(User, 50.0).unwrap().done_m, 0.0);
        trips.drive(User, &at(0.0, 0.0));
        assert!(!trips.set_out(&to(Job, 1.0), Some(&load)));
        assert_eq!(trips.on_route(Job, 700.0).unwrap().done_m, 500.0);
    }

    #[test]
    fn another_job_and_the_load_picked_up_begin_a_trip() {
        let mut trips = Trips::default();
        let mut done = |job: JobPlaces| {
            trips.set_out(&to(Job, 1.0), Some(&job));
            let told = trips.on_route(Job, 1000.0).unwrap();
            trips.drive(Job, &at(900.0, 0.0));
            told.done_m
        };
        assert_eq!(done(job(900, false)), 0.0);
        assert_eq!(done(job(900, false)), 100.0);
        assert_eq!(done(job(900, true)), 0.0);
        assert_eq!(done(job(950, true)), 0.0);
    }

    /// The first trip told of when the game says that `left_m` of 100 km is left, on a route of 1,000 m that begins now.
    fn first_seen(job: JobPlaces, left_m: Option<f32>, ferry_m: f32) -> Option<f32> {
        let mut trips = Trips::default();
        trips.see(&seen(job.clone(), left_m, 1));
        trips.set_out(&to(Job, 1.0), Some(&job));
        trips.on_route(Job, 1000.0);
        trips.drive(Job, &at(1000.0, ferry_m)).map(|t| t.done_m)
    }

    #[test]
    fn a_job_first_seen_under_way_has_what_the_game_says_behind_it() {
        // 75 of 100 km are driven, and the 25 left are 1,000 m of the map.
        assert_eq!(
            first_seen(job(900, true), Some(25_000.0), 0.0),
            Some(3000.0)
        );
        // 20 km of road and 40 of ferry are left; the plan is of the road alone.
        assert_eq!(
            first_seen(job(900, true), Some(60_000.0), 500.0),
            Some(2000.0)
        );
        // Hardly begun, a detour, nothing said, and the way to the load.
        assert_eq!(first_seen(job(900, true), Some(95_000.0), 0.0), None);
        assert_eq!(first_seen(job(900, true), Some(130_000.0), 0.0), None);
        assert_eq!(first_seen(job(900, true), None, 0.0), None);
        assert_eq!(first_seen(job(900, false), Some(25_000.0), 0.0), None);
    }

    #[test]
    fn the_game_is_asked_once_and_as_soon_as_it_says_so() {
        let (mut trips, load) = (Trips::default(), job(900, true));
        trips.set_out(&to(Job, 1.0), Some(&load));
        trips.on_route(Job, 1200.0);
        assert_eq!(trips.drive(Job, &at(1100.0, 0.0)), None);
        // The game's GPS knows its way only now.
        trips.see(&seen(load.clone(), Some(25_000.0), 1));
        let told = trips.drive(Job, &at(1000.0, 0.0)).unwrap();
        assert_eq!(
            told.done_m, 2800.0,
            "with the 200 m of this route it is 3,000"
        );
        trips.see(&seen(load, Some(10_000.0), 2));
        assert_eq!(trips.drive(Job, &at(900.0, 0.0)), None);
        assert_eq!(trips.on_route(Job, 900.0).unwrap().done_m, 3100.0);
    }

    #[test]
    fn an_older_save_begins_a_trip() {
        let (mut trips, load) = (Trips::default(), job(900, true));
        assert!(!trips.see(&seen(load.clone(), None, 500)));
        trips.set_out(&to(Job, 1.0), Some(&load));
        // The clock stands still in the menu, and says nothing while the game is away.
        assert!(!trips.see(&seen(load.clone(), None, 500)));
        assert!(!trips.see(&disconnected_snapshot(1)));
        assert!(!trips.set_out(&to(Job, 1.0), Some(&load)));
        assert!(trips.see(&seen(load.clone(), None, 499)));
        assert!(trips.set_out(&to(Job, 1.0), Some(&load)));
    }
}
