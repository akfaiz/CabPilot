//! The game's map as geometry: definitions (prefabs, road looks), sectors,
//! prefab placement, and the road and prefab shapes in world meters. Read-only
//! and headless; nothing here draws or writes.
//!
//! Built on `scs-vfs` (the mounted archives) and `scs-map` (the formats), and
//! checked against real files by `map-check`.

pub mod facilities;
pub mod mounting;

use std::collections::{HashMap, HashSet};

use scs_archive::ArchiveError;
use scs_map::{
    CityDef, ClassLimit, CountryDef, Detail, FerryConnection, ItemKind, LANE_TYPE_AREA,
    ModelBounds, Node, Placement, PrefabDef, PrefabDescriptor, RoadItem, RoadLook, Sector,
    parse_city_defs, parse_company_defs, parse_country_defs, parse_ferry_connection,
    parse_ferry_name, parse_localization, parse_model_defs, parse_photo_album, parse_prefab_defs,
    parse_road_looks, parse_speed_limits, parse_traffic_lane_classes, road_curve,
};
use scs_vfs::Vfs;

pub use facilities::{Facility, FacilityKind, facilities};

pub type Point = [f64; 2];
pub type Segment = (Point, Point);

/// What the game's definition files say about prefabs.
#[derive(Debug)]
pub struct Library {
    pub defs: HashMap<u64, PrefabDef>,
    pub descriptors: HashMap<u64, PrefabDescriptor>,
    pub looks: HashMap<u64, RoadLook>,
    /// City definitions by token (the first definition of a token wins).
    pub cities: HashMap<u64, CityDef>,
    /// Company names by token (the first definition of a token wins).
    pub companies: HashMap<u64, String>,
    /// The size of every building model by token (the first definition wins).
    pub buildings: HashMap<u64, ModelBounds>,
    /// Texts of the game's English localization, by key.
    pub l10n: HashMap<String, String>,
    /// The photo album: the object (viewpoint or landmark) uid to the key of its name.
    pub album: HashMap<u64, String>,
    /// The countries, with where their names go.
    pub countries: Vec<CountryDef>,
    /// The speed class of each lane type, by its full name (`traffic_lane.road.motorway`).
    pub lane_classes: HashMap<String, String>,
    /// What a truck may do in each country (by its key) on each speed class.
    pub truck_limits: HashMap<String, HashMap<String, ClassLimit>>,
    /// Names of ferry ports and train terminals by token.
    pub ferry_names: HashMap<u64, String>,
    /// The lines between them (each one way: a line back is its own entry).
    pub ferry_connections: Vec<FerryConnection>,
    /// Building models whose geometry file is missing or unreadable.
    pub buildings_unreadable: usize,
    pub look_files: usize,
    pub look_total: usize,
    pub look_conflicts: usize,
    pub def_files: usize,
    pub def_total: usize,
    pub conflicts: usize,
    pub missing: usize,
    pub failed: usize,
    pub versions: std::collections::BTreeMap<i32, usize>,
    pub samples: Vec<String>,
}

impl Library {
    pub fn load(vfs: &mut Vfs) -> Result<Self, String> {
        let world = vfs
            .list("def/world")
            .map_err(|e| format!("def/world: {e}"))?;
        let mut lib = Self {
            defs: HashMap::new(),
            descriptors: HashMap::new(),
            looks: HashMap::new(),
            cities: HashMap::new(),
            companies: HashMap::new(),
            buildings: HashMap::new(),
            l10n: HashMap::new(),
            album: HashMap::new(),
            countries: Vec::new(),
            lane_classes: HashMap::new(),
            truck_limits: HashMap::new(),
            ferry_names: HashMap::new(),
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
        };
        for file in world
            .files
            .iter()
            .filter(|f| f.starts_with("prefab") && f.ends_with(".sii"))
        {
            let path = format!("def/world/{file}");
            let bytes = vfs.read(&path).map_err(|e| format!("{path}: {e}"))?;
            lib.def_files += 1;
            for def in parse_prefab_defs(&String::from_utf8_lossy(&bytes)) {
                lib.def_total += 1;
                match lib.defs.get(&def.token) {
                    Some(first) if first.descriptor != def.descriptor => lib.conflicts += 1,
                    Some(_) => {}
                    None => {
                        lib.defs.insert(def.token, def);
                    }
                }
            }
        }
        // The speed class of each lane type; the first definition of a name wins.
        for file in world
            .files
            .iter()
            .filter(|f| f.starts_with("traffic_lane") && f.ends_with(".sii"))
        {
            let path = format!("def/world/{file}");
            let Ok(bytes) = vfs.read(&path) else { continue };
            for (lane, class) in parse_traffic_lane_classes(&String::from_utf8_lossy(&bytes)) {
                lib.lane_classes.entry(lane).or_insert(class);
            }
        }
        for file in world
            .files
            .iter()
            .filter(|f| f.starts_with("road_look") && f.ends_with(".sii"))
        {
            let path = format!("def/world/{file}");
            let bytes = vfs.read(&path).map_err(|e| format!("{path}: {e}"))?;
            lib.look_files += 1;
            for look in parse_road_looks(&String::from_utf8_lossy(&bytes)) {
                lib.look_total += 1;
                match lib.looks.get(&look.token) {
                    Some(first) if *first != look => lib.look_conflicts += 1,
                    Some(_) => {}
                    None => {
                        lib.looks.insert(look.token, look);
                    }
                }
            }
        }
        // The names of viewpoints and landmarks: the album in `def/photo_album`,
        // and the texts in the English localization. What is missing leaves a
        // viewpoint or landmark without a label, never without its icon.
        if let Ok(dir) = vfs.list("def/photo_album") {
            for file in dir
                .files
                .iter()
                .filter(|f| f == &"viewpoints.sui" || f == &"landmarks.sui")
            {
                if let Ok(bytes) = vfs.read(&format!("def/photo_album/{file}")) {
                    for (uid, key) in parse_photo_album(&String::from_utf8_lossy(&bytes)) {
                        lib.album.entry(uid).or_insert(key);
                    }
                }
            }
        }
        if let Ok(dir) = vfs.list("locale/en_us") {
            for file in dir
                .files
                .iter()
                .filter(|f| f.ends_with(".sui") || f.ends_with(".sii"))
            {
                if let Ok(bytes) = vfs.read(&format!("locale/en_us/{file}")) {
                    for (key, value) in parse_localization(&String::from_utf8_lossy(&bytes)) {
                        lib.l10n.entry(key).or_insert(value);
                    }
                }
            }
        }
        // Countries: one `def/country/*.sui` each, plus `def/country*.sii` from mods.
        // The same country in two files (a mod repeats it) is listed once.
        let mut country_files: Vec<String> = Vec::new();
        if let Ok(dir) = vfs.list("def/country") {
            country_files.extend(
                dir.files
                    .iter()
                    .filter(|f| f.ends_with(".sui") || f.ends_with(".sii"))
                    .map(|f| format!("def/country/{f}")),
            );
        }
        for path in country_files {
            let Ok(bytes) = vfs.read(&path) else {
                continue;
            };
            for country in parse_country_defs(&String::from_utf8_lossy(&bytes)) {
                if !lib.countries.iter().any(|c| c.name == country.name) {
                    lib.countries.push(country);
                }
            }
        }
        // What a truck may do in each country: every `speed_limits*.sii` of its
        // folder, the first value of a class wins (a mod's file comes after the game's).
        for country in lib.countries.clone() {
            let dir = format!("def/country/{}", country.key);
            let Ok(listing) = vfs.list(&dir) else {
                continue;
            };
            let mut files: Vec<&String> = listing
                .files
                .iter()
                .filter(|f| f.starts_with("speed_limits") && f.ends_with(".sii"))
                .collect();
            files.sort();
            for file in files {
                let Ok(bytes) = vfs.read(&format!("{dir}/{file}")) else {
                    continue;
                };
                for (vehicle, classes) in parse_speed_limits(&String::from_utf8_lossy(&bytes)) {
                    if vehicle == "truck" {
                        let table = lib.truck_limits.entry(country.key.clone()).or_default();
                        for (class, limit) in classes {
                            table.entry(class).or_insert(limit);
                        }
                    }
                }
            }
        }
        // Ferry and train lines: port names in `def/ferry/*.sui` (or `.sii`), the
        // lines in `def/ferry/connection/*.sii`. What cannot be read is skipped:
        // a line without names or points only loses its drawing.
        if let Ok(dir) = vfs.list("def/ferry") {
            for file in dir
                .files
                .iter()
                .filter(|f| f.ends_with(".sui") || f.ends_with(".sii"))
            {
                if let Ok(bytes) = vfs.read(&format!("def/ferry/{file}"))
                    && let Some(port) = parse_ferry_name(&String::from_utf8_lossy(&bytes))
                {
                    lib.ferry_names.entry(port.token).or_insert(port.name);
                }
            }
        }
        if let Ok(dir) = vfs.list("def/ferry/connection") {
            for file in dir.files.iter().filter(|f| f.ends_with(".sii")) {
                if let Ok(bytes) = vfs.read(&format!("def/ferry/connection/{file}"))
                    && let Some(c) = parse_ferry_connection(&String::from_utf8_lossy(&bytes))
                {
                    lib.ferry_connections.push(c);
                }
            }
        }
        // Building models: `def/world/model.sii` and `model.<mod>.sii`. A model
        // whose geometry cannot be read gets no footprint.
        let mut model_defs = Vec::new();
        for file in world
            .files
            .iter()
            .filter(|f| f.starts_with("model.") && f.ends_with(".sii"))
        {
            let path = format!("def/world/{file}");
            let Ok(bytes) = vfs.read(&path) else {
                continue;
            };
            model_defs.extend(parse_model_defs(&String::from_utf8_lossy(&bytes)));
        }
        for def in model_defs {
            if lib.buildings.contains_key(&def.token) {
                continue;
            }
            match vfs.read(&def.geometry).map(|b| ModelBounds::parse(&b)) {
                Ok(Ok(bounds)) => {
                    lib.buildings.insert(def.token, bounds);
                }
                _ => lib.buildings_unreadable += 1,
            }
        }
        // City names: `def/city/*.sui` and `*.sii`, plus `def/city*.sii` (mods add
        // `city.<modid>.sii` beside the base `city.sii`). A file that cannot be
        // read is skipped: a city without a name only loses its label.
        let mut city_files: Vec<String> = Vec::new();
        if let Ok(dir) = vfs.list("def/city") {
            city_files.extend(
                dir.files
                    .iter()
                    .filter(|f| f.ends_with(".sui") || f.ends_with(".sii"))
                    .map(|f| format!("def/city/{f}")),
            );
        }
        if let Ok(dir) = vfs.list("def") {
            city_files.extend(
                dir.files
                    .iter()
                    .filter(|f| f.starts_with("city") && f.ends_with(".sii"))
                    .map(|f| format!("def/{f}")),
            );
        }
        for path in city_files {
            let Ok(bytes) = vfs.read(&path) else {
                continue;
            };
            for city in parse_city_defs(&String::from_utf8_lossy(&bytes)) {
                lib.cities.entry(city.token).or_insert(city);
            }
        }
        // Company names: `def/company/*.sui` and `*.sii`, plus `def/company*.sii`
        // from mods. A company without a name is shown by its id.
        let mut company_files: Vec<String> = Vec::new();
        if let Ok(dir) = vfs.list("def/company") {
            company_files.extend(
                dir.files
                    .iter()
                    .filter(|f| f.ends_with(".sui") || f.ends_with(".sii"))
                    .map(|f| format!("def/company/{f}")),
            );
        }
        if let Ok(dir) = vfs.list("def") {
            company_files.extend(
                dir.files
                    .iter()
                    .filter(|f| f.starts_with("company") && f.ends_with(".sii"))
                    .map(|f| format!("def/{f}")),
            );
        }
        for path in company_files {
            let Ok(bytes) = vfs.read(&path) else {
                continue;
            };
            for company in parse_company_defs(&String::from_utf8_lossy(&bytes)) {
                lib.companies.entry(company.token).or_insert(company.name);
            }
        }
        let tokens: Vec<(u64, String)> = lib
            .defs
            .values()
            .map(|d| (d.token, d.descriptor.clone()))
            .collect();
        for (token, path) in tokens {
            match vfs.read(&path) {
                Ok(bytes) => match PrefabDescriptor::parse(&bytes) {
                    Ok(d) => {
                        *lib.versions.entry(d.version).or_default() += 1;
                        lib.descriptors.insert(token, d);
                    }
                    Err(e) => lib.fail(format!("{path}: {e}")),
                },
                Err(ArchiveError::NotFound(_)) => lib.missing += 1,
                Err(e) => lib.fail(format!("{path}: {e}")),
            }
        }
        Ok(lib)
    }

    fn fail(&mut self, sample: String) {
        self.failed += 1;
        if self.samples.len() < 6 {
            self.samples.push(sample);
        }
    }
}

/// A prefab item as placed on the map.
#[derive(Clone, Debug)]
pub struct PlacedPrefab {
    pub token: u64,
    pub nodes: Vec<u64>,
    pub origin: u8,
    pub hidden: bool,
    pub secret: bool,
    pub position: [f32; 3],
}

/// A model item as placed on the map.
#[derive(Clone, Copy, Debug)]
pub struct PlacedModel {
    pub model: u64,
    pub node: u64,
    /// Scale along the model's own `[x, y (up), z]` axes.
    pub scale: [f32; 3],
}

/// A map area item: the outline of a flat polygon the game's map fills.
#[derive(Clone, Debug)]
pub struct PlacedMapArea {
    pub nodes: Vec<u64>,
    /// The game's color index (0 road, 1 light, 2 dark, 3 green, 4 to 8 navigation).
    pub color: u32,
    pub flags: u32,
    pub hidden: bool,
}

/// A city item as placed on the map: its city token and where its label goes.
#[derive(Clone, Copy, Debug)]
pub struct PlacedCity {
    pub token: u64,
    /// World meters (x east, y up, z south).
    pub position: [f32; 3],
}

/// A company site as placed on the map: its company token and where it is.
#[derive(Clone, Debug)]
pub struct PlacedCompany {
    /// Token of the city the site belongs to.
    pub city: u64,
    pub token: u64,
    /// World meters (x east, y up, z south).
    pub position: [f32; 3],
    /// The nodes the item lists, each with its marker (see `scs_map::CompanyItem`).
    pub nodes: Vec<(u64, u32)>,
}

/// A service item: a type number and the node it hangs on.
#[derive(Clone, Copy, Debug)]
pub struct PlacedService {
    pub kind: u8,
    pub node: u64,
    /// World meters (x east, y up, z south).
    pub position: [f32; 3],
}

/// A map overlay item: an icon pinned to a node.
#[derive(Clone, Copy, Debug)]
pub struct PlacedOverlay {
    pub uid: u64,
    /// `scs_map::OVERLAY_*`.
    pub kind: u8,
    pub token: u64,
    pub node: u64,
    /// World meters (x east, y up, z south).
    pub position: [f32; 3],
}

/// A ferry or train terminal.
#[derive(Clone, Copy, Debug)]
pub struct PlacedFerry {
    pub port: u64,
    pub train: bool,
    pub node: u64,
    /// World meters (x east, y up, z south).
    pub position: [f32; 3],
}

/// A trigger item and where it is.
#[derive(Clone, Debug)]
pub struct PlacedTrigger {
    pub actions: Vec<u64>,
    /// World meters (x east, y up, z south).
    pub position: [f32; 3],
}

/// Everything read from the sectors: nodes, roads, prefabs, cities, companies and services.
#[derive(Debug, Default)]
pub struct Sectors {
    pub nodes: HashMap<u64, Node>,
    pub cities: Vec<PlacedCity>,
    pub companies: Vec<PlacedCompany>,
    pub services: Vec<PlacedService>,
    pub overlays: Vec<PlacedOverlay>,
    pub triggers: Vec<PlacedTrigger>,
    pub ferries: Vec<PlacedFerry>,
    /// Where the map marks a viewpoint: the item's uid and its position (world meters, x east, y up, z south).
    pub viewpoints: Vec<(u64, [f32; 3])>,
    pub roads: Vec<(RoadItem, bool, [f32; 3])>,
    pub prefabs: Vec<PlacedPrefab>,
    pub map_areas: Vec<PlacedMapArea>,
    pub models: Vec<PlacedModel>,
    pub parsed: usize,
    pub skipped: usize,
}

impl Sectors {
    pub fn load(vfs: &mut Vfs, dir: &str) -> Result<Self, String> {
        let listing = vfs.list(dir).map_err(|e| format!("{dir}: {e}"))?;
        let mut out = Self {
            nodes: HashMap::new(),
            cities: Vec::new(),
            companies: Vec::new(),
            services: Vec::new(),
            overlays: Vec::new(),
            triggers: Vec::new(),
            ferries: Vec::new(),
            viewpoints: Vec::new(),
            roads: Vec::new(),
            prefabs: Vec::new(),
            map_areas: Vec::new(),
            models: Vec::new(),
            parsed: 0,
            skipped: 0,
        };
        for file in listing
            .files
            .iter()
            .filter(|f| f.ends_with(".base") || f.ends_with(".aux"))
        {
            let path = format!("{dir}/{file}");
            let bytes = vfs.read(&path).map_err(|e| format!("{path}: {e}"))?;
            let Ok(sector) = Sector::parse(&bytes) else {
                out.skipped += 1;
                continue;
            };
            out.parsed += 1;
            for node in &sector.nodes {
                out.nodes.insert(node.uid, *node);
            }
            for item in &sector.items {
                match (item.kind, &item.detail) {
                    (ItemKind::Road, Detail::Road(r)) => {
                        out.roads.push((*r, item.hidden, item.position));
                    }
                    (ItemKind::Prefab, Detail::Prefab(p)) => out.prefabs.push(PlacedPrefab {
                        token: p.prefab,
                        nodes: p.nodes.clone(),
                        origin: p.origin,
                        hidden: item.hidden,
                        secret: p.secret,
                        position: item.position,
                    }),
                    (ItemKind::Model, Detail::Model(m)) => out.models.push(PlacedModel {
                        model: m.model,
                        node: m.node,
                        scale: m.scale,
                    }),
                    (ItemKind::MapArea, Detail::MapArea(a)) => out.map_areas.push(PlacedMapArea {
                        nodes: a.nodes.clone(),
                        color: a.color,
                        flags: a.flags,
                        hidden: item.hidden,
                    }),
                    (ItemKind::City, Detail::City(c)) => out.cities.push(PlacedCity {
                        token: c.city,
                        position: item.position,
                    }),
                    (ItemKind::Company, Detail::Company(c)) => out.companies.push(PlacedCompany {
                        city: c.city,
                        token: c.company,
                        position: item.position,
                        nodes: c.nodes.clone(),
                    }),
                    (ItemKind::Service, Detail::Service(v)) => out.services.push(PlacedService {
                        kind: v.kind,
                        node: v.node,
                        position: item.position,
                    }),
                    (ItemKind::MapOverlay, Detail::Overlay(o)) => {
                        out.overlays.push(PlacedOverlay {
                            uid: item.uid,
                            kind: o.kind,
                            token: o.token,
                            node: o.node,
                            position: item.position,
                        })
                    }
                    (ItemKind::Trigger, Detail::Trigger(t)) => out.triggers.push(PlacedTrigger {
                        actions: t.actions.clone(),
                        position: item.position,
                    }),
                    (ItemKind::Ferry, Detail::Ferry(f)) => out.ferries.push(PlacedFerry {
                        port: f.port,
                        train: f.train,
                        node: f.node,
                        position: item.position,
                    }),
                    (ItemKind::Cutscene, Detail::Cutscene(c)) if c.is_viewpoint() => {
                        out.viewpoints.push((item.uid, item.position));
                    }
                    _ => {}
                }
            }
        }
        Ok(out)
    }

    /// The world nodes of a prefab item, if all are known and there are as
    /// many as the descriptor has.
    pub fn nodes_of(
        &self,
        item: &PlacedPrefab,
        descriptor: &PrefabDescriptor,
    ) -> Option<Vec<Node>> {
        if item.nodes.len() != descriptor.nodes.len() {
            return None;
        }
        item.nodes
            .iter()
            .map(|u| self.nodes.get(u).copied())
            .collect()
    }
}

/// The heights the game gives: the nodes that roads and prefabs hang on, as
/// `[x, z, height]` in world meters. Nodes with a height outside the range the
/// game's terrain can have (a placeholder, not a place) are left out.
pub fn elevation_points(sectors: &Sectors) -> Vec<[f64; 3]> {
    let mut seen: HashSet<u64> = HashSet::new();
    let uids = sectors
        .roads
        .iter()
        .flat_map(|(road, _, _)| [road.start_node, road.end_node])
        .chain(sectors.prefabs.iter().flat_map(|p| p.nodes.iter().copied()));
    let mut out = Vec::new();
    for uid in uids {
        let Some(node) = sectors.nodes.get(&uid) else {
            continue;
        };
        let [x, y, z] = node.position;
        if seen.insert(uid)
            && [x, y, z].iter().all(|v| v.is_finite())
            && (-500.0..5000.0).contains(&y)
        {
            out.push([x, z, y]);
        }
    }
    out
}

/// What a traffic point on the map marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrafficKind {
    Roadwork,
    RailCrossing,
}

/// Whether a prefab descriptor path is a level crossing of a road and a railway
/// (`..._rail1_x_road...`, `.../rail2_x_road...`).
fn is_rail_crossing(path: &str) -> bool {
    path.match_indices("_x_road").any(|(at, _)| {
        let b = &path.as_bytes()[..at];
        let n = b.len();
        n >= 6
            && b[n - 1].is_ascii_digit()
            && &b[n - 5..n - 1] == b"rail"
            && matches!(b[n - 6], b'_' | b'/')
    })
}

/// The places the map marks with a warning: road works (a prefab in a
/// `roadwork` folder, at the middle of its two nodes) and level crossings (at
/// the center of the box of the prefab's nodes). Hidden prefabs are not on the
/// map.
pub fn traffic_points(library: &Library, sectors: &Sectors) -> Vec<(TrafficKind, [f64; 2])> {
    let mut out = Vec::new();
    for prefab in sectors.prefabs.iter().filter(|p| !p.hidden) {
        let Some(def) = library.defs.get(&prefab.token) else {
            continue;
        };
        let kind = if def.descriptor.contains("/roadwork/") {
            TrafficKind::Roadwork
        } else if is_rail_crossing(&def.descriptor) {
            TrafficKind::RailCrossing
        } else {
            continue;
        };
        let nodes: Option<Vec<&Node>> = prefab.nodes.iter().map(|u| sectors.nodes.get(u)).collect();
        let Some(nodes) = nodes.filter(|n| !n.is_empty()) else {
            continue;
        };
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for n in &nodes {
            for (k, v) in [n.position[0], n.position[2]].into_iter().enumerate() {
                lo[k] = lo[k].min(v);
                hi[k] = hi[k].max(v);
            }
        }
        let at = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        if at.iter().all(|v| v.is_finite()) {
            out.push((kind, at));
        }
    }
    out
}

/// The footprint of a building model on the ground: the four corners of its
/// bounding box (in world meters, x east and z south), and its height in
/// meters.
///
/// The box is in the model's own axes, scaled along them and then turned to
/// face where the node faces (a model with no turn faces north, the game's
/// forward axis being -Z), then moved to the node. On the real base game and
/// 11 DLC this keeps 99.8% of 177,642 footprints off the roads; the formula of
/// the TsMap reference (box moved by the box center, turned half a turn the
/// other way) overlaps a road 2.2 times as often.
pub fn building_footprint(
    bounds: &ModelBounds,
    scale: [f32; 3],
    node: &Node,
) -> Option<([[f64; 2]; 4], f64)> {
    let forward = node.forward();
    if forward == [0.0, 0.0] {
        return None;
    }
    let angle = forward[0].atan2(-forward[1]);
    let (sin, cos) = angle.sin_cos();
    let (sx, sz) = (f64::from(scale[0]), f64::from(scale[2]));
    let (x0, z0) = (
        f64::from(bounds.start[0]) * sx,
        f64::from(bounds.start[1]) * sz,
    );
    let (x1, z1) = (f64::from(bounds.end[0]) * sx, f64::from(bounds.end[1]) * sz);
    let height = f64::from(bounds.height) * f64::from(scale[1]);
    let corner = |x: f64, z: f64| {
        [
            node.position[0] + cos * x - sin * z,
            node.position[2] + sin * x + cos * z,
        ]
    };
    let ring = [
        corner(x0, z0),
        corner(x1, z0),
        corner(x1, z1),
        corner(x0, z1),
    ];
    (ring.iter().flatten().all(|v| v.is_finite()) && height.is_finite() && height > 0.0)
        .then_some((ring, height))
}

/// The placement the data settled on: descriptor node
/// `(origin + i) mod n` is the item's node `i`; node 0 pins the prefab, and
/// descriptor and world directions agree (no half turn).
pub fn place(descriptor: &PrefabDescriptor, world: &[Node], origin: u8) -> Option<Placement> {
    let n = descriptor.nodes.len();
    if n == 0 || world.is_empty() {
        return None;
    }
    let first = &descriptor.nodes[usize::from(origin) % n];
    Some(Placement::pin(first, &world[0], false))
}

/// Straight road shapes of a placed prefab, split into road links and control
/// links (see `PrefabDescriptor::is_control_link`), and its area outlines.
#[derive(Clone, Debug)]
pub struct PrefabShape {
    pub roads: Vec<Segment>,
    pub control: Vec<Segment>,
    pub areas: Vec<(Vec<Point>, u8)>,
}

pub fn shape_of(descriptor: &PrefabDescriptor, placement: &Placement) -> PrefabShape {
    let at = |i: usize| placement.apply(descriptor.map_points[i].position);
    let mut shape = PrefabShape {
        roads: Vec::new(),
        control: Vec::new(),
        areas: Vec::new(),
    };
    for (i, j) in descriptor.road_links() {
        let seg = (at(i), at(j));
        if descriptor.is_control_link(i, j) {
            shape.control.push(seg);
        } else {
            shape.roads.push(seg);
        }
    }
    // Area outlines: walk each chain of area points through unvisited neighbours.
    let mut seen = vec![false; descriptor.map_points.len()];
    for start in 0..descriptor.map_points.len() {
        if seen[start] || descriptor.map_points[start].lane_type != LANE_TYPE_AREA {
            continue;
        }
        let mut ring = Vec::new();
        let mut at_point = Some(start);
        while let Some(i) = at_point {
            seen[i] = true;
            ring.push(at(i));
            at_point = descriptor.map_points[i]
                .neighbours
                .iter()
                .map(|n| *n as usize)
                .find(|n| !seen[*n] && descriptor.map_points[*n].lane_type == LANE_TYPE_AREA);
        }
        if ring.len() >= 3 {
            let color = descriptor.map_points[start].color_flags;
            shape.areas.push((ring, color));
        }
    }
    shape
}

/// 12-segment curve of a road between its two nodes, if both are known.
pub fn road_polyline(nodes: &HashMap<u64, Node>, road: &RoadItem) -> Option<Vec<Point>> {
    Some(road_curve(
        nodes.get(&road.start_node)?,
        nodes.get(&road.end_node)?,
        12,
    ))
}

#[cfg(test)]
mod traffic_tests {
    use super::is_rail_crossing;

    #[test]
    fn a_level_crossing_is_named_for_a_railway_crossing_a_road() {
        assert!(is_rail_crossing("prefab/rail/rail1_x_road_01.ppd"));
        assert!(is_rail_crossing("prefab/x_rail2_x_road.ppd"));
        assert!(!is_rail_crossing("prefab/rail/rail_x_road.ppd"));
        assert!(!is_rail_crossing("prefab/trail1_x_road.ppd"));
        assert!(!is_rail_crossing("prefab/road/road_x_road.ppd"));
    }
}
