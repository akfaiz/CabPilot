//! `map-build build`: from the game's files to a vector tile package (v2).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::Instant;

use crate::icons;
use crate::route;
use map_tiles::{
    Area, AreaColor, Backdrop, Building, Fingerprint, LAYER_SCHEMA_REVISION, Land, LandField,
    LandSettings, LayerInfo, Line, MercatorProjection, Place, Placement, PmtilesPackage,
    PmtilesWriter, Poi, Points, ProfileInfo, RoadClass, Route, VectorInfo, VectorSettings,
    build_zoom_full, chain, contour_bands, encode_png, road_networks,
};
use scs_world::mounting::{self, Sources};
use scs_world::{
    FacilityKind, Library, Sectors, TrafficKind, building_footprint, elevation_points, facilities,
    place, road_polyline, shape_of, traffic_points,
};

/// Zoom range of a package unless `--min-zoom` / `--max-zoom` say otherwise
/// (a tile at zoom 14 is about 2.4 km wide, one unit about 0.6 m).
const DEFAULT_VECTOR_ZOOMS: (u8, u8) = (6, 14);

/// The version of how the land and the coast are made, in the identity of a
/// package: raised when the same game files give another coast.
const COAST_VERSION: u32 = 7;

/// How high an elevation band is, in meters.
const CONTOUR_INTERVAL_M: f64 = 25.0;

/// The grid cell, in meters, of the elevation bands at a zoom, or `None` above
/// the last zoom that has them. A tile of the full Europe map is 626 km at zoom 6
/// and half of that for each zoom after; a cell of 4000, 2000, 1000 or 500 m is
/// about three pixels at zoom 6-7, 8, 9 and 10.
/// How many land cells (250 m) apart the corners of the land field are at a
/// zoom: a quarter of the cell of the elevation bands, so that the coast cuts
/// the bands finer than a pixel, and the finest from the zoom that has no bands.
fn land_factor(zoom: u8, cell: f64) -> u32 {
    let spacing = match zoom {
        0..=7 => 1000.0,
        8 => 500.0,
        9 => 250.0,
        10 => 125.0,
        _ => 62.5,
    };
    (spacing / cell).round().max(1.0) as u32
}

fn contour_cell(zoom: u8) -> Option<f64> {
    match zoom {
        0..=7 => Some(4000.0),
        8 => Some(2000.0),
        9 => Some(1000.0),
        10 => Some(500.0),
        _ => None,
    }
}

/// Where the coast comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CoastMode {
    /// The picture the game draws under its map if the roads sit on it, else the
    /// roads.
    Auto,
    /// The picture the game draws under its map, or an error if there is none or
    /// the roads do not sit on it.
    Background,
    /// What the roads imply, always.
    Roads,
}

impl CoastMode {
    fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Background => "background",
            Self::Roads => "roads",
        }
    }
}

struct Options {
    coast: CoastMode,
    min_zoom: Option<u8>,
    game: String,
    out: PathBuf,
    sources: Sources,
    dir: String,
    bounds: Option<[f64; 4]>,
    max_zoom: Option<u8>,
    module: String,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut game = None;
    let mut out = None;
    let mut sources = Sources::default();
    let mut dir = "map/europe".to_owned();
    let mut bounds = None;
    let mut max_zoom = None;
    let mut min_zoom = None;
    let mut module = "europe".to_owned();
    let mut coast = CoastMode::Auto;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| iter.next().cloned().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value("--out")?)),
            "--user-dir" => sources.user_dir = Some(value("--user-dir")?),
            "--profile" => sources.profile = Some(value("--profile")?),
            "--profile-file" => sources.profile_file = Some(value("--profile-file")?),
            "--dir" => dir = value("--dir")?,
            "--module" => module = value("--module")?,
            "--max-zoom" => {
                max_zoom = Some(
                    value("--max-zoom")?
                        .parse::<u8>()
                        .map_err(|e| format!("--max-zoom: {e}"))?,
                );
            }
            "--min-zoom" => {
                min_zoom = Some(
                    value("--min-zoom")?
                        .parse::<u8>()
                        .map_err(|e| format!("--min-zoom: {e}"))?,
                );
            }
            "--bounds" => bounds = Some(parse_bounds(&value("--bounds")?)?),
            "--coast" => {
                coast = match value("--coast")?.as_str() {
                    "auto" => CoastMode::Auto,
                    "background" => CoastMode::Background,
                    "roads" => CoastMode::Roads,
                    other => {
                        return Err(format!("--coast: {other} is not auto, background or roads"));
                    }
                };
            }
            other if !other.starts_with("--") && game.is_none() => game = Some(other.to_owned()),
            other => return Err(format!("unexpected argument {other}")),
        }
    }
    if sources.user_dir.is_none() || sources.profile.is_none() || sources.profile_file.is_none() {
        return Err("--user-dir, --profile and --profile-file are needed".into());
    }
    Ok(Options {
        coast,
        min_zoom,
        game: game.ok_or("a game folder is needed")?,
        out: out.ok_or("--out <package.pmtiles> is needed")?,
        sources,
        dir,
        bounds,
        max_zoom,
        module,
    })
}

fn parse_bounds(text: &str) -> Result<[f64; 4], String> {
    let parts: Vec<f64> = text
        .split(',')
        .map(|p| p.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|e| format!("--bounds: {e}"))?;
    match parts.as_slice() {
        [x0, z0, x1, z1] if x0 < x1 && z0 < z1 && parts.iter().all(|v| v.is_finite()) => {
            Ok([*x0, *z0, *x1, *z1])
        }
        _ => Err("--bounds needs minx,minz,maxx,maxz with min below max".into()),
    }
}

/// What was left out, for the manifest's warnings.
#[derive(Default)]
struct Skipped {
    roads_without_look: usize,
    roads_without_lanes: usize,
    roads_without_nodes: usize,
    prefabs_without_descriptor: usize,
    prefabs_without_nodes: usize,
    map_areas_without_nodes: usize,
    sectors: usize,
    cities_without_name: usize,
    companies_without_logo: usize,
    /// A few of their names, for the warning.
    logo_examples: Vec<String>,
    /// Facility kinds whose icon picture could not be read.
    icons_without_picture: usize,
    /// Road shield kinds (distinct tokens) with no readable picture.
    shields_without_picture: usize,
}

pub fn run(args: &[String]) -> Result<(), String> {
    let started = Instant::now();
    let options = parse(args)?;
    let mut mounted = mounting::mount(&options.game, &options.sources)?;
    let active = mounted
        .active
        .as_ref()
        .ok_or("the profile has no map plan")?;
    if active.module != options.module || options.dir != format!("map/{}", active.module) {
        return Err(format!(
            "the profile plays the map {}, not {}",
            active.module, options.module
        ));
    }
    let source_map_id = mounted
        .source_map_id
        .clone()
        .ok_or("the game files cannot be identified")?;
    println!(
        "mounted {} game archives and {} mods",
        mounted.game_archives, mounted.mods
    );
    let library = Library::load(&mut mounted.vfs)?;
    println!("library loaded");
    let sectors = Sectors::load(&mut mounted.vfs, &options.dir)?;
    println!(
        "{} sectors read ({} skipped), {} roads, {} prefabs",
        sectors.parsed,
        sectors.skipped,
        sectors.roads.len(),
        sectors.prefabs.len()
    );

    write_route_graph(&options, &library, &sectors, &source_map_id)?;

    let (mut lines, mut areas, mut skipped) = collect_lines(&library, &sectors);
    skipped.sectors = sectors.skipped;
    let (mut places, unnamed) = city_places(
        sectors.cities.iter().map(|c| (c.token, c.position)),
        &library.cities,
    );
    skipped.cities_without_name = unnamed;
    let backdrop = matches!(options.coast, CoastMode::Auto | CoastMode::Background)
        .then(|| game_backdrop(&mut mounted.vfs));
    // Country names are places of rank 0, carried from the first zoom.
    places.extend(library.countries.iter().map(|c| Place {
        position: c.position,
        name: c.name.clone(),
        rank: 0,
        min_zoom: 6,
    }));
    let mut buildings = collect_buildings(&library, &sectors);
    let mut routes = collect_routes(&library, &sectors);
    println!("{} ferry and train lines", routes.len());
    println!(
        "{} building footprints from {} models ({} building definitions, {} without readable geometry)",
        buildings.len(),
        sectors.models.len(),
        library.buildings.len(),
        library.buildings_unreadable
    );
    let mut elevation = elevation_points(&sectors);
    println!("{} height points for the elevation bands", elevation.len());
    let mut pois = collect_pois(&library, &sectors);
    let mut icons = collect_facility_icons(&pois, &mut mounted.vfs);
    skipped.icons_without_picture = icons.missing.len();
    let mut logos = collect_logos(
        sectors.companies.iter().map(|c| (c.token, c.position)),
        &mut mounted.vfs,
    );
    let shields = collect_shields(road_overlay_icons(&sectors).into_iter(), &mut mounted.vfs);
    skipped.shields_without_picture = shields.without_logo;
    println!(
        "{} road shields ({} pictures), {} kinds without a picture",
        shields.points.len(),
        shields.images.len(),
        shields.without_logo
    );
    logos.points.extend(shields.points);
    let traffic = collect_traffic(&library, &sectors);
    println!("{} road works and level crossings", traffic.points.len());
    logos.points.extend(traffic.points);
    logos.images.extend(traffic.images);
    logos.images.extend(shields.images);
    skipped.companies_without_logo = logos.without_logo;
    skipped.logo_examples = logos.missing_examples.iter().take(5).cloned().collect();
    if !logos.missing_examples.is_empty() {
        println!(
            "no logo for {} companies, for example: {}",
            logos.without_logo,
            logos.missing_examples.join(", ")
        );
    }
    let total_lines = lines.len();
    if let Some([x0, z0, x1, z1]) = options.bounds {
        lines.retain(|l| {
            l.a[0].max(l.b[0]) >= x0
                && l.a[0].min(l.b[0]) <= x1
                && l.a[1].max(l.b[1]) >= z0
                && l.a[1].min(l.b[1]) <= z1
        });
        areas.retain(|a| {
            let (lo, hi) = bounding_box(a.ring.iter().copied());
            hi[0] >= x0 && lo[0] <= x1 && hi[1] >= z0 && lo[1] <= z1
        });
        routes.retain(|r| {
            let (lo, hi) = bounding_box(r.points.iter().copied());
            hi[0] >= x0 && lo[0] <= x1 && hi[1] >= z0 && lo[1] <= z1
        });
        buildings.retain(|b| {
            let (lo, hi) = bounding_box(b.ring.iter().copied());
            hi[0] >= x0 && lo[0] <= x1 && hi[1] >= z0 && lo[1] <= z1
        });
        elevation.retain(|p| p[0] >= x0 && p[0] <= x1 && p[1] >= z0 && p[1] <= z1);
        pois.retain(|p| {
            p.position[0] >= x0 && p.position[0] <= x1 && p.position[1] >= z0 && p.position[1] <= z1
        });
        places.retain(|p| {
            p.position[0] >= x0 && p.position[0] <= x1 && p.position[1] >= z0 && p.position[1] <= z1
        });
        logos.points.retain(|p| {
            p.position[0] >= x0 && p.position[0] <= x1 && p.position[1] >= z0 && p.position[1] <= z1
        });
        logos.keep_used_images();
        icons.keep_used(&pois);
    }
    if lines.is_empty() {
        return Err("no road lines to draw (check --dir and --bounds)".into());
    }
    println!(
        "{} road lines ({total_lines} before --bounds), {} city labels, {} icons, {} company logos ({} pictures)",
        lines.len(),
        places.len(),
        pois.len(),
        logos.points.len(),
        logos.images.len()
    );

    run_vector(
        &options,
        &mounted,
        &Drawing {
            lines: &lines,
            areas: &areas,
            places: &places,
            pois: &pois,
            buildings: &buildings,
            routes: &routes,
            elevation: &elevation,
            backdrop: backdrop.as_ref(),
            icons: &icons.images,
            logos: &logos,
        },
        skipped,
        source_map_id,
        started,
    )
}

/// Builds the road graph and writes it beside the package as `<package>.cabroute`.
fn write_route_graph(
    options: &Options,
    library: &Library,
    sectors: &Sectors,
    source_map_id: &str,
) -> Result<(), String> {
    let at = Instant::now();
    let (graph, stats) = route::build(library, sectors, source_map_id);
    println!(
        "route graph: {} vertices, {} edges, {} places ({} roads, {} one way, {} skipped; {} prefabs with {} turns, {} without lanes, {} skipped) in {:.1} s",
        stats.vertices,
        stats.edges,
        stats.places,
        stats.roads,
        stats.one_way_roads,
        stats.roads_skipped,
        stats.prefabs,
        stats.prefab_turns,
        stats.prefabs_without_lanes,
        stats.prefabs_skipped,
        at.elapsed().as_secs_f64()
    );
    println!(
        "  road speeds: {} roads at the game's limit for trucks in their country, {} at the speed of their class",
        stats.roads_with_limit, stats.roads_without_limit
    );
    println!(
        "  {} roads with only railway or tramway lanes are left out",
        stats.rails_skipped
    );
    for (why, roads) in &stats.limit_missing {
        println!("    {roads} roads: {why}");
    }
    println!(
        "  roundabouts: {} prefabs, {} of their turns have an exit number",
        stats.roundabouts, stats.roundabout_turns_numbered
    );
    println!("  roundabouts of several items: {}", stats.rings);
    println!(
        "  one-way roads checked against the prefab lanes at their ends: {} of {} agree",
        stats.direction_agreed, stats.direction_checked
    );
    println!(
        "  ferry and train lines: {} lines between {} terminals ({} reached by their pier, {} joined to the nearest node)",
        stats.ferry_lines,
        stats.ferry_terminals,
        stats.ferry_terminals_on_pier,
        stats.ferry_terminals_snapped
    );
    let mut path = options.out.clone().into_os_string();
    path.push(".cabroute");
    let path = PathBuf::from(path);
    let bytes = graph.to_bytes();
    std::fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "  wrote {} ({:.1} MB)",
        path.display(),
        bytes.len() as f64 / 1e6
    );
    Ok(())
}

/// A build may take minutes. Do not certify a source if the inputs changed
/// while we read them (the profile's file, a mod or the game).
fn confirm_source(options: &Options, source_map_id: String) -> Result<String, String> {
    let now = options
        .sources
        .plan(&options.game)
        .and_then(Result::ok)
        .and_then(|active| active.source_id().ok());
    if now.as_deref() == Some(source_map_id.as_str()) {
        Ok(source_map_id)
    } else {
        Err("the profile's mods or the game files changed during the build; build again".into())
    }
}

/// What is drawn: road lines, filled areas, city labels, icons and company
/// logos, in world meters.
struct Drawing<'a> {
    lines: &'a [Line],
    areas: &'a [Area],
    places: &'a [Place],
    pois: &'a [Poi],
    buildings: &'a [Building],
    routes: &'a [Route],
    /// Heights `[x, z, height]` for the elevation bands.
    elevation: &'a [[f64; 3]],
    /// The picture the game draws under its map, if the coast may come from it.
    backdrop: Option<&'a Result<GameBackdrop, String>>,
    /// Pictures of the facility kinds, by image name.
    icons: &'a [(String, Vec<u8>)],
    logos: &'a Logos,
}

/// Builds the vector tiles and writes them as a standard PMTiles package.
fn run_vector(
    options: &Options,
    mounted: &mounting::Mounted,
    drawing: &Drawing<'_>,
    skipped: Skipped,
    source_map_id: String,
    started: Instant,
) -> Result<(), String> {
    let Drawing {
        lines,
        areas,
        places,
        pois,
        buildings,
        routes,
        elevation,
        backdrop,
        icons,
        logos,
    } = *drawing;
    let (default_min, default_max) = DEFAULT_VECTOR_ZOOMS;
    let (min_zoom, max_zoom) = (
        options.min_zoom.unwrap_or(default_min),
        options.max_zoom.unwrap_or(default_max),
    );
    if min_zoom > max_zoom || max_zoom > map_tiles::MAX_ZOOM {
        return Err(format!(
            "zoom range {min_zoom} to {max_zoom} is not valid (at most {})",
            map_tiles::MAX_ZOOM
        ));
    }
    let polylines = chain(lines);
    // The land the roads imply: the bands lie on it and end at its coast.
    // It comes first: the picture's land goes on past the roads, and the map's
    // extent has to hold it.
    let land = build_land(options.coast, lines, routes, backdrop)?;
    let projection = fit_mercator(lines, areas, land.as_ref().and_then(Land::land_bounds))?;
    let settings = VectorSettings::default();
    let (min_lon, min_lat, max_lon, max_lat) = projection.lon_lat_bounds();
    println!(
        "{} polylines, {} filled areas; synthetic Mercator: origin ({}, {}), span {} m, lon/lat ({min_lon:.4}, {min_lat:.4}) to ({max_lon:.4}, {max_lat:.4}); zoom {min_zoom} to {max_zoom}, extent {}",
        polylines.len(),
        areas.len(),
        projection.origin_x,
        projection.origin_z,
        projection.span,
        settings.extent,
    );

    let mut writer = PmtilesWriter::create(&options.out).map_err(|e| e.to_string())?;
    for (name, png) in icons.iter().chain(&logos.images) {
        writer.add_image(name, png).map_err(|e| e.to_string())?;
    }
    match &land {
        Some(land) => println!(
            "land: {} cells of {} m ({:.0} km2)",
            land.land_cells(),
            land.cell(),
            land.land_cells() as f64 * land.cell() * land.cell() / 1e6
        ),
        None => println!("land: none (no coast and no elevation bands)"),
    }
    let mut contour_pieces = 0;
    let mut coast_lines = 0;
    let mut fielded: (Option<u32>, Option<LandField>) = (None, None);
    for zoom in min_zoom..=max_zoom {
        let at = Instant::now();
        let factor = land.as_ref().map(|land| land_factor(zoom, land.cell()));
        if factor != fielded.0 {
            fielded = (
                factor,
                land.as_ref().zip(factor).map(|(land, f)| land.field(f)),
            );
        }
        let field = &fielded.1;
        // Elevation bands only at the low zooms, cut finer as the zoom grows
        // (about three pixels a cell); above them they would only be blocks.
        let bands = match (field, contour_cell(zoom)) {
            (Some(field), Some(cell)) => contour_bands(elevation, field, cell, CONTOUR_INTERVAL_M),
            _ => Vec::new(),
        };
        let coast = field.as_ref().map(LandField::coast).unwrap_or_default();
        contour_pieces += bands.len();
        coast_lines += coast.len();
        let count = build_zoom_full(
            &projection,
            &polylines,
            areas,
            &Points {
                places,
                pois,
                logos: &logos.points,
                buildings,
                routes,
                contours: &bands,
                coast: &coast,
            },
            zoom,
            &settings,
            |tile| writer.add_tile(&tile),
        )
        .map_err(|e| e.to_string())?;
        println!(
            "  zoom {zoom:>2}: {count:>6} tiles  ({:.1} s)",
            at.elapsed().as_secs_f64()
        );
    }

    let source_map_id = confirm_source(options, source_map_id)?;
    let profile = mounted
        .active
        .as_ref()
        .and_then(|active| active.profile.as_ref())
        .map(|p| ProfileInfo {
            id: p.id.clone(),
            name: p.name.clone(),
        })
        .ok_or("the profile has no name")?;
    let warnings = warnings(&skipped, options.bounds.is_some());
    let mut layers = vec![LayerInfo::roads()];
    if !areas.is_empty() {
        layers.push(LayerInfo::prefabs());
    }
    if !places.is_empty() {
        layers.push(LayerInfo::places());
    }
    if !pois.is_empty() {
        layers.push(LayerInfo::pois());
    }
    if !logos.points.is_empty() {
        layers.push(LayerInfo::logos());
    }
    if !buildings.is_empty() {
        layers.push(LayerInfo::buildings());
    }
    if !routes.is_empty() {
        layers.push(LayerInfo::routes());
    }
    if contour_pieces > 0 {
        layers.push(LayerInfo::contours());
    }
    if coast_lines > 0 {
        layers.push(LayerInfo::coast());
    }
    let info = VectorInfo {
        map_id: vector_fingerprint(
            options,
            &projection,
            (min_zoom, max_zoom),
            &settings,
            &source_map_id,
            &profile,
        )?,
        source_map_id,
        profile,
        game: "ets2".to_owned(),
        module: options.module.clone(),
        build_mode: "profile".to_owned(),
        game_version: mounted.active.as_ref().map(|a| a.version.clone()),
        parser_version: env!("CARGO_PKG_VERSION").to_owned(),
        projection,
        extent: settings.extent,
        min_zoom,
        max_zoom,
        layers: layers.clone(),
        capabilities: layers.iter().map(|l| l.id.clone()).collect(),
        warnings,
    };
    let manifest = writer.finish(&info).map_err(|e| e.to_string())?;
    // Open it the way a client would: size and digest first.
    let package =
        PmtilesPackage::open_verified(&options.out, &manifest).map_err(|e| e.to_string())?;
    let stored = package.tile_count().map_err(|e| e.to_string())?;
    if stored != manifest.tile_count {
        return Err(format!(
            "package holds {stored} tiles but {} were written",
            manifest.tile_count
        ));
    }
    println!(
        "wrote {} tiles, {:.1} MB, sha256 {}, map id {} ({:.1} s)",
        manifest.tile_count,
        manifest.package_size as f64 / 1e6,
        manifest.sha256,
        manifest.map_id,
        started.elapsed().as_secs_f64()
    );
    for w in &manifest.warnings {
        println!("  warning: {w}");
    }
    Ok(())
}

/// A square extent that holds every line, with a margin, rounded up to a
/// multiple of 1024 m. It need not be a power of two: the tile grid is the
/// world's, not the map's.
fn fit_mercator(
    lines: &[Line],
    areas: &[Area],
    land: Option<([f64; 2], [f64; 2])>,
) -> Result<MercatorProjection, String> {
    let (lo, hi) = bounding_box(
        lines
            .iter()
            .flat_map(|l| [l.a, l.b])
            .chain(areas.iter().flat_map(|a| a.ring.iter().copied()))
            .chain(land.into_iter().flat_map(|(low, high)| [low, high])),
    );
    const MARGIN: f64 = 64.0;
    let origin = [(lo[0] - MARGIN).floor(), (lo[1] - MARGIN).floor()];
    let extent = (hi[0] + MARGIN - origin[0]).max(hi[1] + MARGIN - origin[1]);
    let span = (extent / 1024.0).ceil().max(1.0) * 1024.0;
    MercatorProjection::new(origin[0], origin[1], span).map_err(|e| e.to_string())
}

fn bounding_box(points: impl Iterator<Item = [f64; 2]>) -> ([f64; 2], [f64; 2]) {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// BLAKE3 over what produced a map (PLAN 7.4): parser and layer schema
/// revisions, the projection, zoom range and generator settings, and the
/// identity of the archives and mods it was built from (`sourceMapId`) and the profile.
/// Content hashes of tens of gigabytes are not computed: a replaced archive
/// with the same name, size and time would not change the id. The Android
/// style is not part of it.
fn vector_fingerprint(
    options: &Options,
    projection: &MercatorProjection,
    zooms: (u8, u8),
    settings: &VectorSettings,
    source_map_id: &str,
    profile: &ProfileInfo,
) -> Result<String, String> {
    let mut f = Fingerprint::new();
    f.part("package-build-v4-mvt").part(source_map_id);
    f.part("profile").part(&profile.id);
    f.part(env!("CARGO_PKG_VERSION"))
        .part(LAYER_SCHEMA_REVISION.to_le_bytes())
        .part(map_tiles::VECTOR_SCHEMA_VERSION.to_le_bytes())
        .part(MercatorProjection::TYPE)
        .part(projection.origin_x.to_le_bytes())
        .part(projection.origin_z.to_le_bytes())
        .part(projection.span.to_le_bytes())
        .part([zooms.0, zooms.1])
        .part(settings.extent.to_le_bytes())
        .part(settings.buffer.to_le_bytes())
        .part(settings.tolerance_units.to_le_bytes())
        .part(&options.dir)
        .part(&options.module)
        .part(options.coast.name())
        .part(COAST_VERSION.to_le_bytes());
    // The archives and mods are in the source identity above.
    if let Some(bounds) = options.bounds {
        for v in bounds {
            f.part(v.to_le_bytes());
        }
    }
    Ok(f.finish())
}

/// Every visible road and prefab road link as straight lines in world meters,
/// and the area outlines of the visible prefabs.
fn collect_lines(library: &Library, sectors: &Sectors) -> (Vec<Line>, Vec<Area>, Skipped) {
    let mut lines = Vec::new();
    let mut areas = Vec::new();
    let mut skipped = Skipped::default();
    for (road, hidden, _) in &sectors.roads {
        let secret = road.secret;
        // A hidden road is drawn faintly whatever its look; the others by lanes.
        let class = if *hidden {
            RoadClass::Hidden
        } else {
            let Some(look) = library.looks.get(&road.look) else {
                skipped.roads_without_look += 1;
                continue;
            };
            let lanes = look
                .lanes_left
                .iter()
                .chain(&look.lanes_right)
                .map(String::as_str);
            let Some(class) = RoadClass::of_lanes(lanes) else {
                skipped.roads_without_lanes += 1;
                continue;
            };
            class
        };
        let Some(curve) = road_polyline(&sectors.nodes, road) else {
            skipped.roads_without_nodes += 1;
            continue;
        };
        for pair in curve.windows(2) {
            lines.push(Line {
                a: pair[0],
                b: pair[1],
                class,
                secret,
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
        let placement = sectors
            .nodes_of(prefab, descriptor)
            .and_then(|world| place(descriptor, &world, prefab.origin));
        let Some(placement) = placement else {
            if !prefab.hidden {
                skipped.prefabs_without_nodes += 1;
            }
            continue;
        };
        let shape = shape_of(descriptor, &placement);
        // A hidden prefab gives faint roads and no filled areas.
        let class = if prefab.hidden {
            RoadClass::Hidden
        } else {
            RoadClass::Junction
        };
        for (a, b) in shape.roads {
            lines.push(Line {
                a,
                b,
                class,
                secret: prefab.secret,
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
    (lines, areas, skipped)
}

/// Road works and level crossings, as logo points with pictures drawn here
/// (the game has no map icon for them), from zoom 12.
fn collect_traffic(library: &Library, sectors: &Sectors) -> Logos {
    const FIRST_ZOOM: u8 = 12;
    let mut out = Logos::default();
    let points = traffic_points(library, sectors);
    for (kind, name, picture) in [
        (
            TrafficKind::Roadwork,
            "traffic-roadwork",
            icons::roadwork_icon(),
        ),
        (
            TrafficKind::RailCrossing,
            "traffic-railcrossing",
            icons::railcrossing_icon(),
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
                    min_zoom: FIRST_ZOOM,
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
fn collect_routes(library: &Library, sectors: &Sectors) -> Vec<Route> {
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
fn collect_buildings(library: &Library, sectors: &Sectors) -> Vec<Building> {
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
fn collect_pois(library: &Library, sectors: &Sectors) -> Vec<Poi> {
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

/// The folder of the game's map icons.
const ICON_DIR: &str = "material/ui/map";

/// What the package calls the picture of a facility kind.
fn icon_image_name(kind: &str) -> String {
    format!("facility-{kind}")
}

/// The pictures of the facility kinds in use.
#[derive(Default)]
struct FacilityIcons {
    images: Vec<(String, Vec<u8>)>,
    /// Kinds whose picture could not be read.
    missing: Vec<&'static str>,
}

impl FacilityIcons {
    /// Drops pictures no point uses (after `--bounds` cut points away).
    fn keep_used(&mut self, pois: &[Poi]) {
        let used: std::collections::HashSet<String> =
            pois.iter().map(|p| icon_image_name(&p.kind)).collect();
        self.images.retain(|(name, _)| used.contains(name));
    }
}

/// Reads the game's icon picture of every facility kind that has a point. A
/// distance field picture is drawn out (see `icons`); a plain one is used as it
/// is. A kind whose picture cannot be read is listed in `missing`.
fn collect_facility_icons(pois: &[Poi], source: &mut impl LogoSource) -> FacilityIcons {
    let mut out = FacilityIcons::default();
    for kind in FacilityKind::ALL {
        if !pois.iter().any(|p| p.kind == kind.name()) {
            continue;
        }
        let name = kind.icon_material();
        let png = source
            .file(&format!("{ICON_DIR}/{name}.mat"))
            .and_then(|material| icons::parse_material(&String::from_utf8_lossy(&material)))
            .and_then(|material| {
                let (width, height, rgba) =
                    source.texture(&format!("{ICON_DIR}/{}", material.source))?;
                let (width, height, rgba) = if material.colors.len() == 4 {
                    icons::render_distance_field(&rgba, width, height, &material.colors)
                } else {
                    (width, height, rgba)
                };
                encode_png(width, height, &rgba)
            });
        match png {
            Some(png) => out.images.push((icon_image_name(kind.name()), png)),
            None => out.missing.push(kind.name()),
        }
    }
    out
}

/// Company logos: a point for every company site whose logo could be read, and
/// the logos themselves as PNG, by company name.
#[derive(Default)]
struct Logos {
    points: Vec<Poi>,
    images: Vec<(String, Vec<u8>)>,
    /// Companies (distinct tokens) with no readable logo.
    without_logo: usize,
    /// The names of the first few of them, for the console.
    missing_examples: Vec<String>,
}

impl Logos {
    /// Drops pictures no point uses (after `--bounds` cut points away).
    fn keep_used_images(&mut self) {
        let used: std::collections::HashSet<&str> =
            self.points.iter().map(|p| p.kind.as_str()).collect();
        self.images.retain(|(name, _)| used.contains(name.as_str()));
    }
}

/// The folder of the game's small company logos, by company name.
const LOGO_DIR: &str = "material/ui/company/small";

/// The texture a logo material names: `source : "batisse.tobj"` in
/// `material/ui/company/small/batisse_base.mat`. Several companies of one group
/// share a picture this way. `None` if the material names none or names a path
/// that leaves the logo folder.
fn material_texture(material: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(material).ok()?;
    let line = text.lines().map(str::trim).find(|l| {
        l.strip_prefix("source")
            .is_some_and(|r| r.trim_start().starts_with(':'))
    })?;
    let source = line.split('"').nth(1)?.trim().trim_start_matches('/');
    let safe = !source.is_empty()
        && source.ends_with(".tobj")
        && !source
            .split('/')
            .any(|part| part.is_empty() || part == "..")
        && source
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/'));
    safe.then(|| format!("{LOGO_DIR}/{source}"))
}

/// Where logos are read from: the mounted game files, or a stand-in in tests.
trait LogoSource {
    /// The bytes of the file at `path`.
    fn file(&mut self, path: &str) -> Option<Vec<u8>>;
    /// The width, height and RGBA pixels of the texture at `path`.
    fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)>;
}

impl LogoSource for scs_vfs::Vfs {
    fn file(&mut self, path: &str) -> Option<Vec<u8>> {
        self.read(path).ok()
    }

    fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)> {
        self.read_texture(path)
            .ok()
            .map(|t| (t.width, t.height, t.rgba))
    }
}

/// A logo at every company site, from zoom 12. The source gives the files and
/// textures. The logo is the texture the company's material names, or
/// `<name>.tobj` when there is no material. A company whose logo is missing or
/// cannot be read is counted and left out. Sorted by name, so the same input
/// gives the same package.
fn collect_logos(
    sites: impl Iterator<Item = (u64, [f32; 3])>,
    source: &mut impl LogoSource,
) -> Logos {
    const FIRST_ZOOM: u8 = 12;
    let mut by_company: std::collections::BTreeMap<String, Vec<[f64; 2]>> = Default::default();
    for (token, position) in sites {
        let (x, z) = (f64::from(position[0]), f64::from(position[2]));
        if x.is_finite() && z.is_finite() {
            by_company
                .entry(scs_map::token_to_string(token))
                .or_default()
                .push([x, z]);
        }
    }
    let mut out = Logos::default();
    for (name, positions) in by_company {
        let texture = source
            .file(&format!("{LOGO_DIR}/{name}.mat"))
            .and_then(|material| material_texture(&material))
            .unwrap_or_else(|| format!("{LOGO_DIR}/{name}.tobj"));
        let png = source
            .texture(&texture)
            .and_then(|(width, height, rgba)| encode_png(width, height, &rgba));
        let Some(png) = png else {
            out.without_logo += 1;
            if out.missing_examples.len() < 12 {
                out.missing_examples.push(name);
            }
            continue;
        };
        out.points.extend(positions.into_iter().map(|position| Poi {
            position,
            kind: name.clone(),
            name: String::new(),
            min_zoom: FIRST_ZOOM,
        }));
        out.images.push((name, png));
    }
    out
}

/// The pictures drawn like road shields: the road overlay items by their own
/// token, and the ferry and train terminals as `port_overlay` and `train_ico`
/// (the game keeps those two with the shields), at the terminal's node.
fn road_overlay_icons(sectors: &Sectors) -> Vec<(u64, [f32; 3])> {
    let mut out: Vec<(u64, [f32; 3])> = sectors
        .overlays
        .iter()
        .filter(|o| o.kind == scs_map::OVERLAY_ROAD)
        .map(|o| (o.token, o.position))
        .collect();
    let port = scs_map::string_to_token("port_overlay");
    let train = scs_map::string_to_token("train_ico");
    for ferry in &sectors.ferries {
        let Some(token) = (if ferry.train { train } else { port }) else {
            continue;
        };
        let position = sectors.nodes.get(&ferry.node).map_or(ferry.position, |n| {
            [
                n.position[0] as f32,
                n.position[1] as f32,
                n.position[2] as f32,
            ]
        });
        out.push((token, position));
    }
    out
}

/// The folder of the game's road shield pictures (`road_<token>.mat`).
const SHIELD_DIR: &str = "material/ui/map/road";

/// A road shield (the number of a road) at every road overlay item, from zoom
/// 12, as a point of the `logos` layer. The picture is the one the item's token
/// names: `material/ui/map/road/road_<token>.mat` and the texture it names. An
/// item with no token is not a shield; a token with no readable picture is
/// counted in `without_logo` and left out. Image names start with `road-`
/// (company names cannot hold a hyphen), so they never collide with a logo.
fn collect_shields(
    items: impl Iterator<Item = (u64, [f32; 3])>,
    source: &mut impl LogoSource,
) -> Logos {
    const FIRST_ZOOM: u8 = 12;
    let mut by_token: std::collections::BTreeMap<String, Vec<[f64; 2]>> = Default::default();
    for (token, position) in items {
        let name = scs_map::token_to_string(token);
        let (x, z) = (f64::from(position[0]), f64::from(position[2]));
        if !name.is_empty() && x.is_finite() && z.is_finite() {
            by_token.entry(name).or_default().push([x, z]);
        }
    }
    let mut out = Logos::default();
    for (name, positions) in by_token {
        let png = source
            .file(&format!("{SHIELD_DIR}/road_{name}.mat"))
            .and_then(|material| icons::parse_material(&String::from_utf8_lossy(&material)))
            .and_then(|material| source.texture(&format!("{SHIELD_DIR}/{}", material.source)))
            .and_then(|(width, height, rgba)| encode_png(width, height, &rgba));
        let Some(png) = png else {
            out.without_logo += 1;
            if out.missing_examples.len() < 12 {
                out.missing_examples.push(name);
            }
            continue;
        };
        let image = format!("road-{name}");
        out.points.extend(positions.into_iter().map(|position| Poi {
            position,
            kind: image.clone(),
            name: String::new(),
            min_zoom: FIRST_ZOOM,
        }));
        out.images.push((image, png));
    }
    out
}

/// One label per city: the city items of a city (there are several, one per
/// part of it) become a point at their mean position. The rank and the first
/// zoom come from the population: 1 from 500,000 (zoom 6), 2 from 150,000
/// (zoom 8), 3 from 50,000 (zoom 10), 4 for the rest and for a city whose
/// definition gives none (zoom 11). Cities with no definition get no label;
/// the second value counts those cities (distinct tokens). Sorted by token, so
/// the same input gives the same package.
fn city_places(
    items: impl Iterator<Item = (u64, [f32; 3])>,
    defs: &std::collections::HashMap<u64, scs_map::CityDef>,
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
            name: def.name.clone(),
            rank,
            min_zoom,
        });
    }
    (places, unnamed)
}

/// The land of the map: the coast of the picture the game
/// draws under its map, else what the roads imply.
fn build_land(
    mode: CoastMode,
    lines: &[Line],
    routes: &[Route],
    backdrop: Option<&Result<GameBackdrop, String>>,
) -> Result<Option<Land>, String> {
    let settings = LandSettings::default();
    if mode == CoastMode::Roads {
        println!("coast: from the roads");
    } else {
        match backdrop_land(lines, backdrop, &settings) {
            Ok(land) => return Ok(Some(land)),
            Err(why) if mode == CoastMode::Background => {
                return Err(format!("--coast background: {why}"));
            }
            Err(why) => println!("coast: from the roads (the game's picture: {why})"),
        }
    }
    let ferries: Vec<Vec<[f64; 2]>> = routes
        .iter()
        .filter(|r| r.kind == "ferry")
        .map(|r| r.points.clone())
        .collect();
    Ok(Land::from_lines(lines, &ferries, &settings))
}

/// The land from the picture the game draws under its map, or why
/// that cannot be: there is no picture of a kind that is read, or the roads do
/// not sit on it.
fn backdrop_land(
    lines: &[Line],
    backdrop: Option<&Result<GameBackdrop, String>>,
    settings: &LandSettings,
) -> Result<Land, String> {
    let GameBackdrop {
        picture,
        editor_scale,
    } = match backdrop {
        Some(Ok(backdrop)) => backdrop,
        Some(Err(why)) => return Err(why.clone()),
        None => return Err("it was not read".to_owned()),
    };
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for point in lines.iter().flat_map(|l| [l.a, l.b]) {
        if point.iter().all(|v| v.is_finite()) {
            for axis in 0..2 {
                lo[axis] = lo[axis].min(point[axis]);
                hi[axis] = hi[axis].max(point[axis]);
            }
        }
    }
    // The land is all of the picture, as far as the game draws it.
    let mut window = picture
        .window(lo, hi, 1.0e7)
        .ok_or("the roads are not on the picture")?;
    let points: Vec<[f64; 2]> = lines.iter().map(|l| l.a).collect();
    let mut shift = [0.0; 2];
    let mut settings = *settings;
    if *editor_scale {
        // The picture was made for these coordinates. Roads over water should
        // stay bridges instead of growing new strips of land.
        settings.geo_reach = 0.0;
    } else {
        shift = window.align(&points).shift_m;
        // A landmass the game draws at another scale (Britain) gets its own place.
        for landmass in window.fit_landmasses(&road_networks(lines)) {
            println!(
                "coast: a landmass round ({:.0}, {:.0}) of {} road points ({} px of land) drawn {:.2} times larger, turned {:.1} degrees and moved {:.1} km east, {:.1} km south; its roads on land: {:.1} percent, from {:.1}",
                landmass.centre[0],
                landmass.centre[1],
                landmass.road_points,
                landmass.land_pixels,
                landmass.scale,
                landmass.turn_deg,
                landmass.moved_m[0] / 1000.0,
                landmass.moved_m[1] / 1000.0,
                landmass.on_land_after * 100.0,
                landmass.on_land_before * 100.0
            );
        }
    }
    let on_land = window.on_land(&points);
    if on_land < 0.9 {
        return Err(format!(
            "only {:.0} percent of the road points are on its land",
            on_land * 100.0
        ));
    }
    let (land, fit) = Land::from_backdrop(lines, &window, &settings)
        .ok_or("the roads do not make a grid of land")?;
    println!(
        "coast: the game's picture ({} x {} px, {:.1} percent land), shifted {:.0} m east and {:.0} m south; {:.1} percent of the road points on its land; {} of {} road cells are off it, the farthest 5 percent by {:.1} km or more",
        picture.size().0,
        picture.size().1,
        window.land_share() * 100.0,
        shift[0],
        shift[1],
        on_land * 100.0,
        fit.off_land_cells,
        fit.road_cells,
        fit.off_land_p95_m / 1000.0
    );
    Ok(land)
}

/// The picture the game draws under its map and where the definitions put it.
struct GameBackdrop {
    picture: Backdrop,
    editor_scale: bool,
}

fn game_backdrop(vfs: &mut scs_vfs::Vfs) -> Result<GameBackdrop, String> {
    let text = |vfs: &mut scs_vfs::Vfs, path: &str| -> Result<String, String> {
        let bytes = vfs
            .read(path)
            .map_err(|e| format!("{path} cannot be read: {e}"))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    };
    // Some mods put these in an included file. Prefer direct definitions so a
    // lower-priority include cannot override a mod's complete map_data.sii.
    let ui_map = format!(
        "{}\n{}",
        text(vfs, "def/map_data.sii")?,
        text(vfs, "def/map_data/ui_map.sui").unwrap_or_default()
    );
    let center = definition_pair(&ui_map, "ui_map_center")?;
    let size_km = definition_pair(&ui_map, "ui_map_size")?;
    let size_m = size_km.map(|km| km * 1000.0);
    let editor_scale = map_camera_matches(&ui_map, center, size_m);
    let placement = if editor_scale {
        Placement { center, size_m }
    } else {
        let climate = text(vfs, "def/climate.sii")?;
        Placement::from_world(center, size_km, definition_pair(&climate, "map_factor")?)
    };
    let picture = match backdrop_from_tiles(vfs, placement) {
        Ok(backdrop) => Ok(backdrop),
        Err(tiles) => backdrop_texture(vfs, "material/ui/map/map.tobj", placement)
            .map_err(|file| format!("{tiles}; as one file, {file}")),
    }?;
    let picture = if editor_scale {
        picture.with_border_sea()?
    } else {
        picture
    };
    Ok(GameBackdrop {
        picture,
        editor_scale,
    })
}

/// A standalone map can give the image's exact edges as camera limits, as
/// Grand Utopia does. In this case its size is in editor kilometers, even if
/// the base game's climate definition is still present.
fn map_camera_matches(ui_map: &str, center: [f64; 2], size_m: [f64; 2]) -> bool {
    let (Ok(min), Ok(max)) = (
        definition_pair(ui_map, "ui_map_camera_min"),
        definition_pair(ui_map, "ui_map_camera_max"),
    ) else {
        return false;
    };
    (0..2).all(|axis| {
        let half = size_m[axis] / 2.0;
        half > 0.0
            && min[axis] < max[axis]
            && (min[axis] - (center[axis] - half)).abs() <= 1.0
            && (max[axis] - (center[axis] + half)).abs() <= 1.0
    })
}

/// The four tiles `map0` to `map3`, numbered down the first column and then the second.
fn backdrop_from_tiles(vfs: &mut scs_vfs::Vfs, placement: Placement) -> Result<Backdrop, String> {
    let tile =
        |vfs: &mut _, n| backdrop_texture(vfs, &format!("material/ui/map/map{n}.tobj"), placement);
    Backdrop::from_tiles(
        [tile(vfs, 0)?, tile(vfs, 1)?, tile(vfs, 2)?, tile(vfs, 3)?],
        placement,
    )
}

/// An archive texture or, for a plain `.tobj` file, the DDS file it names.
fn backdrop_texture(
    vfs: &mut scs_vfs::Vfs,
    path: &str,
    placement: Placement,
) -> Result<Backdrop, String> {
    if let Ok(tobj) = vfs.read(path) {
        let path = texture_path(&tobj).ok_or_else(|| format!("{path} names no texture"))?;
        let file = vfs
            .read(&path)
            .map_err(|e| format!("{path} cannot be read: {e}"))?;
        return Backdrop::from_dds(file, placement).map_err(|e| format!("{path}: {e}"));
    }
    let texture = vfs
        .read_large_texture(path, 64 << 20)
        .map_err(|e| format!("{path}: {e}"))?;
    Backdrop::from_rgba(
        texture.width as usize,
        texture.height as usize,
        texture.rgba,
        placement,
    )
}

/// The two numbers of the first line `key: (a, b)` of a definition file; text after
/// `//` or `#` on a line is a comment.
fn definition_pair(text: &str, key: &str) -> Result<[f64; 2], String> {
    text.lines()
        .map(|l| {
            l.split(['#'])
                .next()
                .unwrap_or("")
                .split("//")
                .next()
                .unwrap_or("")
                .trim()
        })
        .filter_map(|l| l.strip_prefix(key))
        .filter_map(|rest| rest.trim_start().strip_prefix(':'))
        .find_map(|rest| {
            let inside = rest.trim().strip_prefix('(')?.split(')').next()?;
            let mut numbers = inside.split(',').map(|v| v.trim().parse::<f64>().ok());
            Some([numbers.next()??, numbers.next()??])
        })
        .ok_or_else(|| format!("{key} is not in the definitions"))
}

/// The path of the `.dds` a `.tobj` names (the game keeps it as plain text).
fn texture_path(tobj: &[u8]) -> Option<String> {
    let end = tobj
        .windows(4)
        .position(|w| w.eq_ignore_ascii_case(b".dds"))?
        + 4;
    let start = tobj[..end]
        .iter()
        .rposition(|b| !(b.is_ascii_graphic()))
        .map_or(0, |at| at + 1);
    let path = std::str::from_utf8(&tobj[start..end]).ok()?;
    path.starts_with('/').then(|| path.to_owned())
}

fn warnings(skipped: &Skipped, bounded: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut note = |count: usize, what: &str| {
        if count > 0 {
            out.push(format!("{count} {what}"));
        }
    };
    note(skipped.sectors, "sectors could not be read and are missing");
    note(
        skipped.roads_without_look,
        "roads have no known look and are not drawn",
    );
    note(
        skipped.roads_without_lanes,
        "roads have no traffic lanes and are not drawn",
    );
    note(
        skipped.roads_without_nodes,
        "roads have a missing node and are not drawn",
    );
    note(
        skipped.prefabs_without_descriptor,
        "prefabs have no descriptor and are not drawn",
    );
    note(
        skipped.prefabs_without_nodes,
        "prefabs could not be placed and are not drawn",
    );
    note(
        skipped.map_areas_without_nodes,
        "map areas have a missing node and are not drawn",
    );
    note(
        skipped.cities_without_name,
        "cities have no known name and get no label",
    );
    note(
        skipped.shields_without_picture,
        "road shield kinds have no readable picture and are not drawn",
    );
    note(
        skipped.icons_without_picture,
        "facility kinds have no readable icon and are drawn without one",
    );
    if skipped.companies_without_logo > 0 {
        out.push(format!(
            "{} companies have no readable logo and get none (for example {})",
            skipped.companies_without_logo,
            skipped.logo_examples.join(", ")
        ));
    }
    if bounded {
        out.push("only a part of the map was built (--bounds)".to_owned());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: [f64; 2], b: [f64; 2]) -> Line {
        Line {
            a,
            b,
            class: RoadClass::Local,
            secret: false,
        }
    }

    #[test]
    fn bounds_need_four_numbers_with_min_below_max() {
        assert_eq!(
            parse_bounds("-15500, -6500,-11500,-3500").unwrap(),
            [-15500.0, -6500.0, -11500.0, -3500.0]
        );
        for bad in [
            "",
            "1,2,3",
            "1,2,3,4,5",
            "a,b,c,d",
            "5,0,1,10",
            "0,5,10,1",
            "0,0,0,1",
            "0,0,inf,1",
            "0,0,NaN,1",
        ] {
            assert!(parse_bounds(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[test]
    fn the_mercator_extent_holds_every_line_in_a_multiple_of_1024_meters() {
        let lines = [
            line([-500.0, -300.0], [1500.0, 100.0]),
            line([0.0, 0.0], [10.0, 2900.0]),
        ];
        let p = fit_mercator(&lines, &[], None).unwrap();
        // 64 m margin: origin (-564, -364); the far corner needs 2064 m, then 3264 m: 4 x 1024.
        assert_eq!((p.origin_x, p.origin_z), (-564.0, -364.0));
        assert_eq!(p.span, 4096.0);
        for l in &lines {
            for q in [l.a, l.b] {
                assert!(p.contains(q[0], q[1]), "{q:?} is outside the extent");
            }
        }
        // Not rounded up to a power of two.
        let wide = fit_mercator(&[line([0.0, 0.0], [3000.0, 10.0])], &[], None).unwrap();
        assert_eq!(wide.span, 4096.0);
        let wider = fit_mercator(&[line([0.0, 0.0], [5000.0, 10.0])], &[], None).unwrap();
        assert_eq!(wider.span, 6144.0);
        assert_eq!(
            fit_mercator(&[line([0.0, 0.0], [10.0, 10.0])], &[], None)
                .unwrap()
                .span,
            1024.0
        );
    }

    #[test]
    fn a_city_is_one_label_at_the_mean_of_its_items_ranked_by_population() {
        let def = |name: &str, population| scs_map::CityDef {
            id: name.to_lowercase(),
            token: scs_map::string_to_token(&name.to_lowercase()).unwrap(),
            name: name.to_owned(),
            population,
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
        let (places, unnamed) = city_places(items.into_iter(), &defs);
        assert_eq!(unnamed, 1, "one city, not two items");
        let by_name = |n: &str| places.iter().find(|p| p.name == n).unwrap();
        assert_eq!(places.len(), 4);
        assert_eq!(by_name("Berlin").position, [50.0, 100.0]);
        assert_eq!((by_name("Berlin").rank, by_name("Berlin").min_zoom), (1, 6));
        assert_eq!((by_name("Kiel").rank, by_name("Kiel").min_zoom), (2, 8));
        assert_eq!((by_name("Dorf").rank, by_name("Dorf").min_zoom), (4, 11));
        assert_eq!((by_name("Quiet").rank, by_name("Quiet").min_zoom), (4, 11));
    }

    /// A source holding the icon materials of two kinds: gas as a distance
    /// field (green shape, white shape), parking as a plain texture; no others.
    struct IconFiles;

    impl LogoSource for IconFiles {
        fn file(&mut self, path: &str) -> Option<Vec<u8>> {
            match path {
                "material/ui/map/gas_ico.mat" => Some(
                    b"effect : \"ui.sdf.rfx\" {\n\taux[0] : { 1.0, 1.0, 2.0, 0.0 }\n\taux[1] : { 0.0, 1.0, 0.0, 1.0 }\n\taux[2] : { 1.0, 1.0, 1.0, 1.0 }\n\taux[3] : { 0.0, 0.0, 0.0, 0.0 }\n\taux[4] : { 0.0, 0.0, 0.0, 0.0 }\n\ttexture : \"texture\" {\n\t\tsource : \"gas_ico.tobj\"\n\t}\n}\n"
                        .to_vec(),
                ),
                "material/ui/map/parking_ico.mat" => Some(
                    b"effect : \"ui.rfx\" {\n\ttexture : \"texture\" {\n\t\tsource : \"parking_ico.tobj\"\n\t}\n}\n"
                        .to_vec(),
                ),
                _ => None,
            }
        }

        fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)> {
            match path {
                // One pixel deep inside the green shape only.
                "material/ui/map/gas_ico.tobj" => Some((1, 1, vec![255, 0, 0, 0])),
                "material/ui/map/parking_ico.tobj" => Some((1, 1, vec![10, 20, 30, 255])),
                _ => None,
            }
        }
    }

    #[test]
    fn facilities_become_icons_and_each_kind_in_use_gets_its_picture() {
        let poi = |kind: &str| Poi {
            position: [0.0, 0.0],
            kind: kind.to_owned(),
            name: String::new(),
            min_zoom: 11,
        };
        // Gas and parking are readable, weigh has no material, dealer is not in use.
        let pois = [poi("gas"), poi("gas"), poi("parking"), poi("weigh")];
        let icons = collect_facility_icons(&pois, &mut IconFiles);
        let names: Vec<_> = icons.images.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["facility-gas", "facility-parking"]);
        assert_eq!(icons.missing, ["weigh"]);
        assert!(icons.images[0].1.starts_with(&[0x89, b'P', b'N', b'G']));
        // After a cut leaves only parking, only its picture stays.
        let mut icons = icons;
        icons.keep_used(&[poi("parking")]);
        assert_eq!(icons.images.len(), 1);
        assert_eq!(icons.images[0].0, "facility-parking");
    }

    /// A source with the shield `a_a1` (plain material, 1x1 texture) only.
    struct ShieldFiles;

    impl LogoSource for ShieldFiles {
        fn file(&mut self, path: &str) -> Option<Vec<u8>> {
            (path == "material/ui/map/road/road_a_a1.mat").then(|| {
                b"effect : \"ui.rfx\" {\n\ttexture : \"texture\" {\n\t\tsource : \"road_a_a1.tobj\"\n\t}\n}\n".to_vec()
            })
        }

        fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)> {
            (path == "material/ui/map/road/road_a_a1.tobj").then(|| (1, 1, vec![1, 2, 3, 255]))
        }
    }

    #[test]
    fn ferry_and_train_terminals_are_drawn_like_shields_at_their_nodes() {
        use scs_world::PlacedFerry;
        let mut sectors = Sectors::default();
        sectors.nodes.insert(
            7,
            scs_map::Node {
                uid: 7,
                position: [10.0, 0.0, 20.0],
                rotation: [1.0, 0.0, 0.0, 0.0],
                flags: 0,
            },
        );
        let ferry = |train, node| PlacedFerry {
            port: 0,
            train,
            node,
            position: [1.0, 2.0, 3.0],
        };
        sectors.ferries = vec![ferry(false, 7), ferry(true, 99)];
        let icons = road_overlay_icons(&sectors);
        let port = scs_map::string_to_token("port_overlay").unwrap();
        let train = scs_map::string_to_token("train_ico").unwrap();
        // The known node wins; an unknown one falls back to the item's position.
        assert_eq!(icons, [(port, [10.0, 0.0, 20.0]), (train, [1.0, 2.0, 3.0])]);
    }

    #[test]
    fn a_road_shield_is_drawn_at_every_item_that_names_it() {
        let token = scs_map::string_to_token;
        let items = [
            (token("a_a1").unwrap(), [1.0_f32, 0.0, 2.0]),
            (token("a_a1").unwrap(), [3.0, 0.0, 4.0]),
            (token("a_b9").unwrap(), [5.0, 0.0, 6.0]), // no picture
            (0, [7.0, 0.0, 8.0]),                      // no token: not a shield
        ];
        let shields = collect_shields(items.into_iter(), &mut ShieldFiles);
        assert_eq!(shields.without_logo, 1);
        assert_eq!(shields.missing_examples, ["a_b9"]);
        assert_eq!(shields.images.len(), 1);
        assert_eq!(shields.images[0].0, "road-a_a1");
        let at: Vec<_> = shields
            .points
            .iter()
            .map(|p| (p.kind.as_str(), p.position))
            .collect();
        assert_eq!(at, [("road-a_a1", [1.0, 2.0]), ("road-a_a1", [3.0, 4.0])]);
    }

    #[test]
    fn a_logo_goes_to_every_site_of_its_company_and_missing_ones_are_counted() {
        let token = scs_map::string_to_token;
        let sites = [
            (token("itcc").unwrap(), [1.0, 0.0, 2.0]),
            (token("itcc").unwrap(), [5.0, 0.0, 6.0]),
            (token("nologo").unwrap(), [9.0, 0.0, 9.0]),
            (token("itcc").unwrap(), [f32::NAN, 0.0, 0.0]),
        ];
        let mut source = Files::default();
        let logos = collect_logos(sites.into_iter(), &mut source);
        assert_eq!(
            source.textures_asked,
            [
                "material/ui/company/small/itcc.tobj",
                "material/ui/company/small/nologo.tobj"
            ]
        );
        assert_eq!(logos.without_logo, 1);
        assert_eq!(logos.missing_examples, ["nologo"]);
        assert_eq!(logos.images.len(), 1);
        assert_eq!(logos.images[0].0, "itcc");
        assert!(logos.images[0].1.starts_with(&[0x89, b'P', b'N', b'G']));
        let at: Vec<_> = logos
            .points
            .iter()
            .map(|p| (p.kind.as_str(), p.position))
            .collect();
        assert_eq!(at, [("itcc", [1.0, 2.0]), ("itcc", [5.0, 6.0])]);
        // A texture of the wrong size for its bytes is a missing logo.
        let mut wrong = Files {
            texture: (2, 2, vec![0; 4]),
            ..Files::default()
        };
        let bad = collect_logos(
            [(token("itcc").unwrap(), [0.0, 0.0, 0.0])].into_iter(),
            &mut wrong,
        );
        assert_eq!((bad.points.len(), bad.without_logo), (0, 1));
    }

    /// A stand-in for the game files: textures named `*/itcc.tobj`, `*/batisse.tobj`
    /// exist, and one material is given.
    struct Files {
        material: Option<Vec<u8>>,
        texture: (u32, u32, Vec<u8>),
        textures_asked: Vec<String>,
    }

    impl Default for Files {
        fn default() -> Self {
            Self {
                material: None,
                texture: (1, 1, vec![1, 2, 3, 4]),
                textures_asked: Vec::new(),
            }
        }
    }

    impl LogoSource for Files {
        fn file(&mut self, path: &str) -> Option<Vec<u8>> {
            assert!(path.ends_with(".mat"), "{path}");
            self.material.clone()
        }

        fn texture(&mut self, path: &str) -> Option<(u32, u32, Vec<u8>)> {
            self.textures_asked.push(path.to_owned());
            (path.ends_with("/itcc.tobj") || path.ends_with("/batisse.tobj"))
                .then(|| self.texture.clone())
        }
    }

    #[test]
    fn a_logo_material_names_the_texture_a_group_of_companies_share() {
        let token = scs_map::string_to_token;
        let material = b"effect : \"ui.rfx\" {\n\ttexture : \"texture\" {\n\t\tsource : \"batisse.tobj\"\n\t\tu_address : clamp\n\t}\n}\n";
        assert_eq!(
            material_texture(material).as_deref(),
            Some("material/ui/company/small/batisse.tobj")
        );
        let mut source = Files {
            material: Some(material.to_vec()),
            ..Files::default()
        };
        let logos = collect_logos(
            [(token("batisse_base").unwrap(), [1.0, 0.0, 2.0])].into_iter(),
            &mut source,
        );
        assert_eq!(
            source.textures_asked,
            ["material/ui/company/small/batisse.tobj"]
        );
        // The picture is stored under the company's own name.
        assert_eq!(logos.images[0].0, "batisse_base");
        // Names that leave the folder, or are not textures, are not followed.
        for bad in [
            "source : \"../../x.tobj\"",
            "source : \"a//b.tobj\"",
            "source : \"a b.tobj\"",
            "source : \"x.dds\"",
            "source : \"\"",
            "texture : \"x.tobj\"",
            "",
        ] {
            assert_eq!(material_texture(bad.as_bytes()), None, "{bad}");
        }
        assert_eq!(material_texture(&[0xff, 0xfe]), None);
    }

    #[test]
    fn warnings_name_only_what_was_left_out() {
        assert!(warnings(&Skipped::default(), false).is_empty());
        let skipped = Skipped {
            roads_without_look: 3,
            prefabs_without_nodes: 1,
            ..Skipped::default()
        };
        let w = warnings(&skipped, true);
        assert_eq!(w.len(), 3);
        assert!(w[0].starts_with("3 roads have no known look"));
        assert!(w[2].contains("--bounds"));
    }
}

#[cfg(test)]
mod backdrop_tests {
    use super::*;

    #[test]
    fn the_numbers_of_a_definition_are_read_past_comments_and_spacing() {
        let text = "\t// map_factor: (1, 2)\n\tui_map_size:\t(5308.2, 5200.0)\t# in km\n\tui_map_center :(-13500.0,-4950.0) // editor\n\tmap_factor: (-1.71570875e-4, 1.729241463e-4)\n";
        assert_eq!(
            definition_pair(text, "ui_map_size").unwrap(),
            [5308.2, 5200.0]
        );
        assert_eq!(
            definition_pair(text, "ui_map_center").unwrap(),
            [-13500.0, -4950.0]
        );
        assert_eq!(
            definition_pair(text, "map_factor").unwrap(),
            [-1.71570875e-4, 1.729241463e-4]
        );
        assert!(definition_pair(text, "map_origin").is_err());
        assert!(definition_pair("ui_map_size: (1, x)", "ui_map_size").is_err());
        assert!(definition_pair("ui_map_size: 5", "ui_map_size").is_err());
    }

    #[test]
    fn editor_scale_requires_both_camera_edges_to_match_the_picture() {
        let ui_map = "ui_map_camera_min: (2000, -15000)\nui_map_camera_max: (10000, 5000)\n";
        assert!(map_camera_matches(
            ui_map,
            [6000.0, -5000.0],
            [8000.0, 20_000.0]
        ));
        assert!(!map_camera_matches(
            ui_map,
            [6000.0, -5000.0],
            [8000.0, 21_000.0]
        ));
        assert!(!map_camera_matches(
            ui_map,
            [6000.0, -6000.0],
            [8000.0, 20_000.0]
        ));
        assert!(!map_camera_matches(
            "",
            [6000.0, -5000.0],
            [8000.0, 20_000.0]
        ));
    }

    #[test]
    fn a_tobj_names_its_texture() {
        let mut tobj = vec![
            0x01, 0x0a, 0xb1, 0x70, 0, 0, 0, 0, 0x18, 0, 0, 0, 0, 0, 0, 0,
        ];
        tobj.extend(b"/material/ui/map/map.dds");
        assert_eq!(
            texture_path(&tobj).as_deref(),
            Some("/material/ui/map/map.dds")
        );
        assert_eq!(texture_path(b"nothing here"), None);
        assert_eq!(texture_path(b"\x01material/ui/map/map.dds"), None);
    }
}
