//! The route graph of a map: which way traffic can drive.
//!
//! Roads are edges between their two nodes, both ways unless the road's look
//! has lanes on one side only. A prefab (a junction, ramp or roundabout) is
//! read through its navigation curves, the lanes the game's own traffic
//! follows: from each node traffic can enter, the cheapest lane path to every
//! other node it can leave through becomes one edge. That keeps turns the game
//! forbids out of the graph, and the direction of one-way ramps right.
//!
//! Where two items meet at a node there is one vertex per direction, so
//! traffic cannot turn round on the spot; where three or more meet, each pair
//! is joined by an edge of no length, again never an item with itself. Only
//! where a road ends in nothing can traffic turn round, for `map_route::TURN_ROUND_S`.
//!
//! Most depots, garages, dealers and repair shops have no lanes, so no edges:
//! they are kept as yards, their ground and the vertices their gates lead to.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

use map_route::{Crossing, EdgeKind, GraphBuilder, Lanes, LineKind, RouteGraph, StopKind};
use scs_map::{FerryConnection, Node, NodeLanes, Placement, PrefabDescriptor, road_curve};
use scs_world::{
    FacilityKind, Library, PlacedPrefab, Sectors, coach_stops, facilities, place, road_polyline,
    shape_of, traffic_lights,
};

use map_tiles::{RoadClass, simplify};

use crate::lanes::lanes_from;

/// Free-flow speeds in meters per second, for a road whose look, country or
/// limit table the game files do not give (the limit of a truck is read there
/// where it exists; these are what is left). Only their relation matters: the route time
/// is an estimate of the game's, not a measurement.
const MOTORWAY_MPS: f32 = 25.0;
const EXPRESSWAY_MPS: f32 = 19.0;
const LOCAL_MPS: f32 = 13.0;
const JUNCTION_MPS: f32 = 15.0;
/// Hidden roads are real roads the game's map leaves out; they are driven
/// only when it saves a lot.
const HIDDEN_PENALTY: f32 = 2.5;
/// Prefabs with spawn points are depots, stations and parkings: a destination,
/// not a way through.
const SERVICE_PENALTY: f32 = 4.0;
/// A way through a junction that has lanes for small vehicles only: a truck can
/// drive it, but the game sends no truck there.
const SMALL_LANE_PENALTY: f32 = 10.0;
/// Added to the length of a lane for small vehicles when a chain is chosen, so
/// one is taken only when no lane for trucks leads there.
const SMALL_LANE_AVOID_M: f32 = 100_000.0;
/// A ferry or train line is driven at this speed in the route's time: a crossing
/// is taken when it saves a good part of the way round, not for a few minutes.
const FERRY_MPS: f32 = 20.0;
/// A terminal that sits on no node of the road network joins the nearest one
/// within this many meters.
const TERMINAL_SNAP_M: f64 = 250.0;

/// What was read and what was left out, for the build's log.
#[derive(Debug, Default)]
pub struct RouteStats {
    pub roads: usize,
    pub one_way_roads: usize,
    pub roads_skipped: usize,
    pub prefabs: usize,
    pub prefab_turns: usize,
    /// Ways through a prefab that have a traffic light.
    pub turns_with_lights: usize,
    /// Ways through a junction or roundabout that begin with more than one lane, each with where it leads.
    pub turns_with_lanes: usize,
    /// Roads whose speed is the game's limit for trucks in their country, and those that fell back to the class speeds.
    /// Roads left out because all their lanes are railway or tramway (counted in `roads_skipped` too).
    pub rails_skipped: usize,
    pub roads_with_limit: usize,
    pub roads_without_limit: usize,
    /// Why a road has no limit: what was missing, with how many roads.
    pub limit_missing: std::collections::BTreeMap<&'static str, usize>,
    /// Prefabs that are roundabouts, and how many of their turns got an exit number.
    pub roundabouts: usize,
    pub roundabout_turns_numbered: usize,
    pub prefabs_without_lanes: usize,
    pub prefabs_skipped: usize,
    pub vertices: usize,
    pub places: usize,
    pub edges: usize,
    /// One-way roads checked against the lanes of the prefab at an end, and how many agreed.
    pub direction_checked: usize,
    pub direction_agreed: usize,
    /// Roundabouts built out of several items, found by their shape.
    pub rings: usize,
    /// Ferry and train lines that became edges, and terminals that are on the road network.
    pub ferry_lines: usize,
    pub ferry_terminals: usize,
    /// Terminals that had to be joined to the nearest node, not their own.
    pub ferry_terminals_snapped: usize,
    /// Terminals joined to the road by the pier they stand on.
    pub ferry_terminals_on_pier: usize,
    /// Yards without lanes that a road leads to.
    pub yards: usize,
    /// Company sites, and those a route leads to by a gate of their yard.
    pub companies: usize,
    pub companies_by_gate: usize,
    /// Coach stations of cities and the stops of tourist jobs.
    pub coach_stops: usize,
}

/// Where a ferry or train line starts or ends on the road network.
struct Terminal {
    /// Vertices traffic arrives at the terminal's node on.
    arrivals: Vec<u32>,
    /// Vertices traffic leaves it from.
    departures: Vec<u32>,
    /// The node of the road network the terminal is joined to.
    position: [f32; 2],
    /// The terminal itself, where the game draws its lines from (a pier end, not on a road).
    berth: [f64; 2],
    kind: LineKind,
}

/// A berth within this many meters of a pier's line stands on that pier.
const PIER_REACH_M: f64 = 30.0;

/// Where a point lies from the line between two points: the distance to the nearest point of it.
fn distance_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dz * dz;
    let t = if len2 < 1e-9 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / len2).clamp(0.0, 1.0)
    };
    (p[0] - (a[0] + t * dx)).hypot(p[1] - (a[1] + t * dz))
}

/// The node a berth is reached from: the pier it stands on (within [`PIER_REACH_M`] of the
/// line between the pier's two nodes), at the end that the network reaches. With both ends
/// reached it is the nearer one.
fn pier_end(
    berth: [f64; 2],
    piers: &[([u64; 2], [[f64; 2]; 2])],
    reached: impl Fn(u64) -> bool,
) -> Option<u64> {
    piers
        .iter()
        .filter(|(nodes, _)| nodes.iter().any(|&n| reached(n)))
        .map(|(nodes, at)| (nodes, at, distance_to_segment(berth, at[0], at[1])))
        .filter(|&(_, _, d)| d <= PIER_REACH_M)
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .and_then(|(nodes, at, _)| {
            (0..2)
                .filter(|&i| reached(nodes[i]))
                .min_by(|&i, &j| {
                    let d = |k: usize| (at[k][0] - berth[0]).hypot(at[k][1] - berth[1]);
                    d(i).total_cmp(&d(j))
                })
                .map(|i| nodes[i])
        })
}

/// Nodes this much farther than the nearest are as near as it is.
const SAME_DISTANCE_M: f64 = 0.01;

/// Every node nearest to `at`, within [`TERMINAL_SNAP_M`], in the order given. Items often
/// end in nodes of their own at one spot, and only some of those lead on: taking one of
/// them would cut a terminal off, or not, by chance.
fn nearest_nodes(at: [f64; 2], nodes: impl Iterator<Item = (u64, [f64; 2])>) -> Vec<u64> {
    let near: Vec<(u64, f64)> = nodes
        .map(|(uid, p)| (uid, (p[0] - at[0]).hypot(p[1] - at[1])))
        .filter(|&(_, d)| d <= TERMINAL_SNAP_M)
        .collect();
    let nearest = near.iter().map(|&(_, d)| d).fold(f64::INFINITY, f64::min);
    near.into_iter()
        .filter(|&(_, d)| d <= nearest + SAME_DISTANCE_M)
        .map(|(uid, _)| uid)
        .collect()
}

/// The game's figures of a line, in meters and seconds; `None` unless it gives both.
fn crossing_of(line: &FerryConnection) -> Option<Crossing> {
    Some(Crossing {
        distance_m: line.distance_km? * 1000.0,
        time_s: line.time_min? * 60.0,
    })
}

/// The line of a ferry or train between two terminals, the way the game draws it: a smooth
/// curve from one terminal through the points between them, passing each in its direction.
pub fn ferry_curve(from: [f64; 2], to: [f64; 2], via: &[([f64; 2], [f64; 2])]) -> Vec<[f64; 2]> {
    let unit = |v: [f64; 2]| {
        let length = v[0].hypot(v[1]);
        if length < 1e-9 {
            [0.0, 0.0]
        } else {
            [v[0] / length, v[1] / length]
        }
    };
    let mut control: Vec<([f64; 2], [f64; 2])> = Vec::new();
    let first = via.first().map_or(to, |v| v.0);
    control.push((from, unit([first[0] - from[0], first[1] - from[1]])));
    control.extend(via.iter().map(|(p, d)| (*p, unit(*d))));
    let last = via.last().map_or(from, |v| v.0);
    control.push((to, unit([to[0] - last[0], to[1] - last[1]])));
    let mut points = vec![control[0].0];
    for pair in control.windows(2) {
        let ((p0, d0), (p1, d1)) = (pair[0], pair[1]);
        let chord = (p1[0] - p0[0]).hypot(p1[1] - p0[1]);
        const STEPS: usize = 16;
        for i in 1..=STEPS {
            let t = i as f64 / STEPS as f64;
            let (t2, t3) = (t * t, t * t * t);
            let (h00, h10, h01, h11) = (
                2.0 * t3 - 3.0 * t2 + 1.0,
                t3 - 2.0 * t2 + t,
                -2.0 * t3 + 3.0 * t2,
                t3 - t2,
            );
            points.push([
                h00 * p0[0] + h10 * d0[0] * chord + h01 * p1[0] + h11 * d1[0] * chord,
                h00 * p0[1] + h10 * d0[1] * chord + h01 * p1[1] + h11 * d1[1] * chord,
            ]);
        }
    }
    points
}

enum Pending {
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
    },
    Prefab {
        item: u32,
        turns: Vec<Turn>,
    },
}

struct Turn {
    enter: u64,
    leave: u64,
    shape: Vec<[f32; 2]>,
    penalty: f32,
    kind: EdgeKind,
    /// For a roundabout, the exit this turn takes; 0 when not known.
    exit: u8,
    /// The points of `shape` where the way waits at a traffic light.
    lights: Vec<u32>,
    /// The lanes it begins with, where there is more than one. None in a roundabout.
    lanes: Option<Lanes>,
}

fn point(p: [f64; 2]) -> [f32; 2] {
    [p[0] as f32, p[1] as f32]
}

/// Fewest points that keep a shape within this many meters of the original.
const SHAPE_TOLERANCE_M: f64 = 0.3;

fn thin(points: &[[f64; 2]]) -> Vec<[f32; 2]> {
    simplify(points, SHAPE_TOLERANCE_M)
        .into_iter()
        .map(point)
        .collect()
}

/// Which way(s) a road with this look carries traffic: `(start to end, end to start)`.
fn directions(left: bool, right: bool) -> Option<(bool, bool)> {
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
fn any_carries_trucks(library: &Library, lanes: &[String]) -> bool {
    lanes.iter().any(|lane| carries_trucks(library, lane))
}

/// Which country a road is in: from the country id in the flags of its nodes,
/// and for a road whose nodes carry none (about one in ten), the country of
/// the nearest nodes that do.
struct CountryMap<'a> {
    keys: HashMap<u32, &'a str>,
    /// The country most nodes of each square of `CELL_M` meters carry.
    cells: HashMap<(i32, i32), u32>,
}

impl<'a> CountryMap<'a> {
    const CELL_M: f64 = 1000.0;
    /// How many squares out to look for a country, so a road far from any
    /// (a mod's far corner of the map) stays without.
    const REACH: i32 = 4;

    fn new(library: &'a Library, sectors: &Sectors) -> Self {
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
fn road_class(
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
fn truck_limit_mps(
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

impl RouteStats {
    fn count_limit(&mut self, limit: Result<f32, &'static str>) {
        match limit {
            Ok(_) => self.roads_with_limit += 1,
            Err(why) => {
                self.roads_without_limit += 1;
                *self.limit_missing.entry(why).or_default() += 1;
            }
        }
    }
}

pub fn build(
    library: &Library,
    sectors: &Sectors,
    source_map_id: &str,
) -> (RouteGraph, RouteStats) {
    let mut stats = RouteStats::default();
    let countries = CountryMap::new(library, sectors);
    let mut pending: Vec<Pending> = Vec::new();
    // Ordered: vertices are numbered by it, and the same map must give the same graph.
    let mut at_node: BTreeMap<u64, Vec<u32>> = BTreeMap::new();
    // Prefabs that are drawn as a road between two nodes but have no lanes: the ends of a
    // ferry's pier. (Their nodes join the network where another item meets them.)
    let mut piers: Vec<[u64; 2]> = Vec::new();
    // Yards without lanes: their ground, and their nodes, some of which are gates.
    let mut yards: Vec<(Vec<[f32; 2]>, &[u64])> = Vec::new();
    // The nodes of every prefab without lanes, by its uid: a company names its own.
    let mut without_lanes: HashMap<u64, &[u64]> = HashMap::new();
    let mut next_item = 0_u32;
    // For the direction check: the lanes a prefab node has, by world node uid.
    let mut prefab_lanes: HashMap<u64, (bool, bool)> = HashMap::new();
    let mut roundabouts: HashMap<u64, bool> = HashMap::new();

    for prefab in &sectors.prefabs {
        if prefab.secret {
            continue;
        }
        let Some(descriptor) = library.descriptors.get(&prefab.token) else {
            stats.prefabs_skipped += 1;
            continue;
        };
        if descriptor.curves.is_empty() {
            without_lanes.insert(prefab.uid, &prefab.nodes);
            // A pier: drawn as a road between two nodes, with no lanes to drive.
            if let [a, b] = prefab.nodes[..] {
                piers.push([a, b]);
            }
            if let Some(ground) = yard_ground(sectors, prefab, descriptor) {
                yards.push((ground, &prefab.nodes));
            }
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
            prefab_lanes.insert(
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
        if turns.is_empty() {
            without_lanes.insert(prefab.uid, &prefab.nodes);
            if let Some(ground) = yard_ground(sectors, prefab, descriptor) {
                yards.push((ground, &prefab.nodes));
            }
            stats.prefabs_without_lanes += 1;
            continue;
        }
        let item = next_item;
        next_item += 1;
        for turn in &turns {
            for uid in [turn.enter, turn.leave] {
                let list = at_node.entry(uid).or_default();
                if !list.contains(&item) {
                    list.push(item);
                }
            }
        }
        stats.prefabs += 1;
        stats.prefab_turns += turns.len();
        pending.push(Pending::Prefab { item, turns });
    }

    for (road, hidden, _) in &sectors.roads {
        if road.secret || road.start_node == road.end_node {
            continue;
        }
        let (forward, backward, speed) = if *hidden {
            // The look, if there is one, still says which way; else both.
            let (left, right) = library.looks.get(&road.look).map_or((true, true), |l| {
                (
                    any_carries_trucks(library, &l.lanes_left),
                    any_carries_trucks(library, &l.lanes_right),
                )
            });
            let Some((f, b)) = directions(left, right) else {
                if library
                    .looks
                    .get(&road.look)
                    .is_some_and(|l| !l.lanes_left.is_empty() || !l.lanes_right.is_empty())
                {
                    stats.rails_skipped += 1;
                }
                stats.roads_skipped += 1;
                continue;
            };
            let limit = library
                .looks
                .get(&road.look)
                .ok_or("the road's look is not known")
                .and_then(|look| truck_limit_mps(library, sectors, &countries, road, look));
            stats.count_limit(limit);
            (f, b, limit.unwrap_or(LOCAL_MPS))
        } else {
            let Some(look) = library.looks.get(&road.look) else {
                stats.roads_skipped += 1;
                continue;
            };
            let Some((f, b)) = directions(
                any_carries_trucks(library, &look.lanes_left),
                any_carries_trucks(library, &look.lanes_right),
            ) else {
                if !look.lanes_left.is_empty() || !look.lanes_right.is_empty() {
                    stats.rails_skipped += 1;
                }
                stats.roads_skipped += 1;
                continue;
            };
            let class = drawn_class(road, look);
            let limit = truck_limit_mps(library, sectors, &countries, road, look);
            stats.count_limit(limit);
            let speed = limit.unwrap_or(match class {
                Some(RoadClass::Motorway) => MOTORWAY_MPS,
                Some(RoadClass::Main) => EXPRESSWAY_MPS,
                _ => LOCAL_MPS,
            });
            (f, b, speed)
        };
        let Some(curve) = road_polyline(&sectors.nodes, road) else {
            stats.roads_skipped += 1;
            continue;
        };
        let item = next_item;
        next_item += 1;
        for uid in [road.start_node, road.end_node] {
            at_node.entry(uid).or_default().push(item);
        }
        stats.roads += 1;
        if forward != backward {
            stats.one_way_roads += 1;
            // Check the direction against the prefabs at the ends.
            let checks = [(road.start_node, forward), (road.end_node, !forward)];
            for (uid, expect_leaves_prefab) in checks {
                if let Some(&(inputs, outputs)) = prefab_lanes.get(&uid)
                    && inputs != outputs
                {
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
        pending.push(Pending::Road {
            item,
            start: road.start_node,
            end: road.end_node,
            shape: thin(&curve),
            forward,
            backward,
            speed,
            penalty: if *hidden { HIDDEN_PENALTY } else { 1.0 },
            class: (library.looks.get(&road.look)).map_or(map_route::RoadClass::Unknown, |look| {
                road_class(library, road, look)
            }),
        });
    }

    // Vertices: one per direction through a node where two items meet.
    let mut graph = GraphBuilder::new();
    // (item, node) -> (vertex traffic enters the item at, vertex it leaves at)
    let mut ports: HashMap<(u32, u64), (u32, u32)> = HashMap::new();
    for (uid, items) in &at_node {
        let Some(node) = sectors.nodes.get(uid) else {
            continue;
        };
        let here = [node.position[0] as f32, node.position[2] as f32];
        match items.as_slice() {
            [x, y] => {
                let (x_to_y, y_to_x) = (graph.add_vertex(here), graph.add_vertex(here));
                ports.insert((*x, *uid), (y_to_x, x_to_y));
                ports.insert((*y, *uid), (x_to_y, y_to_x));
            }
            // A road that ends in nothing: a truck turns round there, slowly.
            [x] => {
                let (enter, leave) = (graph.add_vertex(here), graph.add_vertex(here));
                ports.insert((*x, *uid), (enter, leave));
                graph.add_turn_round(leave, enter);
            }
            list => {
                for &item in list {
                    let (enter, leave) = (graph.add_vertex(here), graph.add_vertex(here));
                    ports.insert((item, *uid), (enter, leave));
                }
                for &a in list {
                    for &b in list {
                        if a != b {
                            let (_, a_leaves) = ports[&(a, *uid)];
                            let (b_enters, _) = ports[&(b, *uid)];
                            graph.add_edge(a_leaves, b_enters, vec![here, here], 1.0, 1.0);
                        }
                    }
                }
            }
        }
    }

    // The vertices traffic arrives on.
    let mut arrivals: HashSet<u32> = HashSet::new();
    for p in pending {
        match p {
            Pending::Road {
                item,
                start,
                end,
                shape,
                forward,
                backward,
                speed,
                penalty,
                class,
            } => {
                let (Some(&(start_in, start_out)), Some(&(end_in, end_out))) =
                    (ports.get(&(item, start)), ports.get(&(item, end)))
                else {
                    continue;
                };
                if forward {
                    arrivals.insert(end_out);
                    graph.add_road(start_in, end_out, shape.clone(), speed, penalty, class);
                }
                if backward {
                    arrivals.insert(start_out);
                    let mut back = shape;
                    back.reverse();
                    graph.add_road(end_in, start_out, back, speed, penalty, class);
                }
            }
            Pending::Prefab { item, turns } => {
                for turn in turns {
                    let (Some(&(enter, _)), Some(&(_, leave))) = (
                        ports.get(&(item, turn.enter)),
                        ports.get(&(item, turn.leave)),
                    ) else {
                        continue;
                    };
                    arrivals.insert(leave);
                    graph.add_edge_of(
                        turn.kind,
                        turn.exit,
                        enter,
                        leave,
                        turn.shape,
                        JUNCTION_MPS,
                        turn.penalty,
                    );
                    graph.set_lights(enter, leave, turn.lights);
                    if let Some(lanes) = turn.lanes {
                        graph.set_lanes(enter, leave, lanes);
                    }
                }
            }
        }
    }
    for (ground, nodes) in yards {
        // A yard is no item of the graph, so whatever else meets at one of its nodes is a way out.
        let mut gates: Vec<u32> = Vec::new();
        for uid in nodes {
            for &item in at_node.get(uid).into_iter().flatten() {
                if let Some(&(enter, _)) = ports.get(&(item, *uid)) {
                    gates.push(enter);
                }
            }
        }
        stats.yards += usize::from(graph.add_yard(ground, gates));
    }
    // Ferry and train lines: from where traffic arrives at one terminal to where
    // it leaves from the other. A line is listed for each way, or once for both.
    let mut terminals: HashMap<u64, Terminal> = HashMap::new();
    for ferry in &sectors.ferries {
        let own = at_node.contains_key(&ferry.node).then_some(ferry.node);
        let berth_at = sectors.nodes.get(&ferry.node).map_or(
            [f64::from(ferry.position[0]), f64::from(ferry.position[2])],
            |n| [n.position[0], n.position[2]],
        );
        // The way to the berth is the pier it stands on, if it stands on one: the end of
        // the pier the road reaches, then along the pier.
        let on_pier = own.is_none().then(|| {
            let ends: Vec<([u64; 2], [[f64; 2]; 2])> = piers
                .iter()
                .filter_map(|&[a, b]| {
                    let (na, nb) = (sectors.nodes.get(&a)?, sectors.nodes.get(&b)?);
                    Some((
                        [a, b],
                        [
                            [na.position[0], na.position[2]],
                            [nb.position[0], nb.position[2]],
                        ],
                    ))
                })
                .collect();
            pier_end(berth_at, &ends, |uid| at_node.contains_key(&uid))
        });
        let on_pier = on_pier.flatten();
        let own = own.or(on_pier);
        let nodes = own.map_or_else(
            || {
                let at = [f64::from(ferry.position[0]), f64::from(ferry.position[2])];
                nearest_nodes(
                    at,
                    at_node.keys().filter_map(|uid| {
                        let n = sectors.nodes.get(uid)?;
                        Some((*uid, [n.position[0], n.position[2]]))
                    }),
                )
            },
            |uid| vec![uid],
        );
        let Some(position) = nodes
            .first()
            .and_then(|uid| sectors.nodes.get(uid))
            .map(|n| point([n.position[0], n.position[2]]))
        else {
            continue;
        };
        if on_pier.is_some() {
            stats.ferry_terminals_on_pier += 1;
        } else if own.is_none() {
            stats.ferry_terminals_snapped += 1;
        }
        let berth = berth_at;
        let entry = terminals.entry(ferry.port).or_insert_with(|| Terminal {
            arrivals: Vec::new(),
            departures: Vec::new(),
            position,
            berth,
            kind: if ferry.train {
                LineKind::Train
            } else {
                LineKind::Ferry
            },
        });
        for uid in nodes {
            for &item in &at_node[&uid] {
                if let Some(&(enter, leave)) = ports.get(&(item, uid)) {
                    entry.arrivals.push(leave);
                    entry.departures.push(enter);
                }
            }
        }
    }
    stats.ferry_terminals = terminals.len();
    stats.rings = graph.mark_rings();
    let mut lines: std::collections::BTreeSet<(u64, u64)> = std::collections::BTreeSet::new();
    for c in &library.ferry_connections {
        lines.insert((c.from, c.to));
    }
    let listed = lines.clone();
    for &(from, to) in &listed {
        lines.insert((to, from));
    }
    for (from, to) in lines {
        let (Some(a), Some(b)) = (terminals.get(&from), terminals.get(&to)) else {
            continue;
        };
        // The way the game draws it, if it has one for this direction or the other (then
        // walked backwards), from the terminals' berths; the road is joined at both ends.
        let own = library
            .ferry_connections
            .iter()
            .find(|c| (c.from, c.to) == (from, to));
        let curve = match own {
            Some(c) => ferry_curve(a.berth, b.berth, &c.via),
            None => {
                let other = library
                    .ferry_connections
                    .iter()
                    .find(|c| (c.from, c.to) == (to, from));
                let mut curve = ferry_curve(b.berth, a.berth, other.map_or(&[][..], |c| &c.via));
                curve.reverse();
                curve
            }
        };
        let mut shape = vec![a.position];
        shape.extend(curve.into_iter().map(point));
        shape.push(b.position);
        // A line that is listed one way only is as long and as far the other way.
        let crossing = own
            .or_else(|| {
                library
                    .ferry_connections
                    .iter()
                    .find(|c| (c.from, c.to) == (to, from))
            })
            .and_then(crossing_of);
        let mut added = false;
        for &arrive in &a.arrivals {
            for &depart in &b.departures {
                added |= graph.add_edge_of(
                    EdgeKind::Line,
                    0,
                    arrive,
                    depart,
                    shape.clone(),
                    FERRY_MPS,
                    1.0,
                );
                if let Some(crossing) = crossing {
                    graph.set_crossing(arrive, depart, crossing);
                }
                graph.set_line_kind(arrive, depart, a.kind);
            }
        }
        stats.ferry_lines += usize::from(added);
    }
    for company in &sectors.companies {
        let site = [company.position[0], company.position[2]];
        // A road beyond the fence can be nearer to the site than the one that leads in, so the place is the gate of
        // its yard: of several, the nearest one to the site that a road leads to.
        let nodes = without_lanes.get(&company.prefab).copied();
        let gate = (nodes.unwrap_or_default().iter())
            .filter(|uid| {
                (at_node.get(uid).into_iter().flatten())
                    .filter_map(|&item| ports.get(&(item, **uid)))
                    .any(|(_, leave)| arrivals.contains(leave))
            })
            .filter_map(|uid| sectors.nodes.get(uid))
            .map(|node| point([node.position[0], node.position[2]]))
            .min_by(|a, b| {
                let from_site = |p: &[f32; 2]| (p[0] - site[0]).hypot(p[1] - site[1]);
                from_site(a).total_cmp(&from_site(b))
            });
        graph.add_place(company.city, company.token, gate.unwrap_or(site));
        stats.companies_by_gate += usize::from(gate.is_some());
        stats.companies += 1;
        stats.places += 1;
    }
    for city in &sectors.cities {
        graph.add_place(city.token, 0, [city.position[0], city.position[2]]);
        stats.places += 1;
    }
    // What the places are called, for searching. A company without a
    // definition keeps its id.
    for company in &sectors.companies {
        match library.companies.get(&company.token) {
            Some(name) => graph.name_company(company.token, name),
            None => graph.name_company(company.token, &scs_map::token_to_string(company.token)),
        }
    }
    let cities = sectors.companies.iter().map(|c| c.city);
    for city in cities.chain(sectors.cities.iter().map(|c| c.token)) {
        if let Some(def) = library.cities.get(&city) {
            graph.name_city(city, def.display_name(&library.l10n));
            // The country in English, as the city is.
            if let Some(country) = def
                .country
                .as_deref()
                .and_then(|key| library.countries.iter().find(|c| c.key == key))
            {
                graph.name_country_of_city(city, country.display_name(&library.l10n));
            }
        }
    }
    for stop in coach_stops(library, sectors) {
        graph.add_coach_stop(stop.viewpoint, stop.id, stop.position.map(|v| v as f32));
        stats.coach_stops += 1;
    }
    for facility in facilities(library, sectors) {
        let kind = match facility.kind {
            FacilityKind::Gas => StopKind::Fuel,
            FacilityKind::Parking => StopKind::Rest,
            FacilityKind::Service => StopKind::Repair,
            FacilityKind::Garage => StopKind::Garage,
            _ => continue,
        };
        graph.add_stop(kind, facility.position.map(|v| v as f32));
    }
    stats.vertices = graph.vertex_count();
    stats.edges = graph.edge_count();
    (graph.finish(source_map_id), stats)
}

/// The ground of a prefab where trucks stop (it has spawn points): the largest of its areas, the others being the
/// buildings and lawns on it. `None` for any other prefab.
fn yard_ground(
    sectors: &Sectors,
    prefab: &PlacedPrefab,
    descriptor: &PrefabDescriptor,
) -> Option<Vec<[f32; 2]>> {
    if descriptor.spawn_points.is_empty() {
        return None;
    }
    let world = sectors.nodes_of(prefab, descriptor)?;
    let placement = place(descriptor, &world, prefab.origin)?;
    let areas = shape_of(descriptor, &placement).areas.into_iter();
    let (ground, _) = areas.max_by(|(a, _), (b, _)| ring_area(a).total_cmp(&ring_area(b)))?;
    Some(ground.into_iter().map(point).collect())
}

/// The area inside a closed outline.
fn ring_area(ring: &[[f64; 2]]) -> f64 {
    let next = ring.iter().cycle().skip(1);
    let twice: f64 = ring
        .iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    twice.abs() / 2.0
}

/// One edge per ordered pair of the prefab's nodes that traffic can drive
/// between: enter at one, leave at the other, along the cheapest chain of
/// navigation curves. The pair may be one node twice: a yard with one gate has
/// lanes that lead in and lanes that lead out, and that is its way to turn round.
fn prefab_turns(
    descriptor: &PrefabDescriptor,
    placement: &Placement,
    prefab: &PlacedPrefab,
    uid_of: &impl Fn(usize) -> u64,
    roundabout: bool,
    lights: &HashSet<u32>,
) -> Vec<Turn> {
    let curves = &descriptor.curves;
    let penalty = if prefab.hidden {
        HIDDEN_PENALTY
    } else if descriptor.spawn_points.is_empty() {
        1.0
    } else {
        SERVICE_PENALTY
    };
    let mut turns: Vec<Turn> = Vec::new();
    for (k, from) in descriptor.node_lanes.iter().enumerate() {
        if from.inputs.is_empty() {
            continue;
        }
        let lengths = curves.iter().map(truck_length).collect();
        let (dist, via) = shortest(lengths, curves, from);
        let mut lanes = lanes_from(curves, &descriptor.node_lanes, k, roundabout);
        for (j, to) in descriptor.node_lanes.iter().enumerate() {
            // The cheapest of the lanes that end at node j.
            let Some(&end) = to
                .outputs
                .iter()
                .filter(|&&c| dist[c as usize].is_finite())
                .min_by(|&&a, &&b| dist[a as usize].total_cmp(&dist[b as usize]))
            else {
                continue;
            };
            // Walk back along the chain of curves.
            let mut chain = vec![end as usize];
            while let Some(prev) = via[*chain.last().expect("not empty")] {
                chain.push(prev);
            }
            chain.reverse();
            let small_only = chain.iter().any(|&c| curves[c].small_vehicles_only());
            let (shape, lights) = chain_shape(descriptor, placement, &chain, lights);
            turns.push(Turn {
                enter: uid_of(k),
                leave: uid_of(j),
                shape,
                penalty: if small_only {
                    penalty.max(SMALL_LANE_PENALTY)
                } else {
                    penalty
                },
                kind: if roundabout {
                    EdgeKind::Roundabout
                } else {
                    EdgeKind::Junction
                },
                exit: 0,
                lights,
                lanes: lanes.get_mut(j).and_then(Option::take),
            });
        }
    }
    if roundabout {
        number_exits(&mut turns);
    }
    turns
}

/// Gives each turn of a roundabout the number of the exit it takes: 1 is the
/// first exit after the entry, going the way traffic circulates. The nodes sit
/// where their turns start or end; they are put in order by their angle round
/// the middle of them, and the way round is the way the turns sweep (so it is
/// the same in left-hand traffic without being told). A turn that leaves where
/// it entered (turning round) passes every other exit and takes the one after.
fn number_exits(turns: &mut [Turn]) {
    let mut at: HashMap<u64, [f32; 2]> = HashMap::new();
    for t in turns.iter() {
        if let (Some(&a), Some(&b)) = (t.shape.first(), t.shape.last()) {
            at.entry(t.enter).or_insert(a);
            at.entry(t.leave).or_insert(b);
        }
    }
    if at.len() < 3 {
        return;
    }
    let count = at.len() as f32;
    let middle = [
        at.values().map(|p| p[0]).sum::<f32>() / count,
        at.values().map(|p| p[1]).sum::<f32>() / count,
    ];
    let angle = |p: [f32; 2]| (p[1] - middle[1]).atan2(p[0] - middle[0]);
    let tau = std::f32::consts::TAU;
    let wrap = |a: f32| {
        let a = a.rem_euclid(tau);
        if a > tau / 2.0 { a - tau } else { a }
    };
    let sweep: f32 = turns
        .iter()
        .filter(|t| t.enter != t.leave)
        .flat_map(|t| t.shape.windows(2))
        .map(|w| wrap(angle(w[1]) - angle(w[0])))
        .sum();
    if sweep == 0.0 {
        return;
    }
    let way = sweep.signum();
    let mut exits: Vec<u64> = turns.iter().map(|t| t.leave).collect();
    exits.sort_unstable();
    exits.dedup();
    // How far round from `from` to `to`, in the direction of traffic, in (0, tau).
    let ahead = |from: u64, to: u64| (way * (angle(at[&to]) - angle(at[&from]))).rem_euclid(tau);
    for t in turns.iter_mut() {
        // Back where it came in is a whole way round, not none of it.
        let target = if t.enter == t.leave {
            std::f32::consts::TAU
        } else {
            ahead(t.enter, t.leave)
        };
        let before = exits
            .iter()
            .filter(|&&e| e != t.enter && ahead(t.enter, e) < target)
            .count();
        t.exit = (before + 1).min(255) as u8;
    }
}

/// The length of a lane as a truck's chain of lanes weighs it.
fn truck_length(curve: &scs_map::NavCurve) -> f32 {
    if curve.small_vehicles_only() {
        curve.length + SMALL_LANE_AVOID_M
    } else {
        curve.length
    }
}

/// Cheapest cost to the end of each curve, starting at any curve in
/// `from.inputs`, and the curve before it on that path.
fn shortest(
    lengths: Vec<f32>,
    curves: &[scs_map::NavCurve],
    from: &NodeLanes,
) -> (Vec<f32>, Vec<Option<usize>>) {
    let n = curves.len();
    let mut dist = vec![f32::INFINITY; n];
    let mut via: Vec<Option<usize>> = vec![None; n];
    let mut heap = BinaryHeap::new();
    // Non-negative floats order like their bits.
    let key = |d: f32| Reverse(d.to_bits());
    for &c in &from.inputs {
        let c = c as usize;
        dist[c] = lengths[c];
        heap.push((key(dist[c]), c));
    }
    while let Some((Reverse(bits), c)) = heap.pop() {
        if f32::from_bits(bits) > dist[c] {
            continue;
        }
        for &next in &curves[c].next {
            let next = next as usize;
            let d = dist[c] + lengths[next];
            if d < dist[next] {
                dist[next] = d;
                via[next] = Some(c);
                heap.push((key(d), next));
            }
        }
    }
    (dist, via)
}

/// The world points of a chain of curves, each drawn as a small Hermite curve,
/// and which of them are where a curve with one of the `lights` begins.
fn chain_shape(
    descriptor: &PrefabDescriptor,
    placement: &Placement,
    chain: &[usize],
    lights: &HashSet<u32>,
) -> (Vec<[f32; 2]>, Vec<u32>) {
    let node = |position: [f32; 2], rotation: [f32; 4]| Node {
        uid: 0,
        position: [f64::from(position[0]), 0.0, f64::from(position[1])],
        rotation,
        flags: 0,
    };
    let mut shape: Vec<[f64; 2]> = Vec::new();
    let mut stops: Vec<usize> = Vec::new();
    let mut obeyed = None;
    for &c in chain {
        let curve = &descriptor.curves[c];
        let light = curve.semaphore.filter(|id| lights.contains(id));
        if light.is_some() && light != obeyed {
            stops.push(shape.len().saturating_sub(1));
        }
        obeyed = light;
        let segments = if curve.length > 12.0 { 6 } else { 2 };
        let points = road_curve(
            &node(curve.start, curve.start_rotation),
            &node(curve.end, curve.end_rotation),
            segments,
        );
        for p in points {
            let world = placement.apply([p[0] as f32, p[1] as f32]);
            if shape.last() != Some(&world) {
                shape.push(world);
            }
        }
    }
    // Thinned from light to light, so the points of the lights stay.
    let mut out = Vec::new();
    let mut points = Vec::new();
    let mut from = 0;
    for stop in stops {
        out.extend(thin(&shape[from..=stop]));
        points.push(out.len() as u32 - 1);
        out.pop();
        from = stop;
    }
    out.extend(thin(&shape[from..]));
    (out, points)
}

#[cfg(test)]
mod tests {
    use super::{TERMINAL_SNAP_M, ferry_curve, nearest_nodes, pier_end, shortest, truck_length};

    #[test]
    fn a_lane_for_small_vehicles_is_taken_only_when_no_other_leads_there() {
        let curve = |length, flags, next: &[u32]| scs_map::NavCurve {
            start: [0.0, 0.0],
            end: [0.0, 0.0],
            start_rotation: [1.0, 0.0, 0.0, 0.0],
            end_rotation: [1.0, 0.0, 0.0, 0.0],
            length,
            next: next.to_vec(),
            flags,
            semaphore: None,
        };
        // From curve 0 to curve 3: a short lane for small vehicles, a long one for all.
        let mut curves = [
            curve(10.0, 0x60, &[1, 2]),
            curve(5.0, 0x20, &[3]),
            curve(50.0, 0x60, &[3]),
            curve(10.0, 0x60, &[]),
        ];
        let from = scs_map::NodeLanes {
            inputs: vec![0],
            outputs: Vec::new(),
        };
        let lengths = curves.iter().map(truck_length).collect();
        assert_eq!(shortest(lengths, &curves, &from).1[3], Some(2));
        // With the other lane gone there is still a way.
        curves[0].next = vec![1];
        let lengths = curves.iter().map(truck_length).collect();
        assert_eq!(shortest(lengths, &curves, &from).1[3], Some(1));
    }

    #[test]
    fn a_terminal_joins_every_node_that_is_nearest_to_it() {
        let nodes = [
            (1, [20.0, 0.0]),
            (2, [10.0, 0.0]),
            (3, [10.0, 0.0]),
            (4, [TERMINAL_SNAP_M + 1.0, 0.0]),
        ];
        assert_eq!(nearest_nodes([0.0, 0.0], nodes.into_iter()), [2, 3]);
        assert!(nearest_nodes([0.0, 0.0], nodes[3..].iter().copied()).is_empty());
    }

    #[test]
    fn a_ferry_curve_runs_from_berth_to_berth_through_the_points_between() {
        let via = [([1000.0, 500.0], [1.0, 0.0])];
        let curve = ferry_curve([0.0, 0.0], [2000.0, 0.0], &via);
        assert_eq!(curve.first(), Some(&[0.0, 0.0]));
        let end = curve.last().unwrap();
        assert!((end[0] - 2000.0).abs() < 1e-9 && end[1].abs() < 1e-9);
        // It goes through the point between (the end of the first stretch)...
        assert!(
            curve
                .iter()
                .any(|p| (p[0] - 1000.0).hypot(p[1] - 500.0) < 1e-6)
        );
        // ...so it is no straight line from end to end.
        assert!(curve.iter().any(|p| p[1] > 300.0));
    }

    #[test]
    fn without_points_between_a_ferry_curve_is_straight() {
        let curve = ferry_curve([0.0, 0.0], [900.0, 400.0], &[]);
        for p in &curve {
            // On the line from (0, 0) to (900, 400).
            assert!((p[1] * 900.0 - p[0] * 400.0).abs() < 1e-6, "{p:?}");
        }
    }

    #[test]
    fn a_berth_on_a_pier_is_reached_from_the_end_of_the_pier_the_road_meets() {
        // A pier from (0, 0) to (0, 150); the berth is on it near the far end.
        let pier = ([1, 2], [[0.0, 0.0], [0.0, 150.0]]);
        let elsewhere = ([3, 4], [[500.0, 0.0], [500.0, 150.0]]);
        let piers = [elsewhere, pier];
        // Only the near end (1) has a road: the way is by it, along the pier.
        assert_eq!(pier_end([4.0, 110.0], &piers, |n| n == 1), Some(1));
        // Only the far end (2) has one.
        assert_eq!(pier_end([4.0, 110.0], &piers, |n| n == 2), Some(2));
        // Both: the end nearer the berth.
        assert_eq!(pier_end([4.0, 110.0], &piers, |_| true), Some(2));
        // No road at either end, or a berth that is not on the pier: not a pier berth.
        assert_eq!(pier_end([4.0, 110.0], &piers, |_| false), None);
        assert_eq!(pier_end([100.0, 110.0], &piers, |n| n == 1), None);
    }
}

#[cfg(test)]
mod yard_tests {
    use super::*;

    const COMPANY: u64 = 1000;

    /// A depot 100 m square with a building on it and no lanes, its gate where a road from the west ends.
    fn depot(spawns: bool) -> RouteGraph {
        let mut bytes = vec![0_u8; 0x60];
        bytes[0] = 25;
        let mut descriptor = PrefabDescriptor::parse(&bytes).expect("an empty descriptor");
        descriptor.nodes.push(scs_map::PrefabNode {
            position: [0.0, 0.0],
            direction: [0.0, -1.0],
            lanes: 0,
        });
        descriptor.node_lanes.push(NodeLanes::default());
        let building = [[40.0, -10.0], [60.0, -10.0], [60.0, 10.0], [40.0, 10.0]];
        let ground = [[0.0, -50.0], [100.0, -50.0], [100.0, 50.0], [0.0, 50.0]];
        for ring in [building, ground] {
            let first = descriptor.map_points.len() as u32;
            for (i, position) in (0..4).zip(ring) {
                descriptor.map_points.push(scs_map::MapPoint {
                    position,
                    neighbours: vec![first + (i + 1) % 4, first + (i + 3) % 4],
                    hidden: false,
                    lane_type: scs_map::LANE_TYPE_AREA,
                    color_flags: 2,
                });
            }
        }
        if spawns {
            descriptor.spawn_points.push(scs_map::SpawnPoint {
                position: [50.0, 20.0],
                kind: scs_map::SPAWN_COMPANY,
            });
        }
        let mut library = Library::default();
        library.descriptors.insert(1, descriptor);
        let mut sectors = Sectors::default();
        for (uid, x) in [(10, -200.0), (11, 0.0)] {
            let node = Node {
                uid,
                position: [x, 0.0, 0.0],
                rotation: [1.0, 0.0, 0.0, 0.0],
                flags: 0,
            };
            sectors.nodes.insert(uid, node);
        }
        sectors.prefabs.push(PlacedPrefab {
            uid: 0,
            token: 1,
            nodes: vec![11],
            origin: 0,
            hidden: false,
            secret: false,
            semaphores: false,
            semaphore_profile: 0,
            position: [0.0; 3],
        });
        let road = scs_map::RoadItem {
            look: 0,
            start_node: 10,
            end_node: 11,
            secret: false,
            variants: [0; 2],
        };
        // Hidden, so that it needs no look.
        sectors.roads.push((road, true, [0.0; 3]));
        // Two companies at the far end of the ground, the second without a yard on the map.
        for (token, prefab) in [(COMPANY, 0), (COMPANY + 1, 404)] {
            sectors.companies.push(scs_world::PlacedCompany {
                city: 7,
                token,
                prefab,
                position: [95.0, 0.0, 30.0],
                nodes: Vec::new(),
            });
        }
        build(&library, &sectors, "map").0
    }

    #[test]
    fn a_depot_without_lanes_is_a_yard_with_a_gate_to_the_road() {
        let graph = depot(true);
        let [yard] = graph.yards() else {
            panic!("{:?}", graph.yards());
        };
        assert!(yard.contains([90.0, 40.0]) && yard.contains([50.0, 0.0]));
        assert!(!yard.contains([-10.0, 0.0]) && !yard.contains([110.0, 0.0]));
        let [gate] = yard.gates[..] else {
            panic!("{:?}", yard.gates);
        };
        assert_eq!(graph.vertex(gate), [0.0, 0.0]);
        let ways: Vec<u32> = graph.edges_from(gate).collect();
        let [way] = ways[..] else {
            panic!("{ways:?}");
        };
        assert_eq!(graph.shape(way).last(), Some(&[-200.0, 0.0]));
    }

    #[test]
    fn a_company_is_reached_by_the_gate_of_its_yard() {
        let graph = depot(true);
        assert_eq!(graph.find_place(7, COMPANY), Some([0.0, 0.0]));
        assert_eq!(
            graph.find_place(7, COMPANY + 1),
            Some([95.0, 30.0]),
            "no yard is known: the site itself"
        );

        // From the road the way ends at the gate; from inside the yard there is none left to drive.
        let gate = [0.0, 0.0];
        let router = map_route::Router::new(graph);
        let road = map_route::SnapOptions {
            // The road is curved: its ends face north.
            radius_m: 100.0,
            heading: Some([1.0, 0.0]),
        };
        let from = router.snap([-100.0, 0.0], road).unwrap();
        let route = router
            .route_near(from, gate, 1500.0, 3.0, map_route::RouteMode::Best)
            .unwrap();
        assert_eq!(route.points.last(), Some(&gate));
        assert!(route.length_m > 50.0, "{}", route.length_m);
        // As `snap_yard_gate` starts it, which needs a longer road to lead out.
        let way = router.graph().yards()[0].gates[0];
        let inside = map_route::Snap {
            edge: router.graph().edges_from(way).next().unwrap(),
            offset_m: 0.0,
            point: gate,
            distance_m: 99.6,
        };
        let left = router
            .route_near(inside, gate, 1500.0, 3.0, map_route::RouteMode::Best)
            .unwrap();
        assert!(left.length_m.abs() < 0.01, "{}", left.length_m);
    }

    #[test]
    fn ground_where_no_truck_stops_is_no_yard() {
        assert!(depot(false).yards().is_empty());
    }
}

#[cfg(test)]
mod light_tests {
    use super::*;

    #[test]
    fn a_way_keeps_the_points_where_it_waits_at_a_light() {
        // Five lanes in a row, 10 m each: lights 1, 1 (the same one), none, a barrier (9), 2.
        let mut descriptor = PrefabDescriptor::parse(&{
            let mut bytes = vec![0_u8; 0x60];
            bytes[0] = 25;
            bytes
        })
        .expect("an empty descriptor");
        let along = [1.0, 0.0, 0.0, 0.0];
        for (i, semaphore) in [Some(1), Some(1), None, Some(9), Some(2)]
            .into_iter()
            .enumerate()
        {
            let z = -10.0 * i as f32;
            descriptor.curves.push(scs_map::NavCurve {
                start: [0.0, z],
                end: [0.0, z - 10.0],
                start_rotation: along,
                end_rotation: along,
                length: 10.0,
                next: Vec::new(),
                flags: 0,
                semaphore,
            });
        }
        let here = scs_map::PrefabNode {
            position: [0.0, 0.0],
            direction: [0.0, -1.0],
            lanes: 1,
        };
        let world = Node {
            uid: 0,
            position: [0.0; 3],
            rotation: along,
            flags: 0,
        };
        let placement = Placement::pin(&here, &world, false);
        let chain = [0, 1, 2, 3, 4];
        let way = |lights: &[u32]| {
            let lights = lights.iter().copied().collect();
            let (shape, stops) = chain_shape(&descriptor, &placement, &chain, &lights);
            let stops: Vec<f32> = stops.iter().map(|&i| shape[i as usize][1]).collect();
            (shape.len(), stops)
        };
        assert_eq!(way(&[]), (2, vec![]), "a straight way is its ends");
        assert_eq!(way(&[1, 2]), (3, vec![0.0, -40.0]));
        assert_eq!(way(&[2]), (3, vec![-40.0]));
    }
}

#[cfg(test)]
mod roundabout_tests {
    use super::*;

    /// A four-arm roundabout of radius 20 m: arms at 0, 90, 180 and 270
    /// degrees, a turn from every arm to every other going round the island by
    /// `way` (+1 or -1 along the angle).
    fn island(way: f32) -> Vec<Turn> {
        let on = |deg: f32| {
            let a = deg.to_radians();
            [20.0 * a.cos(), 20.0 * a.sin()]
        };
        let mut turns = Vec::new();
        for enter in 0..4_u64 {
            for leave in 0..4_u64 {
                let mut shape = vec![on(enter as f32 * 90.0)];
                if enter != leave {
                    // Round the island in steps of 10 degrees until the leaving arm.
                    let steps =
                        (((leave as f32 - enter as f32) * way).rem_euclid(4.0) * 9.0) as i32;
                    for i in 1..=steps {
                        shape.push(on(enter as f32 * 90.0 + way * 10.0 * i as f32));
                    }
                } else {
                    shape.push(on(enter as f32 * 90.0));
                }
                turns.push(Turn {
                    enter,
                    leave,
                    shape,
                    penalty: 1.0,
                    kind: EdgeKind::Roundabout,
                    exit: 0,
                    lights: Vec::new(),
                    lanes: None,
                });
            }
        }
        turns
    }

    fn exit(turns: &[Turn], enter: u64, leave: u64) -> u8 {
        turns
            .iter()
            .find(|t| t.enter == enter && t.leave == leave)
            .expect("a turn")
            .exit
    }

    #[test]
    fn exits_are_counted_from_the_entry_in_the_way_traffic_goes_round() {
        for way in [1.0_f32, -1.0] {
            let mut turns = island(way);
            number_exits(&mut turns);
            // Entering at arm 0, the next arm the way round is the first exit.
            let next = |k: u64| ((0.0 + k as f32 * way).rem_euclid(4.0)) as u64;
            assert_eq!(exit(&turns, 0, next(1)), 1, "way {way}");
            assert_eq!(exit(&turns, 0, next(2)), 2, "way {way}");
            assert_eq!(exit(&turns, 0, next(3)), 3, "way {way}");
            // The same from another entry.
            assert_eq!(exit(&turns, 2, (2 + (way as i32)).rem_euclid(4) as u64), 1);
            // Turning round passes the other three and leaves by the fourth.
            assert_eq!(exit(&turns, 1, 1), 4);
        }
    }

    #[test]
    fn an_arm_nobody_leaves_by_is_not_counted_as_an_exit() {
        // Arm 1 only enters: take away every turn that leaves by it.
        let mut turns = island(1.0);
        turns.retain(|t| t.leave != 1);
        number_exits(&mut turns);
        // From arm 0 the way round is 1, 2, 3: with 1 gone, arm 2 is the first exit.
        assert_eq!(exit(&turns, 0, 2), 1);
        assert_eq!(exit(&turns, 0, 3), 2);
    }

    #[test]
    fn a_roundabout_with_too_few_arms_is_left_unnumbered() {
        let mut turns = island(1.0);
        turns.retain(|t| t.enter < 2 && t.leave < 2);
        number_exits(&mut turns);
        assert!(turns.iter().all(|t| t.exit == 0));
    }
}

#[cfg(test)]
mod speed_tests {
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
