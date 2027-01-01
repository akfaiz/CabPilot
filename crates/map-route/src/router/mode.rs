//! What the way to a place should be, and what the search counts an edge for.

use super::Router;
use crate::graph::{EdgeKind, RoadClass, Vehicle};

/// The fastest the cost model allows (meters per second): the A* heuristic
/// divides straight-line distance by it, so no edge may be cheaper per meter.
pub const FASTEST_MPS: f32 = 33.4;

/// What the way to a place should be, as the game's own "Navigation mode" has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RouteMode {
    /// Quick without being much longer for it, and with few traffic lights.
    #[default]
    Best,
    /// The fewest meters.
    Shortest,
    /// Off the highways, wherever there is another way.
    SmallRoads,
}

/// What a way is looked for: what it should be, and what drives it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drive {
    pub mode: RouteMode,
    pub vehicle: Vehicle,
}

impl From<RouteMode> for Drive {
    /// In a truck.
    fn from(mode: RouteMode) -> Self {
        Self {
            mode,
            vehicle: Vehicle::Truck,
        }
    }
}

// ASSUMPTION: the game does not tell what its modes weigh, only what they are for. These
// were chosen over a few hundred routes of a whole map with `map-check route-sim`.

/// What a meter more is worth to [`RouteMode::Best`], in seconds.
const BEST_METER_S: f32 = 0.01;
/// What it goes out of its way for to miss a traffic light, in seconds.
const BEST_LIGHT_S: f32 = 15.0;
/// What turning round is worth to [`RouteMode::Shortest`], in meters: it is no way at all, and would be free.
const SHORTEST_TURN_ROUND_M: f32 = 1000.0;
/// How many times over [`RouteMode::SmallRoads`] counts the time on a highway or a ferry, and on a divided road.
/// With much more a route leaves a highway only to come back to it.
const SMALL_ROADS_HIGHWAY: f32 = 4.0;
const SMALL_ROADS_DIVIDED: f32 = 2.0;
/// How many times over a road counts that the game keeps the vehicle off. Most are short, so with 10 a route
/// still took one to save a few meters. They are not left out: a place can be on one, or the way around very long.
const CLOSED: f32 = 50.0;

impl RouteMode {
    /// The least a meter can weigh, on any edge: the A* heuristic is the straight line times this.
    pub(super) fn least_per_meter(self) -> f32 {
        match self {
            Self::Best => 1.0 / FASTEST_MPS + BEST_METER_S,
            Self::Shortest => 1.0,
            Self::SmallRoads => 1.0 / FASTEST_MPS,
        }
    }
}

impl Router {
    /// What driving edge `e` counts for in `drive`: the search finds the way where the sum is least. It is in
    /// seconds or in meters, so it only compares with others of its mode; the time a way takes is the sum of
    /// `cost_s`. What an edge is avoided for, such as leading through a depot, holds in every mode.
    pub(super) fn weight(&self, e: u32, drive: Drive) -> f32 {
        let edge = self.graph.edge(e);
        let open = match drive.mode {
            RouteMode::Best => {
                let lights = f32::from(self.lights[e as usize]);
                edge.cost_s + edge.length_m * BEST_METER_S + lights * BEST_LIGHT_S
            }
            RouteMode::Shortest if edge.kind == EdgeKind::UTurn => SHORTEST_TURN_ROUND_M,
            RouteMode::Shortest => edge.length_m * edge.penalty,
            RouteMode::SmallRoads => {
                // A ferry or train is no small road either: it would be a way out of every highway along a coast.
                let factor = match edge.class {
                    _ if edge.kind == EdgeKind::Line => SMALL_ROADS_HIGHWAY,
                    RoadClass::Highway => SMALL_ROADS_HIGHWAY,
                    RoadClass::Divided => SMALL_ROADS_DIVIDED,
                    RoadClass::Local | RoadClass::Unknown => 1.0,
                };
                edge.cost_s * factor
            }
        };
        if self.closed[e as usize] & drive.vehicle.bit() == 0 {
            open
        } else {
            open * CLOSED
        }
    }
}
