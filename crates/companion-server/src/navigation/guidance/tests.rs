//! What is shown and said along made-up routes, and how announcements are held.

use std::borrow::Cow;

use cabpilot_protocol::messages::{
    Cue, ForkSide, Guidance, LaneChoice, LaneSide, LaneWay, NextTurn, RouteFork, RouteLane,
    RouteLanes, RouteStatus, RouteStretch, RouteUpdate, RouteVia, StretchKind, TurnKind,
};

use super::GuidanceSession;
use super::lanes::choice;
use super::route::{FollowedRoute, Maneuver, to_first_via, turn_of};

/// Slow enough for the last cue to come at 80 m.
const SLOW: f32 = 10.0;

fn update(points: &[[f64; 2]], stretches: Vec<RouteStretch>) -> RouteUpdate {
    let length: f64 = (points.windows(2))
        .map(|p| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]))
        .sum();
    RouteUpdate {
        status: RouteStatus::Ready,
        line: (points.iter().flatten()).map(|v| *v as f32).collect(),
        length_m: Some(length as f32),
        time_s: Some(600.0),
        stretches,
        ..RouteUpdate::idle(1)
    }
}

fn stretch(kind: StretchKind, first_point: u32, last_point: u32) -> RouteStretch {
    RouteStretch {
        kind,
        first_point,
        last_point,
        exit: 0,
        bend_rad: None,
        off_point: None,
        train: None,
    }
}

/// A junction where the route turns by `degrees`, or (`None`) goes straight on.
fn junction(first: u32, last: u32, degrees: impl Into<Option<f64>>) -> RouteStretch {
    RouteStretch {
        bend_rad: degrees.into().map(|d| d.to_radians() as f32),
        ..stretch(StretchKind::Junction, first, last)
    }
}

fn roundabout(first: u32, last: u32, exit: u8) -> RouteStretch {
    RouteStretch {
        exit,
        ..stretch(StretchKind::Roundabout, first, last)
    }
}

fn sea(first: u32, last: u32, train: Option<bool>) -> RouteStretch {
    RouteStretch {
        train,
        ..stretch(StretchKind::Line, first, last)
    }
}

fn fork(point: u32, side: ForkSide) -> RouteFork {
    RouteFork {
        point,
        side,
        exit: false,
    }
}

fn exit(point: u32, side: ForkSide) -> RouteFork {
    RouteFork {
        point,
        side,
        exit: true,
    }
}

fn then(turn: TurnKind) -> Option<NextTurn> {
    Some(NextTurn { turn, exit: 0 })
}

/// A road from `start`: each leg is a heading (degrees clockwise from north) and a length, corners rounded.
fn road(start: [f64; 2], legs: &[(f64, f64)]) -> Vec<[f64; 2]> {
    let mut points = vec![start];
    let [mut x, mut z] = start;
    let mut go = |heading: f64, length: f64| {
        x += heading.to_radians().sin() * length;
        z -= heading.to_radians().cos() * length;
        points.push([x, z]);
    };
    for (i, (heading, length)) in legs.iter().enumerate() {
        let Some((next, _)) = legs.get(i + 1) else {
            go(*heading, *length);
            break;
        };
        go(*heading, length - 20.0);
        for k in 1..=8 {
            go(heading + change(*heading, *next) * f64::from(k) / 8.0, 5.0);
        }
    }
    points
}

fn change(from: f64, to: f64) -> f64 {
    (to - from + 540.0) % 360.0 - 180.0
}

/// The route along a [`road`], with its corners named as junctions: where its line changes direction, and by how much.
fn along(points: &[[f64; 2]]) -> RouteUpdate {
    let heading = |i: usize| {
        let (a, b) = (points[i], points[i + 1]);
        (b[0] - a[0]).atan2(a[1] - b[1]).to_degrees()
    };
    let bent =
        |i: usize| i > 0 && i + 1 < points.len() && change(heading(i - 1), heading(i)).abs() > 1.0;
    let mut corners = Vec::new();
    for first in (1..points.len()).filter(|i| bent(*i) && !bent(i - 1)) {
        let last = (first..points.len()).find(|i| !bent(i + 1)).unwrap();
        let degrees = change(heading(first - 1), heading(last));
        corners.push(junction(first as u32, last as u32, degrees));
    }
    update(points, corners)
}

fn built(route: &RouteUpdate) -> FollowedRoute {
    FollowedRoute::build(route).unwrap()
}

fn turns(route: &RouteUpdate) -> Vec<TurnKind> {
    let maneuvers: Vec<Maneuver> = built(route).maneuvers;
    maneuvers.iter().map(|m| m.turn).collect()
}

fn near(a: f64, b: f64, within: f64) {
    assert!((a - b).abs() <= within, "{a} is not {b}");
}

/// What an announcement says, without its lanes and what follows.
type Said = (TurnKind, u8, Option<u32>);

/// A device that shows and says what the session tells it, by the rules of the protocol.
#[derive(Default)]
struct Device {
    session: GuidanceSession,
    /// The number of the last announcement it said.
    last: u64,
}

impl Device {
    fn on(route: &RouteUpdate) -> Self {
        let mut device = Self::default();
        device.session.set_route(route);
        device
    }

    /// What it shows and what it says with the truck there.
    fn try_at(&mut self, here: [f64; 2], speed: f32) -> (Option<Guidance>, Option<Cue>) {
        let guidance = self.session.observe(here, Some(speed));
        let cues = guidance.as_ref().map_or(&[][..], |g| &g.cues);
        let new: Vec<Cue> = (cues.iter().copied())
            .filter(|cue| cue.sequence > self.last)
            .collect();
        assert!(new.len() <= 1, "one at a time: {new:?}");
        let said = new.first().copied();
        if let Some(cue) = said {
            self.last = cue.sequence;
        }
        (guidance, said)
    }

    fn at_speed(&mut self, x: f64, z: f64, speed: f32) -> (Guidance, Option<Cue>) {
        let (guidance, said) = self.try_at([x, z], speed);
        (guidance.unwrap_or_else(|| panic!("at {x}, {z}")), said)
    }

    fn at(&mut self, x: f64, z: f64) -> (Guidance, Option<Cue>) {
        self.at_speed(x, z, SLOW)
    }

    /// What it shows with the truck at `x` on the axis: the turn and how far it is.
    fn shows(&mut self, x: f64) -> (TurnKind, f32) {
        let (guidance, _) = self.at(x, 0.0);
        (guidance.turn, guidance.distance_m)
    }

    /// What it says, and at which x, on the way along the axis.
    fn heard(&mut self, xs: impl Iterator<Item = i32>) -> Vec<(i32, Cue)> {
        xs.filter_map(|x| Some((x, self.at(f64::from(x), 0.0).1?)))
            .collect()
    }
}

fn words(cue: &Cue) -> Said {
    (cue.turn, cue.exit, cue.in_meters)
}

fn heard_words(heard: &[(i32, Cue)]) -> Vec<(i32, Said)> {
    heard.iter().map(|(x, cue)| (*x, words(cue))).collect()
}

/// East along z = 0 to a junction at x -10..0, then south: a right turn inside the junction.
const CORNER: [[f64; 2]; 4] = [[-900.0, 0.0], [-10.0, 0.0], [0.0, 10.0], [0.0, 610.0]];

/// East along z = 0 with a point every 500 m.
const EAST: [[f64; 2]; 4] = [[0.0, 0.0], [500.0, 0.0], [1000.0, 0.0], [1500.0, 0.0]];

#[test]
fn a_right_turn_is_found_at_its_corner_and_the_arrival_closes_the_list() {
    let route = along(&road([-900.0, 0.0], &[(90.0, 900.0), (180.0, 600.0)]));
    let built = built(&route);
    assert_eq!(turns(&route), [TurnKind::Right, TurnKind::Arrive]);
    near(built.maneuvers[0].at_m, 880.0, 1.0);
    near(built.total_m(), f64::from(route.length_m.unwrap()), 3.0);
    near(built.maneuvers[1].at_m, built.total_m(), 1e-9);
}

#[test]
fn left_slight_sharp_and_round_turns_get_their_own_kind() {
    let turn = |heading: f64| {
        let points = road([-900.0, 0.0], &[(90.0, 400.0), (heading, 400.0)]);
        turns(&along(&points))[0]
    };
    assert_eq!(turn(0.0), TurnKind::Left);
    assert_eq!(turn(180.0), TurnKind::Right);
    assert_eq!(turn(135.0), TurnKind::SlightRight);
    assert_eq!(turn(45.0), TurnKind::SlightLeft);
    assert_eq!(turn(315.0), TurnKind::SharpLeft);
    assert_eq!(turn_of(135.0), TurnKind::SharpRight);
    assert_eq!(turn_of(-170.0), TurnKind::UTurn);
}

#[test]
fn a_turn_close_to_the_start_or_the_end_is_one_and_two_turns_apart_are_two() {
    let of = |legs: &[(f64, f64)]| turns(&along(&road([-900.0, 0.0], legs)));
    let right = [TurnKind::Right, TurnKind::Arrive];
    assert_eq!(of(&[(90.0, 25.0), (180.0, 400.0)]), right);
    assert_eq!(of(&[(90.0, 400.0), (180.0, 25.0)]), right);
    assert_eq!(
        of(&[(90.0, 400.0), (180.0, 150.0), (90.0, 400.0)]),
        [TurnKind::Right, TurnKind::Left, TurnKind::Arrive]
    );
}

#[test]
fn a_route_that_cannot_be_followed_gives_nothing() {
    assert!(FollowedRoute::build(&RouteUpdate::idle(1)).is_none());
    let nowhere = [[0.0, 0.0], [0.0, 0.0]];
    assert!(FollowedRoute::build(&update(&nowhere, Vec::new())).is_none());
    let odd = [[0.0, 0.0], [f64::NAN, 0.0], [900.0, 0.0]];
    assert!(FollowedRoute::build(&update(&odd, Vec::new())).is_none());
}

#[test]
fn a_truck_is_placed_along_the_route_and_not_when_it_is_far_from_it() {
    let points = road([-900.0, 0.0], &[(90.0, 900.0), (180.0, 600.0)]);
    let route = built(&along(&points));
    near(route.locate([-800.0, 0.0], None).unwrap(), 100.0, 0.5);
    near(route.locate([-800.0, 25.0], None).unwrap(), 100.0, 0.5);
    near(route.locate([0.0, 200.0], None).unwrap(), 1100.0, 25.0);
    assert_eq!(route.locate([-800.0, 500.0], None), None);
}

#[test]
fn a_route_that_comes_back_along_its_road_does_not_make_the_truck_jump_to_the_other_pass() {
    // Out 500 m and back the same way: a dead end and a turn around.
    let points = [
        [0.0, 0.0],
        [500.0, 0.0],
        [500.0, 3.0],
        [0.0, 3.0],
        [-300.0, 3.0],
    ];
    let route = built(&update(&points, Vec::new()));
    // On the way out, the road at x = 250 is the first pass, though the way back is 3 m away.
    near(route.locate([250.0, 0.0], Some(240.0)).unwrap(), 250.0, 1.0);
    // On the way back, near where it was last.
    near(route.locate([250.0, 3.0], Some(745.0)).unwrap(), 753.0, 2.0);
}

#[test]
fn a_split_the_pc_named_is_a_maneuver_unless_a_turn_is_there() {
    let route = RouteUpdate {
        forks: vec![
            fork(2, ForkSide::Right),
            fork(1, ForkSide::Left),
            fork(9, ForkSide::Left),
        ],
        ..update(&EAST, Vec::new())
    };
    let named = [TurnKind::KeepLeft, TurnKind::KeepRight, TurnKind::Arrive];
    assert_eq!(turns(&route), named);
    near(built(&route).maneuvers[0].at_m, 500.0, 0.1);

    let corner = RouteUpdate {
        forks: vec![fork(1, ForkSide::Right)],
        ..update(&CORNER, vec![junction(1, 2, 90.0)])
    };
    let said_by_the_turn = [TurnKind::Right, TurnKind::Arrive];
    assert_eq!(turns(&corner), said_by_the_turn);
}

#[test]
fn an_exit_is_told_as_one_and_in_place_of_a_slight_turn_to_its_side() {
    let first = |degrees: Option<f64>, side: ForkSide| {
        let junctions = degrees.map(|d| junction(1, 2, d)).into_iter().collect();
        let turns = turns(&RouteUpdate {
            forks: vec![exit(1, side)],
            ..update(&EAST, junctions)
        });
        assert_eq!(turns[1..], [TurnKind::Arrive]);
        turns[0]
    };
    assert_eq!(first(None, ForkSide::Right), TurnKind::ExitRight);
    assert_eq!(first(None, ForkSide::Left), TurnKind::ExitLeft);
    assert_eq!(first(Some(45.0), ForkSide::Right), TurnKind::ExitRight);
    // A real turn says more, and one to the other side is another.
    assert_eq!(first(Some(80.0), ForkSide::Right), TurnKind::Right);
    assert_eq!(first(Some(-45.0), ForkSide::Right), TurnKind::SlightLeft);
}

#[test]
fn an_exit_whose_way_off_parts_again_is_told_with_the_side_to_keep_to() {
    let line = [
        [0.0, 0.0],
        [1000.0, 0.0],
        [1050.0, 0.0],
        [1100.0, 0.0],
        [3000.0, 0.0],
    ];
    let route = RouteUpdate {
        forks: vec![exit(1, ForkSide::Right), fork(2, ForkSide::Left)],
        ..update(&line, vec![junction(1, 2, 45.0), junction(2, 3, None)])
    };
    let named = [TurnKind::ExitRight, TurnKind::KeepLeft, TurnKind::Arrive];
    assert_eq!(turns(&route), named);
    let mut device = Device::on(&route);
    let said = device.at(700.0, 0.0).1.unwrap();
    assert_eq!(said.turn, TurnKind::ExitRight);
    assert_eq!(said.then, then(TurnKind::KeepLeft));
    assert_eq!(device.shows(1060.0).0, TurnKind::KeepLeft);
}

#[test]
fn the_next_traffic_light_is_told_of_from_500_m_before_it_until_the_truck_is_past() {
    let line = [[0.0, 0.0], [1000.0, 0.0], [1200.0, 0.0], [3000.0, 0.0]];
    // An index that is not in the line is left out.
    let mut device = Device::on(&RouteUpdate {
        lights: vec![1, 2, 9],
        ..update(&line, Vec::new())
    });
    let mut light_at = |x: f64| device.at(x, 0.0).0.light_distance_m;
    assert_eq!(light_at(400.0), None, "too far to say");
    assert_eq!(light_at(600.0), Some(400.0));
    assert_eq!(light_at(990.0), Some(10.0));
    assert_eq!(light_at(1010.0), Some(190.0), "the next one");
    assert_eq!(light_at(1210.0), None, "past the last");
}

/// East along z = 0, with a crossing to go straight over at each of `xs`.
fn crossings(length: f64, xs: &[f64]) -> RouteUpdate {
    let mut line = vec![[0.0, 0.0]];
    line.extend(xs.iter().map(|x| [*x, 0.0]));
    line.push([length, 0.0]);
    let forks = (1..=xs.len() as u32).map(|i| fork(i, ForkSide::Straight));
    RouteUpdate {
        forks: forks.collect(),
        ..update(&line, Vec::new())
    }
}

/// A crossing at 1000 m, and a left turn 220 m after it.
fn crossing_and_turn() -> RouteUpdate {
    let line = [
        [0.0, 0.0],
        [1000.0, 0.0],
        [1220.0, 0.0],
        [1230.0, -10.0],
        [1230.0, -900.0],
    ];
    RouteUpdate {
        forks: vec![fork(1, ForkSide::Straight)],
        ..update(&line, vec![junction(2, 3, -90.0)])
    }
}

#[test]
fn a_crossing_to_go_straight_over_is_shown_when_near_and_said_and_then_the_turn_is_next_again() {
    let mut device = Device::on(&crossing_and_turn());
    assert_eq!(device.shows(600.0), (TurnKind::Left, 620.0));
    assert_eq!(device.shows(900.0), (TurnKind::Straight, 100.0));
    assert_eq!(device.shows(1003.0), (TurnKind::Straight, 0.0));
    assert_eq!(device.shows(1010.0), (TurnKind::Left, 210.0));

    let heard = Device::on(&crossing_and_turn()).heard((0..=1210).step_by(10));
    assert_eq!(
        heard_words(&heard),
        [
            (700, (TurnKind::Straight, 0, Some(300))),
            (920, (TurnKind::Straight, 0, None)),
            // Due at the same place, said right after it.
            (930, (TurnKind::Left, 0, Some(300))),
            (1140, (TurnKind::Left, 0, None)),
        ]
    );
}

#[test]
fn a_crossing_beside_a_turn_or_the_arrival_is_left_to_it() {
    let said = |route: &RouteUpdate| -> Vec<f64> {
        built(route).said_straights().map(|s| s.at_m).collect()
    };
    assert_eq!(said(&crossings(1000.0, &[10.0, 500.0, 950.0])), [500.0]);
    // A right turn at 890 m: too close before it, too close after it, and far enough.
    let line = [
        [-900.0, 0.0],
        [-110.0, 0.0],
        [-90.0, 0.0],
        [-10.0, 0.0],
        [0.0, 10.0],
        [0.0, 40.0],
        [0.0, 110.0],
        [0.0, 610.0],
    ];
    let route = RouteUpdate {
        forks: [1, 2, 5, 6].map(|i| fork(i, ForkSide::Straight)).to_vec(),
        ..update(&line, vec![junction(3, 4, 90.0)])
    };
    assert_eq!(turns(&route), [TurnKind::Right, TurnKind::Arrive]);
    let straights = said(&route);
    assert_eq!(straights.len(), 2, "{straights:?}");
    near(straights[0], 790.0, 0.5);
}

#[test]
fn of_the_crossings_of_city_blocks_all_are_shown_and_the_first_is_said() {
    let route = crossings(3000.0, &[500.0, 620.0, 740.0, 1500.0]);
    let heard = Device::on(&route).heard((0..=1490).step_by(10));
    let straight = heard.iter().filter(|h| h.1.turn == TurnKind::Straight);
    let at: Vec<i32> = straight.map(|h| h.0).collect();
    assert_eq!(at, [200, 420, 1200, 1420]);
    let shown = Device::on(&route).shows(700.0);
    assert_eq!(shown, (TurnKind::Straight, 40.0));
}

/// What is said to a truck that joins `from` meters before a right turn and drives to it at `speed`: how far before
/// the turn, and what distance is named.
fn heard_from(from: i32, speed: f32) -> Vec<(i32, Option<u32>)> {
    let line = [[0.0, 0.0], [5000.0, 0.0], [5010.0, 10.0], [5010.0, 900.0]];
    let mut device = Device::on(&update(&line, vec![junction(1, 2, 90.0)]));
    let on_the_way = (0..=from).rev().filter_map(|to_go| {
        let said = device.at_speed(5000.0 - f64::from(to_go), 0.0, speed).1?;
        Some((to_go, said.in_meters))
    });
    on_the_way.collect()
}

#[test]
fn a_device_that_joins_on_the_way_is_told_the_true_distance() {
    assert_eq!(heard_from(2000, SLOW), [(300, Some(300)), (80, None)]);
    assert_eq!(heard_from(520, SLOW), [(300, Some(300)), (80, None)]);
    assert_eq!(heard_from(230, SLOW), [(230, Some(250)), (80, None)]);
    // Right before the next cue nothing is said.
    assert_eq!(heard_from(150, SLOW), [(80, None)]);
    assert_eq!(heard_from(30, SLOW), [(30, None)]);
}

#[test]
fn the_last_cue_comes_sooner_to_a_fast_truck_and_nothing_is_said_again_when_it_slows_down() {
    assert_eq!(heard_from(2000, 25.0), [(300, Some(300)), (150, None)]);
    assert_eq!(heard_from(2000, 60.0).last(), Some(&(160, None)));
    let mut device = Device::on(&update(&CORNER, vec![junction(1, 2, 90.0)]));
    let mut says = |to_go: f64, speed: f32| device.at_speed(-10.0 - to_go, 0.0, speed).1.is_some();
    assert!(says(300.0, 25.0));
    assert!(says(150.0, 25.0));
    assert!(!says(140.0, 5.0));
    assert!(!says(79.0, 5.0));
}

#[test]
fn a_turn_close_behind_another_is_told_with_it() {
    /// A right turn at 1000 m and then a left one, `apart` meters after the first is done.
    fn device(apart: f64) -> Device {
        let z = 10.0 + apart;
        let line = [
            [0.0, 0.0],
            [1000.0, 0.0],
            [1010.0, 10.0],
            [1010.0, z],
            [1020.0, z + 10.0],
            [2000.0, z + 10.0],
        ];
        let corners = vec![junction(1, 2, 90.0), junction(3, 4, -90.0)];
        Device::on(&update(&line, corners))
    }
    let left = then(TurnKind::Left);
    let mut near = device(50.0);
    let heard = near.heard((100..=1000).step_by(10));
    let said: Vec<_> = heard.iter().map(|h| (h.1.in_meters, h.1.then)).collect();
    assert_eq!(said, [(Some(300), left), (None, left)]);
    assert_eq!(near.at(1010.0, 30.0).0.then, None, "the arrival is none");
    assert_eq!(near.at(1010.0, 30.0).0.turn, TurnKind::Left);

    let mut near = device(50.0);
    let shown = [400.0, 500.0, 1000.0].map(|x| near.at(x, 0.0).0.then);
    assert_eq!(shown, [None, left, left]);
    assert_eq!(device(150.0).at(950.0, 0.0).0.then, None);
}

fn lane(used: bool, ways: &[LaneWay]) -> RouteLane {
    RouteLane {
        ways: ways.to_vec(),
        used,
    }
}

fn row(point: u32, lanes: &[RouteLane]) -> RouteLanes {
    RouteLanes {
        point,
        lanes: lanes.to_vec(),
    }
}

/// Two lanes that go on and one that leaves to the right.
fn exit_on_the_right() -> [RouteLane; 3] {
    let on = lane(true, &[LaneWay::Through]);
    [on.clone(), on, lane(false, &[LaneWay::SlightRight])]
}

fn turn_left() -> [RouteLane; 3] {
    let on = lane(false, &[LaneWay::Through]);
    [lane(true, &[LaneWay::Left]), on.clone(), on]
}

fn left_two() -> [RouteLane; 3] {
    let on = lane(true, &[LaneWay::Through]);
    [on.clone(), on, lane(false, &[LaneWay::Right])]
}

fn on_the_left(count: u8) -> Option<LaneChoice> {
    Some(LaneChoice {
        side: LaneSide::Left,
        count,
    })
}

/// East, past an exit at 1000 m and over a crossing at 2000 m, and left at 3000 m through two junctions 20 m apart.
fn with_lanes() -> RouteUpdate {
    let line = [
        [0.0, 0.0],
        [1000.0, 0.0],
        [2000.0, 0.0],
        [3000.0, 0.0],
        [3010.0, 0.0],
        [3030.0, 0.0],
        [3040.0, -10.0],
        [3040.0, -900.0],
    ];
    RouteUpdate {
        forks: vec![fork(2, ForkSide::Straight)],
        lanes: vec![
            row(1, &exit_on_the_right()),
            row(2, &left_two()),
            row(3, &left_two()),
            row(5, &turn_left()),
        ],
        ..update(&line, vec![junction(3, 6, -90.0)])
    }
}

#[test]
fn lanes_are_shown_with_the_turn_the_crossing_and_the_exit_passed_they_belong_to() {
    let mut device = Device::on(&with_lanes());
    let mut shown = |x: f64, turn: TurnKind, distance_m: f32, lanes: &[RouteLane]| {
        let guidance = device.at(x, 0.0).0;
        assert_eq!((guidance.turn, guidance.distance_m), (turn, distance_m));
        assert_eq!(guidance.lanes, lanes, "at {x}");
        assert_eq!(guidance.lane_choice, choice(lanes), "at {x}");
    };
    shown(650.0, TurnKind::Left, 2350.0, &[]);
    shown(750.0, TurnKind::Straight, 250.0, &exit_on_the_right());
    shown(1100.0, TurnKind::Left, 1900.0, &[]);
    shown(1800.0, TurnKind::Straight, 200.0, &left_two());
    shown(2400.0, TurnKind::Left, 600.0, &[]);
    // Of the two junctions the turn is made of, the lanes that show the turn.
    shown(2550.0, TurnKind::Left, 450.0, &turn_left());
}

#[test]
fn lanes_are_said_once_for_a_turn_and_a_crossing_and_not_at_an_exit_passed() {
    let heard = Device::on(&with_lanes()).heard((0..=2990).step_by(10));
    let said: Vec<_> = (heard.iter())
        .map(|(_, cue)| (cue.turn, cue.in_meters, cue.lanes))
        .collect();
    assert_eq!(
        said,
        [
            (TurnKind::Straight, Some(300), on_the_left(2)),
            (TurnKind::Straight, None, None),
            (TurnKind::Left, Some(300), on_the_left(1)),
            (TurnKind::Left, None, None),
        ]
    );
}

#[test]
fn a_turn_on_a_short_road_names_its_lanes_in_the_one_announcement_it_has() {
    let line = [[0.0, 0.0], [200.0, 0.0], [210.0, -10.0], [210.0, -600.0]];
    let route = RouteUpdate {
        lanes: vec![row(1, &turn_left())],
        ..update(&line, vec![junction(1, 2, -90.0)])
    };
    let said = Device::on(&route).at(130.0, 0.0).1.unwrap();
    assert_eq!(said.lanes, on_the_left(1));
}

#[test]
fn lanes_that_only_bear_to_one_side_say_so_and_those_that_do_not_fit_do_no_harm() {
    let right = [
        lane(false, &[LaneWay::SlightLeft]),
        lane(true, &[LaneWay::SlightRight]),
    ];
    let route = RouteUpdate {
        lanes: vec![
            row(1, &right),
            row(9, &right),
            row(2, &[lane(false, &[LaneWay::Left])]),
        ],
        ..update(&[[0.0, 0.0], [1000.0, 0.0], [3000.0, 0.0]], Vec::new())
    };
    let (shown, said) = Device::on(&route).at(900.0, 0.0);
    assert_eq!(shown.turn, TurnKind::KeepRight);
    assert_eq!(shown.lanes, right);
    assert_eq!(said, None);
}

#[test]
fn lanes_are_named_by_the_side_they_are_on_when_they_lie_together() {
    let named = |used: &[bool]| {
        let lanes: Vec<_> = (used.iter())
            .map(|used| lane(*used, &[LaneWay::Through]))
            .collect();
        choice(&lanes).map(|choice| (choice.side, choice.count))
    };
    let (yes, no) = (true, false);
    assert_eq!(named(&[yes, yes, no]), Some((LaneSide::Left, 2)));
    assert_eq!(named(&[no, no, yes]), Some((LaneSide::Right, 1)));
    assert_eq!(named(&[no, yes, yes, no]), Some((LaneSide::Middle, 2)));
    assert_eq!(named(&[no, yes, no]), Some((LaneSide::Middle, 1)));
    // Either of two could be the middle one.
    assert_eq!(named(&[no, yes, no, no]), None);
    assert_eq!(named(&[no, no, yes, no]), None);
    assert_eq!(named(&[yes, no, yes]), None);
    assert_eq!(named(&[yes, yes]), None);
    assert_eq!(named(&[no, no]), None);
    assert_eq!(named(&[]), None);
}

/// Out of a gate at the origin and left onto a road, 500 m along it, and right into another gate, both turns inside
/// the first and last 20 m.
fn gates() -> RouteUpdate {
    let line = [
        [0.0, 0.0],
        [0.0, -10.0],
        [-10.0, -20.0],
        [-20.0, -20.0],
        [-480.0, -20.0],
        [-490.0, -20.0],
        [-500.0, -30.0],
        [-500.0, -40.0],
    ];
    update(&line, vec![junction(0, 3, -90.0), junction(4, 7, 90.0)])
}

#[test]
fn the_turns_out_of_a_gate_and_into_one_are_told_though_the_route_begins_and_ends_with_them() {
    let named = [TurnKind::Left, TurnKind::Right, TurnKind::Arrive];
    assert_eq!(turns(&gates()), named);
    near(built(&gates()).maneuvers[0].at_m, 0.0, 0.0);
}

#[test]
fn a_truck_in_a_yard_is_told_the_turn_at_the_gate_with_the_way_there() {
    let mut device = Device::on(&gates());
    let (inside, said) = device.at(0.0, 45.0);
    assert_eq!((inside.turn, inside.distance_m), (TurnKind::Left, 45.0));
    // Said at once, with no distance, and once.
    assert_eq!(words(&said.unwrap()), (TurnKind::Left, 0, None));
    assert_eq!(device.at(0.0, 20.0).1, None);
    assert_eq!(device.at(-100.0, -20.0).0.turn, TurnKind::Right);
}

/// Out of a gate at the origin to a road north of the yard, right onto it and right again down past the fence, 150 m
/// east of the gate.
fn past_the_fence(revision: u64) -> RouteUpdate {
    let line = [
        [0.0, 0.0],
        [0.0, -20.0],
        [10.0, -30.0],
        [140.0, -30.0],
        [150.0, -20.0],
        [150.0, 400.0],
    ];
    let corners = vec![junction(1, 2, 90.0), junction(3, 4, 90.0)];
    RouteUpdate {
        revision,
        ..update(&line, corners)
    }
}

#[test]
fn a_truck_deep_in_a_yard_is_guided_to_the_gate_and_not_from_the_road_beyond_the_fence() {
    let mut device = Device::on(&past_the_fence(1));
    let mut heard = Vec::new();
    let mut at = |x: f64, z: f64| {
        let (guidance, said) = device.at(x, z);
        heard.extend(said.map(|cue| words(&cue)));
        (guidance.turn, f64::from(guidance.distance_m))
    };
    let (turn, distance) = at(-100.0, 200.0);
    assert_eq!(turn, TurnKind::Right);
    // To the gate, and 20 m on to the junction.
    near(distance, 100_f64.hypot(200.0) + 20.0, 1.0);
    // 25 m from the road beyond the fence, 160 m from the gate.
    near(at(125.0, 100.0).1, 125_f64.hypot(100.0) + 20.0, 1.0);
    at(0.0, 30.0);
    // On the route it is followed as ever: to the second turn, and to the arrival.
    near(at(100.0, -30.0).1, 40.0, 0.1);
    assert_eq!(at(150.0, 100.0).0, TurnKind::Arrive);
    // Once, when it is near.
    assert_eq!(heard[0], (TurnKind::Right, 0, None));
    assert_eq!(heard.len(), 3, "and one each for the others: {heard:?}");
}

#[test]
fn the_same_route_sent_again_before_the_truck_is_on_it_is_not_said_twice() {
    let mut device = Device::on(&past_the_fence(1));
    assert!(device.at(0.0, 40.0).1.is_some());
    device.session.set_route(&RouteUpdate::idle(2));
    device.session.set_route(&past_the_fence(3));
    assert_eq!(device.at(0.0, 35.0).1, None);
    // Another route is.
    device.session.set_route(&RouteUpdate {
        revision: 4,
        ..gates()
    });
    assert!(device.at(0.0, 35.0).1.is_some());
}

#[test]
fn a_truck_that_goes_elsewhere_than_to_the_route_is_not_guided() {
    let mut device = Device::on(&past_the_fence(1));
    device.at(-100.0, 0.0);
    // More than 45 m farther than it was.
    assert_eq!(device.try_at([-150.0, 0.0], SLOW).0, None);
    // One that is far from where the route begins is somewhere along it, or not on it.
    let mut far = Device::on(&past_the_fence(1));
    assert_eq!(far.try_at([-600.0, 0.0], SLOW).0, None);
}

#[test]
fn a_turn_is_taken_where_the_pc_says_the_junction_is() {
    let route = update(&CORNER, vec![junction(1, 2, 90.0)]);
    assert_eq!(turns(&route), [TurnKind::Right, TurnKind::Arrive]);
    near(built(&route).maneuvers[0].at_m, 890.0, 0.5);
}

#[test]
fn a_bend_that_is_no_junction_is_no_turn() {
    assert_eq!(turns(&update(&CORNER, Vec::new())), [TurnKind::Arrive]);
}

#[test]
fn a_junction_the_pc_gives_no_bend_is_not_a_turn() {
    let route = update(&CORNER, vec![junction(1, 2, None)]);
    assert_eq!(turns(&route), [TurnKind::Arrive]);
}

#[test]
fn how_a_turn_goes_is_as_the_pc_says_and_not_as_the_thinned_line_does() {
    let turn = |degrees: f64| turns(&update(&CORNER, vec![junction(1, 2, degrees)]))[0];
    assert_eq!(turn(-31.0), TurnKind::SlightLeft);
    assert_eq!(turn(120.0), TurnKind::SharpRight);
    assert_eq!(turn(-175.0), TurnKind::UTurn);
}

#[test]
fn a_roundabout_is_one_maneuver_with_its_exit_and_the_voice_names_the_exit() {
    let line = [[-900.0, 0.0], [-20.0, 0.0], [20.0, 0.0], [600.0, 0.0]];
    let route = update(&line, vec![roundabout(1, 2, 2)]);
    assert_eq!(turns(&route), [TurnKind::Roundabout, TurnKind::Arrive]);
    assert_eq!(built(&route).maneuvers[0].exit, 2);
    let mut device = Device::on(&route);
    let heard = device.heard((-900..-30).step_by(10));
    assert_eq!(words(&heard[0].1), (TurnKind::Roundabout, 2, Some(300)));
    assert_eq!(device.at(-40.0, 0.0).0.exit, 2);
}

#[test]
fn a_roundabout_shows_and_names_the_lanes_it_is_entered_by() {
    let line = [
        [-900.0, 0.0],
        [-20.0, 0.0],
        [20.0, 0.0],
        [50.0, 0.0],
        [600.0, 0.0],
    ];
    // Those of a junction right behind it are not for the roundabout.
    let behind = row(3, &exit_on_the_right());
    let with = |lanes: Vec<RouteLanes>| RouteUpdate {
        lanes,
        ..update(&line, vec![roundabout(1, 2, 3)])
    };
    let route = with(vec![row(1, &turn_left()), behind.clone()]);
    assert_eq!(built(&route).maneuvers[0].lanes, turn_left());
    assert_eq!(built(&with(vec![behind])).maneuvers[0].lanes, []);
    let mut device = Device::on(&route);
    let heard = device.heard((-900..=-30).step_by(10));
    let lanes: Vec<_> = heard.iter().map(|h| h.1.lanes).collect();
    assert_eq!(lanes, [on_the_left(1), None]);
    assert_eq!(device.at(-30.0, 0.0).0.lanes, turn_left());
}

#[test]
fn a_roundabout_stays_next_until_the_truck_is_off_it() {
    // Entered at 500 m and left at 600 m, with a turn 200 m behind it.
    let line = [
        [0.0, 0.0],
        [500.0, 0.0],
        [600.0, 0.0],
        [800.0, 0.0],
        [830.0, 30.0],
        [830.0, 600.0],
    ];
    let mut device = Device::on(&update(
        &line,
        vec![roundabout(1, 2, 2), junction(3, 4, 90.0)],
    ));
    let mut spoken = Vec::new();
    let mut seen = Vec::new();
    for x in (450..=620).step_by(10) {
        let (now, said) = device.at(f64::from(x), 0.0);
        spoken.extend(said.map(|cue| (x, cue.turn)));
        if [450, 500, 510, 600, 610].contains(&x) {
            seen.push((now.turn, now.exit, now.distance_m.round() as i32));
        }
    }
    assert_eq!(
        seen,
        [
            (TurnKind::Roundabout, 2, 50),
            (TurnKind::Roundabout, 2, 0),
            // On it the way to the exit.
            (TurnKind::Roundabout, 2, 90),
            (TurnKind::Roundabout, 2, 0),
            (TurnKind::Right, 0, 190),
        ]
    );
    spoken.retain(|(x, _)| *x <= 600);
    assert_eq!(spoken, [(450, TurnKind::Roundabout)], "nothing on it");
    // A route that ends right behind a roundabout still comes to its end.
    let short = [line[0], line[1], line[2], [610.0, 0.0]];
    device.session.set_route(&RouteUpdate {
        revision: 99,
        ..update(&short, vec![roundabout(1, 2, 0)])
    });
    assert_eq!(device.shows(609.0).0, TurnKind::Arrive);
}

/// A roundabout entered at 500 m, that the route turns off at `off` meters.
fn turned_off_at(off: f64) -> RouteUpdate {
    let line = [
        [0.0, 0.0],
        [500.0, 0.0],
        [off, 0.0],
        [620.0, 0.0],
        [1500.0, 0.0],
    ];
    let on_it = RouteStretch {
        off_point: Some(2),
        ..roundabout(1, 3, 2)
    };
    update(&line, vec![on_it])
}

#[test]
fn on_a_roundabout_the_driver_is_told_once_right_before_its_exit_to_leave() {
    let told_to_leave = |off: f64, speed: f32| -> Vec<i32> {
        let mut device = Device::on(&turned_off_at(off));
        let leaves = |x: &i32| {
            let said = device.at_speed(f64::from(*x), 0.0, speed).1;
            said.is_some_and(|cue| cue.leave_now)
        };
        (0..=1000).filter(leaves).collect()
    };
    assert_eq!(told_to_leave(600.0, 8.0), [584], "2 s before it");
    assert_eq!(told_to_leave(600.0, 0.0), [588], "never nearer than 12 m");
    assert_eq!(told_to_leave(600.0, 30.0), [575], "nor farther than 25 m");
    let soon = told_to_leave(520.0, 8.0);
    assert!(soon.is_empty(), "left as soon as it is entered: {soon:?}");
}

#[test]
fn a_device_that_joins_on_a_roundabout_hears_nothing_of_it_after_the_word_to_leave() {
    let heard = Device::on(&turned_off_at(600.0)).heard(590..=620);
    let leave: Vec<bool> = heard.iter().map(|h| h.1.leave_now).collect();
    assert_eq!(leave, [true]);
}

#[test]
fn a_junction_stays_next_until_the_truck_is_through_it() {
    // A turn of 45 degrees over 40 m, seen on the part of it that still runs east; then a crossing gone straight over
    // and a split, each a junction of 40 m; and an interchange of 300 m, of which only the beginning counts.
    let line = [
        [0.0, 0.0],
        [500.0, 0.0],
        [530.0, 0.0],
        [540.0, 10.0],
        [900.0, 370.0],
    ];
    let mut device = Device::on(&update(&line, vec![junction(1, 3, 45.0)]));
    assert_eq!(device.shows(490.0), (TurnKind::SlightRight, 10.0));
    assert_eq!(device.shows(530.0), (TurnKind::SlightRight, 0.0));

    let line = [0.0, 500.0, 540.0, 800.0, 1100.0, 2000.0].map(|x| [x, 0.0]);
    for (side, named) in [
        (ForkSide::Straight, TurnKind::Straight),
        (ForkSide::Left, TurnKind::KeepLeft),
    ] {
        let mut device = Device::on(&RouteUpdate {
            forks: vec![fork(1, side), fork(3, side)],
            ..update(&line, vec![junction(1, 2, None), junction(3, 4, None)])
        });
        assert_eq!(device.shows(540.0), (named, 0.0));
        assert_eq!(device.shows(550.0), (named, 250.0), "the next one");
        assert_eq!(device.shows(860.0), (named, 0.0));
        // Not to the end of the interchange.
        assert_eq!(device.shows(870.0), (TurnKind::Arrive, 1130.0));
    }
}

#[test]
fn of_the_arrows_of_a_roundabout_the_one_the_route_takes_is_known() {
    use LaneWay::{Left, Right, SharpLeft, Through};
    let every = [
        lane(false, &[Left]),
        lane(true, &[SharpLeft, Left, Through]),
        lane(true, &[Left, Through, Right]),
    ];
    let arrow = |degrees: f64, lanes: &[RouteLane]| {
        let line = [[-900.0, 0.0], [-20.0, 0.0], [20.0, 0.0], [600.0, 0.0]];
        let bent = RouteStretch {
            bend_rad: Some(degrees.to_radians() as f32),
            ..roundabout(1, 2, 2)
        };
        let route = RouteUpdate {
            lanes: vec![row(1, lanes)],
            ..update(&line, vec![bent])
        };
        Device::on(&route).at(-200.0, 0.0).0.arrow
    };
    assert_eq!(arrow(-90.0, &every), Some(Left));
    assert_eq!(arrow(0.0, &every), Some(Through));
    // A road that bends as much as a slight turn, where there is no such arrow; and one to the right, which only one
    // of the lanes to use has.
    assert_eq!(arrow(-34.0, &every), Some(Through));
    assert_eq!(arrow(90.0, &every), Some(Through));
    assert_eq!(arrow(0.0, &[]), None);
}

#[test]
fn a_turn_round_is_a_maneuver_and_so_is_boarding_a_ferry_or_train() {
    let line = [-900.0, -100.0, -99.9, 100.0, 600.0].map(|x| [x, 0.0]);
    let first = |stretches: Vec<RouteStretch>| {
        let turns = turns(&update(&line, stretches));
        assert_eq!(turns[1..], [TurnKind::Arrive]);
        turns[0]
    };
    let round = stretch(StretchKind::UTurn, 1, 2);
    assert_eq!(first(vec![round]), TurnKind::UTurn);
    assert_eq!(first(vec![sea(1, 3, Some(false))]), TurnKind::Ferry);
    assert_eq!(first(vec![sea(1, 3, Some(true))]), TurnKind::Train);
    assert_eq!(first(vec![sea(1, 3, None)]), TurnKind::Crossing);
    // Two lines end to end are one passage: it is announced once, by the one that is boarded.
    let twice = vec![sea(1, 2, Some(false)), sea(2, 3, Some(true))];
    assert_eq!(first(twice), TurnKind::Ferry);
}

#[test]
fn boarding_a_ferry_stays_next_until_the_truck_is_over() {
    // 500 m of road, a pier of 100 m and 50 km of sea in one line, then a left turn 200 m after landing.
    let line = [
        [0.0, 0.0],
        [500.0, 0.0],
        [600.0, 0.0],
        [50_600.0, 0.0],
        [50_800.0, 0.0],
        [50_810.0, -10.0],
        [50_810.0, -900.0],
    ];
    let stretches = vec![sea(1, 3, Some(false)), junction(4, 5, -90.0)];
    let mut device = Device::on(&update(&line, stretches));
    assert_eq!(device.shows(400.0), (TurnKind::Ferry, 100.0));
    for x in [505.0, 550.0, 600.0] {
        assert_eq!(device.shows(x), (TurnKind::Ferry, 0.0), "on the pier");
    }
    let (landed, said) = device.at(50_600.0, 0.0);
    assert_eq!((landed.turn, landed.distance_m), (TurnKind::Left, 200.0));
    // The turn is 200 m from the ship: a cue of 300 m would not be true.
    assert_eq!(said.and_then(|cue| cue.in_meters), None);
}

#[test]
fn a_route_from_the_terminal_begins_with_the_ferry() {
    let line = [[0.0, 0.0], [50_000.0, 0.0], [51_000.0, 0.0]];
    let mut device = Device::on(&update(&line, vec![sea(0, 1, Some(false))]));
    assert_eq!(device.shows(0.0).0, TurnKind::Ferry);
}

#[test]
fn a_stretch_whose_points_are_not_on_the_line_is_ignored_not_a_crash() {
    let bad = vec![
        junction(2, 1, 90.0),
        junction(7, 9, 90.0),
        roundabout(0, 99, 1),
    ];
    assert_eq!(turns(&update(&CORNER, bad)), [TurnKind::Arrive]);
}

#[test]
fn the_session_follows_the_truck_and_says_what_comes_next() {
    let points = road([-900.0, 0.0], &[(90.0, 900.0), (180.0, 600.0)]);
    let mut device = Device::on(&along(&points));
    let east = (-90..-2).map(|i| [f64::from(i) * 10.0, 0.0]);
    let south = (0..59).map(|i| [0.0, f64::from(i) * 10.0]);
    let mut seen: Vec<(TurnKind, f32)> = Vec::new();
    let mut heard: Vec<Said> = Vec::new();
    for [x, z] in east.chain(south) {
        let (guidance, said) = device.at(x, z);
        seen.push((guidance.turn, guidance.distance_m));
        heard.extend(said.map(|cue| words(&cue)));
    }
    assert_eq!(seen[0].0, TurnKind::Right);
    near(f64::from(seen[0].1), 880.0, 1.0);
    let corner = seen.iter().position(|s| s.0 == TurnKind::Arrive).unwrap();
    let (to_turn, after) = seen.split_at(corner);
    assert!(to_turn.windows(2).all(|s| s[1].1 <= s[0].1 + 1.0));
    // After the corner the arrival is what is next.
    assert!(after.iter().all(|s| s.0 == TurnKind::Arrive));
    assert!(after.last().unwrap().1 < 60.0);
    // Each is said once.
    assert_eq!(
        heard,
        [
            (TurnKind::Right, 0, Some(300)),
            (TurnKind::Right, 0, None),
            (TurnKind::Arrive, 0, Some(300)),
            (TurnKind::Arrive, 0, None),
        ]
    );
}

fn via(point: Option<u32>) -> RouteVia {
    RouteVia {
        id: 1,
        x: 1000.0,
        z: 4.0,
        label: None,
        kind: None,
        point,
    }
}

#[test]
fn a_route_by_way_of_a_stop_is_guided_to_the_stop_and_not_along_the_way_back() {
    // East to the stop, and back west over the same road.
    let line = [0.0, 400.0, 1000.0, 400.0, -500.0].map(|x| [x, 0.0]);
    let whole = RouteUpdate {
        forks: vec![fork(1, ForkSide::Left), fork(3, ForkSide::Right)],
        lights: vec![1, 3],
        lanes: [1, 2, 3].map(|i| row(i, &exit_on_the_right())).to_vec(),
        vias: vec![via(Some(2))],
        ..update(&line, Vec::new())
    };
    let leg = to_first_via(&whole);
    assert_eq!(leg.line.len(), 6);
    assert_eq!(leg.lights, [1]);
    // At the stop the way on is another route.
    assert_eq!(leg.lanes, [row(1, &exit_on_the_right())]);
    assert_eq!(leg.forks, [fork(1, ForkSide::Left)]);
    // The stop is what is next.
    assert_eq!(Device::on(&whole).shows(700.0), (TurnKind::Arrive, 300.0));
}

#[test]
fn a_route_without_a_reachable_stop_is_guided_whole() {
    let route = update(&[[0.0, 0.0], [1000.0, 0.0]], Vec::new());
    assert!(matches!(to_first_via(&route), Cow::Borrowed(_)));
    for point in [None, Some(0), Some(2), Some(u32::MAX)] {
        let odd = RouteUpdate {
            vias: vec![via(point)],
            ..route.clone()
        };
        assert!(matches!(to_first_via(&odd), Cow::Borrowed(_)), "{point:?}");
    }
}

#[test]
fn the_session_is_quiet_while_the_truck_is_off_the_route_and_starts_again_on_a_new_one() {
    let first = along(&road([-900.0, 0.0], &[(90.0, 900.0), (180.0, 600.0)]));
    let mut device = Device::on(&first);
    near(f64::from(device.shows(-880.0).1), 860.0, 1.0);
    // The same revision again leaves it where it is.
    device.session.set_route(&first);
    assert_eq!(device.shows(-880.0).0, TurnKind::Right);
    assert_eq!(device.try_at([-880.0, 400.0], SLOW).0, None, "400 m off");
    // A new route from the truck: its own start.
    device.session.set_route(&RouteUpdate {
        revision: 2,
        ..along(&road([-880.0, 400.0], &[(90.0, 300.0)]))
    });
    let guidance = device.at(-870.0, 400.0).0;
    assert_eq!((guidance.turn, guidance.revision), (TurnKind::Arrive, 2));
    near(f64::from(guidance.distance_m), 290.0, 1.0);
    device.session.set_route(&RouteUpdate::idle(3));
    assert_eq!(device.try_at([-870.0, 400.0], SLOW).0, None);
}

// ---- how announcements are held, for a device that does not get every snapshot ----

/// The turns of the announcements that hold with the truck at `x`.
fn held(session: &mut GuidanceSession, x: f64) -> Vec<(TurnKind, Option<u32>)> {
    let guidance = session.observe([x, 0.0], Some(SLOW));
    let cues = guidance.map(|g| g.cues).unwrap_or_default();
    assert!(cues.windows(2).all(|c| c[0].sequence < c[1].sequence));
    cues.iter().map(|cue| (cue.turn, cue.in_meters)).collect()
}

#[test]
fn an_announcement_holds_until_another_of_the_same_turn_or_the_turn_is_passed() {
    let mut session = GuidanceSession::default();
    session.set_route(&crossing_and_turn());
    let straight = |meters| (TurnKind::Straight, meters);
    let left = |meters| (TurnKind::Left, meters);
    assert_eq!(held(&mut session, 690.0), []);
    assert_eq!(held(&mut session, 700.0), [straight(Some(300))]);
    assert_eq!(held(&mut session, 800.0), [straight(Some(300))]);
    assert_eq!(held(&mut session, 920.0), [straight(None)]);
    // The one of the turn comes with the next snapshot, and does not push out that of the crossing.
    let both = [straight(None), left(Some(300))];
    assert_eq!(held(&mut session, 921.0), both);
    assert_eq!(held(&mut session, 1004.0), both);
    assert_eq!(held(&mut session, 1006.0), [left(Some(300))]);
    assert_eq!(held(&mut session, 1140.0), [left(None)]);
}

#[test]
fn the_word_to_leave_a_roundabout_holds_only_until_the_way_off() {
    let mut session = GuidanceSession::default();
    session.set_route(&turned_off_at(600.0));
    held(&mut session, 480.0);
    let leaves = |session: &mut GuidanceSession, x: f64| {
        let guidance = session.observe([x, 0.0], Some(SLOW)).unwrap();
        (guidance.cues.iter()).any(|cue| cue.leave_now)
    };
    assert!(!leaves(&mut session, 570.0));
    assert!(leaves(&mut session, 585.0));
    assert!(leaves(&mut session, 599.0));
    assert!(!leaves(&mut session, 601.0));
}

#[test]
fn nothing_that_was_said_is_held_once_the_truck_is_off_the_route() {
    let mut session = GuidanceSession::default();
    session.set_route(&crossing_and_turn());
    assert_eq!(held(&mut session, 700.0).len(), 1);
    assert_eq!(session.observe([700.0, 400.0], Some(SLOW)), None);
    // Back on it, it is not said again.
    assert_eq!(held(&mut session, 710.0), []);
    assert_eq!(session.observe([f64::NAN, 0.0], None), None);
}
