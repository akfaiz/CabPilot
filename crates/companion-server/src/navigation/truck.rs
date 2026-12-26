//! Where the truck is, and which road it is on.

use map_route::{Router, Snap, SnapOptions};

/// Roads this far from the truck, with its heading (meters), then without it.
const ORIGIN_RADIUS_M: f32 = 40.0;
const ORIGIN_RADIUS_ANY_M: f32 = 150.0;
/// The speed (m/s) from which the direction of travel says which road the truck is on.
const HEADING_TRUSTED_MPS: f32 = 2.0;
/// Roads this much farther than the nearest (meters) are still the road a truck
/// that is standing is on: both ways of it, and its lanes.
const SAME_ROAD_M: f32 = 5.0;

/// A truck on the map.
#[derive(Clone, Copy, Debug)]
pub(super) struct Truck {
    pub(super) here: [f32; 2],
    /// `None` when it is not known which way it points.
    pub(super) course: Option<Course>,
    /// Negative in reverse.
    pub(super) speed_mps: f32,
}

impl Truck {
    pub(super) fn new(here: [f32; 2], heading_rad: f64, speed_mps: f32) -> Self {
        Self {
            here,
            course: course_of(heading_rad, speed_mps),
            speed_mps,
        }
    }
}

/// The direction of travel in world axes (east, south) of a truck heading
/// `heading_rad` at `speed_mps`, negative in reverse.
fn travel_of(heading_rad: f64, speed_mps: f32) -> [f32; 2] {
    let h = heading_rad as f32;
    let forward = if speed_mps >= 0.0 { 1.0 } else { -1.0 };
    [-h.sin() * forward, -h.cos() * forward]
}

/// The way a truck points, for choosing the road it starts on.
#[derive(Clone, Copy, Debug)]
pub(super) struct Course {
    /// The direction of travel, or of the cab while slower than that tells.
    pub(super) ahead: [f32; 2],
    moving: bool,
}

fn course_of(heading_rad: f64, speed_mps: f32) -> Option<Course> {
    let moving = speed_mps.abs() >= HEADING_TRUSTED_MPS;
    heading_rad.is_finite().then(|| Course {
        ahead: travel_of(heading_rad, if moving { speed_mps } else { 0.0 }),
        moving,
    })
}

/// The road the truck is on. In a yard without lanes, the one its gate leads to. Moving, the
/// one its direction fits. Standing, the nearest, and of the two ways of that road the one it
/// faces: parked across it, neither, and the nearest stands. A road that leads nowhere (a yard
/// nothing connects to) gives way to the nearest one that leads out.
pub(super) fn start_at(router: &Router, truck: Truck) -> Option<Snap> {
    let here = truck.here;
    if let Some(gate) = router.snap_yard_gate(here) {
        return Some(gate);
    }
    let road = road_at(router, here, truck.course)?;
    if router.leads_out(road) {
        return Some(road);
    }
    router
        .snap_leading_out(here, ORIGIN_RADIUS_ANY_M)
        .or(Some(road))
}

/// Where a route to `target` begins: for a truck in the yard whose gate that is, at the gate, so that no way is left.
/// Else as [`start_at`]: another gate can be nearer, or a road beyond the fence.
pub(super) fn start_for(router: &Router, truck: Truck, target: [f32; 2]) -> Option<Snap> {
    router
        .snap_gate_at(truck.here, target)
        .or_else(|| start_at(router, truck))
}

/// The road of [`start_at`], whether it leads out or not.
fn road_at(router: &Router, here: [f32; 2], course: Option<Course>) -> Option<Snap> {
    let nearest = || router.snap(here, SnapOptions::anywhere(ORIGIN_RADIUS_ANY_M));
    let along = |radius_m, ahead| {
        router.snap(
            here,
            SnapOptions {
                radius_m,
                heading: Some(ahead),
            },
        )
    };
    match course {
        Some(course) if course.moving => along(ORIGIN_RADIUS_M, course.ahead).or_else(nearest),
        Some(course) => {
            let close = nearest()?;
            along(close.distance_m + SAME_ROAD_M, course.ahead).or(Some(close))
        }
        None => nearest(),
    }
}
