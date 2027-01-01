//! The directed road graph: vertices with positions, edges with a cost, a
//! length and a shape.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::lanes::Lanes;

/// The longest name kept for a place, in bytes.
pub(crate) const MAX_NAME_BYTES: usize = 128;
/// The most corners and gates of a yard; each count is a byte in the file.
pub(crate) const MAX_YARD_POINTS: usize = 255;
pub(crate) const MAX_YARD_GATES: usize = 255;

/// What an edge is, for telling the driver what to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeKind {
    /// A stretch of road, or a joint of no length between items.
    #[default]
    Road,
    /// A lane path through a junction (a prefab that is not a roundabout).
    Junction,
    /// A lane path through a roundabout; `Edge::exit` says which exit it takes.
    Roundabout,
    /// A ferry or train line.
    Line,
    /// The turn round where a road ends in nothing.
    UTurn,
    /// A piece of a roundabout that is built out of several items (see
    /// [`GraphBuilder::mark_rings`]). A route names the exit it takes, counted
    /// when it is searched, so `Edge::exit` is 0.
    Ring,
}

impl EdgeKind {
    pub fn to_byte(self) -> u8 {
        match self {
            Self::Road => 0,
            Self::Junction => 1,
            Self::Roundabout => 2,
            Self::Line => 3,
            Self::UTurn => 4,
            Self::Ring => 5,
        }
    }

    pub fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0 => Self::Road,
            1 => Self::Junction,
            2 => Self::Roundabout,
            3 => Self::Line,
            4 => Self::UTurn,
            5 => Self::Ring,
            _ => return None,
        })
    }
}

/// What a road is built as, for a route that would rather keep off the large ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoadClass {
    /// Not a road (a junction, a line, a joint), or one the game's files do not tell the class of.
    #[default]
    Unknown,
    Local,
    /// An expressway, or a divided road.
    Divided,
    /// A motorway, or a freeway.
    Highway,
}

impl RoadClass {
    pub(crate) fn to_byte(self) -> u8 {
        match self {
            Self::Unknown => 0,
            Self::Local => 1,
            Self::Divided => 2,
            Self::Highway => 3,
        }
    }

    pub(crate) fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Unknown),
            1 => Some(Self::Local),
            2 => Some(Self::Divided),
            3 => Some(Self::Highway),
            _ => None,
        }
    }
}

/// What turning round where a road ends costs, in seconds. ASSUMPTION: about what
/// a truck with a trailer needs to turn in a yard. It has to be more than a turn at
/// a crossing costs over lanes for small vehicles, or a route goes into the yard
/// beside a crossing and out again instead of turning there.
pub const TURN_ROUND_S: f32 = 60.0;

/// The penalty of a hidden road or junction: a real road the game's map leaves
/// out, driven only when it saves a lot.
pub const HIDDEN_PENALTY: f32 = 2.5;
/// The penalty of a way through a depot, station or parking: a destination, not a way through.
pub const SERVICE_PENALTY: f32 = 4.0;

/// A directed edge: one way along a road, or one lane path through a junction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub from: u32,
    pub to: u32,
    /// Estimated travel time in seconds, including any penalty for roads the
    /// route would rather avoid.
    pub cost_s: f32,
    /// Length of the shape in meters.
    pub length_m: f32,
    /// How many times over `cost_s` counts the time it takes, for a way a route
    /// would rather avoid; 1 for any other.
    pub penalty: f32,
    pub class: RoadClass,
    pub kind: EdgeKind,
    /// For a roundabout edge, the exit it takes (1 is the first after the
    /// entry); 0 when not known or not a roundabout.
    pub exit: u8,
}

/// What the player drives, for the roads the game keeps some vehicles off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Vehicle {
    #[default]
    Truck,
    Coach,
    Car,
}

impl Vehicle {
    /// Its bit in [`RouteGraph::closed_to`].
    pub fn bit(self) -> u8 {
        match self {
            Self::Truck => 1,
            Self::Coach => 2,
            Self::Car => 4,
        }
    }
}

/// The bits [`RouteGraph::closed_to`] can have: one for each [`Vehicle`].
pub(crate) const ALL_VEHICLES: u8 = 7;

/// What carries the truck over a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Ferry,
    Train,
}

impl LineKind {
    pub(crate) fn to_byte(self) -> u8 {
        match self {
            Self::Ferry => 0,
            Self::Train => 1,
        }
    }

    pub(crate) fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Ferry),
            1 => Some(Self::Train),
            _ => None,
        }
    }
}

/// What the game says a ferry or train line is: its own figures, which are not
/// the length and cost of the line's edge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Crossing {
    /// Meters as the game's GPS counts them.
    pub distance_m: f32,
    /// Seconds on the game's clock.
    pub time_s: f32,
}

impl Crossing {
    /// Both of them, one after the other.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self {
            distance_m: self.distance_m + other.distance_m,
            time_s: self.time_s + other.time_s,
        }
    }

    pub(crate) fn is_possible(self) -> bool {
        [self.distance_m, self.time_s]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
    }
}

/// A named place a destination can be looked up by: a company's depot, or a
/// city's center (`company` is 0 for a city). The names are the game's tokens.
/// A depot's position is the gate of its yard, where one is known, else its site.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub city: u64,
    pub company: u64,
    pub position: [f32; 2],
}

/// What a driver can stop for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopKind {
    /// A gas station.
    Fuel,
    /// A place to park and sleep.
    Rest,
    /// A service that repairs the truck.
    Repair,
    /// A garage the player can own. The map does not say whether they do.
    Garage,
}

impl StopKind {
    pub fn to_byte(self) -> u8 {
        match self {
            Self::Fuel => 0,
            Self::Rest => 1,
            Self::Repair => 2,
            Self::Garage => 3,
        }
    }

    pub fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Fuel),
            1 => Some(Self::Rest),
            2 => Some(Self::Repair),
            3 => Some(Self::Garage),
            _ => None,
        }
    }
}

/// A place to stop at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub kind: StopKind,
    pub position: [f32; 2],
}

/// Where a coach job can lead to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoachStop {
    /// Whether `id` is a viewpoint's (a tourist job), not a city's.
    pub viewpoint: bool,
    /// The game's token of the city or of the viewpoint.
    pub id: u64,
    pub position: [f32; 2],
}

/// A yard without lanes of its own (a depot, garage, dealer or repair shop): the only way out is by a gate.
#[derive(Clone, Debug, PartialEq)]
pub struct Yard {
    /// The corners of its ground, in order.
    pub outline: Vec<[f32; 2]>,
    /// The vertices traffic leaves its gates from.
    pub gates: Vec<u32>,
}

impl Yard {
    /// Whether `p` is on its ground.
    pub fn contains(&self, p: [f32; 2]) -> bool {
        let mut inside = false;
        let mut b = match self.outline.last() {
            Some(last) => *last,
            None => return false,
        };
        for &a in &self.outline {
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                inside = !inside;
            }
            b = a;
        }
        inside
    }

    /// Whether it can be kept: a bounded outline with an area, and a bounded number of gates, at least one.
    pub(crate) fn is_possible(&self, vertices: usize) -> bool {
        (3..=MAX_YARD_POINTS).contains(&self.outline.len())
            && (1..=MAX_YARD_GATES).contains(&self.gates.len())
            && self.outline.iter().flatten().all(|v| v.is_finite())
            && self.gates.iter().all(|&v| (v as usize) < vertices)
    }
}

/// What a named point that is no city or company is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoiKind {
    /// A truck dealer, named after its brand.
    Dealer,
    /// A sight of the game's photo album.
    Landmark,
}

impl PoiKind {
    pub fn to_byte(self) -> u8 {
        match self {
            Self::Dealer => 0,
            Self::Landmark => 1,
        }
    }

    pub fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Dealer),
            1 => Some(Self::Landmark),
            _ => None,
        }
    }
}

/// A named dealer or landmark, to search for.
#[derive(Clone, Debug, PartialEq)]
pub struct Poi {
    pub kind: PoiKind,
    pub position: [f32; 2],
    pub name: String,
}

/// The graph. Edges are sorted by their `from` vertex.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteGraph {
    /// Identity of the map inputs this graph was built from (the package's
    /// `sourceMapId`); a graph is only used for the map it belongs to.
    pub source_map_id: String,
    pub(crate) vertices: Vec<[f32; 2]>,
    pub(crate) edges: Vec<Edge>,
    /// `first_edge[v]..first_edge[v + 1]` are the edges leaving vertex `v`.
    pub(crate) first_edge: Vec<u32>,
    /// `shape_start[e]..shape_start[e + 1]` index the points of edge `e`.
    pub(crate) shape_start: Vec<u32>,
    pub(crate) shape_points: Vec<[f32; 2]>,
    pub(crate) places: Vec<Place>,
    pub(crate) stops: Vec<Stop>,
    pub(crate) pois: Vec<Poi>,
    pub(crate) city_names: BTreeMap<u64, String>,
    /// The name of the country each city is in, by the city's token; empty for a graph written before they were kept.
    pub(crate) city_countries: BTreeMap<u64, String>,
    pub(crate) company_names: BTreeMap<u64, String>,
    /// The game's figures of the ferry and train lines, by edge; none for a graph written before they were kept.
    pub(crate) crossings: BTreeMap<u32, Crossing>,
    /// Which of the two each line is, by edge; none for a graph written before it was kept.
    pub(crate) line_kinds: BTreeMap<u32, LineKind>,
    /// Where a driver along an edge waits at a traffic light: the edge and the point of its shape, in order.
    pub(crate) lights: BTreeSet<(u32, u32)>,
    /// The lanes at the start of ways through a junction or roundabout, by edge (see [`least_lanes`]).
    pub(crate) lanes: BTreeMap<u32, Lanes>,
    /// The vehicles kept off a road, by edge; empty for a graph written before they were kept.
    pub(crate) closed: BTreeMap<u32, u8>,
    /// None for a graph written before they were kept.
    pub(crate) yards: Vec<Yard>,
    pub(crate) coach_stops: Vec<CoachStop>,
}

impl RouteGraph {
    /// Where the job's destination is: the depot of `company` in `city`, else
    /// the only depot of that company, else the center of `city`. `None` when
    /// the map knows neither.
    pub fn find_place(&self, city: u64, company: u64) -> Option<[f32; 2]> {
        let depots: Vec<&Place> = self
            .places
            .iter()
            .filter(|p| company != 0 && p.company == company)
            .collect();
        if let Some(depot) = depots.iter().find(|p| p.city == city) {
            return Some(depot.position);
        }
        if let [only] = depots.as_slice() {
            return Some(only.position);
        }
        if city == 0 {
            return None;
        }
        self.places
            .iter()
            .find(|p| p.company == 0 && p.city == city)
            .map(|p| p.position)
    }

    /// Where a coach stops in a city, or at a viewpoint. A city without a coach
    /// station is led to by its center.
    pub fn find_coach_stop(&self, viewpoint: bool, id: u64) -> Option<[f32; 2]> {
        (self.coach_stops.iter())
            .find(|stop| id != 0 && stop.viewpoint == viewpoint && stop.id == id)
            .map(|stop| stop.position)
            .or_else(|| self.find_place(id, 0).filter(|_| !viewpoint))
    }

    pub fn coach_stops(&self) -> &[CoachStop] {
        &self.coach_stops
    }

    pub fn places(&self) -> &[Place] {
        &self.places
    }

    /// The part of the graph inside the box `min..=max` (`[x, z]` corners, game meters): the vertices in it, the
    /// edges whose two ends are both in it (with their whole shape), and the places and stops in it with the names
    /// of their cities and companies. It keeps the graph's `source_map_id`, so it serves the same map. Used to keep
    /// a small piece of a map's graph, where the whole is tens of megabytes.
    pub fn clipped(&self, min: [f32; 2], max: [f32; 2]) -> RouteGraph {
        let inside =
            |p: [f32; 2]| (min[0]..=max[0]).contains(&p[0]) && (min[1]..=max[1]).contains(&p[1]);
        let ends_in = |edge: &Edge| {
            inside(self.vertices[edge.from as usize]) && inside(self.vertices[edge.to as usize])
        };
        // Only the vertices an edge still uses are kept; the renumbering keeps the edges sorted by origin.
        let mut renumber = vec![u32::MAX; self.vertices.len()];
        for edge in self.edges.iter().filter(|e| ends_in(e)) {
            renumber[edge.from as usize] = 0;
            renumber[edge.to as usize] = 0;
        }
        let mut vertices = Vec::new();
        for (old, new) in renumber.iter_mut().enumerate() {
            if *new != u32::MAX {
                *new = vertices.len() as u32;
                vertices.push(self.vertices[old]);
            }
        }
        let (mut edges, mut shape_start, mut shape_points) = (Vec::new(), vec![0_u32], Vec::new());
        let (mut crossings, mut lights) = (BTreeMap::new(), BTreeSet::new());
        let (mut line_kinds, mut lanes) = (BTreeMap::new(), BTreeMap::new());
        let mut closed = BTreeMap::new();
        for (i, edge) in self.edges.iter().enumerate() {
            if !ends_in(edge) {
                continue;
            }
            let shape = self.shape_start[i] as usize..self.shape_start[i + 1] as usize;
            shape_points.extend_from_slice(&self.shape_points[shape]);
            shape_start.push(shape_points.len() as u32);
            if let Some(crossing) = self.crossings.get(&(i as u32)) {
                crossings.insert(edges.len() as u32, *crossing);
            }
            if let Some(kind) = self.line_kind(i as u32) {
                line_kinds.insert(edges.len() as u32, kind);
            }
            lights.extend(
                self.lights(i as u32)
                    .map(|point| (edges.len() as u32, point)),
            );
            if let Some(of_edge) = self.lanes(i as u32) {
                lanes.insert(edges.len() as u32, of_edge.clone());
            }
            if let Some(vehicles) = self.closed.get(&(i as u32)) {
                closed.insert(edges.len() as u32, *vehicles);
            }
            edges.push(Edge {
                from: renumber[edge.from as usize],
                to: renumber[edge.to as usize],
                ..*edge
            });
        }
        let places: Vec<Place> = self
            .places
            .iter()
            .copied()
            .filter(|p| inside(p.position))
            .collect();
        let stops = self
            .stops
            .iter()
            .copied()
            .filter(|s| inside(s.position))
            .collect();
        let pois = (self.pois.iter())
            .filter(|p| inside(p.position))
            .cloned()
            .collect();
        let kept =
            |names: &BTreeMap<u64, String>, token: fn(&Place) -> u64| -> BTreeMap<u64, String> {
                names
                    .iter()
                    .filter(|(t, _)| places.iter().any(|p| token(p) == **t))
                    .map(|(t, n)| (*t, n.clone()))
                    .collect()
            };
        let city_names = kept(&self.city_names, |p| p.city);
        let city_countries = kept(&self.city_countries, |p| p.city);
        let company_names = kept(&self.company_names, |p| p.company);
        let yards = self
            .yards
            .iter()
            .map(|yard| Yard {
                outline: yard.outline.clone(),
                gates: yard
                    .gates
                    .iter()
                    .map(|&gate| renumber[gate as usize])
                    .filter(|&gate| gate != u32::MAX)
                    .collect(),
            })
            .filter(|yard| !yard.gates.is_empty())
            .collect();
        let coach_stops = (self.coach_stops.iter().copied())
            .filter(|stop| inside(stop.position))
            .collect();
        RouteGraph::from_parts(
            self.source_map_id.clone(),
            vertices,
            edges,
            shape_start,
            shape_points,
            places,
            stops,
            pois,
            city_names,
            city_countries,
            company_names,
            crossings,
            line_kinds,
            lights,
            lanes,
            closed,
            yards,
            coach_stops,
        )
    }

    /// Empty for a graph file written before yards were kept.
    pub fn yards(&self) -> &[Yard] {
        &self.yards
    }

    /// Empty for a graph file written before they were kept.
    pub fn pois(&self) -> &[Poi] {
        &self.pois
    }

    /// Empty for a graph file written before stops were kept.
    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub fn vertex(&self, v: u32) -> [f32; 2] {
        self.vertices[v as usize]
    }

    pub fn edge(&self, e: u32) -> &Edge {
        &self.edges[e as usize]
    }

    /// The game's figures of edge `e`, a ferry or train line; `None` when not known.
    pub fn crossing(&self, e: u32) -> Option<Crossing> {
        self.crossings.get(&e).copied()
    }

    /// Whether edge `e`, a line, is a ferry or a train; `None` when not known.
    pub fn line_kind(&self, e: u32) -> Option<LineKind> {
        self.line_kinds.get(&e).copied()
    }

    /// The points of the shape of edge `e` where its traffic waits at a traffic light, by index, in order.
    pub fn lights(&self, e: u32) -> impl Iterator<Item = u32> + '_ {
        self.lights
            .range((e, 0)..=(e, u32::MAX))
            .map(|&(_, point)| point)
    }

    /// The lanes at the start of edge `e`, a way through a junction or
    /// roundabout with more than one, or a piece of a ring with any; `None` for
    /// any other and where they are not known.
    pub fn lanes(&self, e: u32) -> Option<&Lanes> {
        self.lanes.get(&e)
    }

    /// The vehicles the game keeps off edge `e`, a [bit](Vehicle::bit) each; 0 for a road open to all. The player
    /// can drive there all the same.
    pub fn closed_to(&self, e: u32) -> u8 {
        self.closed.get(&e).copied().unwrap_or(0)
    }

    /// The points of edge `e`, from its `from` vertex to its `to` vertex.
    pub fn shape(&self, e: u32) -> &[[f32; 2]] {
        let (a, b) = (
            self.shape_start[e as usize] as usize,
            self.shape_start[e as usize + 1] as usize,
        );
        &self.shape_points[a..b]
    }

    /// The edges leaving vertex `v`, as indices.
    pub fn edges_from(&self, v: u32) -> std::ops::Range<u32> {
        self.first_edge[v as usize]..self.first_edge[v as usize + 1]
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_parts(
        source_map_id: String,
        vertices: Vec<[f32; 2]>,
        edges: Vec<Edge>,
        shape_start: Vec<u32>,
        shape_points: Vec<[f32; 2]>,
        places: Vec<Place>,
        stops: Vec<Stop>,
        pois: Vec<Poi>,
        city_names: BTreeMap<u64, String>,
        city_countries: BTreeMap<u64, String>,
        company_names: BTreeMap<u64, String>,
        crossings: BTreeMap<u32, Crossing>,
        line_kinds: BTreeMap<u32, LineKind>,
        lights: BTreeSet<(u32, u32)>,
        lanes: BTreeMap<u32, Lanes>,
        closed: BTreeMap<u32, u8>,
        yards: Vec<Yard>,
        coach_stops: Vec<CoachStop>,
    ) -> Self {
        let mut first_edge = vec![0_u32; vertices.len() + 1];
        for edge in &edges {
            first_edge[edge.from as usize + 1] += 1;
        }
        for v in 0..vertices.len() {
            first_edge[v + 1] += first_edge[v];
        }
        Self {
            source_map_id,
            vertices,
            edges,
            first_edge,
            shape_start,
            shape_points,
            places,
            stops,
            pois,
            city_names,
            city_countries,
            company_names,
            crossings,
            line_kinds,
            lights,
            lanes,
            closed,
            yards,
            coach_stops,
        }
    }
}

/// Length of a polyline in meters.
pub fn polyline_length(points: &[[f32; 2]]) -> f32 {
    points
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// Collects vertices and edges, then sorts them into a [`RouteGraph`].
#[derive(Debug, Default)]
pub struct GraphBuilder {
    vertices: Vec<[f32; 2]>,
    pub(crate) edges: Vec<(Edge, Vec<[f32; 2]>)>,
    places: Vec<Place>,
    stops: Vec<Stop>,
    pois: Vec<Poi>,
    city_names: BTreeMap<u64, String>,
    city_countries: BTreeMap<u64, String>,
    company_names: BTreeMap<u64, String>,
    /// By the vertices a line joins.
    crossings: HashMap<(u32, u32), Crossing>,
    line_kinds: HashMap<(u32, u32), LineKind>,
    /// By the vertices an edge joins, the points of its shape.
    lights: HashMap<(u32, u32), Vec<u32>>,
    lanes: HashMap<(u32, u32), Lanes>,
    closed: HashMap<(u32, u32), u8>,
    yards: Vec<Yard>,
    coach_stops: Vec<CoachStop>,
}

/// `name` trimmed and cut to what is kept; `None` when nothing is left.
fn kept_name(name: &str) -> Option<String> {
    let name = name.trim();
    let mut end = name.len().min(MAX_NAME_BYTES);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    (end > 0).then(|| name[..end].to_owned())
}

/// The fewest lanes kept for an edge: one is no choice, but on a ring it says which lane it comes out in.
pub(crate) fn least_lanes(kind: EdgeKind) -> usize {
    match kind {
        EdgeKind::Junction | EdgeKind::Roundabout => 2,
        EdgeKind::Ring => 1,
        EdgeKind::Road | EdgeKind::Line | EdgeKind::UTurn => usize::MAX,
    }
}

impl GraphBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// A new vertex at `position`; returns its id.
    pub fn add_vertex(&mut self, position: [f32; 2]) -> u32 {
        self.vertices.push(position);
        u32::try_from(self.vertices.len() - 1).expect("fewer than 2^32 vertices")
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// Where vertex `v` was put.
    pub fn vertex_position(&self, v: u32) -> [f32; 2] {
        self.vertices[v as usize]
    }

    /// A depot (`company` not 0) or a city center (`company` 0).
    pub fn add_place(&mut self, city: u64, company: u64, position: [f32; 2]) {
        if position.iter().all(|v| v.is_finite()) {
            self.places.push(Place {
                city,
                company,
                position,
            });
        }
    }

    /// What the city with this token is called.
    pub fn name_city(&mut self, city: u64, name: &str) {
        if let Some(name) = kept_name(name) {
            self.city_names.insert(city, name);
        }
    }

    /// The name of the country the city with this token is in.
    pub fn name_country_of_city(&mut self, city: u64, country: &str) {
        if let Some(country) = kept_name(country) {
            self.city_countries.insert(city, country);
        }
    }

    /// What the company with this token is called.
    pub fn name_company(&mut self, company: u64, name: &str) {
        if let Some(name) = kept_name(name) {
            self.company_names.insert(company, name);
        }
    }

    /// A gas station, a place to sleep, a repair service or a garage.
    pub fn add_stop(&mut self, kind: StopKind, position: [f32; 2]) {
        if position.iter().all(|v| v.is_finite()) {
            self.stops.push(Stop { kind, position });
        }
    }

    /// A dealer or landmark that can be searched for. One without a name is not kept.
    pub fn add_poi(&mut self, kind: PoiKind, position: [f32; 2], name: &str) {
        if position.iter().all(|v| v.is_finite())
            && let Some(name) = kept_name(name)
        {
            self.pois.push(Poi {
                kind,
                position,
                name,
            });
        }
    }

    /// Where coaches stop in the city `id`, or at the viewpoint `id`.
    pub fn add_coach_stop(&mut self, viewpoint: bool, id: u64, position: [f32; 2]) {
        if position.iter().all(|v| v.is_finite()) {
            self.coach_stops.push(CoachStop {
                viewpoint,
                id,
                position,
            });
        }
    }

    /// A yard without lanes: the corners of its ground and the vertices traffic leaves its gates from. One that
    /// cannot be is not kept; returns whether it was.
    pub fn add_yard(&mut self, outline: Vec<[f32; 2]>, gates: Vec<u32>) -> bool {
        let yard = Yard { outline, gates };
        let possible = yard.is_possible(self.vertices.len());
        if possible {
            self.yards.push(yard);
        }
        possible
    }

    /// The game's figures of the ferry or train line `from -> to`. Figures that cannot be are not kept.
    pub fn set_crossing(&mut self, from: u32, to: u32, crossing: Crossing) {
        if crossing.is_possible() {
            self.crossings.insert((from, to), crossing);
        }
    }

    /// Whether the line `from -> to` is a ferry or a train.
    pub fn set_line_kind(&mut self, from: u32, to: u32, kind: LineKind) {
        self.line_kinds.insert((from, to), kind);
    }

    /// Traffic lights on the way `from -> to`, by the points of its shape where its traffic waits.
    pub fn set_lights(&mut self, from: u32, to: u32, points: Vec<u32>) {
        if !points.is_empty() {
            self.lights.insert((from, to), points);
        }
    }

    /// The lanes at the start of the edge `from -> to` through a junction or roundabout. Ignored when they are not
    /// [possible](Lanes::is_possible); a single lane is kept only on a ring.
    pub fn set_lanes(&mut self, from: u32, to: u32, lanes: Lanes) {
        if lanes.is_possible() {
            self.lanes.insert((from, to), lanes);
        }
    }

    /// The vehicles the game keeps off the edge `from -> to`, as in [`RouteGraph::closed_to`].
    pub fn set_closed(&mut self, from: u32, to: u32, vehicles: u8) {
        let vehicles = vehicles & ALL_VEHICLES;
        if vehicles != 0 {
            self.closed.insert((from, to), vehicles);
        }
    }

    /// Adds the directed edge `from -> to` along `shape` (which should start
    /// near `from` and end near `to`; the endpoints are set to the vertices'
    /// positions). Its cost is the length at `speed_mps`, times `penalty`
    /// (at least 1: a cost below the free-flow time would break the A*
    /// heuristic). Edges with fewer than two shape points or a non-finite
    /// number are ignored; returns whether the edge was added.
    pub fn add_edge(
        &mut self,
        from: u32,
        to: u32,
        shape: Vec<[f32; 2]>,
        speed_mps: f32,
        penalty: f32,
    ) -> bool {
        self.add_edge_of(EdgeKind::Road, 0, from, to, shape, speed_mps, penalty)
    }

    /// [`add_edge`](Self::add_edge) for a road of a known `class`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_road(
        &mut self,
        from: u32,
        to: u32,
        shape: Vec<[f32; 2]>,
        speed_mps: f32,
        penalty: f32,
        class: RoadClass,
    ) -> bool {
        let added = self.add_edge(from, to, shape, speed_mps, penalty);
        if added && let Some((edge, _)) = self.edges.last_mut() {
            edge.class = class;
        }
        added
    }

    /// [`add_edge`](Self::add_edge) for an edge that is not plain road.
    #[allow(clippy::too_many_arguments)]
    pub fn add_edge_of(
        &mut self,
        kind: EdgeKind,
        exit: u8,
        from: u32,
        to: u32,
        mut shape: Vec<[f32; 2]>,
        speed_mps: f32,
        penalty: f32,
    ) -> bool {
        if shape.len() < 2
            || from == to
            || !(speed_mps.is_finite() && speed_mps > 0.0)
            || !penalty.is_finite()
            || shape.iter().flatten().any(|v| !v.is_finite())
            || from as usize >= self.vertices.len()
            || to as usize >= self.vertices.len()
        {
            return false;
        }
        let last = shape.len() - 1;
        shape[0] = self.vertices[from as usize];
        shape[last] = self.vertices[to as usize];
        let length_m = polyline_length(&shape);
        let penalty = penalty.max(1.0);
        self.edges.push((
            Edge {
                from,
                to,
                cost_s: length_m / speed_mps * penalty,
                length_m,
                penalty,
                class: RoadClass::Unknown,
                kind,
                exit,
            },
            shape,
        ));
        true
    }

    /// The turn round where a road ends in nothing: from the vertex traffic arrives
    /// at to the one it leaves from, both at one place, for [`TURN_ROUND_S`].
    /// `false` and nothing added as for [`add_edge`](Self::add_edge).
    pub fn add_turn_round(&mut self, from: u32, to: u32) -> bool {
        let nowhere = vec![[0.0; 2]; 2];
        let added = self.add_edge_of(EdgeKind::UTurn, 0, from, to, nowhere, 1.0, 1.0);
        if added && let Some((edge, _)) = self.edges.last_mut() {
            edge.cost_s = TURN_ROUND_S;
        }
        added
    }

    pub fn finish(mut self, source_map_id: impl Into<String>) -> RouteGraph {
        self.edges.sort_by_key(|(edge, _)| edge.from);
        let mut edges = Vec::with_capacity(self.edges.len());
        let mut shape_start = Vec::with_capacity(self.edges.len() + 1);
        let mut shape_points = Vec::new();
        let (mut crossings, mut lights) = (BTreeMap::new(), BTreeSet::new());
        let (mut line_kinds, mut lanes) = (BTreeMap::new(), BTreeMap::new());
        let mut closed = BTreeMap::new();
        for (edge, shape) in self.edges {
            if edge.kind == EdgeKind::Line {
                let ends = (edge.from, edge.to);
                if let Some(crossing) = self.crossings.get(&ends) {
                    crossings.insert(edges.len() as u32, *crossing);
                }
                if let Some(kind) = self.line_kinds.get(&ends) {
                    line_kinds.insert(edges.len() as u32, *kind);
                }
            }
            if let Some(of_edge) = self.lanes.get(&(edge.from, edge.to))
                && of_edge.lanes.len() >= least_lanes(edge.kind)
            {
                lanes.insert(edges.len() as u32, of_edge.clone());
            }
            if let Some(vehicles) = self.closed.get(&(edge.from, edge.to)) {
                closed.insert(edges.len() as u32, *vehicles);
            }
            for &point in self.lights.get(&(edge.from, edge.to)).into_iter().flatten() {
                if (point as usize) < shape.len() {
                    lights.insert((edges.len() as u32, point));
                }
            }
            shape_start.push(shape_points.len() as u32);
            shape_points.extend(shape);
            edges.push(edge);
        }
        shape_start.push(shape_points.len() as u32);
        RouteGraph::from_parts(
            source_map_id.into(),
            self.vertices,
            edges,
            shape_start,
            shape_points,
            self.places,
            self.stops,
            self.pois,
            self.city_names,
            self.city_countries,
            self.company_names,
            crossings,
            line_kinds,
            lights,
            lanes,
            closed,
            self.yards,
            self.coach_stops,
        )
    }
}

/// Fewest points of `points` that keep every dropped one within `tolerance_m`
/// of the line (Douglas-Peucker, without recursion). The ends are kept.
pub fn simplify(points: &[[f32; 2]], tolerance_m: f32) -> Vec<[f32; 2]> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut work = vec![(0_usize, points.len() - 1)];
    while let Some((a, b)) = work.pop() {
        let (pa, pb) = (points[a], points[b]);
        let (dx, dz) = (pb[0] - pa[0], pb[1] - pa[1]);
        let len2 = dx * dx + dz * dz;
        let (mut far, mut far_at) = (0.0_f32, a);
        for (i, p) in points.iter().enumerate().take(b).skip(a + 1) {
            let t = if len2 <= f32::EPSILON {
                0.0
            } else {
                (((p[0] - pa[0]) * dx + (p[1] - pa[1]) * dz) / len2).clamp(0.0, 1.0)
            };
            let d = (p[0] - (pa[0] + dx * t)).hypot(p[1] - (pa[1] + dz * t));
            if d > far {
                far = d;
                far_at = i;
            }
        }
        if far > tolerance_m {
            keep[far_at] = true;
            work.push((a, far_at));
            work.push((far_at, b));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(p, keep)| keep.then_some(*p))
        .collect()
}

/// [`simplify`] that also keeps the points at the indices `keep` (in any
/// order). Returns the thinned line and, for each index of `keep` in the order
/// given, where that point is in it. Indices past the end are ignored (they
/// map to the last point).
pub fn simplify_keeping(
    points: &[[f32; 2]],
    tolerance_m: f32,
    keep: &[usize],
) -> (Vec<[f32; 2]>, Vec<usize>) {
    if points.is_empty() {
        return (Vec::new(), vec![0; keep.len()]);
    }
    let last = points.len() - 1;
    let mut cuts: Vec<usize> = keep.iter().map(|&i| i.min(last)).collect();
    cuts.push(0);
    cuts.push(last);
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<[f32; 2]> = Vec::new();
    let mut new_index: HashMap<usize, usize> = HashMap::new();
    new_index.insert(0, 0);
    out.push(points[0]);
    for pair in cuts.windows(2) {
        let piece = simplify(&points[pair[0]..=pair[1]], tolerance_m);
        out.extend_from_slice(&piece[1..]);
        new_index.insert(pair[1], out.len() - 1);
    }
    let mapped = keep.iter().map(|&i| new_index[&i.min(last)]).collect();
    (out, mapped)
}
