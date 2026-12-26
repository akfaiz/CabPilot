//! Following a route: how much of it is left, and whether the truck has left it.

use std::time::{Duration, Instant};

use cabpilot_protocol::messages::RouteProgress;
use map_route::{Fix, Guide, Route, Router};

use super::SEARCH_EVERY;
use super::truck::{Truck, start_for};

/// How far from the route line the truck may be before the route is called lost.
const OFF_ROUTE_M: f32 = 45.0;
/// How long it must stay lost before a new route is looked for.
const LOST_FOR: Duration = Duration::from_secs(2);
/// The forward speed (m/s) from which driving against the route counts; slower
/// is manoeuvring, and reversing never counts.
const WRONG_WAY_MPS: f32 = 3.0;
/// How long it must drive against the route before a new one is looked for.
const WRONG_WAY_FOR: Duration = Duration::from_secs(3);
/// While the truck has yet to reach its route, a road this much nearer (meters) than
/// the route is the one it should begin on.
const NEARER_START_M: f32 = 10.0;

/// The route being driven.
pub(super) struct Active {
    /// Along the leg being driven: to the first stop, or to the destination.
    pub(super) guide: Guide,
    /// The legs after it. They are not followed yet: a leg may come back along
    /// the road of the last one, and the truck would seem to be on it already.
    pub(super) later: Vec<Route>,
    pub(super) revision: u64,
    lost_since: Option<Instant>,
    wrong_way_since: Option<Instant>,
    /// How far off the line the truck may be. More than [`OFF_ROUTE_M`] while
    /// it has yet to reach a route that begins away from it.
    allowed_off_m: f32,
    /// When the road it begins on was last compared with where the truck is now.
    start_checked_at: Option<Instant>,
}

impl Active {
    /// The route of `legs`, told to the devices as `revision`, for a truck at `here`. `None` without a leg.
    pub(super) fn new(mut legs: Vec<Route>, revision: u64, here: [f32; 2]) -> Option<Self> {
        if legs.is_empty() {
            return None;
        }
        let first = legs.remove(0);
        let gap_m = first
            .points
            .first()
            .map_or(0.0, |p| (p[0] - here[0]).hypot(p[1] - here[1]));
        Some(Self {
            guide: Guide::new(&first),
            later: legs,
            revision,
            lost_since: None,
            wrong_way_since: None,
            allowed_off_m: if gap_m > OFF_ROUTE_M {
                gap_m + OFF_ROUTE_M
            } else {
                OFF_ROUTE_M
            },
            start_checked_at: None,
        })
    }

    /// Whether a new route is needed for a truck that is at `fix` on this one. `driving` is
    /// false while the game is paused, and `target` is where the leg being driven leads.
    pub(super) fn is_lost(
        &mut self,
        fix: &Fix,
        router: &Router,
        truck: Truck,
        target: [f32; 2],
        driving: bool,
        now: Instant,
    ) -> bool {
        let mut lost = false;
        if fix.off_route_m <= OFF_ROUTE_M {
            self.allowed_off_m = OFF_ROUTE_M;
        }
        if fix.off_route_m > self.allowed_off_m {
            let since = *self.lost_since.get_or_insert(now);
            lost = now.duration_since(since) >= LOST_FOR;
        } else {
            self.lost_since = None;
        }
        // On the line but heading the other way: the route is as good as
        // lost. The new one starts in the truck's direction.
        let wrong_way = driving
            && truck.speed_mps >= WRONG_WAY_MPS
            && self.allowed_off_m <= OFF_ROUTE_M
            && (truck.course).is_some_and(|course| self.guide.against(truck.here, course.ahead));
        if !wrong_way {
            self.wrong_way_since = None;
        } else {
            let since = *self.wrong_way_since.get_or_insert(now);
            lost |= now.duration_since(since) >= WRONG_WAY_FOR;
        }
        // Not on it yet, and by now nearer another road to begin on.
        if self.allowed_off_m > OFF_ROUTE_M {
            let checked = *self.start_checked_at.get_or_insert(now);
            if now.duration_since(checked) >= SEARCH_EVERY {
                self.start_checked_at = Some(now);
                let start = start_for(router, truck, target);
                lost |= start.is_some_and(|s| s.distance_m + NEARER_START_M < fix.off_route_m);
            }
        }
        lost
    }

    /// What is left of the route from `fix`.
    pub(super) fn progress(&self, fix: &Fix) -> RouteProgress {
        let later = || self.later.iter();
        let last = self.later.is_empty();
        let train_m = fix
            .train_m
            .and_then(|first| later().try_fold(first, |sum, leg| Some(sum + leg.train_m()?)));
        let crossing = fix.crossing.and_then(|first| {
            later().try_fold(first, |sum, leg| leg.crossing().map(|c| sum.and(c)))
        });
        RouteProgress {
            revision: self.revision,
            remaining_distance_m: fix.remaining_m + later().map(|leg| leg.length_m).sum::<f32>(),
            ferry_distance_m: fix.ferry_m + later().map(Route::ferry_m).sum::<f32>(),
            train_distance_m: train_m,
            remaining_time_s: fix.remaining_s + later().map(|leg| leg.time_s).sum::<f32>(),
            off_route_m: fix.off_route_m,
            crossing_distance_m: crossing.map(|c| c.distance_m),
            crossing_time_s: crossing.map(|c| c.time_s),
            via_distance_m: (!last).then_some(fix.remaining_m),
            via_ferry_distance_m: (!last).then_some(fix.ferry_m),
            via_train_distance_m: fix.train_m.filter(|_| !last),
            via_time_s: (!last).then_some(fix.remaining_s),
            arrived: fix.arrived && last,
        }
    }
}
