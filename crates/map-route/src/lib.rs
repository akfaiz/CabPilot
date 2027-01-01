//! CabPilot routes: a directed road graph of the game's map, a file
//! format for it, snapping a position to a road, and A* routing.
//!
//! Headless and dependency-free: nothing here knows the game's files.
//! `map-build` turns the parsed map into a [`GraphBuilder`]; the desktop
//! service loads the finished [`RouteGraph`] and answers route requests.
//! Coordinates are the game's world meters: `[x east, z south]`.
//!
//! These are **CabPilot routes**. They follow the map's roads and the
//! junction lanes of its prefabs, but they are not the game's own GPS route:
//! costs are estimates and the game's turn restrictions beyond the lanes are
//! not known.

mod forks;
mod format;
mod graph;
mod guide;
mod jogs;
mod lanes;
mod rings;
mod round_lanes;
mod router;
mod search;
mod straight;
mod turns;

pub use format::{FormatError, HEAD_BYTES, MAGIC, peek_source_map_id};
pub use graph::{
    CoachStop, Crossing, Edge, EdgeKind, GraphBuilder, HIDDEN_PENALTY, LineKind, Place, Poi,
    PoiKind, RoadClass, RouteGraph, SERVICE_PENALTY, Stop, StopKind, TURN_ROUND_S, Vehicle, Yard,
    polyline_length, simplify, simplify_keeping,
};
pub use guide::{Fix, Guide};
pub use lanes::{Lane, LaneArrow, LaneHint, Lanes, Way};
pub use round_lanes::AGAIN;
pub use router::{
    Drive, FASTEST_MPS, Fork, Reach, Route, RouteMode, Router, Side, Snap, SnapOptions, Stretch,
};
pub use search::{Found, FoundKind, Located, PlaceIndex};
