//! What the parsed map holds, in the shapes the tiles are built from.

use super::levels::{Piece, levels};
use super::pictures::Logos;
use super::report::Skipped;
use crate::icons;
use crate::route;
use map_tiles::{Area, AreaColor, Building, Line, Place, Poi, RoadClass, Route};
use scs_world::{
    FacilityKind, Library, Sectors, TrafficKind, building_footprint, facilities, place,
    road_polyline, shape_of, traffic_points,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// A country with no road of its own is named only where a road is this near to its label,
/// in meters: San Marino has roads, but none that say so.
const COUNTRY_ROAD_WITHIN_M: f64 = 5000.0;

/// Every visible road and prefab road link as straight lines in world meters,
/// and the area outlines of the visible prefabs. A line that passes over
/// another road has a `level` (see [`levels`]).
pub(super) fn collect_lines(
    library: &Library,
    sectors: &Sectors,
) -> (Vec<Line>, Vec<Area>, Skipped) {
    let mut lines = Vec::new();
    let mut areas = Vec::new();
    let mut skipped = Skipped::default();
    // The pieces of the roads that are drawn, for working out which passes over which.
    let mut pieces: Vec<Piece> = Vec::new();
    let mut piece_line: Vec<usize> = Vec::new();
    let mut item_nodes: Vec<Vec<u64>> = Vec::new();
    // The class of the roads that hang on each node (the widest, where several do).
    let mut node_class: HashMap<u64, RoadClass> = HashMap::new();
    for (road, hidden, _) in &sectors.roads {
        let secret = road.secret;
        // A hidden road is one the game keeps off its map: it still counts for
        // the land the roads imply, but the tiles do not carry it. A hidden road that is also secret is drawn
        // like any secret road, by its lanes. The others are classed by lanes.
        let class = if *hidden && !secret {
            RoadClass::Hidden
        } else {
            let Some(look) = library.looks.get(&road.look) else {
                skipped.roads_without_look += 1;
                continue;
            };
            let Some(class) = route::drawn_class(road, look) else {
                skipped.roads_without_lanes += 1;
                continue;
            };
            class
        };
        let Some(curve) = road_polyline(&sectors.nodes, road) else {
            skipped.roads_without_nodes += 1;
            continue;
        };
        // The height at each end, from the nodes the road hangs on.
        let (from, to) = match (
            sectors.nodes.get(&road.start_node),
            sectors.nodes.get(&road.end_node),
        ) {
            (Some(from), Some(to)) => (from.position[1], to.position[1]),
            _ => (f64::NAN, f64::NAN),
        };
        if class != RoadClass::Hidden {
            for node in [road.start_node, road.end_node] {
                node_class
                    .entry(node)
                    .and_modify(|known| *known = (*known).max(class))
                    .or_insert(class);
            }
        }
        let item = item_nodes.len() as u32;
        item_nodes.push(vec![road.start_node, road.end_node]);
        let count = (curve.len() - 1) as f64;
        for (k, pair) in curve.windows(2).enumerate() {
            if class != RoadClass::Hidden {
                let at = |i: f64| from + (to - from) * i / count;
                pieces.push(Piece {
                    a: pair[0],
                    b: pair[1],
                    height_a: at(k as f64),
                    height_b: at(k as f64 + 1.0),
                    item,
                });
                piece_line.push(lines.len());
            }
            lines.push(Line {
                a: pair[0],
                b: pair[1],
                class,
                secret,
                level: 0,
            });
        }
    }
    for prefab in &sectors.prefabs {
        let Some(descriptor) = library.descriptors.get(&prefab.token) else {
            if !prefab.hidden {
                skipped.prefabs_without_descriptor += 1;
            }
            continue;
        };
        let world = sectors.nodes_of(prefab, descriptor);
        let placement = world
            .as_ref()
            .and_then(|world| place(descriptor, world, prefab.origin));
        let Some(placement) = placement else {
            if !prefab.hidden {
                skipped.prefabs_without_nodes += 1;
            }
            continue;
        };
        let shape = shape_of(descriptor, &placement);
        // A hidden prefab gives no filled areas, and roads the tiles leave out
        // unless the prefab is secret.
        let hidden = prefab.hidden && !prefab.secret;
        // The roads the prefab joins, with where: its own roads take their class
        // (and so their width), or the road would change width at every junction.
        let attached: Vec<([f64; 2], RoadClass)> = world
            .iter()
            .flatten()
            .zip(&prefab.nodes)
            .filter_map(|(node, uid)| {
                Some(([node.position[0], node.position[2]], *node_class.get(uid)?))
            })
            .collect();
        // A prefab has no height of its own along its roads: the middle of its nodes.
        let height = world
            .as_ref()
            .map(|nodes| {
                nodes.iter().map(|n| n.position[1]).sum::<f64>() / nodes.len().max(1) as f64
            })
            .unwrap_or(f64::NAN);
        let item = item_nodes.len() as u32;
        item_nodes.push(prefab.nodes.clone());
        for (a, b) in shape.roads {
            let class = if hidden {
                RoadClass::Hidden
            } else {
                class_near(&attached, a, b)
            };
            if class != RoadClass::Hidden {
                pieces.push(Piece {
                    a,
                    b,
                    height_a: height,
                    height_b: height,
                    item,
                });
                piece_line.push(lines.len());
            }
            lines.push(Line {
                a,
                b,
                class,
                secret: prefab.secret,
                level: 0,
            });
        }
        if prefab.hidden {
            continue;
        }
        for (ring, flags) in shape.areas {
            areas.push(Area {
                ring,
                color: AreaColor::from_flags(flags),
            });
        }
    }
    for area in &sectors.map_areas {
        // Hidden and secret areas are not on the game's map; the navigation
        // colors are for the route planner and never drawn.
        if area.hidden || area.flags & 0x1000_0010 != 0 {
            continue;
        }
        let Some(color) = AreaColor::from_map_area(area.color) else {
            continue;
        };
        let ring: Option<Vec<[f64; 2]>> = area
            .nodes
            .iter()
            .map(|uid| {
                sectors
                    .nodes
                    .get(uid)
                    .map(|n| [n.position[0], n.position[2]])
            })
            .collect();
        match ring {
            Some(ring) if ring.len() >= 3 => areas.push(Area { ring, color }),
            _ => skipped.map_areas_without_nodes += 1,
        }
    }
    for (level, line) in levels(&pieces, &item_nodes).into_iter().zip(piece_line) {
        lines[line].level = level;
    }
    (lines, areas, skipped)
}

/// The class of a piece of prefab road from `a` to `b`: that of the road hanging
/// on the prefab's node nearest to it, so that a prefab is as wide as the roads
/// it joins. `Junction` where no road hangs on any node of the prefab.
fn class_near(attached: &[([f64; 2], RoadClass)], a: [f64; 2], b: [f64; 2]) -> RoadClass {
    let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    attached
        .iter()
        .min_by(|x, y| {
            let far = |p: [f64; 2]| (p[0] - middle[0]).hypot(p[1] - middle[1]);
            far(x.0).total_cmp(&far(y.0))
        })
        .map_or(RoadClass::Junction, |(_, class)| *class)
}

/// Road works, level crossings and traffic lights, as logo points with pictures
/// drawn here (the game has no map icon for them), from zoom 12; the lights, of
/// which a city has many, from 13.
pub(super) fn collect_traffic(library: &Library, sectors: &Sectors) -> Logos {
    let mut out = Logos::default();
    let points = traffic_points(library, sectors);
    for (kind, name, min_zoom, picture) in [
        (
            TrafficKind::Roadwork,
            "traffic-roadwork",
            12,
            icons::roadwork_icon(),
        ),
        (
            TrafficKind::RailCrossing,
            "traffic-railcrossing",
            12,
            icons::railcrossing_icon(),
        ),
        (
            TrafficKind::TrafficLight,
            "traffic-light",
            13,
            icons::traffic_light_icon(),
        ),
    ] {
        let Some(png) = picture else { continue };
        let before = out.points.len();
        out.points.extend(
            points
                .iter()
                .filter(|(k, _)| *k == kind)
                .map(|(_, position)| Poi {
                    position: *position,
                    kind: name.to_owned(),
                    name: String::new(),
                    min_zoom,
                }),
        );
        if out.points.len() > before {
            out.images.push((name.to_owned(), png));
        }
    }
    out
}

/// The ferry and train lines: one per pair of terminals, from the definitions of
/// the lines and where the terminals are placed. A line with points between its
/// ends is a smooth curve through them, using the direction given at each.
pub(super) fn collect_routes(library: &Library, sectors: &Sectors) -> Vec<Route> {
    // Where each terminal is, and whether it is a train terminal.
    let mut ports: HashMap<u64, ([f64; 2], bool)> = HashMap::new();
    for f in &sectors.ferries {
        let at = sectors
            .nodes
            .get(&f.node)
            .map_or([f64::from(f.position[0]), f64::from(f.position[2])], |n| {
                [n.position[0], n.position[2]]
            });
        ports.entry(f.port).or_insert((at, f.train));
    }
    // One line of each pair: the one with points between its ends, else the
    // one that starts at the smaller token.
    let mut chosen: BTreeMap<(u64, u64), &scs_map::FerryConnection> = BTreeMap::new();
    for c in &library.ferry_connections {
        let key = (c.from.min(c.to), c.from.max(c.to));
        let better = |old: &scs_map::FerryConnection| {
            (c.via.is_empty(), c.from) < (old.via.is_empty(), old.from)
        };
        match chosen.get(&key) {
            Some(old) if !better(old) => {}
            _ => {
                chosen.insert(key, c);
            }
        }
    }
    let mut routes = Vec::new();
    for c in chosen.into_values() {
        let (Some(&(from, train)), Some(&(to, _))) = (ports.get(&c.from), ports.get(&c.to)) else {
            continue;
        };
        let points = route::ferry_curve(from, to, &c.via);
        let mut names: Vec<&str> = [c.from, c.to]
            .iter()
            .filter_map(|t| library.ferry_names.get(t).map(String::as_str))
            .collect();
        names.sort_unstable();
        routes.push(Route {
            points,
            kind: if train { "train" } else { "ferry" }.to_owned(),
            name: names.join(" – "),
        });
    }
    routes
}

/// The footprint of every building model placed on the map.
pub(super) fn collect_buildings(library: &Library, sectors: &Sectors) -> Vec<Building> {
    sectors
        .models
        .iter()
        .filter_map(|m| {
            let bounds = library.buildings.get(&m.model)?;
            let node = sectors.nodes.get(&m.node)?;
            let (ring, height) = building_footprint(bounds, m.scale, node)?;
            // Under a meter is a fence or a wall, not worth a polygon.
            (height >= 1.0).then(|| Building {
                ring: ring.to_vec(),
                height: height.round().min(f64::from(u16::MAX)) as u16,
            })
        })
        .collect()
}

/// An icon for every facility the game's map marks: gas stations,
/// rest areas, service stations, weigh stations, dealers, garages, recruitment
/// agencies and landmarks. They show from zoom 11, where a tablet screen is a
/// few kilometers wide; the rarer ones from 10, since there are few of them.
pub(super) fn collect_pois(library: &Library, sectors: &Sectors) -> Vec<Poi> {
    facilities(library, sectors)
        .into_iter()
        .map(|f| Poi {
            position: f.position,
            kind: f.kind.name().to_owned(),
            name: f.label,
            min_zoom: match f.kind {
                FacilityKind::Gas
                | FacilityKind::Parking
                | FacilityKind::Landmark
                | FacilityKind::BusStation
                | FacilityKind::Viewpoint => 11,
                _ => 10,
            },
        })
        .collect()
}

/// One label per city: the city items of a city (there are several, one per
/// part of it) become a point at their mean position. The rank and the first
/// zoom come from the population: 1 from 500,000 (zoom 6), 2 from 150,000
/// (zoom 8), 3 from 50,000 (zoom 10), 4 for the rest and for a city whose
/// definition gives none (zoom 11). Cities with no definition get no label;
/// the second value counts those cities (distinct tokens). Sorted by token, so
/// the same input gives the same package. A city is named as the game's English
/// localization names it (`l10n`: Copenhagen), else by its own name (København).
pub(super) fn city_places(
    items: impl Iterator<Item = (u64, [f32; 3])>,
    defs: &std::collections::HashMap<u64, scs_map::CityDef>,
    l10n: &std::collections::HashMap<String, String>,
) -> (Vec<Place>, usize) {
    let mut grouped: std::collections::BTreeMap<u64, (f64, f64, usize)> = Default::default();
    for (token, position) in items {
        let (x, z) = (f64::from(position[0]), f64::from(position[2]));
        if !x.is_finite() || !z.is_finite() {
            continue;
        }
        let entry = grouped.entry(token).or_default();
        entry.0 += x;
        entry.1 += z;
        entry.2 += 1;
    }
    let (mut places, mut unnamed) = (Vec::new(), 0);
    for (token, (x, z, count)) in grouped {
        let Some(def) = defs.get(&token) else {
            unnamed += 1;
            continue;
        };
        let (rank, min_zoom) = match def.population {
            Some(p) if p >= 500_000 => (1, 6),
            Some(p) if p >= 150_000 => (2, 8),
            Some(p) if p >= 50_000 => (3, 10),
            _ => (4, 11),
        };
        places.push(Place {
            position: [x / count as f64, z / count as f64],
            name: def.display_name(l10n).to_owned(),
            rank,
            min_zoom,
        });
    }
    (places, unnamed)
}

/// The ids of the countries that have a road, from the nodes the roads hang on.
pub(super) fn road_countries(sectors: &Sectors) -> HashSet<u32> {
    sectors
        .roads
        .iter()
        .flat_map(|(road, ..)| [road.start_node, road.end_node])
        .filter_map(|uid| sectors.nodes.get(&uid))
        .map(scs_map::Node::country)
        .collect()
}

/// The names of the countries, places of rank 0. A map defines countries it has nothing
/// in (ProMods has China, the game a hidden winter land): one with no road of its own
/// (`with_roads`) and none at its label is left out, and its land stays bare.
pub(super) fn country_places(
    countries: &[scs_map::CountryDef],
    with_roads: &HashSet<u32>,
    lines: &[Line],
) -> Vec<Place> {
    let road_at = |[x, z]: [f64; 2]| {
        lines
            .iter()
            .any(|l| (l.a[0] - x).hypot(l.a[1] - z) <= COUNTRY_ROAD_WITHIN_M)
    };
    countries
        .iter()
        .filter(|c| with_roads.contains(&c.id) || road_at(c.position))
        .map(|c| Place {
            position: c.position,
            name: c.name.clone(),
            rank: 0,
            min_zoom: 6,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_country_is_named_only_where_the_map_has_a_road_in_it() {
        let country = |id: u32, key: &str, x: f64| scs_map::CountryDef {
            id,
            key: key.to_owned(),
            name: key.to_uppercase(),
            name_key: None,
            position: [x, 0.0],
            imperial_units: false,
        };
        let countries = [
            // Its label is far from its roads.
            country(1, "wide", 90_000.0),
            // Its roads do not say whose they are.
            country(2, "tiny", 4000.0),
            country(3, "empty", 15_000.0),
        ];
        let road = Line {
            a: [0.0, 0.0],
            b: [100.0, 0.0],
            class: RoadClass::Main,
            secret: false,
            level: 0,
        };
        let places = country_places(&countries, &HashSet::from([0, 1]), &[road]);
        let names: Vec<(&str, u8)> = places.iter().map(|p| (p.name.as_str(), p.rank)).collect();
        assert_eq!(names, [("WIDE", 0), ("TINY", 0)]);
    }

    #[test]
    fn a_city_is_one_label_at_the_mean_of_its_items_ranked_by_population() {
        let def = |name: &str, population| scs_map::CityDef {
            id: name.to_lowercase(),
            token: scs_map::string_to_token(&name.to_lowercase()).unwrap(),
            name: name.to_owned(),
            name_key: None,
            population,
            country: None,
        };
        let big = def("Berlin", Some(3_500_000));
        let mid = def("Kiel", Some(250_000));
        let small = def("Dorf", Some(9_000));
        let nameless_pop = def("Quiet", None);
        let defs: std::collections::HashMap<u64, scs_map::CityDef> =
            [&big, &mid, &small, &nameless_pop]
                .into_iter()
                .map(|d| (d.token, d.clone()))
                .collect();
        let unknown = scs_map::string_to_token("nowhere").unwrap();
        let items = vec![
            (big.token, [0.0_f32, 0.0, 0.0]),
            (big.token, [100.0, 0.0, 200.0]),
            (mid.token, [5.0, 0.0, 5.0]),
            (small.token, [1.0, 0.0, 1.0]),
            (nameless_pop.token, [2.0, 0.0, 2.0]),
            (unknown, [3.0, 0.0, 3.0]),
            (unknown, [4.0, 0.0, 4.0]),
            (mid.token, [f32::NAN, 0.0, 1.0]),
        ];
        let (places, unnamed) = city_places(items.into_iter(), &defs, &Default::default());
        assert_eq!(unnamed, 1, "one city, not two items");
        let by_name = |n: &str| places.iter().find(|p| p.name == n).unwrap();
        assert_eq!(places.len(), 4);
        assert_eq!(by_name("Berlin").position, [50.0, 100.0]);
        assert_eq!((by_name("Berlin").rank, by_name("Berlin").min_zoom), (1, 6));
        assert_eq!((by_name("Kiel").rank, by_name("Kiel").min_zoom), (2, 8));
        assert_eq!((by_name("Dorf").rank, by_name("Dorf").min_zoom), (4, 11));
        assert_eq!((by_name("Quiet").rank, by_name("Quiet").min_zoom), (4, 11));
    }

    #[test]
    fn a_city_is_named_as_the_english_localization_has_it_else_by_its_own_name() {
        let def = |id: &str, name: &str, key: Option<&str>| scs_map::CityDef {
            id: id.to_owned(),
            token: scs_map::string_to_token(id).unwrap(),
            name: name.to_owned(),
            name_key: key.map(str::to_owned),
            population: Some(600_000),
            country: None,
        };
        let copenhagen = def("copenhagen", "København", Some("copenhagen"));
        let unlisted = def("dorf", "Dorf", Some("dorf"));
        let plain = def("plain", "Plain", None);
        let defs: std::collections::HashMap<u64, scs_map::CityDef> =
            [&copenhagen, &unlisted, &plain]
                .into_iter()
                .map(|d| (d.token, d.clone()))
                .collect();
        let l10n: std::collections::HashMap<String, String> =
            [("copenhagen".to_owned(), "Copenhagen".to_owned())].into();
        let items = defs.keys().map(|t| (*t, [0.0_f32, 0.0, 0.0]));
        let (places, _) = city_places(items, &defs, &l10n);
        let mut names: Vec<&str> = places.iter().map(|p| p.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["Copenhagen", "Dorf", "Plain"]);
    }

    fn empty_library() -> Library {
        Library {
            defs: Default::default(),
            descriptors: Default::default(),
            semaphore_profiles: Default::default(),
            looks: Default::default(),
            cities: Default::default(),
            companies: Default::default(),
            water_materials: Default::default(),
            terrain_profiles: Default::default(),
            buildings: Default::default(),
            l10n: Default::default(),
            album: Default::default(),
            album_items: Default::default(),
            countries: Vec::new(),
            lane_classes: Default::default(),
            truck_limits: Default::default(),
            ferry_names: Default::default(),
            ferry_connections: Vec::new(),
            buildings_unreadable: 0,
            look_files: 0,
            look_total: 0,
            look_conflicts: 0,
            def_files: 0,
            def_total: 0,
            conflicts: 0,
            missing: 0,
            failed: 0,
            versions: Default::default(),
            samples: Vec::new(),
        }
    }

    /// A hidden road is left to the land only; a secret one stays on the map,
    /// hidden or not, classed by its lanes.
    #[test]
    fn hidden_roads_get_the_hidden_class_unless_they_are_secret() {
        let node = |uid: u64, x: f64| scs_map::Node {
            uid,
            position: [x, 0.0, 0.0],
            rotation: [1.0, 0.0, 0.0, 0.0],
            flags: 0,
        };
        let mut sectors = Sectors::default();
        sectors.nodes.insert(1, node(1, 0.0));
        sectors.nodes.insert(2, node(2, 100.0));
        let look = scs_map::RoadLook {
            name: "look1".into(),
            token: 7,
            title: None,
            lanes_left: Vec::new(),
            lanes_right: vec!["traffic_lane.road.local".into()],
            size_left: None,
            size_right: None,
            offset: 0.0,
        };
        let mut library = empty_library();
        library.looks.insert(look.token, look);
        // (hidden, secret) of each road, in order.
        let flags = [(false, false), (true, false), (true, true), (false, true)];
        for (hidden, secret) in flags {
            let road = scs_map::RoadItem {
                look: 7,
                start_node: 1,
                end_node: 2,
                secret,
                variants: [0; 2],
            };
            sectors.roads.push((road, hidden, [0.0; 3]));
        }

        let (lines, _, skipped) = collect_lines(&library, &sectors);

        assert_eq!(skipped.roads_without_look, 0);
        let per_road = lines.len() / flags.len();
        assert!(per_road > 0 && lines.len() % flags.len() == 0);
        let got: Vec<(RoadClass, bool)> = lines
            .chunks(per_road)
            .map(|road| {
                assert!(
                    road.iter()
                        .all(|l| (l.class, l.secret) == (road[0].class, road[0].secret))
                );
                (road[0].class, road[0].secret)
            })
            .collect();
        assert_eq!(
            got,
            [
                (RoadClass::Local, false),
                (RoadClass::Hidden, false),
                (RoadClass::Local, true),
                (RoadClass::Local, true),
            ]
        );
    }

    /// One look serves for streets and motorways: the road names which it is, for each side.
    #[test]
    fn a_road_is_drawn_as_the_lane_variant_it_names() {
        let look = |left: &[&str], right: &[&str]| {
            let lanes = |names: &[&str]| names.iter().map(|&n| n.to_owned()).collect();
            scs_map::RoadLook {
                name: "look1".into(),
                token: 7,
                title: None,
                lanes_left: lanes(left),
                lanes_right: lanes(right),
                size_left: None,
                size_right: None,
                offset: 0.0,
            }
        };
        let (local, motorway) = ("traffic_lane.road.local", "traffic_lane.road.motorway");
        let one_way = look(&[], &[local]);
        let two_way = look(&[local], &[local]);
        for (look, variants, expected) in [
            (&one_way, ["", ""], Some(RoadClass::Local)),
            (&one_way, ["motorway", ""], Some(RoadClass::Motorway)),
            (&one_way, ["expressway", ""], Some(RoadClass::Main)),
            (&one_way, ["", "motorway"], Some(RoadClass::Local)),
            (&one_way, ["tram", ""], Some(RoadClass::Local)),
            (&two_way, ["", "motorway"], Some(RoadClass::Motorway)),
            (&look(&[], &[motorway]), ["", ""], Some(RoadClass::Motorway)),
            (
                &look(&[], &[motorway]),
                ["local_road", ""],
                Some(RoadClass::Local),
            ),
            (&look(&[], &[]), ["motorway", "motorway"], None),
        ] {
            let road = scs_map::RoadItem {
                look: 7,
                start_node: 1,
                end_node: 2,
                secret: false,
                variants: variants.map(|name| scs_map::string_to_token(name).unwrap()),
            };
            assert_eq!(route::drawn_class(&road, look), expected, "{variants:?}");
        }
    }

    #[test]
    fn a_prefab_road_takes_the_class_of_the_road_at_the_nearest_node() {
        let attached = [
            ([0.0, 0.0], RoadClass::Motorway),
            ([100.0, 0.0], RoadClass::Local),
        ];
        let near = |a, b| class_near(&attached, a, b);
        assert_eq!(near([5.0, 1.0], [15.0, 1.0]), RoadClass::Motorway);
        assert_eq!(near([85.0, 0.0], [95.0, 3.0]), RoadClass::Local);
        // Left of the first node: still the first one's.
        assert_eq!(near([-30.0, 0.0], [-20.0, 0.0]), RoadClass::Motorway);
        assert_eq!(class_near(&[], [0.0, 0.0], [1.0, 1.0]), RoadClass::Junction);
    }
}
