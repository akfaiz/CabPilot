//! Sideways steps in the line of a route that no road has.
//!
//! Where a road parts into two carriageways, the road on one side runs along the
//! middle and those on the other beside it, so the junction between them goes up to
//! 20 m sideways, there or there and back. Trucks drive straight on. Left in, such
//! a step looks like a turn, or like the beginning of one.
//!
//! A way through a junction leaves the road before it in the road's own direction,
//! however tight it turns, so a sharp corner right where two edges meet is no turn
//! of the road. With the same direction before it and after it, it is a step.

use crate::forks::{Line, Point, dot, length, sub};
use crate::turns::turn;

/// The directions at the meeting of two edges are taken over this much of them.
const MEETING_M: f32 = 2.0;
/// A corner of this much there is none that a truck drives.
const SHARP_DEG: f32 = 35.0;
/// Sharp corners this close are one step: into the middle of the road and out of it.
const SAME_STEP_M: f32 = 35.0;
/// The direction of the road beside a step is taken over this much of it.
const ROAD_M: f32 = 15.0;
/// The road begins at most this far from the last sharp corner.
const ROAD_WITHIN_M: f32 = 30.0;
/// Its direction before a step and after it differ by no more than this.
const SAME_WAY_DEG: f32 = 25.0;
/// No carriageway is farther to the side.
const ASIDE_MAX_M: f32 = 20.0;
/// Nor is a step longer than this, there and back included.
const STEP_MAX_M: f32 = 50.0;
/// The line goes over to the other side at this angle or less, where there is room.
const GENTLE_DEG: f32 = 10.0;
/// The room looked for before a step and after it.
const ROOM_M: f32 = 60.0;
const STEP_M: f32 = 2.0;

/// A sideways step that was taken out of a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Step {
    /// The points between which the line goes over to the other side.
    pub(crate) from: usize,
    pub(crate) to: usize,
    /// A point of the road after the step, and its direction there. The line itself is at
    /// a small angle to it.
    road: Point,
    way: Point,
    /// How far to the side that road is from the one before the step.
    aside: Point,
}

impl Step {
    /// The same in a line that has `count` more points before it.
    pub(crate) fn after(self, count: usize) -> Self {
        Self {
            from: self.from + count,
            to: self.to + count,
            ..self
        }
    }

    /// `p`, a point in the step, where it would be if the road after the step had
    /// always run there.
    pub(crate) fn on_road(&self, p: Point) -> Point {
        let share = dot(sub(p, self.road), self.way) / dot(self.way, self.way);
        [
            self.road[0] + self.way[0] * share,
            self.road[1] + self.way[1] * share,
        ]
    }

    /// `p`, a point `share` of the way over the step or after it (1), where it would be
    /// if the road before the step had gone on.
    pub(crate) fn undone(&self, p: Point, share: f32) -> Point {
        [p[0] - self.aside[0] * share, p[1] - self.aside[1] * share]
    }

    /// The direction of the road after it.
    pub(crate) fn way(&self) -> Point {
        self.way
    }
}

/// A line without its sideways steps.
pub(crate) struct Straightened {
    pub(crate) points: Vec<Point>,
    /// Where each point of the old line is in `points`: two more are there for every step.
    pub(crate) now: Vec<usize>,
    pub(crate) steps: Vec<Step>,
}

/// Whether a way that begins in direction `on` leaves one that ends in direction
/// `road` by a sharp corner.
fn is_sharp(road: Point, on: Point) -> bool {
    turn(road, on).abs() >= SHARP_DEG
}

/// Takes the sideways steps out of the line through `old`, whose edges end at the
/// points `ends`. `others` gives the lines of the other ways on at the end of edge
/// `k`, reached in a direction. Where one of them goes straight on, the corner is
/// the route's own, as at the beginning of a ramp, and no step.
pub(crate) fn straighten(
    old: &[Point],
    ends: &[usize],
    others: impl Fn(usize, Point) -> Vec<Vec<Point>>,
) -> Straightened {
    let line = Line::new(old);
    let is_corner = |at: f32| {
        at >= MEETING_M
            && at + MEETING_M <= line.end()
            && is_sharp(before(&line, at, MEETING_M), after(&line, at, MEETING_M))
    };
    let leaves_a_road = |k: usize, at: f32| {
        let road = before(&line, at, MEETING_M);
        others(k, road).iter().any(|other| {
            let other = Line::new(other);
            other.end() >= MEETING_M && !is_sharp(road, after(&other, 0.0, MEETING_M))
        })
    };
    // Edges of no length end at the same place: the choice can be at any of them.
    let mut sharp: Vec<f32> = Vec::new();
    let mut own = f32::NEG_INFINITY;
    for (k, at) in ends.iter().map(|&end| line.along[end]).enumerate() {
        if !is_corner(at) || at - own < 0.1 {
            continue;
        }
        if leaves_a_road(k, at) {
            own = at;
            sharp.retain(|&corner| at - corner >= 0.1);
        } else {
            sharp.push(at);
        }
    }
    let mut corners: Vec<(f32, f32)> = Vec::new();
    for at in sharp {
        match corners.last_mut() {
            Some((_, last)) if at - *last <= SAME_STEP_M => *last = at,
            _ => corners.push((at, at)),
        }
    }
    let mut new = Straightened {
        points: Vec::with_capacity(old.len() + 2 * corners.len()),
        now: Vec::with_capacity(old.len()),
        steps: Vec::new(),
    };
    let mut done = 0.0;
    for (first, last) in corners {
        let Some(room) = room(&line, first, last, done) else {
            continue;
        };
        // A crossing the route goes through is no part of a step.
        let crosses = (ends.iter().enumerate()).any(|(k, &end)| {
            let at = line.along[end];
            at > room.road_to
                && at < room.road_from
                && !is_corner(at)
                && !others(k, before(&line, at, MEETING_M)).is_empty()
        });
        if crosses {
            continue;
        }
        done = room.to;
        let (a, b) = (line.at(room.from), line.at(room.to));
        let over = sub(b, a);
        new.copy(old, &line, room.from);
        let from = new.points.len();
        new.points.push(a);
        let mut furthest = 0.0_f32;
        while let Some(&p) = old.get(new.now.len())
            && line.along[new.now.len()] < room.to
        {
            // Along the road it stays where it was.
            let share = dot(sub(p, a), over) / dot(over, over);
            furthest = furthest.max(share.min(1.0));
            new.now.push(new.points.len());
            new.points
                .push([a[0] + over[0] * furthest, a[1] + over[1] * furthest]);
        }
        let road = line.at(room.road_from);
        let (start, came) = (line.at(room.road_to), before(&line, room.road_to, ROAD_M));
        let on = dot(sub(road, start), came) / dot(came, came);
        new.steps.push(Step {
            from,
            to: new.points.len(),
            road,
            way: after(&line, room.road_from, ROAD_M),
            aside: sub(road, [start[0] + came[0] * on, start[1] + came[1] * on]),
        });
        new.points.push(b);
    }
    new.copy(old, &line, f32::INFINITY);
    new
}

impl Straightened {
    /// Takes over the points of the old line up to `to` meters along it.
    fn copy(&mut self, old: &[Point], line: &Line, to: f32) {
        while let Some(&p) = old.get(self.now.len())
            && line.along[self.now.len()] <= to
        {
            self.now.push(self.points.len());
            self.points.push(p);
        }
    }
}

/// Where the line goes straight over a step, in meters along it.
struct Room {
    from: f32,
    to: f32,
    /// Where the road before the step ends, and the one after it begins.
    road_to: f32,
    road_from: f32,
}

/// The direction of the line over the `over` meters before `at`.
fn before(line: &Line, at: f32, over: f32) -> Point {
    sub(line.at(at), line.at(at - over))
}

/// The same after it.
fn after(line: &Line, at: f32, over: f32) -> Point {
    sub(line.at(at + over), line.at(at))
}

/// The room for a step with its sharp corners from `first` to `last`, not before
/// `floor`. `None` when it is no step.
fn room(line: &Line, first: f32, last: f32, floor: f32) -> Option<Room> {
    let steps = |over: f32| (0..=(over / STEP_M) as usize).map(|step| step as f32 * STEP_M);
    // The least that has to go for the road to have one direction.
    let mut least: Option<(f32, f32)> = None;
    for back in steps(ROAD_WITHIN_M) {
        for on in steps(ROAD_WITHIN_M) {
            let (from, to) = (first - back, last + on);
            if from - ROAD_M < floor
                || to + ROAD_M > line.end()
                || to - from > STEP_MAX_M
                || least.is_some_and(|(a, b)| b - a <= to - from)
            {
                continue;
            }
            let (road, beyond) = (before(line, from, ROAD_M), after(line, to, ROAD_M));
            let over = sub(line.at(to), line.at(from));
            let aside = (road[0] * over[1] - road[1] * over[0]).abs() / length(road).max(0.1);
            // Right at the ends too: a step is not over in the middle of its last corner.
            let goes = |way: Point| turn(road, way).abs() <= SAME_WAY_DEG;
            if goes(beyond)
                && goes(before(line, from, STEP_M))
                && goes(after(line, to, STEP_M))
                && aside <= ASIDE_MAX_M
                && dot(road, over) >= -length(road)
            {
                least = Some((from, to));
            }
        }
    }
    let (mut from, mut to) = least?;
    let (road_to, road_from) = (from, to);
    let road = before(line, from, ROAD_M);
    let slant = |from: f32, to: f32| turn(road, sub(line.at(to), line.at(from))).abs();
    let (start, end) = ((from - ROOM_M).max(floor), (to + ROOM_M).min(line.end()));
    // A step more on either side, as long as the road there still goes that way.
    while slant(from, to) > GENTLE_DEG {
        let goes = |way: Point| turn(road, way).abs() <= SAME_WAY_DEG;
        let back = from - STEP_M >= start && goes(before(line, from, STEP_M));
        let on = to + STEP_M <= end && goes(after(line, to, STEP_M));
        if !back && !on {
            break;
        }
        from -= if back { STEP_M } else { 0.0 };
        to += if on { STEP_M } else { 0.0 };
    }
    (slant(from, to) <= SAME_WAY_DEG).then_some(Room {
        from,
        to,
        road_to,
        road_from,
    })
}
