//! The graph itself: the vertices where items meet, the edges along them, and the places,
//! names and stops on it.

use std::collections::{BTreeMap, HashMap, HashSet};

use map_route::{GraphBuilder, PoiKind, StopKind, Yard};
use scs_world::{FacilityKind, Library, PlacedCompany, Sectors, coach_stops, facilities};

use super::items::{CompanyYard, Pending};
use super::spatial::{DrawnAreas, RoadNodes};
use super::{RouteStats, point};

/// The speed through a junction, as those of [`super::roads`].
const JUNCTION_MPS: f32 = 15.0;
/// The road to a yard that nothing meets ends this near one of its nodes (meters): the node of
/// many a depot is in its middle, up to 83 m from the gate in one build.
const GATE_REACH_M: f64 = 100.0;

/// The graph while it is built, and where the items of the map meet it.
pub(super) struct Network<'a> {
    pub(super) graph: GraphBuilder,
    at_node: &'a BTreeMap<u64, Vec<u32>>,
    /// The items the game's map does not show.
    hidden: &'a HashSet<u32>,
    /// (item, node) -> (vertex traffic enters the item at, vertex it leaves at)
    ports: HashMap<(u32, u64), (u32, u32)>,
    /// The vertices traffic arrives on.
    arrivals: HashSet<u32>,
}

impl<'a> Network<'a> {
    /// The vertices: one per direction through a node where two items meet.
    pub(super) fn new(
        sectors: &Sectors,
        at_node: &'a BTreeMap<u64, Vec<u32>>,
        hidden: &'a HashSet<u32>,
    ) -> Self {
        let mut graph = GraphBuilder::new();
        let mut ports: HashMap<(u32, u64), (u32, u32)> = HashMap::new();
        for (uid, items) in at_node {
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
        Self {
            graph,
            at_node,
            hidden,
            ports,
            arrivals: HashSet::new(),
        }
    }

    /// Whether an item with edges meets this node.
    pub(super) fn has_node(&self, uid: u64) -> bool {
        self.at_node.contains_key(&uid)
    }

    /// The nodes items with edges meet, in order.
    pub(super) fn nodes(&self) -> impl Iterator<Item = u64> + '_ {
        self.at_node.keys().copied()
    }

    /// For each item at a node, the vertex traffic enters it at and the one it leaves it at.
    pub(super) fn ports_at(&self, uid: u64) -> impl Iterator<Item = (u32, u32)> + '_ {
        (self.at_node.get(&uid).into_iter().flatten())
            .filter_map(move |&item| self.ports.get(&(item, uid)).copied())
    }

    /// The edges along the roads and through the prefabs.
    pub(super) fn add_items(&mut self, pending: Vec<Pending>) {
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
                    closed,
                } => {
                    let (Some(&(start_in, start_out)), Some(&(end_in, end_out))) =
                        (self.ports.get(&(item, start)), self.ports.get(&(item, end)))
                    else {
                        continue;
                    };
                    if forward {
                        self.arrivals.insert(end_out);
                        self.graph.add_road(
                            start_in,
                            end_out,
                            shape.clone(),
                            speed,
                            penalty,
                            class,
                        );
                        self.graph.set_closed(start_in, end_out, closed);
                    }
                    if backward {
                        self.arrivals.insert(start_out);
                        let mut back = shape;
                        back.reverse();
                        self.graph
                            .add_road(end_in, start_out, back, speed, penalty, class);
                        self.graph.set_closed(end_in, start_out, closed);
                    }
                }
                Pending::Prefab { item, turns } => {
                    for turn in turns {
                        let (Some(&(enter, _)), Some(&(_, leave))) = (
                            self.ports.get(&(item, turn.enter)),
                            self.ports.get(&(item, turn.leave)),
                        ) else {
                            continue;
                        };
                        self.arrivals.insert(leave);
                        self.graph.add_edge_of(
                            turn.kind,
                            turn.exit,
                            enter,
                            leave,
                            turn.shape,
                            JUNCTION_MPS,
                            turn.penalty,
                        );
                        self.graph.set_lights(enter, leave, turn.lights);
                        if let Some(lanes) = turn.lanes {
                            self.graph.set_lanes(enter, leave, lanes);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn add_yards(
        &mut self,
        yards: Vec<(Vec<[f32; 2]>, &[u64])>,
        stats: &mut RouteStats,
    ) {
        for (ground, nodes) in yards {
            // A yard is no item of the graph, so whatever else meets at one of its nodes is a way out.
            let gates = (self.shown_first(nodes.to_vec(), None).iter())
                .flat_map(|&uid| self.ports_at(uid))
                .map(|(enter, _)| enter)
                .collect();
            stats.yards += usize::from(self.graph.add_yard(ground, gates));
        }
    }

    /// Of the `gates` of a yard, those on a road the game's map shows, where there are any: the other roads are often
    /// closed. `item` is the yard itself.
    fn shown_first(&self, gates: Vec<u64>, item: Option<u32>) -> Vec<u64> {
        let is_shown = |uid: &u64| {
            let mut items = self.at_node.get(uid).into_iter().flatten();
            items.any(|other| Some(*other) != item && !self.hidden.contains(other))
        };
        let shown: Vec<u64> = gates.iter().copied().filter(is_shown).collect();
        if shown.is_empty() { gates } else { shown }
    }

    /// Whether a road, or a prefab other than `item`, leads to this node.
    fn is_led_to(&self, uid: u64, item: Option<u32>) -> bool {
        (self.at_node.get(&uid).into_iter().flatten())
            .filter(|&&other| Some(other) != item)
            .filter_map(|&other| self.ports.get(&(other, uid)))
            .any(|(_, leave)| self.arrivals.contains(leave))
    }

    /// The nodes where a road leads to `yard`, its gates. Where nothing meets a yard without lanes, it is the
    /// nearest road node that something leads to.
    fn gates_of(&self, sectors: &Sectors, yard: &CompanyYard, nodes: &RoadNodes) -> Vec<u64> {
        let own: Vec<u64> = (yard.nodes.iter().copied())
            .filter(|&uid| self.is_led_to(uid, yard.item))
            .collect();
        if !own.is_empty() || yard.item.is_some() {
            return self.shown_first(own, yard.item);
        }
        let of_yard = yard.nodes.iter().filter_map(|uid| sectors.nodes.get(uid));
        of_yard
            .flat_map(|node| {
                let [x, _, z] = node.position;
                nodes
                    .near([x, z], GATE_REACH_M)
                    .into_iter()
                    .filter(|(uid, _)| self.is_led_to(*uid, None))
                    .map(move |(uid, p)| (uid, (p[0] - x).hypot(p[1] - z)))
            })
            .filter(|(_, far)| *far <= GATE_REACH_M)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(uid, _)| uid)
            .into_iter()
            .collect()
    }

    /// The companies and cities a route can lead to. `yards` are the prefabs of the companies, by their uid.
    pub(super) fn add_places(
        &mut self,
        sectors: &Sectors,
        nodes: &RoadNodes,
        yards: &HashMap<u64, CompanyYard>,
        stats: &mut RouteStats,
    ) {
        let areas = DrawnAreas::new(sectors);
        for company in &sectors.companies {
            let site = [company.position[0], company.position[2]];
            // A road beyond the fence can be nearer to the site than the one that leads in, so the place is the gate of
            // its yard: of several, the nearest one to the site that a road leads to.
            let yard = yards.get(&company.prefab);
            let gates = yard.map_or_else(Vec::new, |yard| self.gates_of(sectors, yard, nodes));
            let gate = (gates.iter())
                .filter_map(|uid| sectors.nodes.get(uid))
                .map(|node| point([node.position[0], node.position[2]]))
                .min_by(|a, b| {
                    let from_site = |p: &[f32; 2]| (p[0] - site[0]).hypot(p[1] - site[1]);
                    from_site(a).total_cmp(&from_site(b))
                });
            self.graph
                .add_place(company.city, company.token, gate.unwrap_or(site));
            stats.companies_by_gate += usize::from(gate.is_some());
            if let Some(yard) = yard {
                self.add_company_yard(sectors, company, yard, &gates, &areas, stats);
            }
            stats.companies += 1;
            stats.places += 1;
        }
        for city in &sectors.cities {
            self.graph
                .add_place(city.token, 0, [city.position[0], city.position[2]]);
            stats.places += 1;
        }
    }

    /// The ground of a company that [`add_yards`](Self::add_yards) leaves out. A yard with lanes, or one that nothing
    /// meets, is not there at all, and of the others only the largest area: a company's loading points can be on more.
    fn add_company_yard(
        &mut self,
        sectors: &Sectors,
        company: &PlacedCompany,
        yard: &CompanyYard,
        gates: &[u64],
        areas: &DrawnAreas,
        stats: &mut RouteStats,
    ) {
        let at = |uid: &u64| {
            let node = sectors.nodes.get(uid)?;
            Some(point([node.position[0], node.position[2]]))
        };
        let loading: Vec<[f32; 2]> = (company.nodes.iter())
            .filter_map(|(uid, _)| at(uid))
            .collect();
        let ways_out: Vec<u32> = (gates.iter())
            .flat_map(|&uid| self.ports_at(uid))
            .map(|(enter, _)| enter)
            .collect();
        let area = |outline| Yard {
            outline,
            gates: ways_out.clone(),
        };
        let own: Vec<Yard> = yard.areas.iter().cloned().map(area).collect();
        // Many a prefab is but the entrance, or a bit of road, with the ground of the yard drawn on the map beside it.
        let beside: Vec<[f32; 2]> = (loading.iter().copied())
            .filter(|p| !own.iter().any(|area| area.contains(*p)))
            .collect();
        let drawn = areas
            .candidates(&beside)
            .into_iter()
            .map(|id| &sectors.map_areas[id])
            .map(|drawn| area(drawn.nodes.iter().filter_map(at).collect()))
            .filter(|area| beside.iter().any(|p| area.contains(*p)));
        let is_known = yard.item.is_none() && gates.iter().any(|uid| yard.nodes.contains(uid));
        let own = (own.iter().enumerate())
            .filter(|(index, area)| {
                if Some(*index) == yard.ground {
                    !is_known
                } else {
                    loading.iter().any(|p| area.contains(*p))
                }
            })
            .map(|(_, area)| area.clone());
        for area in own.chain(drawn) {
            stats.yards += usize::from(self.graph.add_yard(area.outline, area.gates));
        }
    }

    /// What the places are called, for searching. A company without a
    /// definition keeps its id.
    pub(super) fn add_names(&mut self, library: &Library, sectors: &Sectors) {
        for company in &sectors.companies {
            match library.companies.get(&company.token) {
                Some(name) => self.graph.name_company(company.token, name),
                None => self
                    .graph
                    .name_company(company.token, &scs_map::token_to_string(company.token)),
            }
        }
        let cities = sectors.companies.iter().map(|c| c.city);
        for city in cities.chain(sectors.cities.iter().map(|c| c.token)) {
            if let Some(def) = library.cities.get(&city) {
                self.graph.name_city(city, def.display_name(&library.l10n));
                // The country in English, as the city is.
                if let Some(country) = def
                    .country
                    .as_deref()
                    .and_then(|key| library.countries.iter().find(|c| c.key == key))
                {
                    self.graph
                        .name_country_of_city(city, country.display_name(&library.l10n));
                }
            }
        }
    }

    /// Coach stops, the fuel, rest, repair and garage stops, and the dealers and landmarks to search for.
    pub(super) fn add_stops(
        &mut self,
        library: &Library,
        sectors: &Sectors,
        stats: &mut RouteStats,
    ) {
        for stop in coach_stops(library, sectors) {
            self.graph
                .add_coach_stop(stop.viewpoint, stop.id, stop.position.map(|v| v as f32));
            stats.coach_stops += 1;
        }
        for facility in facilities(library, sectors) {
            let position = facility.position.map(|v| v as f32);
            let poi = match facility.kind {
                FacilityKind::Dealer => Some(PoiKind::Dealer),
                FacilityKind::Landmark => Some(PoiKind::Landmark),
                _ => None,
            };
            if let Some(kind) = poi {
                self.graph.add_poi(kind, position, &facility.label);
                continue;
            }
            let kind = match facility.kind {
                FacilityKind::Gas => StopKind::Fuel,
                FacilityKind::Parking => StopKind::Rest,
                FacilityKind::Service => StopKind::Repair,
                FacilityKind::Garage => StopKind::Garage,
                _ => continue,
            };
            self.graph.add_stop(kind, position);
        }
    }
}
