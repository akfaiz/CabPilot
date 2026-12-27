//! The lanes into a junction: which to use, in a few words, and what their arrows show.

use cabpilot_protocol::messages::{LaneChoice, LaneSide, LaneWay, RouteLane, TurnKind};

/// The lanes into a junction `at_m` meters along the route, from left to right.
#[derive(Clone, Debug)]
pub(super) struct LaneRow {
    pub(super) at_m: f64,
    pub(super) lanes: Vec<RouteLane>,
}

impl LaneRow {
    /// The arrows on the lanes to use.
    fn ways(&self) -> impl Iterator<Item = LaneWay> + '_ {
        let used = self.lanes.iter().filter(|lane| lane.used);
        used.flat_map(|lane| lane.ways.iter().copied())
    }

    /// Whether an arrow on a lane to use shows the way `turn` goes.
    pub(super) fn shows(&self, turn: TurnKind) -> bool {
        self.ways().any(|way| is_for(way, turn))
    }

    /// What to tell of lanes that belong to no maneuver: straight on, unless their arrows all bear to one side.
    pub(super) fn turn(&self) -> TurnKind {
        if self.ways().next().is_none() {
            TurnKind::Straight
        } else if self.ways().all(is_left) {
            TurnKind::KeepLeft
        } else if self.ways().all(is_right) {
            TurnKind::KeepRight
        } else {
            TurnKind::Straight
        }
    }
}

/// Which of `lanes` to use. `None` when no lane is to be used, when all are, when others lie between those that
/// are, and when they are neither at a side nor in the very middle.
pub(super) fn choice(lanes: &[RouteLane]) -> Option<LaneChoice> {
    let first = lanes.iter().position(|lane| lane.used)?;
    let last = lanes.iter().rposition(|lane| lane.used)?;
    let count = last - first + 1;
    if count == lanes.len() || !lanes[first..=last].iter().all(|lane| lane.used) {
        return None;
    }
    let after = lanes.len() - 1 - last;
    let side = if first == 0 {
        LaneSide::Left
    } else if after == 0 {
        LaneSide::Right
    } else if first == after {
        // Of four lanes the second is as much in the middle as the third.
        LaneSide::Middle
    } else {
        return None;
    };
    Some(LaneChoice {
        side,
        count: u8::try_from(count).ok()?,
    })
}

/// Of the arrows that all lanes to use have, the one nearest to a road that turns `degrees`.
pub(super) fn arrow_for(degrees: f64, lanes: &[RouteLane]) -> Option<LaneWay> {
    let mut used = lanes.iter().filter(|lane| lane.used);
    let first = used.next()?;
    let off = |way: &LaneWay| {
        let off = (degrees - degrees_of(*way)).abs();
        off.min(360.0 - off)
    };
    let shared = (first.ways.iter()).filter(|way| used.clone().all(|lane| lane.ways.contains(way)));
    shared.min_by(|a, b| off(a).total_cmp(&off(b))).copied()
}

fn is_left(way: LaneWay) -> bool {
    matches!(
        way,
        LaneWay::SharpLeft | LaneWay::Left | LaneWay::SlightLeft
    )
}

fn is_right(way: LaneWay) -> bool {
    matches!(
        way,
        LaneWay::SharpRight | LaneWay::Right | LaneWay::SlightRight
    )
}

/// Whether an arrow this way is one for `turn`: to the same side, however sharp each of the two says it is.
fn is_for(way: LaneWay, turn: TurnKind) -> bool {
    use TurnKind::*;
    match turn {
        Left | SlightLeft | SharpLeft | KeepLeft | ExitLeft => is_left(way),
        Right | SlightRight | SharpRight | KeepRight | ExitRight => is_right(way),
        UTurn => way == LaneWay::UTurn,
        Straight => way == LaneWay::Through,
        Roundabout | Ferry | Train | Crossing | Arrive => false,
    }
}

/// The middle of the turns the route names so.
fn degrees_of(way: LaneWay) -> f64 {
    match way {
        LaneWay::SharpLeft => -135.0,
        LaneWay::Left => -85.0,
        LaneWay::SlightLeft => -45.0,
        LaneWay::Through => 0.0,
        LaneWay::SlightRight => 45.0,
        LaneWay::Right => 85.0,
        LaneWay::SharpRight => 135.0,
        LaneWay::UTurn => 180.0,
    }
}
