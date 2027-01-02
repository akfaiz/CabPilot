//! The game's map as geometry: definitions (prefabs, road looks), sectors,
//! prefab placement, and the road and prefab shapes in world meters. Read-only
//! and headless; nothing here draws or writes.
//!
//! Built on `scs-vfs` (the mounted archives) and `scs-map` (the formats), and
//! checked against real files by `map-check`.

pub mod coach_stops;
pub mod facilities;
pub mod mounting;

use std::collections::{HashMap, HashSet};

use rayon::prelude::*;
use scs_archive::ArchiveError;
use scs_map::{
    CityDef, ClassLimit, CountryDef, Detail, FerryConnection, ItemKind, LANE_TYPE_AREA,
    ModelBounds, ModelDef, Node, Placement, PrefabDef, PrefabDescriptor, RoadItem, RoadLook,
    SECTOR_SIZE, Sector, SemaphoreProfile, Surface, SurfaceDefs, SurfaceGrid, TerrainProfile,
    has_speed_camera, is_water_material, parse_camera_model_defs, parse_city_defs,
    parse_company_defs, parse_country_defs, parse_external_maps, parse_ferry_connection,
    parse_ferry_name, parse_localization, parse_model_defs, parse_photo_album, parse_prefab_defs,
    parse_road_looks, parse_semaphore_profiles, parse_sign_defs, parse_speed_limits,
    parse_terrain_materials, parse_terrain_profiles, parse_traffic_lane_classes, road_curve,
};
use scs_vfs::Vfs;

pub use coach_stops::{CoachStop, coach_stops};
pub use facilities::{Facility, FacilityKind, facilities};

pub type Point = [f64; 2];
pub type Segment = (Point, Point);

/// What the game's definition files say about prefabs.
#[derive(Debug, Default)]
pub struct Library {
    pub defs: HashMap<u64, PrefabDef>,
    pub descriptors: HashMap<u64, PrefabDescriptor>,
    /// The profiles of traffic lights and barriers by token (the first definition wins).
    pub semaphore_profiles: HashMap<u64, SemaphoreProfile>,
    pub looks: HashMap<u64, RoadLook>,
    /// City definitions by token (the first definition of a token wins).
    pub cities: HashMap<u64, CityDef>,
    /// Company names by token (the first definition of a token wins).
    pub companies: HashMap<u64, String>,
    /// The size of every building model by token (the first definition wins).
    pub buildings: HashMap<u64, ModelBounds>,
    /// The signs that are speed cameras, by token.
    pub camera_signs: HashSet<u64>,
    /// The models that are speed cameras, by token.
    pub camera_models: HashSet<u64>,
    /// The terrain materials that are water, by token.
    pub water_materials: HashSet<u64>,
    /// The columns of each terrain profile, by token.
    pub terrain_profiles: HashMap<u64, TerrainProfile>,
    /// Texts of the game's English localization, by key.
    pub l10n: HashMap<String, String>,
    /// The photo album: the object (viewpoint or landmark) uid to the key of its name.
    pub album: HashMap<u64, String>,
    /// The same objects to the token of their item in the album.
    pub album_items: HashMap<u64, u64>,
    /// The countries, with where their names go.
    pub countries: Vec<CountryDef>,
    /// The speed class of each lane type, by its full name (`traffic_lane.road.motorway`).
    pub lane_classes: HashMap<String, String>,
    /// What a truck may do in each country (by its key) on each speed class.
    pub truck_limits: HashMap<String, HashMap<String, ClassLimit>>,
    /// Names of ferry ports and train terminals by token, in English where the game has one.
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
    /// Whether the profile named by `token` makes semaphore `id` a traffic light;
    /// `None` when neither it nor a profile it inherits from says.
    fn is_light(&self, token: u64, id: u32) -> Option<bool> {
        /// Inheritance is a level or two deep; a file that names itself must end.
        const MOST: usize = 8;
        let first = self.semaphore_profiles.get(&token);
        std::iter::successors(first, |p| self.semaphore_profiles.get(&p.inherited?))
            .take(MOST)
            .find_map(|p| p.is_light(id))
    }

    pub fn load(vfs: &mut Vfs) -> Result<Self, String> {
        let world = vfs
            .list("def/world")
            .map_err(|e| format!("def/world: {e}"))?;
        let mut lib = Self {
            defs: HashMap::new(),
            descriptors: HashMap::new(),
            semaphore_profiles: HashMap::new(),
            looks: HashMap::new(),
            cities: HashMap::new(),
            companies: HashMap::new(),
            buildings: HashMap::new(),
            camera_signs: HashSet::new(),
            camera_models: HashSet::new(),
            water_materials: HashSet::new(),
            terrain_profiles: HashMap::new(),
            l10n: HashMap::new(),
            album: HashMap::new(),
            album_items: HashMap::new(),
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
            .filter(|f| f.starts_with("semaphore_profile") && f.ends_with(".sii"))
        {
            let Ok(bytes) = vfs.read(&format!("def/world/{file}")) else {
                continue;
            };
            for profile in parse_semaphore_profiles(&String::from_utf8_lossy(&bytes)) {
                lib.semaphore_profiles
                    .entry(profile.token)
                    .or_insert(profile);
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
                    for object in parse_photo_album(&String::from_utf8_lossy(&bytes)) {
                        lib.album_items.entry(object.uid).or_insert(object.item);
                        lib.album.entry(object.uid).or_insert(object.name);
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
        scs_map::name_by_iso_code(&mut lib.countries);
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
                            let limit = if country.imperial_units {
                                limit.from_mph()
                            } else {
                                limit
                            };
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
                    let name = port.display_name(&lib.l10n).to_owned();
                    lib.ferry_names.entry(port.token).or_insert(name);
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
        let (mut model_defs, mut camera_defs) = (Vec::new(), Vec::new());
        for file in world
            .files
            .iter()
            .filter(|f| f.starts_with("model.") && f.ends_with(".sii"))
        {
            let path = format!("def/world/{file}");
            let Ok(bytes) = vfs.read(&path) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            model_defs.extend(parse_model_defs(&text));
            camera_defs.extend(parse_camera_model_defs(&text));
        }
        let bounds = on_all_cores(vfs, &model_defs, |vfs, def| {
            vfs.read(&def.geometry).map(|b| ModelBounds::parse(&b))
        });
        for (def, bounds) in model_defs.iter().zip(bounds) {
            if lib.buildings.contains_key(&def.token) {
                continue;
            }
            match bounds {
                Ok(Ok(bounds)) => {
                    lib.buildings.insert(def.token, bounds);
                }
                _ => lib.buildings_unreadable += 1,
            }
        }
        lib.camera_models = speed_cameras(vfs, &camera_defs);
        let mut sign_defs = Vec::new();
        for file in &world.files {
            if (file.starts_with("sign.") && file.ends_with(".sii"))
                && let Ok(bytes) = vfs.read(&format!("def/world/{file}"))
            {
                sign_defs.extend(parse_sign_defs(&String::from_utf8_lossy(&bytes)));
            }
        }
        lib.camera_signs = speed_cameras(vfs, &sign_defs);
        // What the ground is made of; the first definition of a token wins. A material
        // is water if its own file says so, whatever it is called.
        let mut materials: HashMap<u64, String> = HashMap::new();
        for file in world.files.iter().filter(|f| f.ends_with(".sii")) {
            let is_material = file.starts_with("terrain_material.");
            if !is_material && !file.starts_with("terrain_profile.") {
                continue;
            }
            let Ok(bytes) = vfs.read(&format!("def/world/{file}")) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            if is_material {
                for (token, path) in parse_terrain_materials(&text) {
                    materials.entry(token).or_insert(path);
                }
            } else {
                for (token, profile) in parse_terrain_profiles(&text) {
                    lib.terrain_profiles.entry(token).or_insert(profile);
                }
            }
        }
        for (token, path) in materials {
            if let Ok(bytes) = vfs.read(&path)
                && is_water_material(&String::from_utf8_lossy(&bytes))
            {
                lib.water_materials.insert(token);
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
            let Some(text) = read_with_includes(vfs, &path) else {
                continue;
            };
            for city in parse_city_defs(&text) {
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
            let Some(text) = read_with_includes(vfs, &path) else {
                continue;
            };
            for company in parse_company_defs(&text) {
                lib.companies.entry(company.token).or_insert(company.name);
            }
        }
        let tokens: Vec<(u64, String)> = lib
            .defs
            .values()
            .map(|d| (d.token, d.descriptor.clone()))
            .collect();
        let descriptors = on_all_cores(vfs, &tokens, |vfs, (_, path)| {
            vfs.read(path).map(|bytes| PrefabDescriptor::parse(&bytes))
        });
        for ((token, path), descriptor) in tokens.into_iter().zip(descriptors) {
            match descriptor {
                Ok(descriptor) => match descriptor {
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
    pub uid: u64,
    pub token: u64,
    pub nodes: Vec<u64>,
    pub origin: u8,
    pub hidden: bool,
    pub secret: bool,
    /// Whether its traffic lights and barriers are there.
    pub semaphores: bool,
    /// Token of the profile of those; 0 for the one the prefab comes with.
    pub semaphore_profile: u64,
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
    /// Uid of the prefab it belongs to: its yard.
    pub prefab: u64,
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

/// A stop of the game's coaches.
#[derive(Clone, Copy, Debug)]
pub struct PlacedBusStop {
    pub uid: u64,
    pub flags: u32,
    /// Token of the city it serves; 0 for a stop outside of any.
    pub city: u64,
    /// Uid of the prefab it belongs to.
    pub prefab: u64,
    pub node: u64,
    /// World meters (x east, y up, z south).
    pub position: [f32; 3],
}

/// A road sign, or what else stands at the road.
#[derive(Clone, Copy, Debug)]
pub struct PlacedSign {
    pub model: u64,
    pub node: u64,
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
    pub bus_stops: Vec<PlacedBusStop>,
    /// Where the map marks a viewpoint: the item's uid and its position (world meters, x east, y up, z south).
    pub viewpoints: Vec<(u64, [f32; 3])>,
    pub roads: Vec<(RoadItem, bool, [f32; 3])>,
    pub prefabs: Vec<PlacedPrefab>,
    pub map_areas: Vec<PlacedMapArea>,
    pub models: Vec<PlacedModel>,
    pub signs: Vec<PlacedSign>,
    /// The ground surfaces with water, if they were asked for.
    pub water: Vec<Surface>,
    pub parsed: usize,
    pub skipped: usize,
}

/// The folders of the further maps the game loads with the map `module`: places that
/// are not part of its world, each with sectors of its own. Most maps have none.
pub fn external_maps(vfs: &mut Vfs, module: &str) -> Vec<String> {
    let own = format!("map/{module}");
    let mut folders = read_with_includes(vfs, &format!("{own}.external.sii"))
        .map(|text| parse_external_maps(&text))
        .unwrap_or_default();
    folders.retain(|folder| *folder != own);
    folders
}

impl Sectors {
    /// Everything but the water.
    pub fn load(vfs: &mut Vfs, dir: &str) -> Result<Self, String> {
        Self::load_with_water(vfs, dir, &HashSet::new())
    }

    /// Everything, with the ground surfaces that hold one of the water `materials`.
    pub fn load_with_water(
        vfs: &mut Vfs,
        dir: &str,
        materials: &HashSet<u64>,
    ) -> Result<Self, String> {
        let mut out = Self::default();
        each_sector(
            vfs,
            dir,
            |_| true,
            |vfs, path| Self::read_sector(vfs, path, materials),
            |sector| out.extend(sector),
        )?;
        Ok(out)
    }

    /// What the sector file at `path` holds.
    fn read_sector(vfs: &mut Vfs, path: &str, materials: &HashSet<u64>) -> Result<Self, String> {
        let bytes = vfs.read(path).map_err(|e| format!("{path}: {e}"))?;
        let mut out = Self::default();
        let Ok(sector) = Sector::parse(&bytes) else {
            out.skipped = 1;
            return Ok(out);
        };
        out.parsed = 1;
        out.nodes = sector.nodes.iter().map(|node| (node.uid, *node)).collect();
        if !materials.is_empty() {
            let water = sector.surfaces(&bytes, materials);
            out.water = water.map_err(|e| format!("{path}: {e}"))?;
        }
        for item in &sector.items {
            match (item.kind, &item.detail) {
                (ItemKind::Road, Detail::Road(r)) => {
                    out.roads.push((*r, item.hidden, item.position));
                }
                (ItemKind::Prefab, Detail::Prefab(p)) => out.prefabs.push(PlacedPrefab {
                    uid: item.uid,
                    token: p.prefab,
                    nodes: p.nodes.clone(),
                    origin: p.origin,
                    hidden: item.hidden,
                    secret: p.secret,
                    semaphores: p.semaphores,
                    semaphore_profile: p.semaphore_profile,
                    position: item.position,
                }),
                (ItemKind::Model, Detail::Model(m)) => out.models.push(PlacedModel {
                    model: m.model,
                    node: m.node,
                    scale: m.scale,
                }),
                (ItemKind::RoadSide, Detail::Sign(s)) => out.signs.push(PlacedSign {
                    model: s.model,
                    node: s.node,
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
                    prefab: c.prefab,
                    position: item.position,
                    nodes: c.nodes.clone(),
                }),
                (ItemKind::Service, Detail::Service(v)) => out.services.push(PlacedService {
                    kind: v.kind,
                    node: v.node,
                    position: item.position,
                }),
                (ItemKind::MapOverlay, Detail::Overlay(o)) => out.overlays.push(PlacedOverlay {
                    uid: item.uid,
                    kind: o.kind,
                    token: o.token,
                    node: o.node,
                    position: item.position,
                }),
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
                (ItemKind::BusStop, Detail::BusStop(b)) => out.bus_stops.push(PlacedBusStop {
                    uid: item.uid,
                    flags: b.flags,
                    city: b.city,
                    prefab: b.prefab,
                    node: b.node,
                    position: item.position,
                }),
                (ItemKind::Cutscene, Detail::Cutscene(c)) if c.is_viewpoint() => {
                    out.viewpoints.push((item.uid, item.position));
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// The box round everything placed on a node, `(low, high)` as x and z in world
    /// meters, or `None` with no node.
    pub fn bounds(&self) -> Option<(Point, Point)> {
        let mut found: Option<(Point, Point)> = None;
        for node in self.nodes.values() {
            let at = [node.position[0], node.position[2]].map(f64::from);
            let (lo, hi) = found.get_or_insert((at, at));
            for axis in 0..2 {
                lo[axis] = lo[axis].min(at[axis]);
                hi[axis] = hi[axis].max(at[axis]);
            }
        }
        found
    }

    /// Gives each node whose uid a node far away has among the `others` another uid, here
    /// and in all that hangs on it. What hangs on a node is in a part that lists the node.
    fn rename_nodes_used_by(&mut self, others: &HashMap<u64, Node>) {
        let is_used =
            |uid: u64, node: &Node| others.get(&uid).is_some_and(|other| are_apart(other, node));
        let mut renamed = HashMap::new();
        for (uid, node) in &self.nodes {
            let mut new = *uid;
            // Every part that has this node finds the same uid for it.
            while is_used(new, node) {
                new = new.wrapping_add(UID_STEP);
            }
            if new != *uid {
                renamed.insert(*uid, new);
            }
        }
        if renamed.is_empty() {
            return;
        }
        for (old, new) in &renamed {
            if let Some(node) = self.nodes.remove(old) {
                self.nodes.insert(*new, Node { uid: *new, ..node });
            }
        }
        let rename = |uid: &mut u64| {
            if let Some(new) = renamed.get(uid) {
                *uid = *new;
            }
        };
        for (road, ..) in &mut self.roads {
            rename(&mut road.start_node);
            rename(&mut road.end_node);
        }
        let prefabs = self.prefabs.iter_mut().flat_map(|p| &mut p.nodes);
        let areas = self.map_areas.iter_mut().flat_map(|a| &mut a.nodes);
        let companies = self.companies.iter_mut().flat_map(|c| &mut c.nodes);
        prefabs.chain(areas).for_each(rename);
        companies.for_each(|(uid, _)| rename(uid));
        self.models.iter_mut().for_each(|m| rename(&mut m.node));
        self.signs.iter_mut().for_each(|s| rename(&mut s.node));
        self.services.iter_mut().for_each(|v| rename(&mut v.node));
        self.overlays.iter_mut().for_each(|o| rename(&mut o.node));
        self.ferries.iter_mut().for_each(|f| rename(&mut f.node));
        self.bus_stops.iter_mut().for_each(|b| rename(&mut b.node));
        for surface in &mut self.water {
            match surface {
                Surface::Strip { start, end, .. } => {
                    rename(start);
                    rename(end);
                }
                Surface::Patch { node, .. } => rename(node),
            }
        }
    }

    /// Adds what another map holds. Where both have a node of one uid this one's stays,
    /// or both if they are far apart.
    pub fn join(&mut self, mut other: Self) {
        other.rename_nodes_used_by(&self.nodes);
        for (uid, node) in std::mem::take(&mut other.nodes) {
            self.nodes.entry(uid).or_insert(node);
        }
        self.extend(other);
    }

    /// Adds what a later part holds: where both have a node of one uid its stays, or both
    /// if they are far apart.
    fn extend(&mut self, mut other: Self) {
        other.rename_nodes_used_by(&self.nodes);
        self.nodes.extend(other.nodes);
        self.cities.extend(other.cities);
        self.companies.extend(other.companies);
        self.services.extend(other.services);
        self.overlays.extend(other.overlays);
        self.triggers.extend(other.triggers);
        self.ferries.extend(other.ferries);
        self.bus_stops.extend(other.bus_stops);
        self.viewpoints.extend(other.viewpoints);
        self.roads.extend(other.roads);
        self.prefabs.extend(other.prefabs);
        self.map_areas.extend(other.map_areas);
        self.models.extend(other.models);
        self.signs.extend(other.signs);
        self.water.extend(other.water);
        self.parsed += other.parsed;
        self.skipped += other.skipped;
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

/// The water of the map: the surfaces with a water material, placed in the world.
pub fn water_grids(library: &Library, sectors: &Sectors) -> Vec<SurfaceGrid> {
    let defs = SurfaceDefs {
        profiles: &library.terrain_profiles,
        road_edges: &HashMap::new(),
    };
    sectors
        .water
        .iter()
        .flat_map(|surface| surface.grids(&sectors.nodes, defs))
        .collect()
}

/// Two nodes with one uid that are further apart than this, in meters, are not the same
/// one. A node that both of its sectors list is at one place, or some meters off. Mods
/// have such uids, and a road to the wrong one would go across the whole map.
const APART_M: f64 = 1000.0;
/// From a uid that is used to the next one that is tried: odd, so that it comes to all.
const UID_STEP: u64 = 0x9E37_79B9_7F4A_7C15;

fn are_apart(a: &Node, b: &Node) -> bool {
    let ([ax, _, az], [bx, _, bz]) = (a.position, b.position);
    (ax - bx).hypot(az - bz) > APART_M
}

/// How far the ground of a sector may reach past its sides, in meters.
const GROUND_REACH_M: f64 = 1000.0;
/// The width of a lane in meters, for a road look that does not say how wide it is.
const LANE_M: f64 = 4.5;

/// What `read` makes of each of the `items`, in their order.
fn on_all_cores<T: Sync, R: Send>(
    vfs: &Vfs,
    items: &[T],
    read: impl Fn(&mut Vfs, &T) -> R + Sync + Send,
) -> Vec<R> {
    let items = items.par_iter();
    items.map_init(|| vfs.fork(), read).collect()
}

/// The tokens of the `defs` that are speed cameras; the first definition of a token wins.
/// One whose geometry cannot be read is none.
fn speed_cameras(vfs: &Vfs, defs: &[ModelDef]) -> HashSet<u64> {
    let mut seen = HashSet::new();
    let defs: Vec<&ModelDef> = defs.iter().filter(|d| seen.insert(d.token)).collect();
    let cameras = on_all_cores(vfs, &defs, |vfs, def| {
        let bytes = vfs.read(&def.geometry).ok()?;
        has_speed_camera(&bytes).ok()?.then_some(def.token)
    });
    cameras.into_iter().flatten().collect()
}

/// The sector files that each thread has to read before the next are begun: enough that
/// none waits long for the others, and few enough to keep what is read of them.
const SECTORS_A_THREAD: usize = 4;

/// Reads the sector files of the map in `dir` that are `wanted` on all cores. `each` gets
/// what `read` makes of them, one after another in the order of their names, so that the
/// same map always gives the same.
fn each_sector<T: Send>(
    vfs: &mut Vfs,
    dir: &str,
    wanted: impl Fn(&str) -> bool,
    read: impl Fn(&mut Vfs, &str) -> Result<T, String> + Sync,
    mut each: impl FnMut(T) + Send,
) -> Result<(), String> {
    let listing = vfs.list(dir).map_err(|e| format!("{dir}: {e}"))?;
    let is_sector = |f: &&String| f.ends_with(".base") || f.ends_with(".aux");
    let files = listing.files.iter().filter(is_sector);
    let files: Vec<&String> = files.filter(|file| wanted(file)).collect();
    let vfs = &*vfs;
    let read =
        |some: &[&String]| on_all_cores(vfs, some, |vfs, file| read(vfs, &format!("{dir}/{file}")));
    let mut some = files.chunks(SECTORS_A_THREAD * rayon::current_num_threads());
    let mut before: Vec<Result<T, String>> = Vec::new();
    loop {
        // While some are read, those before them are taken.
        let next = some.next();
        let (made, taken) = rayon::join(
            || next.map(read),
            || before.into_iter().try_for_each(|made| made.map(&mut each)),
        );
        taken?;
        let Some(made) = made else {
            return Ok(());
        };
        before = made;
    }
}

/// Gives the ground surfaces of the map in `dir`, but for the water, to `lay`: those of
/// one sector file at a time, on many threads at once. What it makes of them goes to
/// `each`, in the order of the files. Only surfaces in a box, `[least x, y, z]` and
/// `[most x, y, z]`, that `near` wants: a map has too many to keep. `sectors` are those
/// of the map, for their nodes.
///
/// # Errors
/// If the folder or a file in it cannot be read. A sector that is not one is left out,
/// as when the map was loaded.
pub fn ground_near<T: Send>(
    vfs: &mut Vfs,
    dir: &str,
    library: &Library,
    sectors: &Sectors,
    near: &(dyn Fn([f64; 3], [f64; 3]) -> bool + Sync),
    lay: impl Fn(&mut dyn Iterator<Item = SurfaceGrid>) -> T + Sync,
    mut each: impl FnMut(T) + Send,
) -> Result<(), String> {
    let road_edges = library
        .looks
        .iter()
        .map(|(token, look)| {
            let edge = |size: Option<f32>, lanes: usize| {
                f64::from(look.offset) / 2.0 + size.map_or(lanes as f64 * LANE_M, f64::from)
            };
            let right = edge(look.size_right, look.lanes_right.len());
            let left = edge(look.size_left, look.lanes_left.len());
            (*token, [right, left])
        })
        .collect();
    let defs = SurfaceDefs {
        profiles: &library.terrain_profiles,
        road_edges: &road_edges,
    };
    let wanted = |file: &str| {
        sector_corner(file).is_none_or(|[x, z]| {
            let (low, high) = (-GROUND_REACH_M, SECTOR_SIZE + GROUND_REACH_M);
            near([x + low, f64::MIN, z + low], [x + high, f64::MAX, z + high])
        })
    };
    let read = |vfs: &mut Vfs, path: &str| {
        let bytes = vfs.read(path).map_err(|e| format!("{path}: {e}"))?;
        let Ok(sector) = Sector::parse(&bytes) else {
            return Ok(None);
        };
        // Beside a sector is a file with the ground of its roads.
        let sides = path
            .strip_suffix(".base")
            .and_then(|sector| vfs.read(&format!("{sector}.data")).ok());
        let ground = sector
            .ground(&bytes, sides.as_deref(), &library.water_materials, near)
            .map_err(|e| format!("{path}: {e}"))?;
        // Where a node here has another uid in `sectors`, those of this file count.
        let is_other = |node: &Node| {
            let same = sectors.nodes.get(&node.uid);
            same.is_some_and(|same| are_apart(same, node))
        };
        let own: HashMap<u64, Node>;
        let nodes = if sector.nodes.iter().any(is_other) {
            own = sector.nodes.iter().map(|node| (node.uid, *node)).collect();
            &own
        } else {
            &sectors.nodes
        };
        let mut grids = ground.iter().flat_map(|surface| surface.grids(nodes, defs));
        Ok(Some(lay(&mut grids)))
    };
    let each = |laid: Option<T>| laid.into_iter().for_each(&mut each);
    each_sector(vfs, dir, wanted, read, each)
}

/// The corner with the least x and z of the sector a file `sec-0001+0002.base` is of.
fn sector_corner(file: &str) -> Option<[f64; 2]> {
    let name = file.strip_prefix("sec")?;
    let number = |part: Option<&str>| {
        part?
            .parse::<i32>()
            .ok()
            .map(|n| f64::from(n) * SECTOR_SIZE)
    };
    Some([number(name.get(..5))?, number(name.get(5..10))?])
}

/// Points along every road and at every prefab node, `[x, z, height]` in world meters,
/// at most `step` meters apart along a road.
pub fn road_heights(sectors: &Sectors, step: f64) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for (road, ..) in &sectors.roads {
        let nodes = &sectors.nodes;
        let (Some(from), Some(to)) = (nodes.get(&road.start_node), nodes.get(&road.end_node))
        else {
            continue;
        };
        let [ax, ay, az] = from.position;
        let [bx, by, bz] = to.position;
        // Two nodes of one road are never this far apart; a damaged file may say so.
        let pieces = ((ax - bx).hypot(az - bz) / step).ceil().clamp(1.0, 1000.0) as usize;
        for (k, [x, z]) in road_curve(from, to, pieces).into_iter().enumerate() {
            out.push([x, z, ay + (by - ay) * k as f64 / pieces as f64]);
        }
    }
    let nodes = sectors.prefabs.iter().flat_map(|p| &p.nodes);
    out.extend(nodes.filter_map(|uid| {
        let [x, y, z] = sectors.nodes.get(uid)?.position;
        Some([x, z, y])
    }));
    out
}

/// What a traffic point on the map marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrafficKind {
    Roadwork,
    RailCrossing,
    TrafficLight,
    SpeedCamera,
}

/// The ids of the traffic lights in use at a placed prefab. Not the barriers of a
/// toll, a border or a gas station, and not the signals of a level crossing.
pub fn traffic_lights(
    library: &Library,
    prefab: &PlacedPrefab,
    descriptor: &PrefabDescriptor,
) -> HashSet<u32> {
    let rails = |d: &PrefabDef| is_rail_crossing(&d.descriptor);
    if !prefab.semaphores || library.defs.get(&prefab.token).is_some_and(rails) {
        return HashSet::new();
    }
    let own = descriptor.semaphores.first().map_or(0, |s| s.profile);
    descriptor.light_ids(|id| {
        [prefab.semaphore_profile, own]
            .into_iter()
            .find_map(|token| library.is_light(token, id))
            .unwrap_or(false)
    })
}

/// Lights of prefabs this close are one crossing: a big one is built of several. Speed
/// cameras this close are one place too: each direction can have its own.
const SAME_PLACE_M: f64 = 40.0;

/// Points that are each a place of its own: one near another is left out.
#[derive(Default)]
struct Places {
    points: Vec<[f64; 2]>,
    /// The points in each square of [`SAME_PLACE_M`], by their index.
    cells: HashMap<(i64, i64), Vec<usize>>,
}

impl Places {
    fn add(&mut self, at: [f64; 2]) {
        if !at.iter().all(|v| v.is_finite()) {
            return;
        }
        let cell = at.map(|v| (v / SAME_PLACE_M).floor() as i64);
        let near = (-1..=1).any(|dx| {
            (-1..=1).any(|dz| {
                let cell = self.cells.get(&(cell[0] + dx, cell[1] + dz));
                cell.into_iter().flatten().any(|&i| {
                    let [x, z] = self.points[i];
                    (x - at[0]).hypot(z - at[1]) < SAME_PLACE_M
                })
            })
        });
        if !near {
            let index = self.points.len();
            self.cells.entry(cell.into()).or_default().push(index);
            self.points.push(at);
        }
    }
}

/// One point per place with speed cameras, where the first of them stands.
fn camera_points(library: &Library, sectors: &Sectors) -> Vec<[f64; 2]> {
    let signs = sectors.signs.iter();
    let signs = signs.filter(|s| library.camera_signs.contains(&s.model));
    let models = sectors.models.iter();
    let models = models.filter(|m| library.camera_models.contains(&m.model));
    let mut out = Places::default();
    for uid in signs.map(|s| s.node).chain(models.map(|m| m.node)) {
        if let Some(node) = sectors.nodes.get(&uid) {
            out.add([node.position[0], node.position[2]]);
        }
    }
    out.points
}

/// One point per crossing with traffic lights: the middle of the places where
/// its traffic waits.
fn light_points(library: &Library, sectors: &Sectors) -> Vec<[f64; 2]> {
    let mut out = Places::default();
    for prefab in sectors.prefabs.iter().filter(|p| !p.hidden) {
        let Some(descriptor) = library.descriptors.get(&prefab.token) else {
            continue;
        };
        let lights = traffic_lights(library, prefab, descriptor);
        let stops: Vec<[f32; 2]> = descriptor
            .curves
            .iter()
            .filter(|c| c.semaphore.is_some_and(|id| lights.contains(&id)))
            .map(|c| c.start)
            .collect();
        if stops.is_empty() {
            continue;
        }
        let placement = sectors
            .nodes_of(prefab, descriptor)
            .and_then(|world| place(descriptor, &world, prefab.origin));
        let Some(placement) = placement else {
            continue;
        };
        let count = stops.len() as f32;
        let sum = stops
            .iter()
            .fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        out.add(placement.apply([sum[0] / count, sum[1] / count]));
    }
    out.points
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

/// The places the map marks for the driver: crossings with traffic lights, speed cameras, road works (a prefab in a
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
    let lights = light_points(library, sectors).into_iter();
    out.extend(lights.map(|at| (TrafficKind::TrafficLight, at)));
    let cameras = camera_points(library, sectors).into_iter();
    out.extend(cameras.map(|at| (TrafficKind::SpeedCamera, at)));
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
mod node_tests {
    use super::*;

    /// A sector with a road between two nodes, `(uid, x)` each, and a building on the first.
    fn sector(from: (u64, f64), to: (u64, f64)) -> Sectors {
        let node = |(uid, x): (u64, f64)| Node {
            uid,
            position: [x, 0.0, 0.0],
            rotation: [1.0, 0.0, 0.0, 0.0],
            flags: 0,
        };
        let road = RoadItem {
            look: 1,
            start_node: from.0,
            end_node: to.0,
            secret: false,
            variants: [0; 2],
        };
        Sectors {
            nodes: [from, to].map(|at| (at.0, node(at))).into(),
            roads: vec![(road, false, [0.0; 3])],
            models: vec![PlacedModel {
                model: 1,
                node: from.0,
                scale: [1.0; 3],
            }],
            ..Sectors::default()
        }
    }

    /// Where each road begins and ends, and where each building is.
    fn placed(all: &Sectors) -> (Vec<[f64; 2]>, Vec<f64>) {
        let x = |uid: &u64| all.nodes[uid].position[0];
        let roads = all.roads.iter();
        (
            roads
                .map(|(r, ..)| [x(&r.start_node), x(&r.end_node)])
                .collect(),
            all.models.iter().map(|m| x(&m.node)).collect(),
        )
    }

    #[test]
    fn two_nodes_far_apart_with_one_uid_stay_two() {
        // Uid 7 is at 100 m, and again 90 km away, in two sectors side by side there.
        let parts = || {
            [
                sector((7, 100.0), (8, 150.0)),
                sector((7, 90_000.0), (9, 90_050.0)),
                sector((7, 90_000.0), (10, 89_950.0)),
            ]
        };
        let roads = vec![[100.0, 150.0], [90_000.0, 90_050.0], [90_000.0, 89_950.0]];
        let want = (roads, vec![100.0, 90_000.0, 90_000.0]);
        let mut all = Sectors::default();
        parts().into_iter().for_each(|part| all.extend(part));
        assert_eq!(placed(&all), want);
        assert_eq!(all.nodes.len(), 5, "the two sectors there share theirs");
        assert!(all.nodes.iter().all(|(uid, node)| *uid == node.uid));

        let mut joined = Sectors::default();
        parts().into_iter().for_each(|part| joined.join(part));
        assert_eq!(placed(&joined), want);
    }

    #[test]
    fn a_node_that_two_sectors_list_some_meters_apart_is_one() {
        let mut all = sector((7, 100.0), (8, 150.0));
        all.extend(sector((7, 140.0), (9, 190.0)));
        assert_eq!(all.nodes.len(), 3);
        assert_eq!(all.nodes[&7].position[0], 140.0);
    }
}

#[cfg(test)]
mod traffic_tests {
    use super::*;

    /// A straight prefab, 30 m along its own x (north where the tests place it), whose lane waits at semaphore 0
    /// 10 m in; its type is left to the profile.
    fn descriptor(kind: u32) -> PrefabDescriptor {
        // The smallest descriptor the reader takes, filled in by hand.
        let mut bytes = vec![0_u8; 0x60 + 2 * 0x68 + 0x84 + 0x54];
        let mut put = |at: usize, v: u32| bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let (curve, semaphore) = (0x60 + 2 * 0x68, 0x60 + 2 * 0x68 + 0x84);
        for (at, v) in [(0, 25), (4, 2), (8, 1), (0x10, 1), (0x30, 0x60)] {
            put(at, v);
        }
        put(0x34, curve as u32);
        put(0x3c, semaphore as u32);
        put(0x60 + 0x68 + 0x10, 30.0_f32.to_bits());
        for node in [0x60, 0x60 + 0x68] {
            put(node + 0x1c, 1.0_f32.to_bits());
        }
        put(curve + 0x10, 10.0_f32.to_bits());
        put(curve + 0x1c, 30.0_f32.to_bits());
        put(semaphore + 0x1c, kind);
        PrefabDescriptor::parse(&bytes).expect("a descriptor")
    }

    fn profile(token: u64, inherited: Option<u64>, lights: &[Option<bool>]) -> SemaphoreProfile {
        SemaphoreProfile {
            token,
            inherited,
            lights: lights.to_vec(),
        }
    }

    fn world(kind: u32, at: &[f64]) -> (Library, Sectors) {
        let mut library = Library::default();
        library.descriptors.insert(1, descriptor(kind));
        for p in [
            profile(5, Some(6), &[]),
            profile(6, None, &[Some(true)]),
            profile(7, None, &[Some(false)]),
            profile(8, Some(8), &[]),
        ] {
            library.semaphore_profiles.insert(p.token, p);
        }
        let mut sectors = Sectors::default();
        for (i, north) in at.iter().enumerate() {
            let nodes = [2 * i as u64, 2 * i as u64 + 1];
            for (uid, north) in nodes.into_iter().zip([*north, *north + 30.0]) {
                let node = Node {
                    uid,
                    position: [0.0, 0.0, -north],
                    rotation: [1.0, 0.0, 0.0, 0.0],
                    flags: 0,
                };
                sectors.nodes.insert(uid, node);
            }
            sectors.prefabs.push(PlacedPrefab {
                uid: 0,
                token: 1,
                nodes: nodes.to_vec(),
                origin: 0,
                hidden: false,
                secret: false,
                semaphores: true,
                semaphore_profile: 5,
                position: [0.0; 3],
            });
        }
        (library, sectors)
    }

    #[test]
    fn a_light_is_known_by_its_profile_or_the_one_that_inherits_from() {
        let (library, sectors) = world(0, &[0.0]);
        let mut prefab = sectors.prefabs[0].clone();
        let lights = |p: &PlacedPrefab| traffic_lights(&library, p, &library.descriptors[&1]);
        assert_eq!(lights(&prefab), [0].into(), "from the profile it inherits");
        for (profile, why) in [
            (7, "a barrier"),
            (8, "inherits from itself"),
            (99, "unknown"),
        ] {
            prefab.semaphore_profile = profile;
            assert!(lights(&prefab).is_empty(), "{why}");
        }
        prefab.semaphore_profile = 5;
        prefab.semaphores = false;
        assert!(lights(&prefab).is_empty(), "not in use");
    }

    #[test]
    fn the_lights_of_one_crossing_are_one_point_where_its_traffic_waits() {
        let (library, mut sectors) = world(4, &[0.0, 25.0, 500.0, 900.0]);
        sectors.prefabs[3].hidden = true;
        let points = light_points(&library, &sectors);
        assert_eq!(points.len(), 2, "{points:?}");
        for (p, north) in points.iter().zip([10.0, 510.0]) {
            assert!(p[0].hypot(p[1] + north) < 0.01, "{p:?}");
        }
    }

    #[test]
    fn cameras_at_one_place_are_one_point_and_other_signs_are_none() {
        let mut library = Library::default();
        library.camera_signs.insert(1);
        library.camera_models.insert(2);
        let mut sectors = Sectors::default();
        for (uid, x) in [(0, 0.0), (1, 30.0), (2, 500.0), (3, 900.0), (4, f64::NAN)] {
            let node = Node {
                uid,
                position: [x, 5.0, -70.0],
                rotation: [1.0, 0.0, 0.0, 0.0],
                flags: 0,
            };
            sectors.nodes.insert(uid, node);
        }
        // The token of a sign says nothing of a model; the last has no node.
        for (model, node) in [(1, 0), (1, 1), (2, 2), (1, 4), (1, 99)] {
            sectors.signs.push(PlacedSign { model, node });
        }
        for (model, node) in [(1, 2), (2, 3)] {
            sectors.models.push(PlacedModel {
                model,
                node,
                scale: [1.0; 3],
            });
        }
        let want = [[0.0, -70.0], [900.0, -70.0]].map(|at| (TrafficKind::SpeedCamera, at));
        assert_eq!(traffic_points(&library, &sectors), want);
    }

    #[test]
    fn a_level_crossing_is_named_for_a_railway_crossing_a_road() {
        assert!(is_rail_crossing("prefab/rail/rail1_x_road_01.ppd"));
        assert!(is_rail_crossing("prefab/x_rail2_x_road.ppd"));
        assert!(!is_rail_crossing("prefab/rail/rail_x_road.ppd"));
        assert!(!is_rail_crossing("prefab/trail1_x_road.ppd"));
        assert!(!is_rail_crossing("prefab/road/road_x_road.ppd"));
    }
}

/// How deep one definition file may include another, and how much one file and
/// all it includes may come to. Definition files are mods' input.
const MAX_INCLUDE_DEPTH: usize = 4;
const MAX_INCLUDES: usize = 4096;
const MAX_INCLUDED_BYTES: usize = 8 * 1024 * 1024;

/// The text of a definition file with each `@include "path"` line replaced by
/// the file it names, which lies relative to the including file's folder (or at
/// the root, with a leading `/`). Map mods keep their units in subfolders that
/// only these lines reach. An include past the limits, or of a file that cannot
/// be read, is left out; `None` if the file itself cannot be read.
fn read_with_includes(vfs: &mut Vfs, path: &str) -> Option<String> {
    fn expand(
        vfs: &mut Vfs,
        path: &str,
        depth: usize,
        includes: &mut usize,
        out: &mut String,
    ) -> Option<()> {
        let bytes = vfs.read(path).ok()?;
        let folder = path.rsplit_once('/').map_or("", |(folder, _)| folder);
        for line in String::from_utf8_lossy(&bytes).lines() {
            let Some(rest) = line.trim_start().strip_prefix("@include") else {
                if out.len() + line.len() < MAX_INCLUDED_BYTES {
                    out.push_str(line);
                    out.push('\n');
                }
                continue;
            };
            let Some(name) = rest.split('"').nth(1) else {
                continue;
            };
            if depth == MAX_INCLUDE_DEPTH || *includes == MAX_INCLUDES {
                continue;
            }
            *includes += 1;
            let target = match name.strip_prefix('/') {
                Some(from_root) => from_root.to_owned(),
                None => format!("{folder}/{name}"),
            };
            let _ = expand(vfs, &target, depth + 1, includes, out);
        }
        Some(())
    }
    let mut out = String::new();
    expand(vfs, path, 0, &mut 0, &mut out)?;
    Some(out)
}

#[cfg(test)]
mod include_tests {
    use super::*;

    /// One in-memory file system of definition files.
    fn vfs(files: &[(&str, &str)]) -> (Vfs, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "cabpilot-include-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("mod.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut zip, text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let mut vfs = Vfs::new();
        vfs.mount(
            "mod",
            scs_archive::open(&path, scs_archive::Limits::default()).unwrap(),
        );
        (vfs, root)
    }

    #[test]
    fn included_files_take_the_place_of_their_line() {
        let (mut vfs, root) = vfs(&[
            (
                "def/city.mod.sii",
                "a\n@include \"city/bc/one.sui\"\n# @include \"city/bc/none.sui\"\n@include \"/def/two.sui\"\n@include \"gone.sui\"\nz\n",
            ),
            ("def/city/bc/one.sui", "one\n"),
            ("def/two.sui", "two\n@include \"two.sui\"\n"),
        ]);
        let text = read_with_includes(&mut vfs, "def/city.mod.sii").unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines[..3], ["a", "one", "# @include \"city/bc/none.sui\""]);
        assert_eq!(lines.last(), Some(&"z"));
        // A file that includes itself stops at the depth limit.
        assert_eq!(
            lines.iter().filter(|line| **line == "two").count(),
            MAX_INCLUDE_DEPTH
        );
        assert_eq!(read_with_includes(&mut vfs, "def/absent.sii"), None);
        drop(vfs);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_map_names_the_further_maps_the_game_loads_with_it() {
        let block =
            |folder: &str| format!("external_map_data : .x {{\n map_root_path: \"{folder}\"\n}}\n");
        let (mut vfs, root) = vfs(&[(
            "map/europe.external.sii",
            &(block("/map/winter") + &block("/map/europe")),
        )]);
        assert_eq!(external_maps(&mut vfs, "europe"), ["map/winter"]);
        assert_eq!(external_maps(&mut vfs, "other"), [""; 0]);
        drop(vfs);
        let _ = std::fs::remove_dir_all(root);
    }
}
