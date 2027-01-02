//! CabPilot map tiles: the synthetic Mercator projection, the
//! vector tile generator (simplify, clip, quantize), an MVT encoder and reader,
//! and the PMTiles package with its manifest.
//!
//! Headless: nothing here knows about the game's files or about a screen. The
//! caller supplies road lines and area outlines in game coordinates;
//! `map-build` gets them from `scs-world`.

mod backdrop;
mod contour;
mod dds;
mod heights;
mod hills;
mod land;
mod mercator;
mod mvt;
mod mvt_read;
mod package;
mod pmtiles;
mod png;
mod road;
mod tile;
mod vtiler;
mod webp;
mod world;

pub use backdrop::{Agreement, Backdrop, DrawnBorders, Landmass, Placement, Window, road_networks};
pub use contour::{ContourBand, SECTOR_M, contour_bands, land_pieces, sea_pieces};
pub use dds::decode_dds;
pub use heights::{Finer, HEIGHTS_MIN_ZOOM, height_tiles};
pub use hills::Hills;
pub use land::{Box2, Built, LAND_CELL_M, Land, LandField, LandSettings};
pub use mercator::{EARTH_RADIUS_M, MercatorInfo, MercatorProjection, WORLD_SPAN_M};
pub use mvt::{LayerBuilder, TileBuilder, TilePoint};
pub use mvt_read::{DecodedFeature, DecodedLayer, DecodedTile, GeometryKind, decode_tile};
pub use package::{Fingerprint, PackageError, manifest_path};
pub use pmtiles::{
    Archive, HomeBox, LayerInfo, PackageView, PmtilesPackage, PmtilesWriter, ProfileInfo,
    VECTOR_SCHEMA_VERSION, VectorInfo, VectorManifest, VectorTileInfo,
};
pub use png::encode_rgba as encode_png;
pub use road::RoadClass;
pub use tile::{MAX_ZOOM, ProjectionError, TileId};
pub use vtiler::{
    Area, AreaColor, BUILDINGS_MIN_ZOOM, Building, DEFAULT_EXTENT, Fade, LAYER_BORDERS,
    LAYER_BUILDINGS, LAYER_COAST, LAYER_CONTOURS, LAYER_FADES, LAYER_LOGOS, LAYER_PLACES,
    LAYER_POIS, LAYER_PREFABS, LAYER_ROADS, LAYER_ROUTES, LAYER_SCHEMA_REVISION, LAYER_WATER, Line,
    MAX_ROAD_LEVEL, MAX_ROAD_RISE, Place, Poi, Points, Polyline, ROAD_LEVELS_MIN_ZOOM, Route,
    VectorBuildError, VectorSettings, VectorTile, build_zoom, build_zoom_full,
    build_zoom_with_areas, chain, chain_flat, clip_polygon, clip_polyline, simplify,
};
pub use world::{
    Border, Outline, WORLD_VERSION, World, WorldLand, WorldPlacement, WorldProjection,
};
