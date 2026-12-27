//! Turn by turn: follows the truck along the route as it was sent to the devices, and works out which maneuver is
//! next, what to show of it and what to say, and when. The words, the units and the voice are the devices'.
//!
//! The Android app still does the same by itself (`core/domain/guidance`), by the same rules and numbers. Until it
//! reads what is worked out here, a change to one is a change to both.

mod lanes;
mod route;
#[cfg(test)]
mod tests;

use cabpilot_protocol::messages::{Cue, Guidance, NextTurn, RouteUpdate, TurnKind};

use lanes::choice;
use route::{Ends, FollowedRoute, Maneuver, boards, to_first_via};

/// Where the spoken cues come before a maneuver; the last at [`NEAR_S`] by the speed of the truck, within these limits.
const EARLY_M: f64 = 300.0;
const NEAR_S: f64 = 6.0;
const NEAR_M: f64 = 80.0;
const NEAR_MOST_M: f64 = 160.0;

/// The word to leave a roundabout comes [`LEAVE_S`] before the place, within these limits: time to hear it and signal,
/// and so near that the exit before is passed.
const LEAVE_S: f64 = 2.0;
const LEAVE_M: f64 = 12.0;
const LEAVE_MOST_M: f64 = 25.0;

/// A roundabout left sooner than this after it is entered has no such word.
const LEAVE_AFTER_M: f64 = 30.0;

/// A cue this much of its distance before a maneuver, or more, is on time.
const ON_TIME: f64 = 0.9;

/// A late cue is left out this close to the next one.
const NEXT_CUE_M: f64 = 100.0;

/// The distance of a late cue is told to the nearest of these.
const ROUND_M: f64 = 50.0;

/// A maneuver this close behind another is told with it.
const THEN_M: f64 = 100.0;

/// From this far before a crossing to go straight over it stands in for the turn after it.
const STRAIGHT_AHEAD_M: f64 = 300.0;

/// A crossing this close after the last one is the same way on, and is shown but not said.
const SAME_WAY_ON_M: f64 = 200.0;

/// A truck this near the line has got to the route. The road beyond the fence of a yard is farther.
const REACHED_M: f64 = 10.0;

/// A route begins no farther from the truck than this: from more, the truck is somewhere along it.
const START_REACH_M: f64 = 500.0;

/// A truck this much farther from where the route begins than it was goes elsewhere. The search for a new route judges
/// the same.
const ASTRAY_M: f64 = 45.0;

/// A maneuver is behind the truck once it is this far past it.
const PASSED_M: f64 = 5.0;

/// A traffic light is told of from this far before it.
const LIGHT_AHEAD_M: f64 = 500.0;

/// The lanes of a maneuver, and what comes right after it, are shown from this far before it.
const LANES_AHEAD_M: f64 = 500.0;

/// Guides along the route the devices were sent: it says nothing while the truck is off it. A truck that has yet to get
/// to where the route begins, as in a yard, is not off it: it is guided there. Of a route with stops on the way it
/// guides to the first; once there, the rest is a route of its own.
#[derive(Default)]
pub(super) struct GuidanceSession {
    /// The revision of the last route, also of one that cannot be followed.
    revision: Option<u64>,
    route: Option<FollowedRoute>,
    along: Option<f64>,
    told: Told,
    told_straight: Told,
    /// The last roundabout the driver was told to leave.
    told_to_leave: Option<Subject>,
    /// What the announcements are told apart by: the revision the route first came as.
    name: u64,
    /// The route while the truck has yet to get to it.
    awaited: Option<Ends>,
    /// How far the truck was from where the route begins when it came, if it was not on it.
    start_gap_m: Option<f64>,
    /// The announcements that still hold, oldest first: the last of each subject.
    held: Vec<Held>,
    /// The number of the last announcement.
    sequence: u64,
}

/// What an announcement is about, by its route and its place among the maneuvers or the crossings of that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Subject {
    Maneuver(u64, usize),
    Straight(u64, usize),
}

/// An announcement, until the truck is `until_m` meters along the route.
struct Held {
    subject: Subject,
    until_m: f64,
    cue: Cue,
}

impl GuidanceSession {
    /// The route the devices were sent. One already followed (same revision) is left alone.
    pub(super) fn set_route(&mut self, update: &RouteUpdate) {
        if self.revision == Some(update.revision) {
            return;
        }
        self.revision = Some(update.revision);
        self.along = None;
        self.start_gap_m = None;
        self.route = FollowedRoute::build(&to_first_via(update));
        let Some(route) = &self.route else {
            self.held.clear();
            return;
        };
        // The same route can be worked out again before the truck is on it: what was said of it is not said twice.
        let ends = route.ends();
        if !(self.awaited.as_ref()).is_some_and(|awaited| awaited.are_as(&ends)) {
            self.name = update.revision;
            self.told = Told::default();
            self.told_straight = Told::default();
            self.held.clear();
        }
        self.awaited = Some(ends);
    }

    /// What to show and say to a truck at `here`; `None` while there is nothing to guide along.
    pub(super) fn observe(&mut self, here: [f64; 2], speed_mps: Option<f32>) -> Option<Guidance> {
        let guidance = self.route.take().and_then(|route| {
            let at = self.place(&route, here);
            let guidance = at.map(|at| self.guidance_of(&route, at, speed_mps));
            self.route = Some(route);
            guidance
        });
        if guidance.is_none() {
            self.be_quiet();
        }
        guidance
    }

    /// Nothing is shown now, so nothing that was said holds any more: a device that comes later is not told it.
    pub(super) fn be_quiet(&mut self) {
        self.held.clear();
    }

    /// How far along `route` the truck is; less than 0 for one that far from where it begins, `None` off the route.
    fn place(&mut self, route: &FollowedRoute, here: [f64; 2]) -> Option<f64> {
        if !here[0].is_finite() || !here[1].is_finite() {
            return None;
        }
        if self.awaited.is_some()
            && let Some(to_start) = self.way_to_start_m(route, here)
        {
            return Some(-to_start);
        }
        let at = route.locate(here, self.along)?;
        self.along = Some(at);
        Some(at)
    }

    /// How far a truck still on its way to the route has to where it begins; `None` once it is on it, and when it goes
    /// elsewhere. The nearest part of the route says nothing of that: from a yard it can be the road beyond the fence.
    fn way_to_start_m(&mut self, route: &FollowedRoute, here: [f64; 2]) -> Option<f64> {
        if route.off_m(here) <= REACHED_M {
            self.awaited = None;
            return None;
        }
        let start = route.start();
        let to_start = (here[0] - start[0]).hypot(here[1] - start[1]);
        if self.start_gap_m.is_none() && to_start <= START_REACH_M {
            self.start_gap_m = Some(to_start);
        }
        (to_start <= self.start_gap_m? + ASTRAY_M).then_some(to_start)
    }

    /// What to show and say `at` meters along `route`.
    fn guidance_of(&mut self, route: &FollowedRoute, at: f64, speed_mps: Option<f32>) -> Guidance {
        let list = &route.maneuvers;
        let index = list
            .iter()
            .position(|m| m.done_m >= at - PASSED_M)
            .unwrap_or(list.len() - 1);
        let next = &list[index];
        let to_go = (next.at_m - at).max(0.0);
        // Where the way to it began: the end of the maneuver before, or where the truck was when the route came.
        let from = match index.checked_sub(1) {
            Some(before) => list[before].end_m,
            None => -self.start_gap_m.unwrap_or(0.0),
        };
        let then = list
            .get(index + 1)
            .filter(|after| !boards(next.turn) && after.at_m - next.end_m <= THEN_M)
            .filter(|after| after.turn != TurnKind::Arrive)
            .map(|after| NextTurn {
                turn: after.turn,
                exit: after.exit,
            });

        self.held.retain(|held| at <= held.until_m);
        let near_m = ahead_m(speed_mps, NEAR_S, NEAR_M, NEAR_MOST_M);
        // The turns are announced as if there were no crossings on the way. Where both are due the crossing, which is
        // nearer, is said first and the turn with the next snapshot.
        if !self.say_straight(route, next, at, from, near_m) {
            self.say_maneuver(next, index, then, (at, to_go, from), near_m, speed_mps);
        }

        // Of the crossings said and the places where only the lane matters the nearest is shown.
        let shown = route
            .straights
            .iter()
            .find(|s| s.done_m >= at - PASSED_M)
            .filter(|s| s.at_m < next.at_m && s.at_m - at <= STRAIGHT_AHEAD_M);
        let light_m = (route.lights_m.iter().find(|light| **light >= at)).map(|light| light - at);
        let mut guidance = Guidance {
            revision: self.revision.unwrap_or_default(),
            turn: next.turn,
            exit: next.exit,
            distance_m: to_go as f32,
            light_distance_m: light_m.filter(|m| *m <= LIGHT_AHEAD_M).map(|m| m as f32),
            lanes: Vec::new(),
            arrow: next.arrow,
            then: None,
            cues: self.held.iter().map(|held| held.cue).collect(),
        };
        if let Some(shown) = shown {
            guidance.turn = shown.turn;
            guidance.exit = 0;
            guidance.distance_m = (shown.at_m - at).max(0.0) as f32;
            guidance.lanes.clone_from(&shown.lanes);
            guidance.arrow = None;
            return guidance;
        }
        if next.turn == TurnKind::Roundabout && at > next.at_m {
            guidance.distance_m = (next.done_m - at).max(0.0) as f32;
        }
        if to_go <= LANES_AHEAD_M {
            guidance.lanes.clone_from(&next.lanes);
            guidance.then = then;
        }
        guidance
    }

    /// Says what is due of the crossing ahead, if there is one before `next`, and whether anything was. `from` is where
    /// the road to it began: the end of the maneuver before. Of crossings one after another, as in the blocks of a
    /// city, only the first is said.
    fn say_straight(
        &mut self,
        route: &FollowedRoute,
        next: &Maneuver,
        at: f64,
        from: f64,
        near_m: f64,
    ) -> bool {
        let mut before = None;
        let mut crossings = route.said_straights().enumerate();
        let Some((i, crossing)) = crossings.find(|(_, crossing)| {
            let ahead = crossing.at_m >= at - PASSED_M;
            if !ahead {
                before = Some(crossing.at_m);
            }
            ahead
        }) else {
            return false;
        };
        let crossing_m = crossing.at_m;
        if crossing_m >= next.at_m || crossing_m - at > STRAIGHT_AHEAD_M {
            return false;
        }
        let before = before.filter(|before| *before > from);
        if before.is_some_and(|before| crossing_m - before <= SAME_WAY_ON_M) {
            return false;
        }
        let subject = Subject::Straight(self.name, i);
        let due = self.told_straight.due(
            subject,
            [STRAIGHT_AHEAD_M, near_m],
            (crossing_m - at).max(0.0),
            crossing_m - before.unwrap_or(from),
        );
        let Some(due) = due else {
            return false;
        };
        let cue = Cue {
            in_meters: due.in_meters,
            lanes: choice(&crossing.lanes).filter(|_| due.first),
            ..plain(TurnKind::Straight, 0)
        };
        self.say(subject, crossing_m + PASSED_M, cue);
        true
    }

    /// Says what is due of the maneuver `next`: the word to leave a roundabout, or a cue before it. The truck is `at`
    /// meters along the route, `to_go` before it, and the way to it began at `from`.
    fn say_maneuver(
        &mut self,
        next: &Maneuver,
        index: usize,
        then: Option<NextTurn>,
        (at, to_go, from): (f64, f64, f64),
        near_m: f64,
        speed_mps: Option<f32>,
    ) {
        let subject = Subject::Maneuver(self.name, index);
        let due = (self.told).due(subject, [EARLY_M, near_m], to_go, next.at_m - from);
        // Right before the place where the route turns off a roundabout. On one left as soon as it is entered the cue
        // before it is enough.
        let leave_m = ahead_m(speed_mps, LEAVE_S, LEAVE_M, LEAVE_MOST_M);
        let off_m = (next.off_m)
            .filter(|off| off - next.at_m >= LEAVE_AFTER_M)
            .filter(|off| at > next.at_m && at < *off && off - at <= leave_m);
        if let Some(off_m) = off_m
            && self.told_to_leave != Some(subject)
        {
            self.told_to_leave = Some(subject);
            let cue = Cue {
                leave_now: true,
                ..plain(next.turn, next.exit)
            };
            self.say(subject, off_m, cue);
        } else if let Some(due) = due {
            let cue = Cue {
                in_meters: due.in_meters,
                lanes: choice(&next.lanes).filter(|_| due.first),
                then,
                ..plain(next.turn, next.exit)
            };
            self.say(subject, next.done_m + PASSED_M, cue);
        }
    }

    /// Makes an announcement, in place of the last one about `subject`.
    fn say(&mut self, subject: Subject, until_m: f64, cue: Cue) {
        self.sequence += 1;
        self.held.retain(|held| held.subject != subject);
        self.held.push(Held {
            subject,
            until_m,
            cue: Cue {
                sequence: self.sequence,
                ..cue
            },
        });
    }
}

/// An announcement of `turn` alone, not numbered yet.
fn plain(turn: TurnKind, exit: u8) -> Cue {
    Cue {
        sequence: 0,
        turn,
        exit,
        in_meters: None,
        lanes: None,
        then: None,
        leave_now: false,
    }
}

/// How far the truck goes in `seconds`, but at `least` and at `most` so many meters.
fn ahead_m(speed_mps: Option<f32>, seconds: f64, least: f64, most: f64) -> f64 {
    let speed = speed_mps.filter(|speed| speed.is_finite()).unwrap_or(0.0);
    (f64::from(speed) * seconds).clamp(least, most)
}

/// One announcement that is due.
struct Due {
    /// `None` when it names no distance.
    in_meters: Option<u32>,
    /// The first of its subject, when the lanes are named.
    first: bool,
}

/// Which cues were said of the maneuver or crossing `of`.
#[derive(Default)]
struct Told {
    of: Option<Subject>,
    last: Option<usize>,
}

impl Told {
    /// The cue due `to_go` meters before `subject`, if it was not said yet. Of `cues`, the farthest first, there are
    /// those that fit in the `gap` before it; a short gap has only the last, due at once. The last names no distance.
    fn due(&mut self, subject: Subject, cues: [f64; 2], to_go: f64, gap: f64) -> Option<Due> {
        if self.of != Some(subject) {
            *self = Self {
                of: Some(subject),
                last: None,
            };
        }
        const LAST: usize = 1;
        let due = if cues.iter().any(|cue| gap > *cue) {
            cues.iter().rposition(|cue| gap > *cue && to_go <= *cue)?
        } else if to_go <= gap.max(cues[LAST]) {
            LAST
        } else {
            return None;
        };
        if self.last.is_some_and(|last| due <= last) {
            return None;
        }
        // A route that begins close to a maneuver comes to a cue late. Then the distance is the true one, and right
        // before the next cue there is nothing to say.
        let late = to_go < cues[due] * ON_TIME;
        if late && due < LAST && to_go - cues[due + 1] < NEXT_CUE_M {
            return None;
        }
        let first = self.last.is_none();
        self.last = Some(due);
        let meters = if late {
            (to_go / ROUND_M).round() * ROUND_M
        } else {
            cues[due]
        };
        Some(Due {
            in_meters: (due < LAST).then_some(meters as u32),
            first,
        })
    }
}
