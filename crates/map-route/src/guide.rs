//! Following a route: where along it a vehicle is, how far is left, and
//! whether it left the route.

use crate::router::Route;

/// How many segments ahead of the last fix are searched first.
const WINDOW: usize = 150;
/// A fix farther than this from the route inside the window triggers a search
/// of the whole route.
const LOST_M: f32 = 40.0;
/// Within this distance of the end the route is done.
const ARRIVED_M: f32 = 35.0;

/// What a position says about progress on a route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fix {
    /// Distance from the route line.
    pub off_route_m: f32,
    pub remaining_m: f32,
    /// Estimated time left: the route's time scaled by the distance left.
    pub remaining_s: f32,
    pub arrived: bool,
}

/// A route being driven.
#[derive(Clone, Debug)]
pub struct Guide {
    points: Vec<[f32; 2]>,
    /// Distance from the start to each point.
    cumulative: Vec<f32>,
    length_m: f32,
    time_s: f32,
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
            cursor: 0,
        }
    }

    pub fn length_m(&self) -> f32 {
        self.length_m
    }

    /// Progress of a vehicle at `p`. An empty route is always arrived.
    pub fn locate(&mut self, p: [f32; 2]) -> Fix {
        let segments = self.points.len().saturating_sub(1);
        if segments == 0 {
            return Fix {
                off_route_m: 0.0,
                remaining_m: 0.0,
                remaining_s: 0.0,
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
        Fix {
            off_route_m,
            remaining_m,
            remaining_s,
            arrived: remaining_m <= ARRIVED_M && off_route_m <= LOST_M,
        }
    }
}
