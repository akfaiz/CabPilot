//! What a road is to a truck: which ways it goes, how fast, and which class it has.

use std::cmp::Reverse;
use std::collections::HashMap;

use map_tiles::RoadClass;
use scs_world::{Library, Sectors};

/// Free-flow speeds in meters per second, for a road whose look, country or
/// limit table the game files do not give (the limit of a truck is read there
/// where it exists; these are what is left). Only their relation matters: the route time
/// is an estimate of the game's, not a measurement.
const MOTORWAY_MPS: f32 = 25.0;
const EXPRESSWAY_MPS: f32 = 19.0;
const LOCAL_MPS: f32 = 13.0;

/// Which way(s) a road with this look carries traffic: `(start to end, end to start)`.
pub(super) fn directions(left: bool, right: bool) -> Option<(bool, bool)> {
    match (left, right) {
        (true, true) => Some((true, true)),
        (false, true) => Some((true, false)),
        (true, false) => Some((false, true)),
        (false, false) => None,
    }
}

/// Whether a truck can drive on a lane: not the lane of a railway or a tramway.
/// A lane the game files give no speed class for counts as a road, unless its
/// name says it is a rail.
fn carries_trucks(library: &Library, lane: &str) -> bool {
    library
        .lane_classes
        .get(lane)
        .map_or(!lane.contains(".rail."), |class| {
            class_rank(class).is_some()
        })
}

/// Whether any of the lanes carries trucks.
pub(super) fn any_carries_trucks(library: &Library, lanes: &[String]) -> bool {
    lanes.iter().any(|lane| carries_trucks(library, lane))
}

/// Which country a road is in: from the country id in the flags of its nodes,
/// and for a road whose nodes carry none (about one in ten), the country of
/// the nearest nodes that do.
pub(super) struct CountryMap<'a> {
    keys: HashMap<u32, &'a str>,
    /// The country most nodes of each square of `CELL_M` meters carry.
    cells: HashMap<(i32, i32), u32>,
}

impl<'a> CountryMap<'a> {
    const CELL_M: f64 = 1000.0;
    /// How many squares out to look for a country, so a road far from any
    /// (a mod's far corner of the map) stays without.
    const REACH: i32 = 4;

    pub(super) fn new(library: &'a Library, sectors: &Sectors) -> Self {
        let mut counts: HashMap<(i32, i32), HashMap<u32, u32>> = HashMap::new();
        for node in sectors.nodes.values() {
            let id = node.country();
            if id != 0 {
                *counts
                    .entry(Self::cell(node.position[0], node.position[2]))
                    .or_default()
                    .entry(id)
                    .or_default() += 1;
            }
        }
        Self {
            keys: library
                .countries
                .iter()
                .map(|c| (c.id, c.key.as_str()))
                .collect(),
            cells: counts
                .into_iter()
                .filter_map(|(cell, ids)| {
                    // Ties go to the lower id, so a build is the same every time.
                    ids.into_iter()
                        .max_by_key(|(id, n)| (*n, Reverse(*id)))
                        .map(|(id, _)| (cell, id))
                })
                .collect(),
        }
    }

    fn cell(x: f64, z: f64) -> (i32, i32) {
        (
            (x / Self::CELL_M).floor() as i32,
            (z / Self::CELL_M).floor() as i32,
        )
    }

    fn of_road(
        &self,
        sectors: &Sectors,
        road: &scs_map::RoadItem,
    ) -> Result<&'a str, &'static str> {
        let nodes = [road.start_node, road.end_node].map(|uid| sectors.nodes.get(&uid));
        let id = nodes
            .iter()
            .flatten()
            .map(|n| n.country())
            .find(|id| *id != 0)
            .or_else(|| {
                let at = nodes.iter().flatten().next()?;
                self.nearest(at.position[0], at.position[2])
            })
            .ok_or("no country at the road, nor near it")?;
        self.keys
            .get(&id)
            .copied()
            .ok_or("the country id has no country definition")
    }

    /// The country of the nearest square that has one, looking ring by ring.
    fn nearest(&self, x: f64, z: f64) -> Option<u32> {
        let (cx, cz) = Self::cell(x, z);
        (0..=Self::REACH).find_map(|ring| {
            let mut best: Option<(i64, u32)> = None;
            for dx in -ring..=ring {
                for dz in -ring..=ring {
                    if dx.abs().max(dz.abs()) != ring {
                        continue;
                    }
                    if let Some(&id) = self.cells.get(&(cx + dx, cz + dz)) {
                        let d = i64::from(dx * dx + dz * dz);
                        if best.is_none_or(|(bd, bid)| (d, id) < (bd, bid)) {
                            best = Some((d, id));
                        }
                    }
                }
            }
            best.map(|(_, id)| id)
        })
    }
}

/// How fast a speed class is, to pick the fastest lane of a road.
fn class_rank(class: &str) -> Option<u8> {
    match class {
        // ETS2's names, and ATS's.
        "motorway" | "freeway" => Some(3),
        "expressway" | "divided_road" => Some(2),
        "local_road" => Some(1),
        "slow_road" => Some(0),
        _ => None, // rail, no vehicles: not a road a truck drives
    }
}

/// The speed class a side of a road has by the lane variant the road names for it, whatever the
/// lanes of its look are; `None` when it names none, or one that is no class.
fn variant_class(lanes: &[String], variant: u64) -> Option<String> {
    let name = scs_map::token_to_string(variant);
    (!lanes.is_empty() && class_rank(&name).is_some()).then_some(name)
}

/// The class a road is drawn as: each side by its lane variant, else by the names of its look's
/// lanes, and the larger of the two. `None` when it has no lanes.
pub(crate) fn drawn_class(road: &scs_map::RoadItem, look: &scs_map::RoadLook) -> Option<RoadClass> {
    let of_side = |lanes: &[String], variant: u64| match variant_class(lanes, variant)
        .and_then(|class| class_rank(&class))
    {
        Some(3) => Some(RoadClass::Motorway),
        Some(2) => Some(RoadClass::Main),
        Some(_) => Some(RoadClass::Local),
        None => RoadClass::of_lanes(lanes.iter().map(String::as_str)),
    };
    let [right, left] = road.variants;
    of_side(&look.lanes_right, right).max(of_side(&look.lanes_left, left))
}

/// The game's speed class of the fastest lane of a road. A side whose lane variant is named like a
/// class is of that class, whatever the lanes of its look are.
fn speed_class(
    library: &Library,
    road: &scs_map::RoadItem,
    look: &scs_map::RoadLook,
) -> Option<String> {
    let of_side = |lanes: &[String], variant: u64| {
        variant_class(lanes, variant).or_else(|| {
            lanes
                .iter()
                .filter_map(|lane| library.lane_classes.get(lane.as_str()))
                .filter(|class| class_rank(class).is_some())
                .max_by_key(|class| class_rank(class))
                .cloned()
        })
    };
    let [right, left] = road.variants;
    of_side(&look.lanes_right, right)
        .into_iter()
        .chain(of_side(&look.lanes_left, left))
        .max_by_key(|class| class_rank(class))
}

/// What a road with this `look` is built as: its speed class by the game's own table, else what the
/// lanes' names say.
pub(super) fn road_class(
    library: &Library,
    road: &scs_map::RoadItem,
    look: &scs_map::RoadLook,
) -> map_route::RoadClass {
    match speed_class(library, road, look).and_then(|class| class_rank(&class)) {
        Some(3) => map_route::RoadClass::Highway,
        Some(2) => map_route::RoadClass::Divided,
        Some(_) => map_route::RoadClass::Local,
        None => match drawn_class(road, look) {
            Some(RoadClass::Motorway) => map_route::RoadClass::Highway,
            Some(RoadClass::Main) => map_route::RoadClass::Divided,
            Some(_) => map_route::RoadClass::Local,
            None => map_route::RoadClass::Unknown,
        },
    }
}

/// The fastest a truck may drive on a road with this `look` in the country of
/// the road's nodes, in m/s, from the game's own tables: the speed
/// class of its fastest lane, the country's limit for that class. `None` when
/// the look, the country or the table does not say; the caller then keeps the
/// speed of the road's class. The limit inside built-up areas is not used: the
/// map does not say where they are.
pub(super) fn truck_limit_mps(
    library: &Library,
    sectors: &Sectors,
    countries: &CountryMap,
    road: &scs_map::RoadItem,
    look: &scs_map::RoadLook,
) -> Result<f32, &'static str> {
    let class =
        speed_class(library, road, look).ok_or("no lane of the look has a known speed class")?;
    let key = countries.of_road(sectors, road)?;
    let table = library
        .truck_limits
        .get(key)
        .ok_or("the country has no speed limit table for trucks")?;
    // The tables have no `slow_road`: such a road is a local road for the limit.
    let class = if class == "slow_road" {
        "local_road"
    } else {
        class.as_str()
    };
    let limit = table
        .get(class)
        .ok_or("the country's table has no limit for the class")?;
    let kmh = [limit.limit_kmh, limit.max_kmh]
        .into_iter()
        .find(|v| *v > 0.0)
        .ok_or("the limit for the class is 0")?;
    // Never above what the A* heuristic assumes, never a crawl.
    Ok((kmh / 3.6).clamp(2.0, map_route::FASTEST_MPS))
}

/// The speed of a road whose limit the game files do not give.
pub(super) fn class_speed(class: Option<RoadClass>) -> f32 {
    match class {
        Some(RoadClass::Motorway) => MOTORWAY_MPS,
        Some(RoadClass::Main) => EXPRESSWAY_MPS,
        _ => LOCAL_MPS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(cells: &[((i32, i32), u32)]) -> CountryMap<'static> {
        CountryMap {
            keys: HashMap::from([(5, "germany"), (4, "france")]),
            cells: cells.iter().copied().collect(),
        }
    }

    #[test]
    fn rail_and_tram_classes_are_no_road_for_a_truck() {
        assert_eq!(class_rank("motorway"), Some(3));
        assert!(class_rank("expressway") > class_rank("local_road"));
        assert!(class_rank("local_road") > class_rank("slow_road"));
        assert_eq!(class_rank("freeway"), class_rank("motorway"));
        assert_eq!(class_rank("divided_road"), class_rank("expressway"));
        for class in ["rail_train", "rail_tram", "rail_train_high_speed", ""] {
            assert_eq!(class_rank(class), None, "{class}");
        }
    }

    #[test]
    fn a_road_is_of_the_class_of_its_fastest_lane() {
        use map_route::RoadClass::{Divided, Highway, Local, Unknown};
        let mut library = Library::default();
        for (lane, class) in [
            ("traffic_lane.road.motorway.low_density", "motorway"),
            ("traffic_lane.fwy", "freeway"),
            ("traffic_lane.road.expressway", "expressway"),
            ("traffic_lane.split", "divided_road"),
            ("traffic_lane.road.local", "local_road"),
            ("traffic_lane.road.slow", "slow_road"),
            // Named as one thing and driven as another: the game's table is right.
            ("traffic_lane.road.motorway.exit", "local_road"),
            ("traffic_lane.rail", "rail_train"),
        ] {
            library.lane_classes.insert(lane.into(), class.into());
        }
        let of_variants = |left: &[&str], right: &[&str], variants: [&str; 2]| {
            let lanes = |names: &[&str]| names.iter().map(|&n| n.to_owned()).collect();
            let look = scs_map::RoadLook {
                name: "look".into(),
                token: 1,
                title: None,
                lanes_left: lanes(left),
                lanes_right: lanes(right),
                size_left: None,
                size_right: None,
                offset: 0.0,
            };
            let road = scs_map::RoadItem {
                look: 1,
                start_node: 1,
                end_node: 2,
                secret: false,
                variants: variants.map(|name| scs_map::string_to_token(name).unwrap()),
            };
            road_class(&library, &road, &look)
        };
        let class = |left: &[&str], right: &[&str]| of_variants(left, right, ["", ""]);
        assert_eq!(
            class(&[], &["traffic_lane.road.motorway.low_density"]),
            Highway
        );
        assert_eq!(class(&["traffic_lane.fwy"], &[]), Highway);
        assert_eq!(class(&[], &["traffic_lane.road.expressway"]), Divided);
        assert_eq!(class(&["traffic_lane.split"; 2], &[]), Divided);
        assert_eq!(class(&["traffic_lane.road.slow"], &[]), Local);
        assert_eq!(class(&[], &["traffic_lane.road.motorway.exit"]), Local);
        assert_eq!(
            class(
                &["traffic_lane.road.local"],
                &["traffic_lane.rail", "traffic_lane.road.expressway"]
            ),
            Divided
        );
        // Not in the table: by the lane's name.
        assert_eq!(class(&[], &["mod.motorway"]), Highway);
        assert_eq!(class(&[], &["mod.divided"]), Divided);
        assert_eq!(class(&[], &["mod.track"]), Local);
        assert_eq!(class(&[], &[]), Unknown);
        // A look for streets and motorways alike: the road says which it is, for each side with lanes.
        let local = ["traffic_lane.road.local"];
        for (left, right, variants, expected) in [
            (&[][..], &local[..], ["motorway", ""], Highway),
            (&local, &local, ["", "expressway"], Divided),
            (&local, &local, ["local_road", "motorway"], Highway),
            (&[], &local, ["", "motorway"], Local),
            (&[], &local, ["tram", ""], Local),
            (&[], &["traffic_lane.fwy"], ["local_road", ""], Local),
        ] {
            assert_eq!(of_variants(left, right, variants), expected, "{variants:?}");
        }
    }

    #[test]
    fn a_road_without_a_country_takes_the_nearest_one() {
        let countries = map(&[((0, 0), 5), ((3, 0), 4)]);
        // In its own square, then the next one over, then the nearer of two.
        assert_eq!(countries.nearest(500.0, 500.0), Some(5));
        assert_eq!(countries.nearest(1500.0, 500.0), Some(5));
        assert_eq!(countries.nearest(2500.0, 500.0), Some(4));
        // Negative coordinates fall in negative squares.
        assert_eq!(countries.nearest(-500.0, -500.0), Some(5));
    }

    #[test]
    fn a_road_far_from_any_country_stays_without() {
        let countries = map(&[((0, 0), 5)]);
        assert_eq!(countries.nearest(50_000.0, 0.0), None);
    }

    #[test]
    fn equally_near_squares_choose_the_lower_id_every_time() {
        let countries = map(&[((-1, 0), 5), ((1, 0), 4)]);
        for _ in 0..20 {
            assert_eq!(countries.nearest(500.0, 500.0), Some(4));
        }
    }
}
