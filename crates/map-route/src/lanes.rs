//! Which lanes to use where a route comes to a junction, from the lanes each
//! junction edge keeps (see [`crate::Lanes`]).

use crate::forks::Line;
use crate::graph::EdgeKind;
use crate::router::Router;

/// Junctions closer than this leave no time to change lanes between them: the
/// lanes of the first are those that also serve the next.
const NEXT_M: f32 = 300.0;

/// The lanes of a junction from this far before something told of on the way to
/// this far after it are for that.
const BEFORE_TOLD_M: f32 = 100.0;
const AFTER_TOLD_M: f32 = 60.0;

/// A way out that turns less than this goes straight on. The app draws the line
/// between a turn and a bend at the same angles.
const STRAIGHT_DEG: f64 = 30.0;
const TURN_DEG: f64 = 60.0;
const SHARP_DEG: f64 = 110.0;
const BACK_DEG: f64 = 160.0;
/// Where the road parts in two and both bend at least this much, to either side,
/// neither is the way straight on.
const PARTS_DEG: f64 = 4.0;

/// A direction an arrow painted on a lane can show. The value is its bit in
/// [`Lane::ways`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Way {
    SharpLeft = 1,
    Left = 1 << 1,
    SlightLeft = 1 << 2,
    Through = 1 << 3,
    SlightRight = 1 << 4,
    Right = 1 << 5,
    SharpRight = 1 << 6,
    UTurn = 1 << 7,
}

impl Way {
    /// All of them, from left to right.
    pub const ALL: [Way; 8] = [
        Way::SharpLeft,
        Way::Left,
        Way::SlightLeft,
        Way::Through,
        Way::SlightRight,
        Way::Right,
        Way::SharpRight,
        Way::UTurn,
    ];

    pub fn bit(self) -> u8 {
        self as u8
    }

    /// The directions of [`Lane::ways`], from left to right.
    pub fn all_in(ways: u8) -> impl Iterator<Item = Way> {
        Self::ALL.into_iter().filter(move |w| ways & w.bit() != 0)
    }

    /// The direction of each way out: by how far it turns, and of ways that all go
    /// more or less straight on by which side of the others they are on. `turns` has
    /// for each how far the road turns, and how far off that and its place together are.
    pub fn of_exits(turns: &[(f64, f64)]) -> Vec<Way> {
        let ahead = |t: &(f64, f64)| t.0.abs() < STRAIGHT_DEG;
        let straightest = (turns.iter().filter(|t| ahead(t)))
            .map(|t| t.1)
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(0.0);
        let parts = straightest.abs() >= PARTS_DEG
            && (turns.iter())
                .any(|t| ahead(t) && t.1.abs() >= PARTS_DEG && (t.1 > 0.0) != (straightest > 0.0));
        let side = |off: f64| {
            if off > 0.0 {
                Way::SlightRight
            } else {
                Way::SlightLeft
            }
        };
        turns
            .iter()
            .map(|t| {
                let (size, right) = (t.0.abs(), t.0 > 0.0);
                if ahead(t) {
                    if parts {
                        side(t.1)
                    } else if t.1 == straightest {
                        Way::Through
                    } else {
                        side(t.1 - straightest)
                    }
                } else if size < TURN_DEG {
                    side(t.0)
                } else if size < SHARP_DEG {
                    if right { Way::Right } else { Way::Left }
                } else if size < BACK_DEG {
                    if right {
                        Way::SharpRight
                    } else {
                        Way::SharpLeft
                    }
                } else {
                    Way::UTurn
                }
            })
            .collect()
    }
}

/// One lane into a junction, for a truck on one way through it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lane {
    /// The directions it leads in, one bit for each [`Way`]; 0 when it leads nowhere.
    pub ways: u8,
    /// The lanes it comes out in on this way, one bit for each, the leftmost
    /// lowest; 0 when a truck cannot take this way from it.
    pub leads_to: u8,
}

/// The lanes at the start of a way through a junction or roundabout, from left
/// to right as the driver sees them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lanes {
    pub lanes: Vec<Lane>,
    /// How many lanes the way comes out in.
    pub leaving: u8,
}

impl Lanes {
    /// The most lanes of a way in or out: a prefab node has no more slots.
    pub const MAX: usize = 8;

    /// Whether the counts and the bits agree, for 1 to [`Self::MAX`] lanes.
    pub fn is_possible(&self) -> bool {
        (1..=Self::MAX).contains(&self.lanes.len())
            && (1..=Self::MAX).contains(&usize::from(self.leaving))
            && (self.lanes.iter()).all(|lane| u16::from(lane.leads_to) < 1 << self.leaving)
    }
}

/// A lane as a route tells of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneArrow {
    /// See [`Lane::ways`].
    pub ways: u8,
    /// Whether the route goes on from it.
    pub used: bool,
}

/// The lanes of a junction on the way where not every one leads on.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneHint {
    /// Meters along the route to where the junction begins.
    pub at_m: f32,
    /// From left to right.
    pub lanes: Vec<LaneArrow>,
}

/// The lanes to be in where a junction begins.
struct Wanted {
    /// How many lanes there are, and which of them, as [`Lane::leads_to`].
    of: usize,
    lanes: u8,
    /// Where the junction that asks for them begins.
    at_m: f32,
}

impl Router {
    /// The lanes to use on a route made of `edges`, whose edge `k` ends at point
    /// `ends_at[k]` of `points`. A roundabout has them where it is entered. A junction
    /// with nothing but dead ends beside the route has none, unless it is at one of
    /// the places of `told`, in meters along: the turns and splits.
    pub(crate) fn lane_hints(
        &self,
        edges: &[u32],
        points: &[[f32; 2]],
        ends_at: &[usize],
        told: &[f32],
    ) -> Vec<LaneHint> {
        let g = self.graph();
        let line = Line::new(points);
        let along = &line.along;
        let mut hints = Vec::new();
        let mut wanted: Option<Wanted> = None;
        // From the end, as what comes next decides between lanes that are all right.
        let mut before = edges.len();
        while before > 1 {
            before -= 1;
            let k = before;
            if self.is_ring(edges[k]) {
                // One maneuver, from the turn onto the ring to the one off it.
                let Some(first) = edges[..k].iter().rposition(|&e| !self.is_ring(e)) else {
                    break;
                };
                let onto = edges[..=first].iter().rposition(|&e| !self.is_joint(e));
                let off = edges[k..]
                    .iter()
                    .find(|&&e| !self.is_ring(e) && !self.is_joint(e));
                wanted = None;
                before = onto.unwrap_or(0);
                if let (Some(onto @ 1..), Some(&off)) = (onto, off)
                    && let Some(lanes) =
                        self.round_lanes(&points[..=ends_at[onto - 1]], edges[onto], off)
                {
                    let at_m = along[ends_at[onto - 1]];
                    let used = (lanes.iter().enumerate())
                        .fold(0_u8, |bits, (i, lane)| bits | u8::from(lane.used) << i);
                    if used != 0 && lanes.iter().any(|lane| !lane.used) {
                        wanted = Some(Wanted {
                            of: lanes.len(),
                            lanes: used,
                            at_m,
                        });
                        hints.push(LaneHint { at_m, lanes });
                    }
                }
                continue;
            }
            if g.edge(edges[k]).kind == EdgeKind::Road {
                continue;
            }
            // The way off a ring: by then the lane is chosen.
            if (edges[..k].iter().rev().find(|&&e| !self.is_joint(e)))
                .is_some_and(|&e| self.is_ring(e))
            {
                wanted = None;
                continue;
            }
            let (from, to) = (along[ends_at[k - 1]], along[ends_at[k]]);
            let Some(lanes) = g.lanes(edges[k]) else {
                wanted = None;
                continue;
            };
            let bits = |test: &dyn Fn(&Lane) -> bool| {
                (lanes.lanes.iter().enumerate())
                    .filter(|(_, lane)| test(lane))
                    .fold(0_u8, |bits, (i, _)| bits | 1 << i)
            };
            let every = bits(&|_| true);
            let able = bits(&|lane| lane.leads_to != 0);
            // On the way round a roundabout there is time for what comes after it.
            let round = g.edge(edges[k]).kind == EdgeKind::Roundabout;
            let next = (wanted.take())
                .filter(|_| !round)
                .filter(|w| w.of == usize::from(lanes.leaving) && w.at_m - to <= NEXT_M);
            let also = next
                .as_ref()
                .map_or(0, |w| bits(&|lane: &Lane| lane.leads_to & w.lanes != 0));
            let used = if also != 0 { also } else { able };
            if used == 0 || used == every {
                continue;
            }
            // Where only the junction after it asks for a lane, that one is the one to be near.
            let asks_at = match next {
                Some(w) if able == every => w.at_m,
                _ => from,
            };
            wanted = Some(Wanted {
                of: lanes.lanes.len(),
                lanes: used,
                at_m: asks_at,
            });
            // Lanes that all lead one way, as where a road widens, are no choice to show.
            let ways = lanes.lanes.iter().fold(0, |ways, lane| ways | lane.ways);
            if able == every && ways.count_ones() < 2 {
                continue;
            }
            let is_told =
                || (told.iter()).any(|at| (at - BEFORE_TOLD_M..=at + AFTER_TOLD_M).contains(&from));
            let at_dead_ends =
                || !self.is_plain(edges[k]) && self.others(edges[k], &line, (from, to)).dead_ends;
            if !round && !is_told() && at_dead_ends() {
                continue;
            }
            hints.push(LaneHint {
                at_m: from,
                lanes: (lanes.lanes.iter().enumerate())
                    .map(|(i, lane)| LaneArrow {
                        ways: lane.ways,
                        used: used & 1 << i != 0,
                    })
                    .collect(),
            });
        }
        hints.reverse();
        hints
    }
}
