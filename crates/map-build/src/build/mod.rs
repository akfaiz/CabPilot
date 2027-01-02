//! `map-build build`: from the game's files to a vector tile package.

mod borders;
mod buildings;
mod coast;
mod collect;
mod cut_off;
mod far_water;
mod ferries;
mod flood;
mod headlands;
mod heights;
mod levels;
mod options;
mod package;
mod pictures;
mod relief;
mod report;
mod shore;
mod water;

use crate::route;
use crate::tell;
use borders::{Course, borders_by_roads, courses};
use buildings::collect_buildings;
use cabpilot_protocol::builder::{BuilderEvent, MapPart};
use coast::{built_ground, game_backdrop};
use collect::{
    city_places, collect_lines, collect_pois, collect_routes, collect_traffic, country_places,
    road_countries,
};
use heights::Heights;
use map_tiles::Box2;
use options::{CoastMode, Options, parse};
use package::{Drawing, MapLand, bounding_box, run_vector};
use pictures::{
    GamePictures, collect_facility_icons, collect_logos, collect_shields, road_overlay_icons,
};
use relief::Relief;
use scs_map::SurfaceGrid;
use scs_world::{
    Library, Sectors, elevation_points, external_maps, ground_near, mounting, road_heights,
    water_grids,
};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

/// Zoom range of a package unless `--min-zoom` / `--max-zoom` say otherwise
/// (a tile at zoom 14 is about 2.4 km wide, one unit about 0.6 m).
const DEFAULT_VECTOR_ZOOMS: (u8, u8) = (6, 14);

/// The first zoom of a map that goes on to the whole world: a phone held upright
/// shows about 1,600 km of the map's plane at zoom 4, and the world is about 1,340.
const WORLD_MIN_ZOOM: u8 = 4;

/// How far apart the points are, in meters, that tell where a road lies on ground.
const ROAD_STEP_M: f64 = 20.0;

/// Says which mod is the cause of `error`, if it is about a file of one, and gives the error back.
fn blame_mod(mounted: &mounting::Mounted, error: String) -> String {
    if let Some(name) = mounted.mod_at_fault(&error) {
        println!("the mod {name} has a file that cannot be used");
        tell(&BuilderEvent::ModAtFault { name: name.into() });
    }
    error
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
    let missing = mounted.active.iter().flat_map(|a| &a.missing_mods);
    for name in missing {
        println!("  left out, not installed: {name}");
    }
    let outdated = mounted.active.iter().flat_map(|a| &a.outdated_mods);
    for name in outdated.clone() {
        println!("  left out, no package for this version of the game: {name}");
    }
    let unusable = outdated.chain(mounted.unreadable.iter().map(|m| &m.0));
    let unusable: Vec<String> = unusable.cloned().collect();
    for (name, why) in &mounted.unreadable {
        println!("  left out, cannot be read: {name}: {why}");
    }
    tell(&BuilderEvent::Mounted);
    let library = Library::load(&mut mounted.vfs).map_err(|e| blame_mod(&mounted, e))?;
    println!("library loaded");
    tell(&BuilderEvent::LibraryLoaded);
    let water_materials = &library.water_materials;
    let mut sectors = Sectors::load_with_water(&mut mounted.vfs, &options.dir, water_materials)
        .map_err(|e| blame_mod(&mounted, e))?;
    println!(
        "{} sectors read ({} skipped), {} roads, {} prefabs",
        sectors.parsed,
        sectors.skipped,
        sectors.roads.len(),
        sectors.prefabs.len()
    );
    // A map apart is one place with a name of its own, not a country.
    let countries_with_roads = road_countries(&sectors);
    let apart = join_maps_apart(
        &mut mounted.vfs,
        &options.module,
        water_materials,
        &mut sectors,
    );
    tell(&BuilderEvent::SectorsRead);

    let (mut lines, mut fades, mut areas, pieces, mut skipped) = collect_lines(&library, &sectors);
    skipped.sectors = sectors.skipped;
    skipped.mods = unusable;
    tell(&BuilderEvent::RoadsCollected);
    let (mut places, unnamed) = city_places(
        sectors.cities.iter().map(|c| (c.token, c.position)),
        &library.cities,
        &library.l10n,
    );
    skipped.cities_without_name = unnamed;
    let backdrop = matches!(options.coast, CoastMode::Auto | CoastMode::Background)
        .then(|| game_backdrop(&mut mounted.vfs, &options.module));
    let countries = country_places(
        &library.countries,
        &countries_with_roads,
        lines.iter().filter(|line| !is_apart(&apart, line.a)),
        &library.l10n,
    );
    println!(
        "{} countries named, {} with no road left out",
        countries.len(),
        library.countries.len() - countries.len()
    );
    places.extend(countries);
    let (mut buildings, over_roads) = collect_buildings(&library, &sectors, &pieces);
    drop(pieces);
    let mut routes = collect_routes(&library, &sectors);
    println!("{} ferry and train lines", routes.len());
    println!(
        "{} building footprints from {} models ({} building definitions, {} without readable geometry); left out {over_roads} over or under a road",
        buildings.len(),
        sectors.models.len(),
        library.buildings.len(),
        library.buildings_unreadable
    );
    let mut elevation = elevation_points(&sectors);
    println!("{} height points for the elevation bands", elevation.len());
    let mut water = if options.has(MapPart::Water) {
        water_grids(&library, &sectors)
    } else {
        Vec::new()
    };
    let roads = road_heights(&sectors, ROAD_STEP_M);
    let mut pois = collect_pois(&library, &sectors);
    let mut pictures = GamePictures::new(&mut mounted.vfs);
    let mut icons = collect_facility_icons(&pois, &mut pictures);
    skipped.icons_without_picture = icons.missing.len();
    let mut logos = collect_logos(
        sectors.companies.iter().map(|c| (c.token, c.position)),
        &mut pictures,
    );
    let shields = collect_shields(road_overlay_icons(&sectors).into_iter(), &mut pictures);
    skipped.shields_without_picture = shields.without_logo;
    println!(
        "{} road shields ({} pictures), {} kinds without a picture",
        shields.points.len(),
        shields.images.len(),
        shields.without_logo
    );
    logos.points.extend(shields.points);
    let traffic = collect_traffic(&library, &sectors);
    println!(
        "{} road works, level crossings, traffic lights and speed cameras",
        traffic.points.len()
    );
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
        fades.retain(|f| {
            let (lo, hi) = bounding_box(f.points.iter().copied());
            hi[0] >= x0 && lo[0] <= x1 && hi[1] >= z0 && lo[1] <= z1
        });
        water.retain(|w| {
            let (lo, hi) = bounding_box(w.corners.iter().copied());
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
    let others = external_maps(&mut mounted.vfs, &options.module);
    let vfs = &mut mounted.vfs;
    let channels = if options.has(MapPart::Water) {
        ferries::channels(&routes, &water)
    } else {
        Vec::new()
    };
    let wet: Vec<&SurfaceGrid> = water
        .iter()
        .chain(channels.iter().map(|c| &c.around))
        .collect();
    let courses = courses(&library, &sectors, &apart);
    let places_of_countries: Vec<_> = courses.iter().flat_map(Course::places).collect();
    // None of these needs another.
    let build_graph = || {
        let graph = write_route_graph(&options, &library, &sectors, &source_map_id);
        tell(&BuilderEvent::GraphBuilt);
        graph
    };
    let build_land = || {
        let backdrop = backdrop.as_ref();
        let land = MapLand::new(
            &options,
            &lines,
            &built_ground(&buildings, &areas),
            &routes,
            backdrop,
            &apart,
            &places_of_countries,
        );
        tell(&BuilderEvent::LandDrawn);
        land
    };
    let (graph, (land, ground)) = rayon::join(build_graph, || {
        rayon::join(build_land, || {
            let ground = read_ground(&wet, &elevation, &options, vfs, &others, &library, &sectors);
            tell(&BuilderEvent::GroundRead);
            ground
        })
    });
    graph?;
    let land = land?;
    let ground = ground.map_err(|e| blame_mod(&mounted, e))?;
    drop(backdrop);
    drop(mounted.vfs);
    let borders = borders_by_roads(land.borders(), &courses);
    // The drawing now owns everything it needs from the game. Free the parsed
    // world before allocating the grids and road chains for tiling.
    drop(sectors);
    drop(library);
    let (relief, heights) = ground;
    elevation = heights.points(&elevation);
    println!("{} height points with the ground", elevation.len());
    println!(
        "{} road lines ({total_lines} before --bounds), {} city labels, {} icons, {} company logos ({} pictures)",
        lines.len(),
        places.len(),
        pois.len(),
        logos.points.len(),
        logos.images.len()
    );
    tell(&BuilderEvent::LinesCollected);

    run_vector(
        &options,
        active,
        &Drawing {
            lines: &lines,
            fades: &fades,
            areas: &areas,
            places: &places,
            pois: &pois,
            buildings: &buildings,
            routes: &routes,
            elevation: &elevation,
            heights: &heights,
            water: &water,
            channels: &channels,
            relief: &relief,
            roads: &roads,
            land: &land,
            borders: &borders,
            icons: &icons.images,
            logos: &logos,
        },
        skipped,
        source_map_id,
        started,
    )
}

/// The ground of the map and of those `apart` from it, within the bounds if there are any:
/// that over the `water`, and the heights of all of it, if the map gets any.
fn read_ground(
    water: &[&SurfaceGrid],
    roads: &[[f64; 3]],
    options: &Options,
    vfs: &mut scs_vfs::Vfs,
    apart: &[String],
    library: &Library,
    sectors: &Sectors,
) -> Result<(Relief, Heights), String> {
    let at = Instant::now();
    let mut relief = Relief::under(water.iter().copied());
    let mut heights = Heights::default();
    let high = options.has(MapPart::Shading) || options.has(MapPart::Elevation);
    if water.is_empty() && !high {
        return Ok((relief, heights));
    }
    let near = |low: [f64; 3], high: [f64; 3]| {
        options.bounds.is_none_or(|[x0, z0, x1, z1]| {
            high[0] >= x0 && low[0] <= x1 && high[2] >= z0 && low[2] <= z1
        })
    };
    let bare = relief.part();
    let lay = |grounds: &mut dyn Iterator<Item = SurfaceGrid>| {
        let mut relief = bare.part();
        let mut heights = Heights::default();
        for ground in grounds {
            relief.cover(&ground);
            if high {
                heights.cover(&ground);
            }
        }
        (relief, heights)
    };
    let mut read = |dir| {
        let join = |(some_relief, some_heights)| {
            relief.join(some_relief);
            heights.join(some_heights);
        };
        ground_near(vfs, dir, library, sectors, &near, lay, join)
    };
    read(&options.dir)?;
    for dir in apart {
        if let Err(e) = read(dir) {
            println!("the ground of {dir} is left out: {e}");
        }
    }
    let sunk = heights.drop_sunk(roads);
    println!(
        "the ground read in {:.1} s; {sunk} cells of it left out, hidden under other ground",
        at.elapsed().as_secs_f64()
    );
    let (wet, over) = relief.blocks();
    println!(
        "ground over the water in {over} of its {wet} blocks{}; heights in {}{}",
        if relief.is_cut() {
            ", the rest left out as too many: water may be drawn over roads there"
        } else {
            ""
        },
        heights.blocks(),
        if heights.blocks() >= heights::BLOCKS_MOST {
            ", the most there may be"
        } else {
            ""
        }
    );
    Ok((relief, heights))
}

/// Adds the maps the game loads beside this one to `sectors` and gives the box round
/// each. One that cannot be read is left out: the map is whole without it.
fn join_maps_apart(
    vfs: &mut scs_vfs::Vfs,
    module: &str,
    water_materials: &HashSet<u64>,
    sectors: &mut Sectors,
) -> Vec<Box2> {
    let mut apart = Vec::new();
    for dir in external_maps(vfs, module) {
        match Sectors::load_with_water(vfs, &dir, water_materials) {
            Ok(other) => {
                println!(
                    "{dir}, a map apart: {} sectors read ({} skipped), {} roads, {} prefabs",
                    other.parsed,
                    other.skipped,
                    other.roads.len(),
                    other.prefabs.len()
                );
                apart.extend(other.bounds());
                sectors.join(other);
            }
            Err(why) => println!("a map apart is left out: {why}"),
        }
    }
    apart
}

/// Whether a place is on one of the maps apart from the world.
fn is_apart(apart: &[Box2], at: [f64; 2]) -> bool {
    apart
        .iter()
        .any(|(lo, hi)| (0..2).all(|k| lo[k] <= at[k] && at[k] <= hi[k]))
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
        "  {} ways through a prefab have a traffic light",
        stats.turns_with_lights
    );
    println!(
        "  {} ways through a junction or roundabout begin with more than one lane",
        stats.turns_with_lanes
    );
    println!(
        "  road speeds: {} roads at the game's limit for trucks in their country, {} at the speed of their class",
        stats.roads_with_limit, stats.roads_without_limit
    );
    println!(
        "  {} roads with only railway or tramway lanes are left out",
        stats.rails_skipped
    );
    println!(
        "  {} roads are closed to trucks and {} to buses",
        stats.roads_closed_to_trucks, stats.roads_closed_to_buses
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
        "  yards without lanes: {} with a way out by a gate",
        stats.yards
    );
    println!(
        "  companies: {}, {} of them reached by a gate of their yard",
        stats.companies, stats.companies_by_gate
    );
    println!("  coach stops: {}", stats.coach_stops);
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
