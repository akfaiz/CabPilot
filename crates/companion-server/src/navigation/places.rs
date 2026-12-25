//! What there is around the truck, and how far it is by the way that would lead there.

use std::sync::Arc;

use cabpilot_protocol::messages::{FoundPlace, FoundStop, PlaceKind, StopKind, Way, Whereabouts};
use map_route::{FoundKind, Reach, RouteMode, Router};

use super::mode::route_mode;
use super::truck::{Truck, start_at};
use super::want::is_position;
use super::{DESTINATION_REACH_M, DESTINATION_SLACK_M, Navigator};

/// How far from a stop a road that can be driven to is looked for: farther off, the route
/// would not arrive at it.
const STOP_REACH_M: f32 = 300.0;
/// Stops of one kind closer together than this are one place: the game lists a
/// parking area slot by slot.
const SAME_STOP_M: f32 = 150.0;
/// How many stops, the nearest in a straight line, the quickest are looked for among.
const STOPS_TRIED: usize = 40;
/// How many places a search answers with.
const PLACES_FOUND: usize = 30;
/// How many stops a device is offered to choose among.
const STOPS_OFFERED: usize = 5;

impl Navigator {
    /// What a search needs: the map's route data, the truck if its place is known, and the mode.
    fn search_basis(&self) -> Option<(Arc<Router>, Option<Truck>, RouteMode)> {
        let state = self.state();
        let router = Arc::clone(state.router.as_ref()?);
        Some((router, state.truck, route_mode(state.mode)))
    }

    /// The cities, company depots, dealers and landmarks called `query`, the best first and those
    /// that match as well by how far the way there is. `None` when the map has no
    /// route data with names. This walks every place and searches for the ways,
    /// so call it off the async threads.
    pub fn search_places(&self, query: &str) -> Option<Vec<FoundPlace>> {
        let (router, truck, mode) = self.search_basis()?;
        let graph = router.graph();
        if !graph.has_names() {
            return None;
        }
        let found = graph.search(query, truck.map(|truck| truck.here), PLACES_FOUND);
        let points: Vec<[f32; 2]> = found.iter().map(|p| p.position).collect();
        let ways = truck
            .and_then(|truck| ways_to(&router, truck, &points, DESTINATION_REACH_M, mode))
            .unwrap_or_else(|| vec![None; found.len()]);
        let mut found: Vec<_> = found.into_iter().zip(ways).collect();
        // Those with no way there last, in the order they came.
        let far = |way: &Option<Reach>| way.map_or(f32::INFINITY, |way| way.length_m());
        found.sort_by(|(a, to_a), (b, to_b)| {
            (a.rank.cmp(&b.rank)).then_with(|| far(to_a).total_cmp(&far(to_b)))
        });
        Some(
            found
                .into_iter()
                .map(|(p, way)| FoundPlace {
                    kind: match p.kind {
                        FoundKind::City | FoundKind::Company => None,
                        FoundKind::Dealer => Some(PlaceKind::Dealer),
                        FoundKind::Landmark => Some(PlaceKind::Landmark),
                    },
                    name: p.name.to_owned(),
                    city: p.city.map(str::to_owned),
                    x: f64::from(p.position[0]),
                    z: f64::from(p.position[1]),
                    way: way.map(way_of),
                })
                .collect(),
        )
    }

    /// How far a point is from the truck by the route that would lead there.
    /// `None` when the truck's place is not known, the map has no route data, or
    /// no road leads there. This searches for the way, so call it off the async
    /// threads.
    pub fn way_to(&self, x: f64, z: f64) -> Option<Way> {
        let (router, truck, mode) = self.search_basis()?;
        let truck = truck?;
        if !is_position(x, z) {
            return None;
        }
        let point = [x as f32, z as f32];
        ways_to(&router, truck, &[point], DESTINATION_REACH_M, mode)?
            .pop()?
            .map(way_of)
    }

    /// The city nearest to a point and the country it is in. `None` when the
    /// map has no route data with city names, or the point is no place.
    pub fn locate(&self, x: f64, z: f64) -> Option<Whereabouts> {
        let router = Arc::clone(self.state().router.as_ref()?);
        let point = [x as f32, z as f32];
        if !point.iter().all(|v| v.is_finite()) {
            return None;
        }
        let near = router.graph().locate(point)?;
        Some(Whereabouts {
            city: near.city.to_owned(),
            country: near.country.map(str::to_owned),
            distance_m: near.distance_m,
        })
    }

    /// The stops of `kind` that are quickest to reach from the truck, the
    /// quickest first, to choose among. `None` when the truck's place is not
    /// known or the map has no route data; empty when none can be reached.
    /// This searches for routes, so call it off the async threads.
    pub fn nearby_stops(&self, kind: StopKind) -> Option<Vec<FoundStop>> {
        let (router, truck, mode) = self.search_basis()?;
        let truck = truck?;
        let ranked = ranked_stops(&router, truck, kind, mode)?;
        Some(
            ranked
                .into_iter()
                .take(STOPS_OFFERED)
                .map(|stop| FoundStop {
                    x: f64::from(stop.position[0]),
                    z: f64::from(stop.position[1]),
                    time_s: stop.way.time_s,
                    way: way_of(stop.way),
                })
                .collect(),
        )
    }
}

/// A stop the route can reach, with what it costs to get there.
struct RankedStop {
    position: [f32; 2],
    way: Reach,
}

/// How far each of `points` is for `truck` by the route that would
/// lead there, which ends on a road within `reach_m` of it. `None` when the truck
/// is not on a road.
fn ways_to(
    router: &Router,
    truck: Truck,
    points: &[[f32; 2]],
    reach_m: f32,
    mode: RouteMode,
) -> Option<Vec<Option<Reach>>> {
    let from = start_at(router, truck)?;
    Some(router.reach_near(from, points, reach_m, DESTINATION_SLACK_M, mode))
}

fn way_of(reach: Reach) -> Way {
    Way {
        road_m: reach.road_m,
        ferry_m: reach.ferry_m,
        train_m: reach.train_m,
        time_s: reach.time_s,
    }
}

/// The stops of `kind` among the nearest in a straight line that a route
/// reaches, the quickest first. `None` when the truck is not on a road;
/// empty when no stop can be reached.
fn ranked_stops(
    router: &Router,
    truck: Truck,
    kind: StopKind,
    mode: RouteMode,
) -> Option<Vec<RankedStop>> {
    let wanted = match kind {
        StopKind::Fuel => map_route::StopKind::Fuel,
        StopKind::Rest => map_route::StopKind::Rest,
        StopKind::Repair => map_route::StopKind::Repair,
        StopKind::Garage => map_route::StopKind::Garage,
    };
    let distance = |p: [f32; 2]| (p[0] - truck.here[0]).hypot(p[1] - truck.here[1]);
    let mut stops: Vec<[f32; 2]> = router
        .graph()
        .stops()
        .iter()
        .filter(|s| s.kind == wanted)
        .map(|s| s.position)
        .collect();
    stops.sort_by(|a, b| distance(*a).total_cmp(&distance(*b)));
    let places = distinct_places(&stops, STOPS_TRIED);
    let ways = ways_to(router, truck, &places, STOP_REACH_M, mode)?;
    let mut ranked: Vec<RankedStop> = places
        .into_iter()
        .zip(ways)
        .filter_map(|(stop, way)| {
            way.map(|way| RankedStop {
                position: stop,
                way,
            })
        })
        .collect();
    ranked.sort_by(|a, b| a.way.time_s.total_cmp(&b.way.time_s));
    Some(ranked)
}

/// The first `count` of `stops` that are places of their own, keeping their order.
fn distinct_places(stops: &[[f32; 2]], count: usize) -> Vec<[f32; 2]> {
    let mut places: Vec<[f32; 2]> = Vec::with_capacity(count);
    for &stop in stops {
        if places.len() == count {
            break;
        }
        let taken = places
            .iter()
            .any(|p| (p[0] - stop[0]).hypot(p[1] - stop[1]) < SAME_STOP_M);
        if !taken {
            places.push(stop);
        }
    }
    places
}

#[cfg(test)]
mod tests {
    use super::distinct_places;

    #[test]
    fn the_slots_of_one_parking_area_are_one_place() {
        let slots = [
            [0.0, 0.0],
            [20.0, 0.0],
            [40.0, 0.0],
            [900.0, 0.0],
            [910.0, 0.0],
            [2000.0, 0.0],
        ];
        assert_eq!(
            distinct_places(&slots, 5),
            [[0.0, 0.0], [900.0, 0.0], [2000.0, 0.0]]
        );
        assert_eq!(distinct_places(&slots, 2), [[0.0, 0.0], [900.0, 0.0]]);
    }
}
