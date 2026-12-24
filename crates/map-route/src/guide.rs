//! Following a route: where along it a vehicle is, how far is left, and
//! whether it left the route.

use crate::graph::{Crossing, EdgeKind, LineKind};
use crate::router::{Route, on_train};

/// How many segments ahead of the last fix are searched first.
const WINDOW: usize = 150;
/// A fix farther than this from the route inside the window triggers a search
/// of the whole route.
const LOST_M: f32 = 40.0;
/// Within this distance of the end the route is done.
const ARRIVED_M: f32 = 35.0;
/// Segments this much farther than the nearest one still count as being where
/// the vehicle is: a route that comes back along its own road lies on itself.
const SAME_PLACE_M: f32 = 10.0;
/// A segment goes against a direction of travel when the cosine of the angle
/// between them is below this (more than 120 degrees apart).
const AGAINST: f32 = -0.5;

/// What a position says about progress on a route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fix {
    /// Distance from the route line.
    pub off_route_m: f32,
    pub remaining_m: f32,
    /// Estimated time left: the route's time scaled by the distance left.
    pub remaining_s: f32,
    /// The ferry and train lines still ahead, by the game's figures, all
    /// together: zeros when there is none, `None` when one's are not known.
    pub crossing: Option<Crossing>,
    /// How much of `remaining_m` is on those lines, in meters on the map.
    pub ferry_m: f32,
    /// How much of `ferry_m` is on trains; `None` when it is not known of a line which of the two it is.
    pub train_m: Option<f32>,
    pub arrived: bool,
}

/// A ferry or train line on the route.
#[derive(Clone, Copy, Debug)]
struct Line {
    /// Meters along the route to its ends.
    from_m: f32,
    to_m: f32,
    /// The game's figures of it.
    crossing: Option<Crossing>,
    kind: Option<LineKind>,
}

/// A route being driven.
#[derive(Clone, Debug)]
pub struct Guide {
    points: Vec<[f32; 2]>,
    /// Distance from the start to each point.
    cumulative: Vec<f32>,
    length_m: f32,
    time_s: f32,
    lines: Vec<Line>,
    cursor: usize,
}

fn nearest_on(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> (f32, f32) {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dz * dz;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / len2).clamp(0.0, 1.0)
    };
    let q = [a[0] + dx * t, a[1] + dz * t];
    ((p[0] - q[0]).hypot(p[1] - q[1]), t * len2.sqrt())
}

impl Guide {
    pub fn new(route: &Route) -> Self {
        let mut cumulative = Vec::with_capacity(route.points.len());
        let mut at = 0.0;
        for (i, p) in route.points.iter().enumerate() {
            if i > 0 {
                let q = route.points[i - 1];
                at += (p[0] - q[0]).hypot(p[1] - q[1]);
            }
            cumulative.push(at);
        }
        Self {
            points: route.points.clone(),
            length_m: at,
            time_s: route.time_s,
            cumulative,
            lines: route
                .stretches
                .iter()
                .filter(|s| s.kind == EdgeKind::Line)
                .map(|s| Line {
                    from_m: s.from_m,
                    to_m: s.to_m,
                    crossing: s.crossing,
                    kind: s.line,
                })
                .collect(),
            cursor: 0,
        }
    }

    pub fn length_m(&self) -> f32 {
        self.length_m
    }

    /// Whether a vehicle at `p` moving along the unit vector `travel` (east,
    /// south) goes the wrong way: every segment of the route where it is points
    /// the other way. Looks around the last fix, so call [`Guide::locate`] first.
    pub fn against(&self, p: [f32; 2], travel: [f32; 2]) -> bool {
        let segments = self.points.len().saturating_sub(1);
        let start = self.cursor.saturating_sub(3);
        // Each segment with a direction: how far it is, and whether it opposes.
        let near: Vec<(f32, bool)> = (start..(start + WINDOW).min(segments))
            .filter_map(|i| {
                let (a, b) = (self.points[i], self.points[i + 1]);
                let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                let length = dx.hypot(dz);
                (length > f32::EPSILON).then(|| {
                    let cosine = (dx * travel[0] + dz * travel[1]) / length;
                    (nearest_on(a, b, p).0, cosine < AGAINST)
                })
            })
            .collect();
        let nearest = near.iter().map(|s| s.0).fold(f32::INFINITY, f32::min);
        !near.is_empty()
            && near
                .iter()
                .filter(|s| s.0 <= nearest + SAME_PLACE_M)
                .all(|s| s.1)
    }

    /// Progress of a vehicle at `p`. An empty route is always arrived.
    pub fn locate(&mut self, p: [f32; 2]) -> Fix {
        let segments = self.points.len().saturating_sub(1);
        if segments == 0 {
            return Fix {
                off_route_m: 0.0,
                remaining_m: 0.0,
                remaining_s: 0.0,
                crossing: Some(Crossing::default()),
                ferry_m: 0.0,
                train_m: Some(0.0),
                arrived: true,
            };
        }
        let scan = |from: usize, to: usize| -> (f32, usize, f32) {
            let mut best = (f32::INFINITY, from, 0.0);
            for i in from..to.min(segments) {
                let (d, along) = nearest_on(self.points[i], self.points[i + 1], p);
                if d < best.0 {
                    best = (d, i, along);
                }
            }
            best
        };
        let start = self.cursor.saturating_sub(3);
        let mut best = scan(start, start + WINDOW);
        if best.0 > LOST_M {
            let all = scan(0, segments);
            if all.0 < best.0 {
                best = all;
            }
        }
        let (off_route_m, index, along) = best;
        self.cursor = index;
        let travelled = self.cumulative[index] + along;
        let remaining_m = (self.length_m - travelled).max(0.0);
        let remaining_s = if self.length_m > 0.0 {
            self.time_s * remaining_m / self.length_m
        } else {
            0.0
        };
        // The game puts the truck from one end to the other: past the middle it is over.
        let ahead = || {
            self.lines
                .iter()
                .filter(|line| (line.from_m + line.to_m) / 2.0 > travelled)
        };
        let left_of = |line: &Line| line.to_m - line.from_m.max(travelled);
        Fix {
            off_route_m,
            remaining_m,
            remaining_s,
            crossing: ahead().try_fold(Crossing::default(), |sum, line| {
                line.crossing.map(|crossing| sum.and(crossing))
            }),
            ferry_m: ahead()
                .fold(0.0, |sum, line| sum + left_of(line))
                .min(remaining_m),
            train_m: ahead()
                .try_fold(0.0, |sum, line| {
                    Some(sum + on_train(line.kind?, left_of(line)))
                })
                .map(|train_m: f32| train_m.min(remaining_m)),
            arrived: remaining_m <= ARRIVED_M && off_route_m <= LOST_M,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EAST: [f32; 2] = [1.0, 0.0];
    const WEST: [f32; 2] = [-1.0, 0.0];
    const SOUTH: [f32; 2] = [0.0, 1.0];

    fn guide(points: &[[f32; 2]]) -> Guide {
        Guide::new(&Route {
            points: points.to_vec(),
            length_m: 0.0,
            time_s: 60.0,
            stretches: Vec::new(),
            forks: Vec::new(),
            lights_m: Vec::new(),
            lanes: Vec::new(),
        })
    }

    #[test]
    fn the_wrong_way_is_against_the_route_not_across_it() {
        let mut g = guide(&[[0.0, 0.0], [500.0, 0.0], [1000.0, 0.0]]);
        g.locate([250.0, 2.0]);
        assert!(!g.against([250.0, 2.0], EAST));
        assert!(g.against([250.0, 2.0], WEST));
        assert!(!g.against([250.0, 2.0], SOUTH), "crossing is not against");
        assert!(!guide(&[[0.0, 0.0]]).against([0.0, 0.0], WEST));
    }

    #[test]
    fn a_route_that_comes_back_along_its_road_goes_both_ways_there() {
        // Out east, turn round, back west on the same line, and on beyond the start.
        let mut g = guide(&[[0.0, 0.0], [500.0, 0.0], [0.0, 0.0], [-500.0, 0.0]]);
        g.locate([250.0, 0.0]);
        assert!(!g.against([250.0, 0.0], EAST), "on the way out");
        assert!(!g.against([250.0, 0.0], WEST), "on the way back");
        g.locate([-250.0, 0.0]);
        assert!(g.against([-250.0, 0.0], EAST), "only westward there");
    }
}
