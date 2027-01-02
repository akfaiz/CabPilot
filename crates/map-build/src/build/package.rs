//! What is drawn, cut into tiles and written as a PMTiles package.

use super::coast::{GameBackdrop, build_land, home_box};
use super::ferries::Channel;
use super::heights::Heights;
use super::options::Options;
use super::pictures::Logos;
use super::relief::Relief;
use super::report::{Skipped, warnings};
use super::shore::Shape;
use super::water::{Ground, water_on_land};
use super::{DEFAULT_VECTOR_ZOOMS, WORLD_MIN_ZOOM, confirm_source, is_apart};
use crate::tell;
use cabpilot_protocol::builder::{BuilderEvent, MapPart};
use map_tiles::{
    Area, Border, Box2, Building, Built, Fade, Fingerprint, HEIGHTS_MIN_ZOOM, Hills, HomeBox,
    LAYER_SCHEMA_REVISION, Land, LandField, LayerInfo, Line, MercatorProjection, Place,
    PmtilesPackage, PmtilesWriter, Poi, Points, ProfileInfo, ROAD_LEVELS_MIN_ZOOM, Route,
    VectorInfo, VectorSettings, WORLD_VERSION, build_zoom_full, chain, chain_flat, contour_bands,
    height_tiles, land_pieces, sea_pieces,
};
use scs_map::SurfaceGrid;
use scs_vfs::active_map::ActiveMap;
use std::time::Instant;

/// The version of how the land, the coast and the borders are made, in the identity of a
/// package: raised when the same game files give others.
const COAST_VERSION: u32 = 2;
/// The first zoom with the names of countries on a map that goes on to the whole world.
const WORLD_COUNTRY_MIN_ZOOM: u8 = 5;

/// The first zoom with lines along the banks of the water on the land.
const BANKS_MIN_ZOOM: u8 = 9;
/// Water narrower than this has none at a zoom, in tile units (8 are a pixel): two lines
/// so near each other are one dark one.
const BANKS_MIN_WIDTH_UNITS: f64 = 32.0;

/// How high an elevation band is, in meters: half of the ground with roads lies below
/// 30 m, and higher bands show as steps on a map seen from near.
const CONTOUR_INTERVAL_M: f64 = 10.0;

/// How many land cells (250 m) apart the corners of the land field are at a
/// zoom: at most half the cell of the elevation bands, so that the coast cuts
/// the bands finer than two pixels.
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

/// The first zoom with the finest elevation bands and land: those above have the same.
const FINEST_GROUND_ZOOM: u8 = 11;

/// The grid cell, in meters, of the elevation bands at a zoom. A tile of the full
/// Europe map is 626 km at zoom 6 and half of that for each zoom after, so a cell is
/// about three pixels from zoom 6 to 11. A finer one than that of zoom 11 would show
/// little more, and the package would grow with every zoom.
fn contour_cell(zoom: u8) -> f64 {
    match zoom {
        0..=6 => 4000.0,
        7 => 2000.0,
        8 => 1000.0,
        9 => 500.0,
        10 => 250.0,
        _ => 125.0,
    }
}

/// The land at the spacing of the zoom being built, kept while it stays the same.
#[derive(Default)]
struct Fields(Option<(u32, LandField)>);

impl Fields {
    /// The field of `land` for `zoom`, of which `part` is drawn (see `LandField::only`).
    fn at(
        &mut self,
        zoom: u8,
        land: Option<&Land>,
        part: Option<(Box2, bool)>,
    ) -> Option<&LandField> {
        let land = land?;
        let factor = land_factor(zoom, land.cell());
        if self.0.as_ref().is_none_or(|(made, _)| *made != factor) {
            let field = land.field(factor);
            // Coarser fields are drawn with less than two pixels a cell.
            let field = if factor == 1 { field.smooth() } else { field };
            let field = match part {
                Some((seam, within)) => field.only(seam, within),
                None => field,
            };
            self.0 = Some((factor, field));
        }
        self.0.as_ref().map(|(_, field)| field)
    }
}

/// What is drawn: road lines, filled areas, city labels, icons and company
/// logos, in world meters.
pub(super) struct Drawing<'a> {
    pub(super) lines: &'a [Line],
    pub(super) fades: &'a [Fade],
    pub(super) areas: &'a [Area],
    pub(super) places: &'a [Place],
    pub(super) pois: &'a [Poi],
    pub(super) buildings: &'a [Building],
    pub(super) routes: &'a [Route],
    /// Heights `[x, z, height]` for the elevation bands.
    pub(super) elevation: &'a [[f64; 3]],
    /// The ground more finely, for the shading.
    pub(super) heights: &'a Heights,
    /// The ground surfaces with water.
    pub(super) water: &'a [SurfaceGrid],
    /// The water that ferries go over.
    pub(super) channels: &'a [Channel],
    /// The ground over them.
    pub(super) relief: &'a Relief,
    /// Points along the roads, `[x, z, height]`.
    pub(super) roads: &'a [[f64; 3]],
    /// The picture the game draws under its map, if the coast may come from it.
    pub(super) land: &'a MapLand,
    /// The borders of the countries and states.
    pub(super) borders: &'a [Border],
    /// Pictures of the facility kinds, by image name.
    pub(super) icons: &'a [(String, Vec<u8>)],
    pub(super) logos: &'a Logos,
}

/// The land the roads imply: the bands lie on it and end at its coast. The picture's
/// land goes on past the roads, and the map's extent has to hold it.
pub(super) struct MapLand {
    ground: Option<super::coast::Ground>,
    /// The initial view, before adding islands for maps apart.
    home: Option<HomeBox>,
}

impl MapLand {
    pub(super) fn new(
        options: &Options,
        lines: &[Line],
        built: &[Built],
        routes: &[Route],
        backdrop: Option<&Result<GameBackdrop, String>>,
        apart: &[Box2],
        places: &[([f64; 2], &str)],
    ) -> Result<Self, String> {
        // A map apart is not on the game's picture and says nothing of how that lies: it
        // gets an island of its own.
        let (main, islands): (Vec<Line>, Vec<Line>);
        let (own, off): (&[Line], &[Line]) = if apart.is_empty() {
            (lines, &[])
        } else {
            (main, islands) = lines.iter().partition(|l| !is_apart(apart, l.a));
            (&main, &islands)
        };
        let ground = build_land(
            options.coast,
            own,
            routes,
            backdrop,
            built,
            options.bounds.is_none().then_some(places),
        )?;
        // Save the initial view before the islands extend the land. The two
        // sets of roads can then be released before tiling.
        let world = ground.as_ref().and_then(|g| g.world.as_ref());
        let home = if let Some(world) = world {
            Some(home_around(own, Some(world.home)))
        } else if !off.is_empty() && !own.is_empty() {
            Some(home_around(
                own,
                ground.as_ref().and_then(|g| g.land.land_bounds()),
            ))
        } else {
            None
        };
        let ground = ground.map(|ground| ground.with_island(off));
        Ok(Self { ground, home })
    }

    /// The borders before they agree with the roads: none if the map shows another world.
    pub(super) fn borders(&self) -> &[Border] {
        (self.ground.as_ref()).map_or(&[], |ground| &ground.borders)
    }
}

/// Include the game's roads even where they extend beyond the picture.
fn home_around(roads: &[Line], picture: Option<Box2>) -> HomeBox {
    let points = roads.iter().flat_map(|l| [l.a, l.b]);
    home_box(bounding_box(
        points.chain(picture.into_iter().flat_map(|(lo, hi)| [lo, hi])),
    ))
}

/// Builds the vector tiles and writes them as a standard PMTiles package.
pub(super) fn run_vector(
    options: &Options,
    active: &ActiveMap,
    drawing: &Drawing<'_>,
    skipped: Skipped,
    source_map_id: String,
    started: Instant,
) -> Result<(), String> {
    let Drawing {
        lines,
        fades,
        areas,
        places,
        pois,
        buildings,
        routes,
        elevation,
        heights,
        water,
        channels,
        relief,
        roads,
        land,
        borders,
        icons,
        logos,
    } = *drawing;
    let polylines = chain(lines);
    let far_polylines = chain_flat(lines);
    // They are the ground of the land and lie over water also where they are not drawn.
    let drawn_buildings: &[Building] = if options.has(MapPart::Buildings) {
        buildings
    } else {
        &[]
    };
    let home = land.home;
    let (land, world) = match &land.ground {
        Some(ground) => (Some(&ground.land), ground.world.as_ref()),
        None => (None, None),
    };
    let mut places = places.to_vec();
    if world.is_some() {
        for country in places.iter_mut().filter(|p| p.rank == 0) {
            country.min_zoom = country.min_zoom.min(WORLD_COUNTRY_MIN_ZOOM);
        }
    }
    let (default_min, default_max) = DEFAULT_VECTOR_ZOOMS;
    let default_min = if world.is_some() {
        WORLD_MIN_ZOOM
    } else {
        default_min
    };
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
    let whole = world.map_or(land, |world| Some(&world.land));
    let projection = fit_mercator(lines, areas, whole.and_then(Land::land_bounds))?;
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
    tell(&BuilderEvent::TilingStarted {
        first: min_zoom,
        last: max_zoom,
    });

    let mut writer = PmtilesWriter::create(&options.out).map_err(|e| e.to_string())?;
    for (name, png) in icons.iter().chain(&logos.images) {
        writer.add_image(name, png).map_err(|e| e.to_string())?;
    }
    match land {
        Some(land) => println!(
            "land: {} cells of {} m ({:.0} km2)",
            land.land_cells(),
            land.cell(),
            land.land_cells() as f64 * land.cell() * land.cell() / 1e6
        ),
        None => println!("land: none (no coast and no elevation bands)"),
    }
    let water = land
        .map(|land| {
            water_on_land(
                water,
                channels,
                land,
                &Ground::new(buildings, roads),
                relief,
                heights,
            )
        })
        .unwrap_or_default();
    println!(
        "water: {} surfaces on the land in {} shapes; left out {} at sea, {} under the ground and {} high above it; {} ferry channels; {:.1} km2 of land between sheets of the sea; {:.1} km2 of water far from the roads left out",
        water.surfaces,
        water.shapes.len(),
        water.at_sea,
        water.under_ground,
        water.high_above,
        water.channels,
        water.headlands / 1e6,
        water.far / 1e6
    );
    tell(&BuilderEvent::WaterDrawn);
    let hills = Hills::new(elevation);
    let mut shaded = false;
    if let Some(land) = land.filter(|_| options.has(MapPart::Shading)) {
        let at = Instant::now();
        let finer = |lo: [f64; 2], hi: [f64; 2], each: &mut dyn FnMut([f64; 3])| {
            heights.visit(lo, hi, each);
        };
        let tiles = height_tiles(elevation, &finer, &hills, land, &projection)
            .map_err(|e| e.to_string())?;
        if let Some(tiles) = tiles {
            println!(
                "heights for the shading: {:.1} MB ({:.1} s)",
                tiles.len() as f64 / 1e6,
                at.elapsed().as_secs_f64()
            );
            writer.set_heights(tiles);
            shaded = true;
        }
    }
    tell(&BuilderEvent::ShadingDrawn);
    let mut sea = Vec::new();
    let mut sea_drawn = false;
    let shapes: Vec<_> = water.shapes.iter().map(|s| s.rings.clone()).collect();
    let mut contour_pieces = 0;
    let mut bands = Vec::new();
    let mut coast_lines = 0;
    let mut fields = Fields::default();
    let mut world_fields = Fields::default();
    for zoom in min_zoom..=max_zoom {
        let at = Instant::now();
        let field = fields.at(zoom, land, world.map(|w| (w.seam, true)));
        let around = world_fields.at(zoom, world.map(|w| &w.land), world.map(|w| (w.seam, false)));
        // The style draws the sea as the background, so all the land has to be there:
        // without heights it is flat pieces.
        if zoom <= FINEST_GROUND_ZOOM || bands.is_empty() {
            let colored = field.filter(|_| options.has(MapPart::Elevation));
            bands = colored.map_or_else(Vec::new, |field| {
                contour_bands(
                    elevation,
                    &hills,
                    field,
                    contour_cell(zoom),
                    CONTOUR_INTERVAL_M,
                )
            });
            if let (Some(field), true) = (field, bands.is_empty()) {
                bands = land_pieces(field);
            }
            bands.extend(around.map(land_pieces).unwrap_or_default());
            // The shading goes on over the sea, which is therefore drawn above it.
            if shaded && zoom >= HEIGHTS_MIN_ZOOM {
                sea = field.map(sea_pieces).unwrap_or_default();
            }
        }
        sea_drawn |= !sea.is_empty();
        let mut coast = field.map(LandField::coast).unwrap_or_default();
        // The banks of a river or a lake look like the coast, and the two meet.
        let unit = projection
            .meters_per_unit(zoom, settings.extent)
            .map_err(|e| e.to_string())?;
        if zoom >= BANKS_MIN_ZOOM {
            coast = water.mask.open(coast);
        }
        let wide = |shape: &&Shape| shape.width >= BANKS_MIN_WIDTH_UNITS * unit;
        coast.extend(
            (water.shapes.iter())
                .filter(|_| zoom >= BANKS_MIN_ZOOM)
                .filter(wide)
                .flat_map(|shape| shape.banks.iter().cloned()),
        );
        if let Some(around) = around {
            coast.extend(around.coast());
        }
        contour_pieces += bands.len();
        coast_lines += coast.len();
        let count = build_zoom_full(
            &projection,
            if zoom < ROAD_LEVELS_MIN_ZOOM {
                &far_polylines
            } else {
                &polylines
            },
            areas,
            &Points {
                places: &places,
                pois,
                logos: &logos.points,
                buildings: drawn_buildings,
                fades,
                routes,
                contours: &bands,
                coast: &coast,
                borders,
                water: &shapes,
                sea: &sea,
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
        tell(&BuilderEvent::ZoomBuilt { zoom });
    }

    let source_map_id = confirm_source(options, source_map_id)?;
    let profile = active
        .profile
        .as_ref()
        .map(|p| ProfileInfo {
            id: p.id.clone(),
            name: p.name.clone(),
        })
        .ok_or("the profile has no name")?;
    let warnings = warnings(&skipped, options.bounds.is_some());
    let mut layers = vec![LayerInfo::roads()];
    if !fades.is_empty() {
        layers.push(LayerInfo::fades());
    }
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
    if !drawn_buildings.is_empty() {
        layers.push(LayerInfo::buildings());
    }
    if !routes.is_empty() {
        layers.push(LayerInfo::routes());
    }
    if contour_pieces > 0 {
        layers.push(LayerInfo::contours());
    }
    if !water.shapes.is_empty() || sea_drawn {
        layers.push(LayerInfo::water());
    }
    if coast_lines > 0 {
        layers.push(LayerInfo::coast());
    }
    if !borders.is_empty() {
        layers.push(LayerInfo::borders());
    }
    let info = VectorInfo {
        map_id: vector_fingerprint(
            options,
            &projection,
            (min_zoom, max_zoom),
            &settings,
            &source_map_id,
            &profile,
            world.is_some() || !borders.is_empty(),
        )?,
        source_map_id,
        profile,
        game: active.game().code().to_owned(),
        module: options.module.clone(),
        build_mode: "profile".to_owned(),
        game_version: Some(active.version.clone()),
        parser_version: env!("CARGO_PKG_VERSION").to_owned(),
        projection,
        home,
        extent: settings.extent,
        min_zoom,
        max_zoom,
        layers: layers.clone(),
        left_out: (options.without.iter())
            .map(|part| part.code().to_owned())
            .collect(),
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
    tell(&BuilderEvent::PackageWritten);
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

pub(super) fn bounding_box(points: impl Iterator<Item = [f64; 2]>) -> ([f64; 2], [f64; 2]) {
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
    with_world: bool,
) -> Result<String, String> {
    let mut f = Fingerprint::new();
    f.part("cabpilot-package-v1").part(source_map_id);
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
    if with_world {
        f.part("world").part(WORLD_VERSION.to_le_bytes());
    }
    if !options.without.is_empty() {
        f.part("without").part(MapPart::join(&options.without));
    }
    // The archives and mods are in the source identity above.
    if let Some(bounds) = options.bounds {
        for v in bounds {
            f.part(v.to_le_bytes());
        }
    }
    Ok(f.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use map_tiles::RoadClass;

    fn line(a: [f64; 2], b: [f64; 2]) -> Line {
        Line {
            a,
            b,
            class: RoadClass::Local,
            secret: false,
            level: 0,
        }
    }

    #[test]
    fn the_initial_view_holds_the_picture_and_any_roads_beyond_it() {
        let roads = [line([-20.0, 10.0], [30.0, -40.0])];
        let picture = ([-10.0, -5.0], [5.0, 15.0]);
        assert_eq!(home_around(&[], Some(picture)), home_box(picture));
        assert_eq!(
            home_around(&roads, Some(picture)),
            home_box(([-20.0, -40.0], [30.0, 15.0]))
        );
        assert_eq!(
            home_around(&roads, None),
            home_box(([-20.0, -40.0], [30.0, 10.0]))
        );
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
}
