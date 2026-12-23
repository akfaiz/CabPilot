//! Where the game's coaches stop: the station of a city, and the stops of tourist
//! jobs, each beside a viewpoint. The game names a stop of a job by the city or by
//! the viewpoint, never by the item on the map.

use crate::{Library, Point, Sectors};

/// Flag of a stop for tourists. Seen on the real map: no city has two stops
/// without it, and each stop with it has a viewpoint of its own close by.
const TOURIST: u32 = 1;
/// How far a tourist stop may be from its viewpoint, in meters. The farthest of
/// the real map is 112 m away.
const VIEWPOINT_WITHIN_M: f64 = 200.0;

/// A place a coach job can lead to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoachStop {
    /// Whether `id` is a viewpoint's, not a city's.
    pub viewpoint: bool,
    /// Token of the city, or of the viewpoint in the photo album.
    pub id: u64,
    /// World meters (x east, z south).
    pub position: Point,
}

/// The coach stops of the sectors that a job can name, sorted, so the same input
/// gives the same list.
pub fn coach_stops(library: &Library, sectors: &Sectors) -> Vec<CoachStop> {
    let mut out: Vec<CoachStop> = (sectors.bus_stops.iter())
        .filter_map(|stop| {
            let position = sectors.nodes.get(&stop.node).map_or(
                [f64::from(stop.position[0]), f64::from(stop.position[2])],
                |node| [node.position[0], node.position[2]],
            );
            let viewpoint = stop.flags & TOURIST != 0;
            let id = if viewpoint {
                viewpoint_at(library, sectors, position)?
            } else {
                stop.city
            };
            (id != 0 && position.iter().all(|v| v.is_finite())).then_some(CoachStop {
                viewpoint,
                id,
                position,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        (a.viewpoint, a.id)
            .cmp(&(b.viewpoint, b.id))
            .then(a.position[0].total_cmp(&b.position[0]))
            .then(a.position[1].total_cmp(&b.position[1]))
    });
    out
}

/// The album item of the viewpoint nearest to `p`.
fn viewpoint_at(library: &Library, sectors: &Sectors, p: Point) -> Option<u64> {
    (sectors.viewpoints.iter())
        .filter_map(|(uid, at)| {
            let away = (f64::from(at[0]) - p[0]).hypot(f64::from(at[2]) - p[1]);
            Some((away, *library.album_items.get(uid)?))
        })
        .filter(|(away, _)| *away <= VIEWPOINT_WITHIN_M)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, item)| item)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlacedBusStop;

    fn stop(flags: u32, city: u64, x: f32) -> PlacedBusStop {
        PlacedBusStop {
            uid: 0,
            flags,
            city,
            prefab: 0,
            node: 0,
            position: [x, 0.0, 0.0],
        }
    }

    #[test]
    fn a_city_has_its_station_and_a_viewpoint_its_tourist_stop() {
        let library = Library {
            album_items: [(70, 7), (80, 8)].into(),
            ..Library::default()
        };
        let sectors = Sectors {
            bus_stops: vec![
                // A tourist stop in a city is the viewpoint's, not the city's.
                stop(0x51, 5, 1000.0),
                stop(0x8000_0010, 5, 0.0),
                // No viewpoint near, and no city: nothing a job could name.
                stop(0x51, 0, 9000.0),
                stop(0x50, 0, 100.0),
            ],
            viewpoints: vec![(80, [1120.0, 0.0, 0.0]), (70, [1030.0, 0.0, 0.0])],
            ..Sectors::default()
        };
        assert_eq!(
            coach_stops(&library, &sectors),
            [
                CoachStop {
                    viewpoint: false,
                    id: 5,
                    position: [0.0, 0.0]
                },
                CoachStop {
                    viewpoint: true,
                    id: 7,
                    position: [1000.0, 0.0]
                },
            ]
        );
    }
}
