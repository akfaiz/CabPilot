//! The route as one to guide along: where on it there is something to do, and where along it a truck is.

use std::borrow::Cow;

use cabpilot_protocol::messages::{
    ForkSide, LaneWay, RouteFork, RouteLane, RouteStatus, RouteStretch, RouteUpdate, StretchKind,
    TurnKind,
};

use super::lanes::{LaneRow, arrow_for};

/// A truck farther than this from the route is off it.
const ON_ROUTE_M: f64 = 60.0;
const LOOK_BACK_M: f64 = 50.0;
const LOOK_AHEAD_M: f64 = 400.0;

/// Two routes whose ends and lengths differ by no more than this are the same.
const SAME_M: f64 = 1.0;

/// A split this close to a turn is not announced beside it.
const MIN_BETWEEN_TURNS_M: f64 = 60.0;

/// A crossing gone straight over this close before a maneuver is not announced: the driver has to get ready for that.
const STRAIGHT_BEFORE_TURN_M: f64 = 100.0;

/// Two things the route names at one place are no farther apart than this.
const SAME_PLACE_M: f64 = 5.0;

/// Two ferry or train lines this close are one passage.
const SAME_PASSAGE_M: f64 = 30.0;

/// A crossing reaches no farther than this.
const CROSSING_M: f64 = 60.0;

/// What ends this close to the end of the route is through before it: the arrival still comes next.
const BEFORE_ARRIVAL_M: f64 = 30.0;

/// No split, crossing or place to turn round is announced this close to the start or to the end.
const FROM_ENDS_M: f64 = 20.0;

/// Whether something else carries the truck from here.
pub(super) fn boards(turn: TurnKind) -> bool {
    matches!(turn, TurnKind::Ferry | TurnKind::Train | TurnKind::Crossing)
}

/// The turn for a change of direction of `degrees`, positive to the right (clockwise).
pub(super) fn turn_of(degrees: f64) -> TurnKind {
    let right = degrees > 0.0;
    match degrees.abs() {
        size if size >= 160.0 => TurnKind::UTurn,
        size if size >= 110.0 && right => TurnKind::SharpRight,
        size if size >= 110.0 => TurnKind::SharpLeft,
        size if size >= 60.0 && right => TurnKind::Right,
        size if size >= 60.0 => TurnKind::Left,
        _ if right => TurnKind::SlightRight,
        _ => TurnKind::SlightLeft,
    }
}

/// Something to do `at_m` meters along the route: a turn, or the arrival at its end.
#[derive(Clone, Debug)]
pub(super) struct Maneuver {
    pub(super) at_m: f64,
    pub(super) turn: TurnKind,
    /// For a roundabout, the exit to take (1 is the first after the entry); 0 when not known.
    pub(super) exit: u8,
    /// Where it is done: for a ferry or train over the water, as the way to the ship is part of its line, and for a
    /// junction or roundabout where the truck is through it.
    pub(super) done_m: f64,
    /// Where the road goes on.
    pub(super) end_m: f64,
    /// Those to choose from, from left to right; none when any will do or it is not known.
    pub(super) lanes: Vec<RouteLane>,
    /// The one of their arrows that shows the way through a roundabout, which `turn` does not say.
    pub(super) arrow: Option<LaneWay>,
    /// Where the route turns off a roundabout, when known.
    pub(super) off_m: Option<f64>,
    /// How far the road turns over a roundabout, positive to the right.
    degrees: Option<f64>,
}

impl Maneuver {
    fn at(at_m: f64, turn: TurnKind) -> Self {
        Self {
            at_m,
            turn,
            exit: 0,
            done_m: at_m,
            end_m: at_m,
            lanes: Vec::new(),
            arrow: None,
            off_m: None,
            degrees: None,
        }
    }

    /// As [`Maneuver::at`], with the truck through it at `through_m`.
    fn through(at_m: f64, turn: TurnKind, through_m: f64) -> Self {
        Self {
            done_m: through_m,
            end_m: through_m,
            ..Self::at(at_m, turn)
        }
    }

    fn with_lanes(mut self, lanes: Vec<RouteLane>) -> Self {
        self.arrow = self.degrees.and_then(|degrees| arrow_for(degrees, &lanes));
        self.lanes = lanes;
        self
    }
}

/// A crossing to go straight on over, or (not `said`) a place where only the lane matters, as beside a motorway
/// exit: that is shown and not said.
#[derive(Clone, Debug)]
pub(super) struct Straight {
    pub(super) at_m: f64,
    /// Where the truck is through it.
    pub(super) done_m: f64,
    pub(super) turn: TurnKind,
    pub(super) lanes: Vec<RouteLane>,
    pub(super) said: bool,
}

/// Where a route begins and ends, and how long it is.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ends {
    first: [f64; 2],
    last: [f64; 2],
    total_m: f64,
}

impl Ends {
    /// Whether both lead from the same place to the same place over the same length.
    pub(super) fn are_as(&self, other: &Self) -> bool {
        (self.total_m - other.total_m).abs() <= SAME_M
            && apart(self.first, other.first) <= SAME_M
            && apart(self.last, other.last) <= SAME_M
    }
}

fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The line of a route, in game meters (x east, z south).
#[derive(Debug)]
struct Line {
    points: Vec<[f64; 2]>,
    /// Meters along the route at each point.
    along: Vec<f64>,
}

impl Line {
    /// `None` for a line with no length.
    fn new(sent: &[f32]) -> Option<Self> {
        let points: Vec<[f64; 2]> = sent
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| p.map(f64::from))
            .collect();
        let mut along = vec![0.0];
        let mut total = 0.0;
        for pair in points.windows(2) {
            total += apart(pair[0], pair[1]);
            along.push(total);
        }
        (points.len() >= 2 && total.is_finite() && total >= 1.0).then_some(Self { points, along })
    }

    fn total_m(&self) -> f64 {
        self.along[self.along.len() - 1]
    }

    /// Meters along the route at point `i`, if there is one.
    fn at(&self, i: u32) -> Option<f64> {
        self.along.get(i as usize).copied()
    }

    /// The segment (its first point) that `s` meters along the route falls on.
    fn segment_at(&self, s: f64) -> usize {
        let after = self.along.partition_point(|along| *along <= s);
        after.saturating_sub(1).min(self.along.len() - 2)
    }

    /// The nearest point of the route between `from` and `to` meters: how far along it is, and how far away.
    fn closest(&self, here: [f64; 2], from: f64, to: f64) -> Option<(f64, f64)> {
        let mut best: Option<(f64, f64)> = None;
        for i in self.segment_at(from)..self.along.len() - 1 {
            if self.along[i] > to {
                break;
            }
            let [x, z] = self.points[i];
            let (dx, dz) = (self.points[i + 1][0] - x, self.points[i + 1][1] - z);
            let len2 = dx * dx + dz * dz;
            let t = if len2 < 1e-9 {
                0.0
            } else {
                (((here[0] - x) * dx + (here[1] - z) * dz) / len2).clamp(0.0, 1.0)
            };
            let off = apart(here, [x + t * dx, z + t * dz]);
            if best.is_none_or(|(_, nearest)| off < nearest) {
                let along = self.along[i] + t * (self.along[i + 1] - self.along[i]);
                best = Some((along, off));
            }
        }
        best
    }

    /// Where the truck is through what lies between `from` and `to`.
    fn through(&self, from: f64, to: f64) -> f64 {
        from.max(to.min(self.total_m() - BEFORE_ARRIVAL_M))
    }

    /// Where a stretch begins and ends; `None` where its points are not on the line.
    fn span(&self, stretch: &RouteStretch) -> Option<(f64, f64)> {
        if stretch.first_point > stretch.last_point {
            return None;
        }
        Some((self.at(stretch.first_point)?, self.at(stretch.last_point)?))
    }

    /// Where the truck is through the junction of `stretches` that `at` is in, or `at` itself where there is none. Of
    /// an interchange built as one junction only the beginning counts: what comes next is to be seen in time.
    fn through_junction(&self, stretches: &[RouteStretch], at: f64) -> f64 {
        let end = stretches
            .iter()
            .filter(|s| s.kind == StretchKind::Junction)
            .filter_map(|s| self.span(s))
            .find(|(first, last)| *first <= at + SAME_PLACE_M && *last > at);
        end.map_or(at, |(_, last)| self.through(at, last.min(at + CROSSING_M)))
    }
}

/// A route sent to the devices, with what there is to do along it.
#[derive(Debug)]
pub(super) struct FollowedRoute {
    line: Line,
    /// In order along the route; the last is the arrival.
    pub(super) maneuvers: Vec<Maneuver>,
    /// Where the traffic lights are, in meters along the route, in order.
    pub(super) lights_m: Vec<f64>,
    /// Where it goes straight on, in order. None is beside a maneuver.
    pub(super) straights: Vec<Straight>,
}

impl FollowedRoute {
    /// `None` when `route` is not ready or has no length.
    pub(super) fn build(route: &RouteUpdate) -> Option<Self> {
        if route.status != RouteStatus::Ready {
            return None;
        }
        let line = Line::new(&route.line)?;
        let rows: Vec<LaneRow> = route
            .lanes
            .iter()
            .filter(|row| row.lanes.iter().any(|lane| lane.used))
            .filter_map(|row| {
                Some(LaneRow {
                    at_m: line.at(row.point)?,
                    lanes: row.lanes.clone(),
                })
            })
            .collect();
        let turns = with_forks(
            &line,
            at_stretches(&line, &route.stretches),
            &route.forks,
            &route.stretches,
        );
        let mut maneuvers: Vec<Maneuver> = turns
            .into_iter()
            .map(|maneuver| {
                let lanes = lanes_for(&maneuver, &rows);
                maneuver.with_lanes(lanes)
            })
            .collect();
        maneuvers.push(Maneuver::at(line.total_m(), TurnKind::Arrive));
        let mut lights_m: Vec<f64> = route.lights.iter().filter_map(|i| line.at(*i)).collect();
        lights_m.sort_by(f64::total_cmp);
        let straights = straights(&line, &maneuvers, &route.forks, &rows, &route.stretches);
        Some(Self {
            line,
            maneuvers,
            lights_m,
            straights,
        })
    }

    pub(super) fn total_m(&self) -> f64 {
        self.line.total_m()
    }

    pub(super) fn start(&self) -> [f64; 2] {
        self.line.points[0]
    }

    pub(super) fn ends(&self) -> Ends {
        Ends {
            first: self.start(),
            last: self.line.points[self.line.points.len() - 1],
            total_m: self.total_m(),
        }
    }

    /// The crossings the driver is told to go straight on over, in order.
    pub(super) fn said_straights(&self) -> impl Iterator<Item = &Straight> {
        self.straights.iter().filter(|straight| straight.said)
    }

    /// How far along the route a truck at `here` is, or `None` when it is not on the route. With `near`, the place it
    /// was last, only the stretch around that is looked at first: a route that goes out and comes back along the same
    /// road does not make the truck jump to the other pass.
    pub(super) fn locate(&self, here: [f64; 2], near: Option<f64>) -> Option<f64> {
        let on_route = |from: f64, to: f64| {
            let (along, off) = self.line.closest(here, from, to)?;
            (off <= ON_ROUTE_M).then_some(along)
        };
        near.and_then(|near| {
            on_route(
                (near - LOOK_BACK_M).max(0.0),
                (near + LOOK_AHEAD_M).min(self.total_m()),
            )
        })
        .or_else(|| on_route(0.0, self.total_m()))
    }

    /// How far a place is from the line.
    pub(super) fn off_m(&self, here: [f64; 2]) -> f64 {
        let closest = self.line.closest(here, 0.0, self.total_m());
        closest.map_or(f64::MAX, |(_, off)| off)
    }
}

/// The turns of a route, where it names one: a junction it gives a bend, begun where the junction does. A roundabout
/// is one maneuver with its exit, a turn round at the end of a road another, and so is boarding a ferry or train line.
fn at_stretches(line: &Line, stretches: &[RouteStretch]) -> Vec<Maneuver> {
    let mut turns: Vec<Maneuver> = Vec::new();
    for stretch in stretches {
        let Some((from, to)) = line.span(stretch) else {
            continue;
        };
        let degrees =
            (stretch.bend_rad.filter(|rad| rad.is_finite())).map(|rad| f64::from(rad).to_degrees());
        match stretch.kind {
            StretchKind::Roundabout => {
                let on_it = stretch.first_point..=stretch.last_point;
                let off = stretch.off_point.filter(|point| on_it.contains(point));
                turns.push(Maneuver {
                    exit: stretch.exit,
                    off_m: off.and_then(|point| line.at(point)),
                    degrees,
                    ..Maneuver::through(from, TurnKind::Roundabout, line.through(from, to))
                });
            }
            // The turn out of a yard and the one into it are at the very ends, and a route worked out at the terminal
            // begins with the ferry. The place to turn round is not told so near them.
            StretchKind::UTurn => {
                if from >= FROM_ENDS_M && from <= line.total_m() - FROM_ENDS_M {
                    turns.push(Maneuver::at(from, TurnKind::UTurn));
                }
            }
            StretchKind::Junction => {
                if let Some(degrees) = degrees {
                    let through = line.through(from, to.min(from + CROSSING_M));
                    turns.push(Maneuver::through(from, turn_of(degrees), through));
                }
            }
            StretchKind::Line => {
                // Of lines that are one passage the first is the one to board.
                let boarded =
                    turns.pop_if(|last| boards(last.turn) && from - last.end_m <= SAME_PASSAGE_M);
                let kind = match stretch.train {
                    None => TurnKind::Crossing,
                    Some(true) => TurnKind::Train,
                    Some(false) => TurnKind::Ferry,
                };
                let (at, turn) = boarded.map_or((from, kind), |first| (first.at_m, first.turn));
                turns.push(Maneuver {
                    // The game puts the truck from one end to the other, so past the middle of the last line it is over.
                    done_m: (from + to) / 2.0,
                    end_m: to,
                    ..Maneuver::at(at, turn)
                });
            }
        }
    }
    turns
}

/// `turns` with the splits the route names added, in order. A split beside a turn says nothing the turn does not, but
/// an exit says more than a slight turn to its side. Splits are not held against each other: the route names two this
/// close only where the way off of an exit parts again.
fn with_forks(
    line: &Line,
    mut turns: Vec<Maneuver>,
    forks: &[RouteFork],
    stretches: &[RouteStretch],
) -> Vec<Maneuver> {
    let mut splits = Vec::new();
    for fork in forks {
        let Some(at) = line.at(fork.point) else {
            continue;
        };
        if at < FROM_ENDS_M || at > line.total_m() - FROM_ENDS_M {
            continue;
        }
        let beside = |turn: &Maneuver| (turn.at_m - at).abs() < MIN_BETWEEN_TURNS_M;
        let (turn, slight) = match (fork.side, fork.exit) {
            (ForkSide::Left, true) => (TurnKind::ExitLeft, Some(TurnKind::SlightLeft)),
            (ForkSide::Right, true) => (TurnKind::ExitRight, Some(TurnKind::SlightRight)),
            (ForkSide::Left, false) => (TurnKind::KeepLeft, None),
            (ForkSide::Right, false) => (TurnKind::KeepRight, None),
            (ForkSide::Straight, _) => continue,
        };
        if let Some(slight) = slight {
            turns.retain(|other| other.turn != slight || !beside(other));
        }
        if !turns.iter().any(beside) {
            let through = line.through_junction(stretches, at);
            splits.push(Maneuver::through(at, turn, through));
        }
    }
    turns.append(&mut splits);
    turns.sort_by(|a, b| a.at_m.total_cmp(&b.at_m));
    turns
}

/// The lanes to be in for `maneuver`: of the junctions that make it up those of the first whose arrows show the way it
/// goes, else of the first, else of one close before it, where the lanes are already chosen. A roundabout has those it
/// is entered by.
fn lanes_for(maneuver: &Maneuver, rows: &[LaneRow]) -> Vec<RouteLane> {
    let (at, turn) = (maneuver.at_m, maneuver.turn);
    if boards(turn) {
        return Vec::new();
    }
    let span_m = if turn == TurnKind::Roundabout {
        SAME_PLACE_M
    } else {
        CROSSING_M
    };
    let own = || {
        rows.iter()
            .filter(|row| row.at_m >= at - SAME_PLACE_M && row.at_m <= at + span_m)
    };
    let before = |row: &&LaneRow| row.at_m < at && row.at_m > at - STRAIGHT_BEFORE_TURN_M;
    own()
        .find(|row| row.shows(turn))
        .or_else(|| own().next())
        .or_else(|| rows.iter().rfind(before))
        .map(|row| row.lanes.clone())
        .unwrap_or_default()
}

/// The crossings of `forks` to go straight over with their lanes, and the other junctions of `rows`, without those
/// beside one of the `maneuvers`.
fn straights(
    line: &Line,
    maneuvers: &[Maneuver],
    forks: &[RouteFork],
    rows: &[LaneRow],
    stretches: &[RouteStretch],
) -> Vec<Straight> {
    // The lanes into a crossing: `at` is where its light is, which can be well inside it.
    let is_into =
        |row: &LaneRow, at: f64| row.at_m >= at - CROSSING_M && row.at_m <= at + SAME_PLACE_M;
    let mut places: Vec<Straight> = forks
        .iter()
        .filter(|fork| fork.side == ForkSide::Straight)
        .filter_map(|fork| line.at(fork.point))
        .map(|at| Straight {
            at_m: at,
            done_m: line.through_junction(stretches, at),
            turn: TurnKind::Straight,
            lanes: (rows.iter().rfind(|row| is_into(row, at)))
                .map(|row| row.lanes.clone())
                .unwrap_or_default(),
            said: true,
        })
        .collect();
    let others: Vec<Straight> = rows
        .iter()
        .filter(|row| !places.iter().any(|crossing| is_into(row, crossing.at_m)))
        .map(|row| Straight {
            at_m: row.at_m,
            done_m: line.through_junction(stretches, row.at_m),
            turn: row.turn(),
            lanes: row.lanes.clone(),
            said: false,
        })
        .collect();
    places.extend(others);
    places.retain(|place| {
        place.at_m >= FROM_ENDS_M
            && !maneuvers.iter().any(|maneuver| {
                place.at_m > maneuver.at_m - STRAIGHT_BEFORE_TURN_M
                    && place.at_m < clear_of(maneuver)
            })
    });
    places.sort_by(|a, b| a.at_m.total_cmp(&b.at_m));
    // The second of two junctions this close leaves no time to change lanes.
    places.dedup_by(|place, last| !place.said && place.at_m - last.at_m < CROSSING_M);
    places
}

/// From where on a crossing behind `maneuver` is one of its own.
fn clear_of(maneuver: &Maneuver) -> f64 {
    if boards(maneuver.turn) {
        maneuver.end_m + MIN_BETWEEN_TURNS_M
    } else {
        maneuver.end_m.max(maneuver.at_m + MIN_BETWEEN_TURNS_M)
    }
}

/// The route as far as its first stop on the way, or all of it when there is none. The way on from a stop can come
/// back over the road that led to it, and a truck is only on the part before the stop.
pub(super) fn to_first_via(update: &RouteUpdate) -> Cow<'_, RouteUpdate> {
    let Some(end) = update.vias.first().and_then(|via| via.point) else {
        return Cow::Borrowed(update);
    };
    let points = end as usize + 1;
    if end < 1 || points > update.line.len() / 2 {
        return Cow::Borrowed(update);
    }
    Cow::Owned(RouteUpdate {
        status: update.status,
        line: update.line[..2 * points].to_vec(),
        stretches: (update.stretches.iter().copied())
            .filter(|stretch| stretch.last_point <= end)
            .collect(),
        forks: (update.forks.iter().copied())
            .filter(|fork| fork.point < end)
            .collect(),
        lights: (update.lights.iter().copied())
            .filter(|light| *light <= end)
            .collect(),
        lanes: (update.lanes.iter())
            .filter(|row| row.point < end)
            .cloned()
            .collect(),
        ..RouteUpdate::idle(update.revision)
    })
}
