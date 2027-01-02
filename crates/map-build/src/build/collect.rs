//! What the parsed map holds, in the shapes the tiles are built from.

use super::levels::{Piece, Standing, standings};
use super::pictures::Logos;
use super::report::Skipped;
use crate::icons;
use crate::route;
use map_tiles::{Area, AreaColor, Fade, Line, Place, Poi, RoadClass, Route};
use scs_map::{Node, PrefabDescriptor};
use scs_world::{
    FacilityKind, Library, Sectors, TrafficKind, facilities, place, road_polyline, shape_of,
    traffic_points,
};
use std::collections::{BTreeMap, HashMap};

/// A country with no road of its own is named only where a road is this near to its label,
/// in meters: San Marino has roads, but none that say so.
const COUNTRY_ROAD_WITHIN_M: f64 = 5000.0;

/// Every visible road and prefab road link as straight lines in world meters,
/// the shades of the roads near a crossing, and the area outlines of the visible
/// prefabs. A line that passes over another road has a `level` (see [`standings`]). The
/// pieces are the drawn roads once more, with their heights.
pub(super) fn collect_lines(
    library: &Library,
    sectors: &Sectors,
) -> (Vec<Line>, Vec<Fade>, Vec<Area>, Vec<Piece>, Skipped) {
    let mut lines = Vec::new();
    let mut areas = Vec::new();
    let mut skipped = Skipped::default();
    // The pieces of the roads that are drawn, for working out which passes over which.
    let mut pieces: Vec<Piece> = Vec::new();
    let mut piece_line: Vec<usize> = Vec::new();
    let mut item_nodes: Vec<Vec<u64>> = Vec::new();
    // The class of the roads that hang on each node (the widest, where several do).
    let mut node_class: HashMap<u64, RoadClass> = HashMap::new();
    let mut road_ends = RoadEnds::default();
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
            if let (Some(from), Some(to)) = (
                sectors.nodes.get(&road.start_node),
                sectors.nodes.get(&road.end_node),
            ) {
                road_ends.add(from.position, to.position, class);
            }
        }
        let item = item_nodes.len() as u32;
        item_nodes.push(vec![road.start_node, road.end_node]);
        let count = (curve.len() - 1) as f64;
        for (k, pair) in curve.windows(2).enumerate() {
            let at = |i: f64| from + (to - from) * i / count;
            let ends = [at(k as f64), at(k as f64 + 1.0)];
            for (a, b, [height_a, height_b]) in short_pieces(pair[0], pair[1], ends, longest(class))
            {
                if class != RoadClass::Hidden {
                    pieces.push(Piece {
                        a,
                        b,
                        height_a,
                        height_b,
                        item,
                    });
                    piece_line.push(lines.len());
                }
                lines.push(Line {
                    a,
                    b,
                    class,
                    secret,
                    level: 0,
                });
            }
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
        let mut attached: Vec<([f64; 2], RoadClass)> = world
            .iter()
            .flatten()
            .zip(&prefab.nodes)
            .filter_map(|(node, uid)| {
                Some(([node.position[0], node.position[2]], *node_class.get(uid)?))
            })
            .collect();
        // A prefab has no height of its own along its roads: it comes from its nodes.
        let nodes: Vec<[f64; 3]> = world
            .iter()
            .flatten()
            .map(|n| n.position.map(f64::from))
            .collect();
        let item = item_nodes.len() as u32;
        item_nodes.push(prefab.nodes.clone());
        let mut roads = shape.roads;
        if let Some(world) = world.as_ref().filter(|_| roads.is_empty() && !hidden) {
            // A gate can also lie over the ends of roads without sharing their nodes.
            let joined: Vec<Option<RoadClass>> = (prefab.nodes.iter().zip(world))
                .map(|(uid, node)| {
                    (node_class.get(uid).copied()).or_else(|| road_ends.class_at(node.position))
                })
                .collect();
            attached = (world.iter().zip(&joined))
                .filter_map(|(node, class)| Some(([node.position[0], node.position[2]], (*class)?)))
                .collect();
            roads = straight_through(descriptor, prefab.origin, world, &joined, &road_ends);
        }
        for (a, b) in roads {
            let class = if hidden {
                RoadClass::Hidden
            } else {
                class_near(&attached, a, b)
            };
            let ends = [height_between(&nodes, a), height_between(&nodes, b)];
            for (a, b, [height_a, height_b]) in short_pieces(a, b, ends, longest(class)) {
                if class != RoadClass::Hidden {
                    pieces.push(Piece {
                        a,
                        b,
                        height_a,
                        height_b,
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
    let standings = standings(&pieces, &item_nodes);
    for (standing, &line) in standings.iter().zip(&piece_line) {
        lines[line].level = standing.level;
    }
    let near: Vec<(&Line, Standing)> = (piece_line.iter().map(|&line| &lines[line]))
        .zip(standings)
        .collect();
    let fades = fades_of(&near);
    (lines, fades, areas, pieces, skipped)
}

/// Where the drawn roads end, by place: for a prefab that has no node in common with the roads it
/// lies over. Kept in cells of [`ROAD_END_M`].
#[derive(Default)]
struct RoadEnds(HashMap<[i64; 2], Vec<RoadEnd>>);

struct RoadEnd {
    at: [f64; 3],
    /// The road's other end.
    other: [f64; 3],
    class: RoadClass,
}

/// How near (meters) two ends are that are one place.
const ROAD_END_M: f64 = 1.0;

impl RoadEnds {
    fn cell(at: [f64; 3]) -> [i64; 2] {
        [at[0], at[2]].map(|v| (v / ROAD_END_M).floor() as i64)
    }

    fn same(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() <= ROAD_END_M)
    }

    fn add(&mut self, from: [f64; 3], to: [f64; 3], class: RoadClass) {
        for (at, other) in [(from, to), (to, from)] {
            let end = RoadEnd { at, other, class };
            self.0.entry(Self::cell(at)).or_default().push(end);
        }
    }

    fn near(&self, at: [f64; 3]) -> impl Iterator<Item = &RoadEnd> {
        let [x, z] = Self::cell(at);
        (-1..=1)
            .flat_map(move |dx| (-1..=1).map(move |dz| [x + dx, z + dz]))
            .filter_map(|cell| self.0.get(&cell))
            .flatten()
            .filter(move |end| Self::same(end.at, at))
    }

    /// The class of the widest road that ends at `at`.
    fn class_at(&self, at: [f64; 3]) -> Option<RoadClass> {
        self.near(at).map(|end| end.class).max()
    }

    /// Whether one road goes from `a` to `b`.
    fn linked(&self, a: [f64; 3], b: [f64; 3]) -> bool {
        self.near(a).any(|end| Self::same(end.other, b))
    }
}

/// The least cosine of the turn between a way through a prefab and the roads at its ends.
const THROUGH_COS: f64 = 0.9;
/// The most nodes a prefab may have to be looked through for such ways.
const MAX_THROUGH_NODES: usize = 32;

/// The ways straight through a prefab that shows no roads of its own, such as the gates of
/// a border or a toll station: the game's map leaves a hole there, and the road would end on
/// both sides of it. Each goes from one node with a drawn road (`joined`) to another that a
/// lane leads to, and only where it goes on the way the roads do: not across a yard. Where a
/// drawn road runs under the prefab already, there is nothing to add.
fn straight_through(
    descriptor: &PrefabDescriptor,
    origin: u8,
    world: &[Node],
    joined: &[Option<RoadClass>],
    road_ends: &RoadEnds,
) -> Vec<([f64; 2], [f64; 2])> {
    // Gates have two to five nodes; a file that claims thousands is not worth the pairs.
    if world.len() > MAX_THROUGH_NODES {
        return Vec::new();
    }
    // The descriptor's node that hangs on the item's node `i` (see `place`).
    let own = |i: usize| (usize::from(origin) + i) % world.len();
    let mut ways = Vec::new();
    for (i, from) in world
        .iter()
        .enumerate()
        .filter(|(i, _)| joined[*i].is_some())
    {
        for (j, to) in (world.iter().enumerate().skip(i + 1)).filter(|(j, _)| joined[*j].is_some())
        {
            let [a, b] = [from, to].map(|node| [node.position[0], node.position[2]]);
            let way = [b[0] - a[0], b[1] - a[1]];
            let along = |node: &Node| {
                let forward = node.forward();
                (forward[0] * way[0] + forward[1] * way[1]).abs()
            };
            let least = THROUGH_COS * way[0].hypot(way[1]);
            if least > 0.0
                && along(from) >= least
                && along(to) >= least
                && !road_ends.linked(from.position, to.position)
                && (descriptor.leads(own(i), own(j)) || descriptor.leads(own(j), own(i)))
            {
                ways.push((a, b));
            }
        }
    }
    ways
}

/// The longest piece of drawn road (meters): a level begins and a shade changes only from one
/// piece to the next, and a prefab's roads can be 40 m from point to point.
pub(super) const PIECE_MAX_M: f64 = 10.0;

/// How long a piece of a road of this class may be: one that no tile carries stays whole.
fn longest(class: RoadClass) -> f64 {
    if class == RoadClass::Hidden {
        f64::INFINITY
    } else {
        PIECE_MAX_M
    }
}

/// The piece from `a` to `b`, with the heights at its ends, in parts of `longest` meters
/// at most.
fn short_pieces(
    a: [f64; 2],
    b: [f64; 2],
    heights: [f64; 2],
    longest: f64,
) -> impl Iterator<Item = ([f64; 2], [f64; 2], [f64; 2])> {
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    // The game's roads are far shorter than the most parts this allows.
    let parts = (length / longest).ceil().clamp(1.0, 1000.0);
    let at = move |k: f64| {
        // The ends exactly: roads that meet there are joined by them.
        if k >= parts {
            return (b, heights[1]);
        }
        let between = |from: f64, to: f64| from + (to - from) * k / parts;
        (
            [between(a[0], b[0]), between(a[1], b[1])],
            between(heights[0], heights[1]),
        )
    };
    (0..parts as u32).map(move |k| {
        let ((a, from), (b, to)) = (at(f64::from(k)), at(f64::from(k) + 1.0));
        (a, b, [from, to])
    })
}

/// How far (meters) a shade goes on past its end, so that none of the road shows
/// between it and the next one.
const FADE_OVERLAP_M: f64 = 1.0;

/// The shades of the roads that have any, one for every run of pieces that stand alike.
fn fades_of(pieces: &[(&Line, Standing)]) -> Vec<Fade> {
    let mut fades: Vec<Fade> = Vec::new();
    for (line, standing) in pieces {
        // A secret road is drawn dashed, on its own.
        if line.secret || (standing.rise, standing.skirt) == (0, 0) {
            continue;
        }
        if let Some(last) = fades.last_mut()
            && (last.class, last.level, last.rise) == (line.class, standing.skirt, standing.rise)
            && last.points.last() == Some(&line.a)
        {
            last.points.push(line.b);
            continue;
        }
        fades.push(Fade {
            points: vec![line.a, line.b],
            class: line.class,
            level: standing.skirt,
            rise: standing.rise,
        });
    }
    for fade in &mut fades {
        let end = fade.points.len() - 1;
        let first = beyond(fade.points[1], fade.points[0]);
        fade.points[end] = beyond(fade.points[end - 1], fade.points[end]);
        fade.points[0] = first;
    }
    fades
}

/// The point [`FADE_OVERLAP_M`] past `to`, coming from `from`.
fn beyond(from: [f64; 2], to: [f64; 2]) -> [f64; 2] {
    let way = [to[0] - from[0], to[1] - from[1]];
    let length = way[0].hypot(way[1]);
    if length <= 0.0 {
        return to;
    }
    [0, 1].map(|axis| to[axis] + way[axis] / length * FADE_OVERLAP_M)
}

/// The height at `p` in a prefab whose nodes are at these places: that of a node at the
/// node itself, and between them the more like a node's the nearer it is.
fn height_between(nodes: &[[f64; 3]], p: [f64; 2]) -> f64 {
    let (mut sum, mut weights) = (0.0, 0.0);
    for [x, height, z] in nodes {
        // Within a centimeter it is the node.
        let weight = 1.0 / ((x - p[0]).powi(2) + (z - p[1]).powi(2)).max(1e-4);
        sum += height * weight;
        weights += weight;
    }
    if weights > 0.0 {
        sum / weights
    } else {
        f64::NAN
    }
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

/// Road works, level crossings, speed cameras and traffic lights, as logo points with pictures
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
            TrafficKind::SpeedCamera,
            "speed-camera",
            12,
            icons::speed_camera_icon(),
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

/// How many ends of roads each country has, by its id, from the nodes the roads hang on.
pub(super) fn road_countries(sectors: &Sectors) -> HashMap<u32, usize> {
    let mut counts = HashMap::new();
    let countries = sectors
        .roads
        .iter()
        .flat_map(|(road, ..)| [road.start_node, road.end_node])
        .filter_map(|uid| sectors.nodes.get(&uid))
        .map(scs_map::Node::country);
    for country in countries {
        *counts.entry(country).or_default() += 1;
    }
    counts
}

/// The names of the countries, places of rank 0. A map defines countries it has nothing
/// in (ProMods has China, the game a hidden winter land): one with no road of its own
/// (`with_roads`) and none at its label is left out, and its land stays bare. A country is
/// named in English, as the cities are (`l10n`: Finland), else by its own name (Suomi).
/// The country with the most roads comes first: a client finds room for the names in this
/// order, and Germany is worth more than Luxembourg.
pub(super) fn country_places<'a>(
    countries: &[scs_map::CountryDef],
    with_roads: &HashMap<u32, usize>,
    lines: impl Iterator<Item = &'a Line> + Clone,
    l10n: &HashMap<String, String>,
) -> Vec<Place> {
    let road_at = |[x, z]: [f64; 2]| {
        lines
            .clone()
            .any(|l| (l.a[0] - x).hypot(l.a[1] - z) <= COUNTRY_ROAD_WITHIN_M)
    };
    let roads_of = |c: &scs_map::CountryDef| with_roads.get(&c.id).copied().unwrap_or(0);
    let mut named: Vec<_> = countries
        .iter()
        .filter(|c| with_roads.contains_key(&c.id) || road_at(c.position))
        .collect();
    named.sort_by_key(|c| std::cmp::Reverse(roads_of(c)));
    named
        .into_iter()
        .map(|c| Place {
            position: c.position,
            name: c.display_name(l10n).to_owned(),
            rank: 0,
            min_zoom: 6,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_country_is_named_only_where_the_map_has_a_road_in_it_and_the_largest_first() {
        let country = |id: u32, key: &str, x: f64| scs_map::CountryDef {
            id,
            key: key.to_owned(),
            name: key.to_uppercase(),
            name_key: Some(format!("{key}_name")),
            position: [x, 0.0],
            iso_code: None,
            english_name: None,
            imperial_units: false,
        };
        let countries = [
            // Its label is far from its roads.
            country(1, "wide", 90_000.0),
            // Its roads do not say whose they are.
            country(2, "tiny", 4000.0),
            country(3, "empty", 15_000.0),
            country(4, "large", 50_000.0),
        ];
        let road = Line {
            a: [0.0, 0.0],
            b: [100.0, 0.0],
            class: RoadClass::Main,
            secret: false,
            level: 0,
        };
        // The game has no English text for the other one.
        let l10n = [("wide_name".to_owned(), "Wideland".to_owned())].into();
        let places = country_places(
            &countries,
            &HashMap::from([(0, 9), (1, 2), (4, 30)]),
            std::iter::once(&road),
            &l10n,
        );
        let names: Vec<(&str, u8)> = places.iter().map(|p| (p.name.as_str(), p.rank)).collect();
        assert_eq!(names, [("LARGE", 0), ("Wideland", 0), ("TINY", 0)]);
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
            camera_signs: Default::default(),
            camera_models: Default::default(),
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

    /// Two roads that go north, `(0, 0)` to `(0, -100)` and `(x, -130)` to `(x, -230)`, and between
    /// them a gate of two nodes that shows no road. `own_nodes`: the gate's nodes are not those of
    /// the roads but lie on them; `lane`: a lane leads through it; `under`: a road does so too.
    fn drawn_at_a_gate(x: f64, own_nodes: bool, lane: bool, under: bool) -> Vec<Line> {
        let look = scs_map::RoadLook {
            name: "look1".into(),
            token: 7,
            title: None,
            lanes_left: Vec::new(),
            lanes_right: vec!["traffic_lane.road.motorway".into()],
            size_left: None,
            size_right: None,
            offset: 0.0,
        };
        let mut library = empty_library();
        library.looks.insert(look.token, look);
        let node = |z: f32| scs_map::PrefabNode {
            position: [0.0, z],
            direction: [0.0, -1.0],
            lanes: 1,
        };
        let curve = scs_map::NavCurve {
            start: [0.0, 0.0],
            end: [0.0, -30.0],
            start_rotation: [1.0, 0.0, 0.0, 0.0],
            end_rotation: [1.0, 0.0, 0.0, 0.0],
            length: 30.0,
            next: Vec::new(),
            flags: 0,
            semaphore: None,
        };
        let lanes = |inputs: &[u32], outputs: &[u32]| scs_map::NodeLanes {
            inputs: inputs.to_vec(),
            outputs: outputs.to_vec(),
        };
        library.descriptors.insert(
            9,
            PrefabDescriptor {
                version: 24,
                nodes: vec![node(0.0), node(-30.0)],
                map_points: Vec::new(),
                nav_curves: 1,
                curves: vec![curve],
                node_lanes: if lane {
                    vec![lanes(&[0], &[]), lanes(&[], &[0])]
                } else {
                    vec![lanes(&[], &[]), lanes(&[], &[])]
                },
                spawn_points: Vec::new(),
                trigger_points: Vec::new(),
                semaphores: Vec::new(),
            },
        );
        let mut sectors = Sectors::default();
        let at = [
            (1, 0.0, 0.0),
            (2, 0.0, -100.0),
            (3, x, -130.0),
            (4, x, -230.0),
            (5, 0.0, -100.0),
            (6, x, -130.0),
        ];
        for (uid, x, z) in at {
            let node = Node {
                uid,
                position: [x, 50.0, z],
                rotation: [1.0, 0.0, 0.0, 0.0],
                flags: 0,
            };
            sectors.nodes.insert(uid, node);
        }
        let mut roads = vec![(1, 2), (3, 4)];
        roads.extend(under.then_some((2, 3)));
        for (start_node, end_node) in roads {
            let road = scs_map::RoadItem {
                look: 7,
                start_node,
                end_node,
                secret: false,
                variants: [0; 2],
            };
            sectors.roads.push((road, false, [0.0; 3]));
        }
        sectors.prefabs.push(scs_world::PlacedPrefab {
            uid: 100,
            token: 9,
            nodes: if own_nodes { vec![5, 6] } else { vec![2, 3] },
            origin: 0,
            hidden: false,
            secret: false,
            semaphores: false,
            semaphore_profile: 0,
            position: [0.0; 3],
        });
        let (lines, ..) = collect_lines(&library, &sectors);
        let inside = |p: [f64; 2]| (-130.1..=-99.9).contains(&p[1]);
        (lines.into_iter())
            .filter(|l| inside(l.a) && inside(l.b))
            .collect()
    }

    #[test]
    fn a_road_goes_on_through_a_gate_that_shows_no_road() {
        let length = |lines: &[Line]| -> f64 {
            (lines.iter())
                .map(|l| (l.a[0] - l.b[0]).hypot(l.a[1] - l.b[1]))
                .sum()
        };
        for own_nodes in [false, true] {
            let way = drawn_at_a_gate(0.0, own_nodes, true, false);
            assert!((length(&way) - 30.0).abs() < 0.1, "{own_nodes}");
            assert!(way.iter().all(|l| l.class == RoadClass::Motorway));
            // The road under the gate is the way through already.
            let once = drawn_at_a_gate(0.0, own_nodes, true, true);
            assert!((length(&once) - 30.0).abs() < 0.1, "{own_nodes}");
            assert!(drawn_at_a_gate(0.0, own_nodes, false, false).is_empty());
            // Across a yard, not on along the road.
            assert!(drawn_at_a_gate(40.0, own_nodes, true, false).is_empty());
        }
    }

    #[test]
    fn a_long_piece_is_cut_and_keeps_its_ends_and_slope() {
        let cut = |longest: f64| -> Vec<_> {
            short_pieces([0.1, 0.2], [25.1, 0.2], [100.0, 110.0], longest).collect()
        };
        assert_eq!(
            cut(f64::INFINITY),
            [([0.1, 0.2], [25.1, 0.2], [100.0, 110.0])]
        );
        let parts = cut(PIECE_MAX_M);
        assert_eq!(parts.len(), 3);
        assert_eq!((parts[0].0, parts[2].1), ([0.1, 0.2], [25.1, 0.2]));
        assert_eq!((parts[0].2[0], parts[2].2[1]), (100.0, 110.0));
        assert!(
            parts
                .windows(2)
                .all(|w| (w[0].1, w[0].2[1]) == (w[1].0, w[1].2[0]))
        );
    }

    #[test]
    fn the_height_in_a_prefab_is_that_of_its_nodes_at_them_and_between_them_in_between() {
        let nodes = [[0.0, 100.0, 0.0], [40.0, 110.0, 0.0]];
        let at = |x: f64| height_between(&nodes, [x, 0.0]);
        assert!((at(0.0) - 100.0).abs() < 0.01 && (at(40.0) - 110.0).abs() < 0.01);
        assert!((at(20.0) - 105.0).abs() < 1e-9);
        assert!(height_between(&[], [0.0, 0.0]).is_nan());
    }

    #[test]
    fn a_shade_is_one_line_as_long_as_it_stands_alike_and_reaches_over_its_ends() {
        let line = |x: f64, secret: bool| Line {
            a: [x, 0.0],
            b: [x + 10.0, 0.0],
            class: RoadClass::Main,
            secret,
            level: 0,
        };
        let stands = |rise: i8, skirt: u8| Standing {
            level: 0,
            skirt,
            rise,
        };
        let lines = [0.0, 10.0, 20.0, 30.0, 40.0].map(|x| line(x, x == 40.0));
        let standings = [
            stands(0, 0),
            stands(-3, 0),
            stands(-3, 0),
            stands(0, 1),
            stands(5, 0),
        ];
        let pieces: Vec<_> = lines.iter().zip(standings).collect();
        let fades = fades_of(&pieces);
        let got: Vec<_> = fades.iter().map(|f| (f.level, f.rise)).collect();
        // None on the road that stands on the ground, nor on the secret one.
        assert_eq!(got, [(0, -3), (1, 0)]);
        assert_eq!(fades[0].points, [[9.0, 0.0], [20.0, 0.0], [31.0, 0.0]]);
        assert_eq!(fades[1].points, [[29.0, 0.0], [41.0, 0.0]]);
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

        let (lines, _, _, _, skipped) = collect_lines(&library, &sectors);

        assert_eq!(skipped.roads_without_look, 0);
        // Each road begins at the first node.
        let got: Vec<(RoadClass, bool)> = lines
            .chunk_by(|_, next| next.a != [0.0, 0.0])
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
