//! Where a route turns at a crossing, by how far the road bends over it.

use crate::forks::{Line, dot, sub};
use crate::graph::EdgeKind;
use crate::router::{CROSSING_GAP_M, CROSSING_REACH_M, Stretch};

/// The road is looked at over this much before a crossing and after it.
pub(crate) const APPROACH_M: f32 = 30.0;
/// A road shorter than this says nothing of its direction.
const MIN_APPROACH_M: f32 = 5.0;
/// A junction's own direction is taken over this much of its ends.
pub(crate) const TANGENT_M: f32 = 3.0;
/// The way through a roundabout or an interchange is followed in steps of this.
pub(crate) const STEP_M: f32 = 2.0;
/// No way through one is longer than this.
const LONGEST_M: f32 = 2000.0;
/// A ramp begins where the route bends this much over [`APPROACH_M`]: a curve of
/// 170 m radius.
const BEGINS_DEG: f32 = 10.0;
/// Up to this much the route still goes the way it came.
const STILL_STRAIGHT_DEG: f32 = 2.0;
/// A route that bends this much over a crossing turns there.
pub(crate) const TURN_DEG: f32 = 30.0;

/// The turn from direction `a` to `b` in degrees, positive to the right (x east, z south).
pub(crate) fn turn(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] * b[1] - a[1] * b[0]).atan2(dot(a, b)).to_degrees()
}

/// The direction in which a junction from `from` to `to` meters along the route is entered.
fn entry(route: &Line, from: f32, to: f32) -> [f32; 2] {
    sub(route.at(to.min(from + TANGENT_M)), route.at(from))
}

/// The direction in which it is left.
fn exit(route: &Line, from: f32, to: f32) -> [f32; 2] {
    sub(route.at(to), route.at(from.max(to - TANGENT_M)))
}

/// How much a junction turns from where it is entered to where it is left.
pub(crate) fn within(route: &Line, from: f32, to: f32) -> f32 {
    turn(entry(route, from, to), exit(route, from, to))
}

/// The direction of the road before it, which is no longer the road's before `floor`.
pub(crate) fn approach(route: &Line, from: f32, to: f32, floor: f32) -> [f32; 2] {
    let start = floor.max(from - APPROACH_M);
    if from - start < MIN_APPROACH_M {
        entry(route, from, to)
    } else {
        sub(route.at(from), route.at(start))
    }
}

/// How much the road turns from [`APPROACH_M`] before `from` to as far after `to`,
/// meters along the route, in degrees, positive to the right. At an end of the
/// route there is no road to look at, only the junction's own.
pub(crate) fn bend_over(route: &Line, from: f32, to: f32) -> f32 {
    bend_between(route, from, to, (0.0, route.end()))
}

/// The same, where the road before and after is looked at between two places only.
fn bend_between(route: &Line, from: f32, to: f32, (floor, ceiling): (f32, f32)) -> f32 {
    let end = ceiling.min(to + APPROACH_M);
    let after = if end - to < MIN_APPROACH_M {
        exit(route, from, to)
    } else {
        sub(route.at(end), route.at(to))
    };
    turn(approach(route, from, to, floor), after)
}

/// The longest turn to one side on a stretch of the route, by meters along it.
struct Sweep {
    /// In degrees, positive to the right.
    turned: f32,
    from: f32,
    to: f32,
}

/// The direction of the route `m` meters along it.
fn heading(route: &Line, m: f32) -> [f32; 2] {
    sub(route.at(m + TANGENT_M), route.at(m - TANGENT_M))
}

/// The longest turn to one side between `from` and `to` meters along the route.
fn longest_sweep(route: &Line, from: f32, to: f32) -> Sweep {
    let steps = ((to - from) / STEP_M) as usize;
    // Of the turn to the left and to the right: how far it was turned the other way
    // before it began and where that was, the longest so far, where that began and ended.
    let mut ways = [(0.0_f32, from, 0.0_f32, from, from); 2];
    let (mut before, mut turned) = (heading(route, from), 0.0);
    for step in 1..=steps {
        let at = from + step as f32 * STEP_M;
        let now = heading(route, at);
        turned += turn(before, now);
        before = now;
        for (sign, (least, least_at, most, start, end)) in [-1.0, 1.0].into_iter().zip(&mut ways) {
            let turned = turned * sign;
            if turned < *least {
                (*least, *least_at) = (turned, at);
            }
            if turned - *least > *most {
                (*most, *start, *end) = (turned - *least, *least_at, at);
            }
        }
    }
    let [left, right] = ways;
    let (sign, (_, _, most, from, to)) = if left.2 >= right.2 {
        (-1.0, left)
    } else {
        (1.0, right)
    };
    Sweep {
        turned: most * sign,
        from,
        to,
    }
}

/// Where the route turns off a roundabout of one item from `from` to `to`, meters
/// along it: the end of its longest turn to one side, which is the way round. A
/// road curves the other way onto a roundabout and off it. `None` when it hardly
/// goes round at all, and for the first exit, whose way round is too short to tell.
fn turns_off(route: &Line, from: f32, to: f32, exit: u8) -> Option<f32> {
    if exit < 2 || to - from > LONGEST_M {
        return None;
    }
    let round = longest_sweep(route, from, to);
    (round.turned.abs() >= TURN_DEG).then_some(round.to)
}

/// Where the route begins to turn in a junction from `from` to `to`, meters along
/// it, and how far the road bends there: `bend_deg`, that over the whole junction,
/// unless the way there is a loop that begins to the other side. The game builds whole interchanges as one junction, and a ramp can leave the
/// road there some hundred meters after the junction begins. `None` in a junction
/// no larger than a crossing, which turns where it begins.
pub(crate) fn turns_at(route: &Line, from: f32, to: f32, bend_deg: f32) -> Option<(f32, f32)> {
    let sweep = sweep_in(route, from, to)?;
    let at = begins(route, &sweep)?;
    let ramp = bend_over(route, at, to.min(at + CROSSING_REACH_M));
    let is_loop = ramp.abs() >= TURN_DEG && ramp * bend_deg < 0.0 && ramp * sweep.turned > 0.0;
    Some((at, if is_loop { ramp } else { bend_deg }))
}

/// The turn made in a junction as large as an interchange.
fn sweep_in(route: &Line, from: f32, to: f32) -> Option<Sweep> {
    if !(CROSSING_REACH_M..=LONGEST_M).contains(&(to - from)) {
        return None;
    }
    Some(longest_sweep(route, from, to)).filter(|sweep| sweep.turned.abs() >= TURN_DEG)
}

/// Where `sweep` begins, but for what the road swerves or curves before it.
fn begins(route: &Line, sweep: &Sweep) -> Option<f32> {
    let turned =
        |a: f32, b: f32| turn(heading(route, a), heading(route, b)) * sweep.turned.signum();
    // The road can swerve or curve a little to the same side long before the ramp, so
    // it is looked for back from where the route has certainly turned.
    let steps = ((sweep.to - sweep.from) / STEP_M) as usize;
    let at = |step: usize| sweep.from + step as f32 * STEP_M;
    let curves =
        |step: &usize| turned(sweep.from.max(at(*step) - APPROACH_M), at(*step)) >= BEGINS_DEG;
    let sure = (0..=steps).find(|&step| turned(sweep.from, at(step)) >= TURN_DEG)?;
    let Some(bent) = (0..=sure).rev().take_while(curves).last().map(at) else {
        return Some(sweep.from);
    };
    let start = sweep.from.max(bent - APPROACH_M);
    let straight = (0..=(APPROACH_M / STEP_M) as usize)
        .map(|step| start + step as f32 * STEP_M)
        .take_while(|&at| at < bent && turned(start, at) < STILL_STRAIGHT_DEG)
        .last();
    Some(straight.unwrap_or(start))
}

/// What is known of a crossing while its junctions are put together.
struct Part {
    /// Where the last of its junctions begins.
    last_from: f32,
    /// Where the crossings that turn the other way right before it and after it are:
    /// the road beyond them is not this one's.
    road: (f32, f32),
}

/// `stretches` with the junctions of one crossing as one, and how far the road
/// bends over each crossing where that makes it a turn, and over each
/// roundabout. Junctions that turn opposite ways stay apart: a left and then a
/// right would cancel out.
pub(crate) fn with_turns(route: &Line, stretches: impl Iterator<Item = Stretch>) -> Vec<Stretch> {
    let mut joined: Vec<(Stretch, Part)> = Vec::new();
    for stretch in stretches {
        let (from, to) = (stretch.from_m, stretch.to_m);
        let mut floor = 0.0;
        if let Some((last, part)) = joined.last_mut()
            && last.kind == EdgeKind::Junction
            && stretch.kind == EdgeKind::Junction
            && from - last.to_m <= CROSSING_GAP_M
            && to - last.from_m <= CROSSING_REACH_M
        {
            let (a, b) = (
                within(route, part.last_from, last.to_m),
                within(route, from, to),
            );
            if a.abs().min(b.abs()) < TURN_DEG || (a > 0.0) == (b > 0.0) {
                last.to_m = to;
                part.last_from = from;
                continue;
            }
            floor = last.to_m;
            part.road.1 = from;
        }
        let part = Part {
            last_from: from,
            road: (floor, route.end()),
        };
        joined.push((stretch, part));
    }
    (joined.into_iter())
        .map(|(stretch, part)| {
            let bend = || bend_between(route, stretch.from_m, stretch.to_m, part.road);
            let bend_deg = match stretch.kind {
                EdgeKind::Junction => Some(bend()).filter(|bend| bend.abs() >= TURN_DEG),
                EdgeKind::Roundabout => Some(bend()),
                _ => None,
            };
            let off_m = stretch.off_m.or_else(|| {
                (stretch.kind == EdgeKind::Roundabout)
                    .then(|| turns_off(route, stretch.from_m, stretch.to_m, stretch.exit))?
            });
            Stretch {
                bend_deg,
                off_m,
                ..stretch
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far a route along `points` bends over the crossings and roundabouts that `parts` of it are, in whole degrees.
    fn bends(points: &[[f32; 2]], parts: &[(EdgeKind, usize, usize)]) -> Vec<Option<i32>> {
        let route = Line::new(points);
        let stretches = parts.iter().map(|&(kind, first, last)| Stretch {
            kind,
            exit: 0,
            from_m: route.along[first],
            to_m: route.along[last],
            bend_deg: None,
            off_m: None,
            crossing: None,
            line: None,
        });
        (with_turns(&route, stretches).iter())
            .map(|s| s.bend_deg.map(|bend| bend.round() as i32))
            .collect()
    }

    /// A way round a roundabout of radius 20 m, entered from the south and left `degrees` round it, sampled every 15
    /// degrees. It bends 45 degrees the other way onto it and off it. With `mirrored` it goes round to the right.
    fn round(degrees: i32, mirrored: bool) -> Vec<[f32; 2]> {
        let mut points = vec![[0.0, 100.0]];
        let mut heading = 0.0_f32;
        let mut go = |turn: f32, times: i32, step: f32| {
            for _ in 0..times {
                heading += turn;
                let [x, z] = points[points.len() - 1];
                let (sin, cos) = heading.to_radians().sin_cos();
                points.push([x + step * sin, z - step * cos]);
            }
        };
        let step = 20.0 * 15.0_f32.to_radians();
        go(0.0, 1, 50.0);
        go(15.0, 3, 5.0);
        go(-15.0, degrees / 15, step);
        go(15.0, 3, 5.0);
        go(0.0, 1, 50.0);
        if mirrored {
            points.iter_mut().for_each(|p| p[0] = -p[0]);
        }
        points
    }

    #[test]
    fn a_roundabout_is_left_where_the_way_round_it_ends() {
        for (degrees, mirrored) in [(90, false), (180, false), (270, false), (180, true)] {
            let points = round(degrees, mirrored);
            let line = Line::new(&points);
            let (first, last) = (1, points.len() - 2);
            let off = turns_off(&line, line.along[first], line.along[last], 2);
            // The last point on the ring.
            let end = line.along[last - 3];
            let off = off.expect("it goes round");
            assert!((off - end).abs() < 5.0, "{degrees}: {off} and not {end}");
            assert_eq!(
                turns_off(&line, line.along[first], line.along[last], 1),
                None
            );
        }
        let straight = Line::new(&[[0.0, 0.0], [100.0, 0.0]]);
        assert_eq!(turns_off(&straight, 20.0, 80.0, 2), None);
    }

    /// A road north with a swerve to the left and back 200 m on, that begins to turn
    /// 340 m on and goes `degrees` round a ramp of 60 m radius, positive to the right.
    fn ramp(degrees: i32) -> Vec<[f32; 2]> {
        let mut points = vec![[0.0, 0.0], [0.0, -200.0], [-4.0, -220.0], [-4.0, -340.0]];
        let mut heading = 0.0_f32;
        for _ in 0..degrees.abs() / 10 {
            heading += 10.0 * degrees.signum() as f32;
            let [x, z] = points[points.len() - 1];
            let (sin, cos) = heading.to_radians().sin_cos();
            points.push([x + 10.5 * sin, z - 10.5 * cos]);
        }
        points
    }

    #[test]
    fn an_interchange_turns_at_its_ramp_and_not_where_it_begins() {
        let told = |degrees: i32, net: f32| {
            let points = ramp(degrees);
            let line = Line::new(&points);
            turns_at(&line, 0.0, line.end(), net).expect("it turns")
        };
        for degrees in [-90, 90] {
            let (at, bend) = told(degrees, degrees as f32);
            assert!((at - 340.0).abs() < 10.0, "{degrees}: {at}");
            assert_eq!(bend, degrees as f32);
        }
        // A loop to the left that comes out going right begins with a left turn.
        let (at, bend) = told(-270, 90.0);
        assert!((at - 340.0).abs() < 10.0, "{at}");
        assert!((-110.0..=-60.0).contains(&bend), "{bend}");
        // A crossing turns where it begins.
        let corner = [[0.0, 0.0], [0.0, -25.0], [25.0, -25.0]];
        assert_eq!(turns_at(&Line::new(&corner), 0.0, 50.0, 90.0), None);
    }

    const JUNCTION: EdgeKind = EdgeKind::Junction;

    #[test]
    fn a_crossing_the_road_goes_straight_over_has_no_bend_and_a_roundabout_always() {
        let east = [[0.0, 0.0], [900.0, 0.0], [920.0, 0.0], [1500.0, 0.0]];
        assert_eq!(bends(&east, &[(JUNCTION, 1, 2)]), [None]);
        assert_eq!(bends(&east, &[(EdgeKind::Roundabout, 1, 2)]), [Some(0)]);
        let south = [[0.0, 0.0], [900.0, 0.0], [910.0, 10.0], [910.0, 600.0]];
        assert_eq!(bends(&south, &[(JUNCTION, 1, 2)]), [Some(90)]);
        // Right at the ends of a route there is only the junction itself to look at.
        let ends = [[0.0, 0.0], [10.0, 0.0], [20.0, 10.0], [20.0, 20.0]];
        assert_eq!(bends(&ends, &[(JUNCTION, 0, 3)]), [Some(90)]);
    }

    #[test]
    fn junctions_a_few_meters_apart_are_one_turn_unless_they_reach_far() {
        // East, then south through two junctions 11 m apart.
        let near = [
            [0.0, 0.0],
            [888.0, 0.0],
            [898.0, 0.0],
            [908.0, 5.0],
            [908.0, 15.0],
            [908.0, 600.0],
        ];
        let both = [(JUNCTION, 1, 2), (JUNCTION, 3, 4)];
        assert_eq!(bends(&near, &both), [Some(90)]);
        // Right to the south, 28 m on, and right again to the west: 80 m in all.
        let far = [
            [0.0, 0.0],
            [888.0, 0.0],
            [900.0, 12.0],
            [900.0, 40.0],
            [900.0, 58.0],
            [888.0, 70.0],
            [300.0, 70.0],
        ];
        let both = [(JUNCTION, 1, 2), (JUNCTION, 3, 5)];
        // The road looked at before the second begins in the end of the first.
        assert_eq!(bends(&far, &both), [Some(90), Some(93)]);
    }

    #[test]
    fn a_left_and_a_right_a_few_meters_apart_stay_two_turns() {
        let jog = [
            [0.0, 0.0],
            [890.0, 0.0],
            [897.0, -3.0],
            [900.0, -10.0],
            [900.0, -25.0],
            [903.0, -32.0],
            [910.0, -35.0],
            [1500.0, -35.0],
        ];
        let both = [(JUNCTION, 1, 3), (JUNCTION, 4, 6)];
        assert_eq!(bends(&jog, &both), [Some(-90), Some(90)]);
        // The same with no road between the two: only their own ends tell the direction there.
        let tight = [
            [0.0, 0.0],
            [890.0, 0.0],
            [897.0, -3.0],
            [900.0, -10.0],
            [903.0, -17.0],
            [910.0, -20.0],
            [1500.0, -20.0],
        ];
        let [Some(left), Some(right)] = bends(&tight, &[(JUNCTION, 1, 3), (JUNCTION, 3, 5)])[..]
        else {
            panic!("two turns");
        };
        assert!((-90..=-60).contains(&left) && (60..=90).contains(&right));
    }
}
