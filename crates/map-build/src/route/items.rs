//! What the map has to drive on: its prefabs with the ways through them, its roads, and the
//! prefabs without lanes.

use std::collections::{BTreeMap, HashMap, HashSet};

use map_route::HIDDEN_PENALTY;
use scs_map::{CLOSED_TO_BUSES, CLOSED_TO_TRUCKS, PrefabDescriptor, RoadItem};
use scs_world::{Library, PlacedPrefab, Sectors, place, road_polyline, shape_of, traffic_lights};

use super::junction::{Turn, prefab_turns};
use super::roads::{
    CountryMap, any_carries_trucks, class_speed, directions, drawn_class, road_class,
    truck_limit_mps,
};
use super::{RouteStats, point, thin};

/// An item of the map whose edges wait for the vertices at its nodes.
pub(super) enum Pending {
    Road {
        item: u32,
        start: u64,
        end: u64,
        shape: Vec<[f32; 2]>,
        forward: bool,
        backward: bool,
        speed: f32,
        penalty: f32,
        class: map_route::RoadClass,
        /// The vehicles kept off it, as in `map_route::RouteGraph::closed_to`.
        closed: u8,
    },
    Prefab {
        item: u32,
        turns: Vec<Turn>,
    },
}

/// The prefab a company names as its yard.
pub(super) struct CompanyYard<'a> {
    pub(super) nodes: &'a [u64],
    /// Its item in the graph; `None` when it has no lanes.
    pub(super) item: Option<u32>,
    /// The outlines of its own areas: its ground, and the buildings and lawns on it.
    pub(super) areas: Vec<Vec<[f32; 2]>>,
    /// Which of them is its ground, where trucks stop on it.
    pub(super) ground: Option<usize>,
}

/// The items of a map, numbered in the order they are read.
#[derive(Default)]
pub(super) struct Items<'a> {
    pub(super) pending: Vec<Pending>,
    /// The items that meet at each node.
    /// Ordered: vertices are numbered by it, and the same map must give the same graph.
    pub(super) at_node: BTreeMap<u64, Vec<u32>>,
    /// Prefabs that are drawn as a road between two nodes but have no lanes: the ends of a
    /// ferry's pier. (Their nodes join the network where another item meets them.)
    pub(super) piers: Vec<[u64; 2]>,
    /// Yards without lanes: their ground, and their nodes, some of which are gates.
    pub(super) yards: Vec<(Vec<[f32; 2]>, &'a [u64])>,
    /// The prefabs that companies name as their yards, by uid.
    pub(super) company_yards: HashMap<u64, CompanyYard<'a>>,
    /// The items the game's map does not show, by number.
    pub(super) hidden: HashSet<u32>,
    /// For the direction check: the lanes a prefab node has, by world node uid.
    prefab_lanes: HashMap<u64, (bool, bool)>,
    items: u32,
}

impl<'a> Items<'a> {
    fn next_item(&mut self) -> u32 {
        self.items += 1;
        self.items - 1
    }

    pub(super) fn read_prefabs(
        &mut self,
        library: &Library,
        sectors: &'a Sectors,
        stats: &mut RouteStats,
    ) {
        let mut roundabouts: HashMap<u64, bool> = HashMap::new();
        let of_companies: HashSet<u64> = sectors.companies.iter().map(|c| c.prefab).collect();
        for prefab in &sectors.prefabs {
            if prefab.secret {
                continue;
            }
            let Some(descriptor) = library.descriptors.get(&prefab.token) else {
                stats.prefabs_skipped += 1;
                continue;
            };
            let of_company = of_companies.contains(&prefab.uid);
            if descriptor.curves.is_empty() {
                // A pier: drawn as a road between two nodes, with no lanes to drive.
                if let [a, b] = prefab.nodes[..] {
                    self.piers.push([a, b]);
                }
                self.add_yard(sectors, prefab, descriptor, None, of_company);
                if descriptor.nodes.len() >= 2 && !prefab.hidden {
                    stats.prefabs_without_lanes += 1;
                }
                continue;
            }
            let Some(world) = sectors.nodes_of(prefab, descriptor) else {
                stats.prefabs_skipped += 1;
                continue;
            };
            let Some(placement) = place(descriptor, &world, prefab.origin) else {
                stats.prefabs_skipped += 1;
                continue;
            };
            let n = descriptor.nodes.len();
            let origin = usize::from(prefab.origin) % n;
            // Descriptor node `d` is the item's node `(d - origin) mod n`.
            let uid_of = |d: usize| prefab.nodes[(d + n - origin) % n];
            for (d, lanes) in descriptor.node_lanes.iter().enumerate() {
                self.prefab_lanes.insert(
                    uid_of(d),
                    (!lanes.inputs.is_empty(), !lanes.outputs.is_empty()),
                );
            }
            // The same answer for every placement of a prefab; its lanes are searched once.
            let roundabout = *roundabouts.entry(prefab.token).or_insert_with(|| {
                library
                    .defs
                    .get(&prefab.token)
                    .is_some_and(|d| descriptor.is_roundabout(&d.descriptor))
            });
            let lights = traffic_lights(library, prefab, descriptor);
            let turns = prefab_turns(descriptor, &placement, prefab, &uid_of, roundabout, &lights);
            stats.turns_with_lights += turns.iter().filter(|t| !t.lights.is_empty()).count();
            stats.turns_with_lanes += (turns.iter())
                .filter(|t| t.lanes.as_ref().is_some_and(|l| l.lanes.len() > 1))
                .count();
            stats.roundabouts += usize::from(roundabout && !turns.is_empty());
            stats.roundabout_turns_numbered += turns.iter().filter(|t| t.exit > 0).count();
            let item = (!turns.is_empty()).then(|| self.next_item());
            self.add_yard(sectors, prefab, descriptor, item, of_company);
            let Some(item) = item else {
                stats.prefabs_without_lanes += 1;
                continue;
            };
            for turn in &turns {
                for uid in [turn.enter, turn.leave] {
                    let list = self.at_node.entry(uid).or_default();
                    if !list.contains(&item) {
                        list.push(item);
                    }
                }
            }
            if prefab.hidden {
                self.hidden.insert(item);
            }
            stats.prefabs += 1;
            stats.prefab_turns += turns.len();
            self.pending.push(Pending::Prefab { item, turns });
        }
    }

    /// Keeps `prefab` as a yard if it is one. With lanes (`item`) only that of a company is.
    fn add_yard(
        &mut self,
        sectors: &Sectors,
        prefab: &'a PlacedPrefab,
        descriptor: &PrefabDescriptor,
        item: Option<u32>,
        of_company: bool,
    ) {
        if item.is_some() && !of_company {
            return;
        }
        let areas = areas_of(sectors, prefab, descriptor);
        let ground = yard_ground(descriptor, &areas);
        let nodes = &prefab.nodes[..];
        if let (None, Some(ground)) = (item, ground) {
            self.yards.push((areas[ground].clone(), nodes));
        }
        if of_company {
            let yard = CompanyYard {
                nodes,
                item,
                areas,
                ground,
            };
            self.company_yards.insert(prefab.uid, yard);
        }
    }

    /// Reads the roads, after the prefabs: their direction is checked against them.
    pub(super) fn read_roads(
        &mut self,
        library: &Library,
        sectors: &Sectors,
        stats: &mut RouteStats,
    ) {
        let countries = CountryMap::new(library, sectors);
        for (road, hidden, _) in &sectors.roads {
            if road.secret || road.start_node == road.end_node {
                continue;
            }
            let traffic = road_traffic(library, sectors, &countries, road, *hidden, stats);
            let Some((forward, backward, speed)) = traffic else {
                stats.roads_skipped += 1;
                continue;
            };
            let Some(curve) = road_polyline(&sectors.nodes, road) else {
                stats.roads_skipped += 1;
                continue;
            };
            let item = self.next_item();
            for uid in [road.start_node, road.end_node] {
                self.at_node.entry(uid).or_default().push(item);
            }
            if *hidden {
                self.hidden.insert(item);
            }
            stats.roads += 1;
            if forward != backward {
                stats.one_way_roads += 1;
                self.check_direction(road, forward, stats);
            }
            let closed = closed_to(sectors, road);
            stats.roads_closed_to_trucks += usize::from(closed & CLOSED_TO_TRUCKS != 0);
            stats.roads_closed_to_buses += usize::from(closed & CLOSED_TO_BUSES != 0);
            self.pending.push(Pending::Road {
                item,
                start: road.start_node,
                end: road.end_node,
                shape: thin(&curve),
                forward,
                backward,
                speed,
                penalty: if *hidden { HIDDEN_PENALTY } else { 1.0 },
                class: (library.looks.get(&road.look))
                    .map_or(map_route::RoadClass::Unknown, |look| {
                        road_class(library, road, look)
                    }),
                closed,
            });
        }
    }

    /// Checks the direction of a one-way road against the prefabs at its ends.
    fn check_direction(&self, road: &RoadItem, forward: bool, stats: &mut RouteStats) {
        for (uid, expect_leaves_prefab) in [(road.start_node, forward), (road.end_node, !forward)] {
            if let Some(&(inputs, outputs)) = self.prefab_lanes.get(&uid)
                && inputs != outputs
            {
                stats.direction_checked += 1;
                // Traffic enters a one-way road from a prefab that only has outputs.
                if outputs == expect_leaves_prefab {
                    stats.direction_agreed += 1;
                }
            }
        }
    }
}

/// Which of the player's vehicles are kept off a road. Both its nodes say so; where only one does, it counts.
fn closed_to(sectors: &Sectors, road: &RoadItem) -> u8 {
    let start = sectors.nodes.get(&road.start_node);
    let end = sectors.nodes.get(&road.end_node);
    start.map_or(0, |node| node.closed_ahead()) | end.map_or(0, |node| node.closed_behind())
}

/// Which ways trucks drive on a road (start to end, end to start) and how fast; `None` when
/// they do not. A hidden road needs no look: without one it goes both ways.
fn road_traffic(
    library: &Library,
    sectors: &Sectors,
    countries: &CountryMap,
    road: &RoadItem,
    hidden: bool,
    stats: &mut RouteStats,
) -> Option<(bool, bool, f32)> {
    let look = library.looks.get(&road.look);
    if look.is_none() && !hidden {
        return None;
    }
    let (left, right) = look.map_or((true, true), |l| {
        (
            any_carries_trucks(library, &l.lanes_left),
            any_carries_trucks(library, &l.lanes_right),
        )
    });
    let Some((forward, backward)) = directions(left, right) else {
        if look.is_some_and(|l| !l.lanes_left.is_empty() || !l.lanes_right.is_empty()) {
            stats.rails_skipped += 1;
        }
        return None;
    };
    let limit = look
        .ok_or("the road's look is not known")
        .and_then(|look| truck_limit_mps(library, sectors, countries, road, look));
    stats.count_limit(limit);
    // A hidden road without a limit is as slow as a local one, whatever its class.
    let class = look.filter(|_| !hidden).and_then(|l| drawn_class(road, l));
    Some((
        forward,
        backward,
        limit.unwrap_or_else(|_| class_speed(class)),
    ))
}

/// The outlines of a placed prefab's areas.
fn areas_of(
    sectors: &Sectors,
    prefab: &PlacedPrefab,
    descriptor: &PrefabDescriptor,
) -> Vec<Vec<[f32; 2]>> {
    let world = sectors.nodes_of(prefab, descriptor);
    let placement = world.and_then(|world| place(descriptor, &world, prefab.origin));
    placement.map_or_else(Vec::new, |placement| {
        let areas = shape_of(descriptor, &placement).areas.into_iter();
        areas
            .map(|(ring, _)| ring.into_iter().map(point).collect())
            .collect()
    })
}

/// Which of the `areas` of a prefab is its ground: the largest, the others being the buildings and lawns on it. `None`
/// where trucks do not stop (it has no spawn points).
fn yard_ground(descriptor: &PrefabDescriptor, areas: &[Vec<[f32; 2]>]) -> Option<usize> {
    if descriptor.spawn_points.is_empty() {
        return None;
    }
    let areas = areas.iter().map(|ring| ring_area(ring)).enumerate();
    areas
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(index, _)| index)
}

/// The area inside a closed outline.
fn ring_area(ring: &[[f32; 2]]) -> f64 {
    let ring = || ring.iter().map(|p| p.map(f64::from));
    let next = ring().cycle().skip(1);
    let twice: f64 = ring()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    twice.abs() / 2.0
}
