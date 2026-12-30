//! The map package (`docs/protocol/map-package.md`): a PMTiles v3
//! archive of gzip-compressed Mapbox Vector Tiles plus a manifest next to it.
//!
//! ```text
//! header (127 bytes) | root directory | metadata (JSON) | leaf directories | tile data | pictures
//! ```
//!
//! Directories and metadata are gzip-compressed; the tile ids are Hilbert
//! curve positions and the tile data is clustered in that order, identical
//! tiles stored once. The metadata holds the TileJSON keys (`vector_layers`,
//! `bounds`, ...) and CabPilot's own; the pictures the style draws with
//! `icon-image` (PNG by name) follow the tile data, indexed in the metadata
//! under `cabpilot_images` by their offset from the end of the tile data.
//! A package is written to `<name>.partial` and renamed only when complete; the
//! manifest carries the SHA-256 of the finished file. Neither file holds a path
//! of the user's machine.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use serde::{Deserialize, Serialize};

use crate::mercator::{MercatorInfo, MercatorProjection};
use crate::package::{PackageError, digest_file, manifest_path, with_suffix};
use crate::tile::TileId;
use crate::vtiler::{
    LAYER_BORDERS, LAYER_BUILDINGS, LAYER_COAST, LAYER_CONTOURS, LAYER_FADES, LAYER_LOGOS,
    LAYER_PLACES, LAYER_POIS, LAYER_PREFABS, LAYER_ROADS, LAYER_ROUTES, LAYER_SCHEMA_REVISION,
    LAYER_WATER, VectorTile,
};

/// Version of the package schema and manifest.
pub const VECTOR_SCHEMA_VERSION: u32 = 1;

/// One vector layer and its attribute fields (names and types), for the
/// `vector_layers` entry of the package metadata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerInfo {
    pub id: String,
    pub description: String,
    pub fields: BTreeMap<String, String>,
}

impl LayerInfo {
    /// The road layer as the tiler writes it.
    #[must_use]
    pub fn roads() -> Self {
        Self {
            id: LAYER_ROADS.to_owned(),
            description: "Roads and prefab road shapes".to_owned(),
            fields: BTreeMap::from([
                ("class".to_owned(), "String".to_owned()),
                ("secret".to_owned(), "String".to_owned()),
                ("level".to_owned(), "String".to_owned()),
            ]),
        }
    }
}

impl LayerInfo {
    /// The layer of the shades of roads near a crossing as the tiler writes it.
    #[must_use]
    pub fn fades() -> Self {
        Self {
            id: LAYER_FADES.to_owned(),
            description: "Roads near a crossing with another, by how far above or below it"
                .to_owned(),
            fields: BTreeMap::from([
                ("class".to_owned(), "String".to_owned()),
                ("rise".to_owned(), "String".to_owned()),
                ("level".to_owned(), "String".to_owned()),
            ]),
        }
    }
}

impl LayerInfo {
    /// The layer of filled prefab areas as the tiler writes it.
    #[must_use]
    pub fn prefabs() -> Self {
        Self {
            id: LAYER_PREFABS.to_owned(),
            description: "Filled prefab areas: depots, service areas, parking, grass".to_owned(),
            fields: BTreeMap::from([("color".to_owned(), "String".to_owned())]),
        }
    }
}

impl LayerInfo {
    /// The layer of ferry and train lines as the tiler writes it.
    #[must_use]
    pub fn routes() -> Self {
        Self {
            id: LAYER_ROUTES.to_owned(),
            description: "Ferry and train lines between terminals".to_owned(),
            fields: BTreeMap::from([
                ("kind".to_owned(), "String".to_owned()),
                ("name".to_owned(), "String".to_owned()),
            ]),
        }
    }
}

impl LayerInfo {
    /// The layer of elevation bands as the tiler writes it.
    #[must_use]
    pub fn contours() -> Self {
        Self {
            id: LAYER_CONTOURS.to_owned(),
            description: "Ground colored by height, over the land and up to its coast: bands of the elevation estimated from the nodes of roads and prefabs, in meters, for the low zoom levels".to_owned(),
            fields: BTreeMap::from([("elevation".to_owned(), "String".to_owned())]),
        }
    }

    /// The layer of the water on the land as the tiler writes it.
    #[must_use]
    pub fn water() -> Self {
        Self {
            id: LAYER_WATER.to_owned(),
            description:
                "Rivers, lakes and canals on the land, where the game has them: near its roads; and the sea, if the map has heights for shading"
                    .to_owned(),
            fields: BTreeMap::new(),
        }
    }

    /// The layer of the coast line as the tiler writes it.
    #[must_use]
    pub fn coast() -> Self {
        Self {
            id: LAYER_COAST.to_owned(),
            description:
                "The coast of the land and the banks of its wider water: lines with no attributes"
                    .to_owned(),
            fields: BTreeMap::new(),
        }
    }

    /// The layer of the borders as the tiler writes it.
    #[must_use]
    pub fn borders() -> Self {
        Self {
            id: LAYER_BORDERS.to_owned(),
            description:
                "Borders between the countries of the map, and between the states of a country: the real ones, moved near the roads to where the game has them"
                    .to_owned(),
            fields: BTreeMap::from([("kind".to_owned(), "String".to_owned())]),
        }
    }

    /// The layer of building footprints as the tiler writes it.
    #[must_use]
    pub fn buildings() -> Self {
        Self {
            id: LAYER_BUILDINGS.to_owned(),
            description: "Building footprints with their height in meters, from zoom 12".to_owned(),
            fields: BTreeMap::from([("height".to_owned(), "String".to_owned())]),
        }
    }
}

impl LayerInfo {
    /// The layer of named places (cities) as the tiler writes it.
    #[must_use]
    pub fn places() -> Self {
        Self {
            id: LAYER_PLACES.to_owned(),
            description: "City labels: one point per city".to_owned(),
            fields: BTreeMap::from([
                ("name".to_owned(), "String".to_owned()),
                ("rank".to_owned(), "String".to_owned()),
            ]),
        }
    }
}

impl LayerInfo {
    /// The layer of icons (gas stations, parking places) as the tiler writes it.
    #[must_use]
    pub fn pois() -> Self {
        Self {
            id: LAYER_POIS.to_owned(),
            description: "Gas stations, rest areas, service stations, weigh stations, dealers, garages, recruitment agencies and landmarks".to_owned(),
            fields: BTreeMap::from([
                ("kind".to_owned(), "String".to_owned()),
                ("name".to_owned(), "String".to_owned()),
            ]),
        }
    }
}

impl LayerInfo {
    /// The layer of company logos as the tiler writes it. The pictures are in
    /// the package's pictures, under the name in the `logo` field.
    #[must_use]
    pub fn logos() -> Self {
        Self {
            id: LAYER_LOGOS.to_owned(),
            description: "Company logos: one point per company site".to_owned(),
            fields: BTreeMap::from([("logo".to_owned(), "String".to_owned())]),
        }
    }
}

/// The tile block of a manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorTileInfo {
    pub format: String,
    pub compression: String,
    pub extent: u32,
    pub scheme: String,
    pub min_zoom: u8,
    pub max_zoom: u8,
}

/// The game profile a package was built for: the profile's folder name (its
/// name as hex) and the name the player gave it. A label, not part of the map's
/// source identity: two profiles with the same mods draw the same map.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileInfo {
    pub id: String,
    pub name: String,
}

/// The part of the map that is the game's own, in game meters: what a client shows
/// first when the package goes on far past it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeBox {
    pub min_x: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_z: f64,
}

impl HomeBox {
    /// Whether it is a box, and one inside the extent.
    #[must_use]
    pub fn is_within(&self, projection: &MercatorProjection) -> bool {
        self.min_x < self.max_x
            && self.min_z < self.max_z
            && self.min_x >= projection.origin_x
            && self.min_z >= projection.origin_z
            && self.max_x <= projection.origin_x + projection.span
            && self.max_z <= projection.origin_z + projection.span
    }
}

/// The manifest published beside a package.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VectorManifest {
    pub schema_version: u32,
    /// Opaque id of the inputs that produced this map (a BLAKE3 fingerprint).
    pub map_id: String,
    /// Identity of the game archives and mods the map was built from,
    /// independent of build settings.
    pub source_map_id: String,
    /// The profile the package was built for.
    pub profile: ProfileInfo,
    pub game: String,
    pub module: String,
    pub build_mode: String,
    pub game_version: Option<String>,
    pub parser_version: String,
    pub layer_schema_revision: u32,
    pub projection: MercatorInfo,
    /// Absent when the package is no more than the game's own map.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<HomeBox>,
    pub tiles: VectorTileInfo,
    pub layers: Vec<String>,
    /// What the player left out of the map: `shading`, `water`, `elevation`, `buildings`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
    pub tile_count: u64,
    /// Size of the package file in bytes.
    pub package_size: u64,
    /// SHA-256 of the package file, lowercase hex.
    pub sha256: String,
    pub capabilities: Vec<String>,
    pub warnings: Vec<String>,
}

impl VectorManifest {
    /// Reads a manifest from its JSON text.
    pub fn from_json(text: &str) -> Result<Self, PackageError> {
        Ok(serde_json::from_str(text)?)
    }
}

/// What the builder knows before it writes: everything in a manifest except
/// what is only known once the file is finished.
#[derive(Clone, Debug)]
pub struct VectorInfo {
    pub map_id: String,
    pub source_map_id: String,
    pub profile: ProfileInfo,
    pub game: String,
    pub module: String,
    pub build_mode: String,
    pub game_version: Option<String>,
    pub parser_version: String,
    pub projection: MercatorProjection,
    /// The game's own part of the map, if the package goes on past it.
    pub home: Option<HomeBox>,
    pub extent: u32,
    pub min_zoom: u8,
    pub max_zoom: u8,
    pub layers: Vec<LayerInfo>,
    pub left_out: Vec<String>,
    pub capabilities: Vec<String>,
    pub warnings: Vec<String>,
}

/// Length of the PMTiles header.
const HEADER_LEN: usize = 127;
/// The root directory and the header together stay within the first 16 KiB, so
/// that one ranged read of the start of the file opens the archive.
const ROOT_BUDGET: usize = 16_384 - HEADER_LEN;
const COMPRESSION_GZIP: u8 = 2;
const COMPRESSION_NONE: u8 = 1;
const TILE_TYPE_MVT: u8 = 1;
const TILE_TYPE_WEBP: u8 = 4;
/// The key of the metadata that indexes the pictures after the tile data.
const IMAGES_KEY: &str = "cabpilot_images";
/// The key of the metadata that says where the archive of the heights is.
const HEIGHTS_KEY: &str = "cabpilot_heights";
/// The largest picture read, in bytes of PNG: the game's are a few KB.
const MAX_IMAGE_BYTES: u64 = 256 * 1024;
/// The longest range read at once: a client asks for a tile, a directory or the metadata.
const MAX_RANGE_BYTES: u64 = 32 * 1024 * 1024;

/// Writes a package.
#[derive(Debug)]
pub struct PmtilesWriter {
    /// The tile data as it arrives, before it is put in order.
    scratch: BufWriter<File>,
    scratch_path: PathBuf,
    scratch_len: u64,
    partial: PathBuf,
    target: PathBuf,
    /// Tile id, offset and length in `scratch`, for every tile.
    tiles: Vec<(u64, u64, u32)>,
    seen: HashSet<u64>,
    /// Where a tile's bytes already are, by digest: identical tiles are stored once.
    stored: HashMap<[u8; 32], (u64, u32)>,
    images: BTreeMap<String, Vec<u8>>,
    heights: Option<Vec<u8>>,
}

impl PmtilesWriter {
    /// Starts a package that will end up at `target`. Anything left over from
    /// an earlier unfinished build at `<target>.partial` is replaced.
    pub fn create(target: &Path) -> Result<Self, PackageError> {
        let partial = with_suffix(target, ".partial");
        let _ = fs::remove_file(&partial);
        let scratch_path = with_suffix(target, ".tiles.partial");
        let scratch = BufWriter::new(File::create(&scratch_path)?);
        Ok(Self {
            scratch,
            scratch_path,
            scratch_len: 0,
            partial,
            target: target.to_owned(),
            tiles: Vec::new(),
            seen: HashSet::new(),
            stored: HashMap::new(),
            images: BTreeMap::new(),
            heights: None,
        })
    }

    /// Adds a tile (a gzip-compressed MVT). A tile is added once.
    pub fn add_tile(&mut self, tile: &VectorTile) -> Result<(), PackageError> {
        let id = tile_id(tile.id)?;
        if !self.seen.insert(id) {
            return Err(PackageError::Format(format!(
                "tile {}/{}/{} added twice",
                tile.id.zoom, tile.id.x, tile.id.y
            )));
        }
        let length = u32::try_from(tile.data.len())
            .map_err(|_| PackageError::Format("a tile of 4 GiB or more".into()))?;
        let digest = *blake3::hash(&tile.data).as_bytes();
        let offset = if let Some((offset, _)) = self.stored.get(&digest) {
            *offset
        } else {
            let offset = self.scratch_len;
            self.scratch.write_all(&tile.data)?;
            self.scratch_len += u64::from(length);
            self.stored.insert(digest, (offset, length));
            offset
        };
        self.tiles.push((id, offset, length));
        Ok(())
    }

    /// Stores a picture (a PNG) under `name`, for symbols the style draws with
    /// `icon-image`. A name stored twice keeps the later picture.
    pub fn add_image(&mut self, name: &str, png: &[u8]) -> Result<(), PackageError> {
        self.images.insert(name.to_owned(), png.to_vec());
        Ok(())
    }

    /// Stores the heights of the ground, an archive made by
    /// [`height_tiles`](crate::height_tiles), after the pictures.
    pub fn set_heights(&mut self, archive: Vec<u8>) {
        self.heights = Some(archive);
    }

    /// Puts the tiles in order, writes the archive, publishes it by renaming,
    /// then writes the manifest next to it (also through a rename).
    pub fn finish(mut self, info: &VectorInfo) -> Result<VectorManifest, PackageError> {
        self.scratch.flush()?;
        let mut scratch = File::open(&self.scratch_path)?;

        // Tile data in the order of the ids, each distinct tile once.
        self.tiles.sort_unstable_by_key(|t| t.0);
        let mut data_length = 0_u64;
        let mut placed: HashMap<u64, u64> = HashMap::new();
        let mut order: Vec<(u64, u32)> = Vec::new();
        let mut entries: Vec<Entry> = Vec::new();
        for &(id, old, length) in &self.tiles {
            let offset = *placed.entry(old).or_insert_with(|| {
                order.push((old, length));
                let at = data_length;
                data_length += u64::from(length);
                at
            });
            match entries.last_mut() {
                Some(last)
                    if last.offset == offset
                        && last.length == length
                        && last.tile_id + u64::from(last.run_length) == id =>
                {
                    last.run_length += 1;
                }
                _ => entries.push(Entry {
                    tile_id: id,
                    offset,
                    length,
                    run_length: 1,
                }),
            }
        }
        let (root, leaves) = directories(&entries)?;

        // The pictures, after the tile data.
        let mut image_index = serde_json::Map::new();
        let mut image_bytes: Vec<u8> = Vec::new();
        for (name, png) in &self.images {
            image_index.insert(
                name.clone(),
                serde_json::json!([image_bytes.len(), png.len()]),
            );
            image_bytes.extend_from_slice(png);
        }

        // The heights, after the pictures.
        let mut metadata = metadata_of(info, image_index)?;
        if let Some(heights) = &self.heights {
            metadata[HEIGHTS_KEY] = serde_json::json!([image_bytes.len(), heights.len()]);
        }

        let metadata = gzip(&serde_json::to_vec(&metadata)?)?;
        let root_offset = HEADER_LEN as u64;
        let metadata_offset = root_offset + root.len() as u64;
        let leaves_offset = metadata_offset + metadata.len() as u64;
        let data_offset = leaves_offset + leaves.len() as u64;
        let (min_lon, min_lat, max_lon, max_lat) = info.projection.lon_lat_bounds();
        let e7 = |degrees: f64| (degrees * 1e7).round() as i32;
        let header = Header {
            root_offset,
            root_length: root.len() as u64,
            metadata_offset,
            metadata_length: metadata.len() as u64,
            leaves_offset,
            leaves_length: leaves.len() as u64,
            data_offset,
            data_length,
            addressed: self.tiles.len() as u64,
            entries: entries.len() as u64,
            contents: order.len() as u64,
            min_zoom: info.min_zoom,
            max_zoom: info.max_zoom,
            bounds: [e7(min_lon), e7(min_lat), e7(max_lon), e7(max_lat)],
            center_zoom: ((u16::from(info.min_zoom) + u16::from(info.max_zoom)) / 2) as u8,
            tiles: [COMPRESSION_GZIP, TILE_TYPE_MVT],
        };

        let mut out = BufWriter::new(File::create(&self.partial)?);
        out.write_all(&header.to_bytes())?;
        out.write_all(&root)?;
        out.write_all(&metadata)?;
        out.write_all(&leaves)?;
        let mut tile = Vec::new();
        for (old, length) in order {
            tile.resize(length as usize, 0);
            scratch.seek(SeekFrom::Start(old))?;
            scratch.read_exact(&mut tile)?;
            out.write_all(&tile)?;
        }
        out.write_all(&image_bytes)?;
        out.write_all(self.heights.as_deref().unwrap_or_default())?;
        out.flush()?;
        drop(out);

        let (sha256, size) = digest_file(&self.partial)?;
        let manifest = VectorManifest {
            schema_version: VECTOR_SCHEMA_VERSION,
            map_id: info.map_id.clone(),
            source_map_id: info.source_map_id.clone(),
            profile: info.profile.clone(),
            game: info.game.clone(),
            module: info.module.clone(),
            build_mode: info.build_mode.clone(),
            game_version: info.game_version.clone(),
            parser_version: info.parser_version.clone(),
            layer_schema_revision: LAYER_SCHEMA_REVISION,
            projection: info.projection.info(),
            home: info.home,
            tiles: VectorTileInfo {
                format: "mvt".to_owned(),
                compression: "gzip".to_owned(),
                extent: info.extent,
                scheme: "xyz".to_owned(),
                min_zoom: info.min_zoom,
                max_zoom: info.max_zoom,
            },
            layers: info.layers.iter().map(|l| l.id.clone()).collect(),
            left_out: info.left_out.clone(),
            tile_count: self.tiles.len() as u64,
            package_size: size,
            sha256,
            capabilities: info.capabilities.clone(),
            warnings: info.warnings.clone(),
        };
        fs::rename(&self.partial, &self.target)?;
        let manifest_path = manifest_path(&self.target);
        let manifest_partial = with_suffix(&manifest_path, ".partial");
        fs::write(
            &manifest_partial,
            serde_json::to_string_pretty(&manifest)? + "\n",
        )?;
        fs::rename(&manifest_partial, &manifest_path)?;
        Ok(manifest)
    }
}

impl Drop for PmtilesWriter {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.scratch_path);
    }
}

/// The metadata JSON of a package: TileJSON's keys and CabPilot's own.
fn metadata_of(
    info: &VectorInfo,
    images: serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, PackageError> {
    let (min_lon, min_lat, max_lon, max_lat) = info.projection.lon_lat_bounds();
    let vector_layers: Vec<serde_json::Value> = info
        .layers
        .iter()
        .map(|l| {
            serde_json::json!({
                "id": l.id,
                "description": l.description,
                "minzoom": info.min_zoom,
                "maxzoom": info.max_zoom,
                "fields": l.fields,
            })
        })
        .collect();
    let mut metadata = serde_json::json!({
        "name": format!("CabPilot {} {}", info.game, info.module),
        "format": "pbf",
        "bounds": format!("{min_lon:.8},{min_lat:.8},{max_lon:.8},{max_lat:.8}"),
        "center": format!(
            "0,0,{}",
            (u16::from(info.min_zoom) + u16::from(info.max_zoom)) / 2
        ),
        "minzoom": info.min_zoom,
        "maxzoom": info.max_zoom,
        "type": "baselayer",
        "version": VECTOR_SCHEMA_VERSION.to_string(),
        "description": "CabPilot synthetic-Mercator game map; the coordinates mean no real place",
        "vector_layers": vector_layers,
        "schema_version": VECTOR_SCHEMA_VERSION,
        "map_id": info.map_id,
        "game": info.game,
        "module": info.module,
        "source_map_id": info.source_map_id,
        "profile_id": info.profile.id,
        "profile_name": info.profile.name,
        "parser_version": info.parser_version,
        "layer_schema_revision": LAYER_SCHEMA_REVISION,
        "projection": info.projection.info(),
        "capabilities": info.capabilities,
        IMAGES_KEY: images,
    });
    if let Some(home) = info.home {
        metadata["home"] = serde_json::to_value(home)?;
    }
    Ok(metadata)
}

/// One entry of a directory: a run of tiles that share their bytes, or (with
/// `run_length` 0) a leaf directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    tile_id: u64,
    offset: u64,
    length: u32,
    run_length: u32,
}

/// The header of an archive, as far as CabPilot sets it.
#[derive(Clone, Copy, Debug)]
struct Header {
    root_offset: u64,
    root_length: u64,
    metadata_offset: u64,
    metadata_length: u64,
    leaves_offset: u64,
    leaves_length: u64,
    data_offset: u64,
    data_length: u64,
    addressed: u64,
    entries: u64,
    contents: u64,
    min_zoom: u8,
    max_zoom: u8,
    bounds: [i32; 4],
    center_zoom: u8,
    /// The compression and the type of the tiles.
    tiles: [u8; 2],
}

impl Header {
    fn to_bytes(self) -> [u8; HEADER_LEN] {
        let mut b = Vec::with_capacity(HEADER_LEN);
        b.extend_from_slice(b"PMTiles");
        b.push(3);
        for v in [
            self.root_offset,
            self.root_length,
            self.metadata_offset,
            self.metadata_length,
            self.leaves_offset,
            self.leaves_length,
            self.data_offset,
            self.data_length,
            self.addressed,
            self.entries,
            self.contents,
        ] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        // Clustered, internal compression, tile compression, tile type.
        b.extend_from_slice(&[1, COMPRESSION_GZIP, self.tiles[0], self.tiles[1]]);
        b.extend_from_slice(&[self.min_zoom, self.max_zoom]);
        for v in self.bounds {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.push(self.center_zoom);
        b.extend_from_slice(&0_i32.to_le_bytes());
        b.extend_from_slice(&0_i32.to_le_bytes());
        b.try_into().expect("a header is 127 bytes")
    }

    /// Reads a header whose tiles must be of `kind` (see `tiles`).
    fn parse(b: &[u8], kind: [u8; 2]) -> Result<Self, PackageError> {
        if b.len() < HEADER_LEN || &b[..7] != b"PMTiles" {
            return Err(PackageError::Format("not a PMTiles archive".into()));
        }
        if b[7] != 3 {
            return Err(PackageError::Format(format!(
                "PMTiles version {}, not 3",
                b[7]
            )));
        }
        let u64_at = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().expect("8 bytes"));
        let i32_at = |at: usize| i32::from_le_bytes(b[at..at + 4].try_into().expect("4 bytes"));
        let tiles = [b[98], b[99]];
        if b[97] != COMPRESSION_GZIP || tiles != kind {
            return Err(PackageError::Format(
                "not tiles of the kind that belongs here".into(),
            ));
        }
        Ok(Self {
            root_offset: u64_at(8),
            root_length: u64_at(16),
            metadata_offset: u64_at(24),
            metadata_length: u64_at(32),
            leaves_offset: u64_at(40),
            leaves_length: u64_at(48),
            data_offset: u64_at(56),
            data_length: u64_at(64),
            addressed: u64_at(72),
            entries: u64_at(80),
            contents: u64_at(88),
            min_zoom: b[100],
            max_zoom: b[101],
            bounds: [i32_at(102), i32_at(106), i32_at(110), i32_at(114)],
            center_zoom: b[118],
            tiles,
        })
    }
}

/// An archive of PNG tiles, whole in memory. Every tile is there once.
pub(crate) fn height_archive(
    tiles: Vec<(TileId, Vec<u8>)>,
    projection: &MercatorProjection,
) -> Result<Vec<u8>, PackageError> {
    let mut placed = Vec::with_capacity(tiles.len());
    let (mut min_zoom, mut max_zoom) = (u8::MAX, 0);
    for (id, png) in tiles {
        min_zoom = min_zoom.min(id.zoom);
        max_zoom = max_zoom.max(id.zoom);
        placed.push((tile_id(id)?, png));
    }
    placed.sort_unstable_by_key(|t| t.0);
    let mut data = Vec::new();
    let mut entries = Vec::with_capacity(placed.len());
    for (tile_id, png) in placed {
        entries.push(Entry {
            tile_id,
            offset: data.len() as u64,
            length: u32::try_from(png.len()).map_err(|_| too_big())?,
            run_length: 1,
        });
        data.extend_from_slice(&png);
    }
    let (root, leaves) = directories(&entries)?;
    let metadata = gzip(&serde_json::to_vec(&serde_json::json!({
        "name": "CabPilot heights",
        "format": "webp",
        "encoding": "mapbox",
        "minzoom": min_zoom,
        "maxzoom": max_zoom,
    }))?)?;
    let (min_lon, min_lat, max_lon, max_lat) = projection.lon_lat_bounds();
    let count = entries.len() as u64;
    let metadata_offset = (HEADER_LEN + root.len()) as u64;
    let leaves_offset = metadata_offset + metadata.len() as u64;
    let header = Header {
        root_offset: HEADER_LEN as u64,
        root_length: root.len() as u64,
        metadata_offset,
        metadata_length: metadata.len() as u64,
        leaves_offset,
        leaves_length: leaves.len() as u64,
        data_offset: leaves_offset + leaves.len() as u64,
        data_length: data.len() as u64,
        addressed: count,
        entries: count,
        contents: count,
        min_zoom,
        max_zoom,
        bounds: [min_lon, min_lat, max_lon, max_lat].map(|v| (v * 1e7).round() as i32),
        center_zoom: min_zoom,
        tiles: [COMPRESSION_NONE, TILE_TYPE_WEBP],
    };
    Ok([&header.to_bytes()[..], &root, &metadata, &leaves, &data].concat())
}

fn gzip(bytes: &[u8]) -> Result<Vec<u8>, PackageError> {
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(bytes)?;
    Ok(gzip.finish()?)
}

fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, PackageError> {
    let mut out = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .map_err(|e| PackageError::Format(format!("not gzip: {e}")))?;
    Ok(out)
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn get_varint(bytes: &[u8], at: &mut usize) -> Result<u64, PackageError> {
    let mut v = 0_u64;
    for shift in (0..70).step_by(7) {
        let byte = *bytes
            .get(*at)
            .ok_or_else(|| PackageError::Format("a directory ends inside a number".into()))?;
        *at += 1;
        v |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Ok(v);
        }
    }
    Err(PackageError::Format("a number too long".into()))
}

/// A directory as the format writes it, gzip-compressed: the count, then the
/// tile ids as differences, the run lengths, the lengths, and the offsets (0
/// for "right after the one before").
fn encode_directory(entries: &[Entry]) -> Result<Vec<u8>, PackageError> {
    let mut raw = Vec::new();
    put_varint(&mut raw, entries.len() as u64);
    let mut last = 0;
    for e in entries {
        put_varint(&mut raw, e.tile_id - last);
        last = e.tile_id;
    }
    for e in entries {
        put_varint(&mut raw, u64::from(e.run_length));
    }
    for e in entries {
        put_varint(&mut raw, u64::from(e.length));
    }
    for (i, e) in entries.iter().enumerate() {
        match i.checked_sub(1).map(|p| entries[p]) {
            Some(p) if e.offset == p.offset + u64::from(p.length) => put_varint(&mut raw, 0),
            _ => put_varint(&mut raw, e.offset + 1),
        }
    }
    gzip(&raw)
}

fn decode_directory(bytes: &[u8]) -> Result<Vec<Entry>, PackageError> {
    let raw = gunzip(bytes)?;
    let mut at = 0;
    let count = get_varint(&raw, &mut at)? as usize;
    // Each entry takes at least four bytes: a count that cannot fit is a lie.
    if count > raw.len() {
        return Err(PackageError::Format(
            "a directory too short for its count".into(),
        ));
    }
    let mut entries = vec![
        Entry {
            tile_id: 0,
            offset: 0,
            length: 0,
            run_length: 0,
        };
        count
    ];
    let mut last = 0_u64;
    for e in &mut entries {
        last += get_varint(&raw, &mut at)?;
        e.tile_id = last;
    }
    for e in &mut entries {
        e.run_length = u32::try_from(get_varint(&raw, &mut at)?)
            .map_err(|_| PackageError::Format("a run too long".into()))?;
    }
    for e in &mut entries {
        e.length = u32::try_from(get_varint(&raw, &mut at)?)
            .map_err(|_| PackageError::Format("a tile too long".into()))?;
    }
    for i in 0..count {
        let v = get_varint(&raw, &mut at)?;
        entries[i].offset = if v == 0 && i > 0 {
            entries[i - 1].offset + u64::from(entries[i - 1].length)
        } else {
            v.checked_sub(1)
                .ok_or_else(|| PackageError::Format("an offset of 0 at the start".into()))?
        };
    }
    Ok(entries)
}

/// The root directory and the leaf directories after it: all the entries in the
/// root if they fit the budget, else leaves of as many entries as lets the root
/// (of pointers to them) fit.
fn directories(entries: &[Entry]) -> Result<(Vec<u8>, Vec<u8>), PackageError> {
    let whole = encode_directory(entries)?;
    if whole.len() <= ROOT_BUDGET {
        return Ok((whole, Vec::new()));
    }
    let mut size = 4096;
    loop {
        let mut leaves = Vec::new();
        let mut root = Vec::new();
        for chunk in entries.chunks(size) {
            let bytes = encode_directory(chunk)?;
            root.push(Entry {
                tile_id: chunk[0].tile_id,
                offset: leaves.len() as u64,
                length: u32::try_from(bytes.len())
                    .map_err(|_| PackageError::Format("a directory of 4 GiB".into()))?,
                run_length: 0,
            });
            leaves.extend_from_slice(&bytes);
        }
        let root = encode_directory(&root)?;
        if root.len() <= ROOT_BUDGET || size >= entries.len() {
            return Ok((root, leaves));
        }
        size *= 2;
    }
}

/// The id of a tile in the format: its place on the Hilbert curve of its zoom,
/// after all the tiles of the zooms above it.
fn tile_id(id: TileId) -> Result<u64, PackageError> {
    if id.zoom > 31 || u64::from(id.x) >= 1 << id.zoom || u64::from(id.y) >= 1 << id.zoom {
        return Err(PackageError::Format(format!(
            "tile {}/{}/{} is off its zoom",
            id.zoom, id.x, id.y
        )));
    }
    let before: u64 = (0..id.zoom).map(|z| 1_u64 << (2 * z)).sum();
    let (mut x, mut y) = (i64::from(id.x), i64::from(id.y));
    let mut d = 0_u64;
    let mut s = 1_i64 << id.zoom >> 1;
    while s > 0 {
        let rx = i64::from(x & s > 0);
        let ry = i64::from(y & s > 0);
        d += (s * s) as u64 * ((3 * rx) ^ ry) as u64;
        if ry == 0 {
            if rx == 1 {
                x = s - 1 - x;
                y = s - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
        s >>= 1;
    }
    Ok(before + d)
}

/// What a program that draws a package needs to know before it asks for tiles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PackageView {
    /// The lowest and highest zoom the package has tiles for.
    pub min_zoom: u8,
    pub max_zoom: u8,
    /// Where the game's square sits on the map plane.
    pub projection: MercatorProjection,
    /// The game's own part of it, if the package goes on past it.
    pub home: Option<HomeBox>,
}

/// One of the archives in a package's file, each a PMTiles archive of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Archive {
    /// The package itself, with the tiles of the map.
    Map,
    /// The heights of the ground, if the package has them.
    Heights,
}

/// A finished package opened for reading (read-only).
#[derive(Debug)]
pub struct PmtilesPackage {
    file: Mutex<File>,
    header: Header,
    root: Vec<Entry>,
    metadata: serde_json::Value,
}

impl PmtilesPackage {
    /// Opens `path` after checking its size and SHA-256 against `manifest`, so
    /// a file that was cut short or altered is never opened as a map, then
    /// checks the metadata the client relies on.
    pub fn open_verified(path: &Path, manifest: &VectorManifest) -> Result<Self, PackageError> {
        let (sha256, size) = digest_file(path)?;
        if size != manifest.package_size {
            return Err(PackageError::Mismatch(format!(
                "{size} bytes, manifest says {}",
                manifest.package_size
            )));
        }
        if sha256 != manifest.sha256 {
            return Err(PackageError::Mismatch("sha256 differs".into()));
        }
        let package = Self::open(path)?;
        let expect = |name: &str, want: &str| -> Result<(), PackageError> {
            let got = package.metadata(name)?;
            if got.as_deref() == Some(want) {
                Ok(())
            } else {
                Err(PackageError::Mismatch(format!(
                    "metadata {name} is {got:?}, expected {want:?}"
                )))
            }
        };
        expect("schema_version", &VECTOR_SCHEMA_VERSION.to_string())?;
        expect("format", "pbf")?;
        expect("map_id", &manifest.map_id)?;
        expect("source_map_id", &manifest.source_map_id)?;
        expect("profile_id", &manifest.profile.id)?;
        expect("profile_name", &manifest.profile.name)?;
        Ok(package)
    }

    /// Opens an archive without checking it against a manifest: the header, the
    /// root directory and the metadata must be well formed.
    pub fn open(path: &Path) -> Result<Self, PackageError> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut head = [0_u8; HEADER_LEN];
        file.read_exact(&mut head)
            .map_err(|_| PackageError::Format("shorter than a header".into()))?;
        let header = Header::parse(&head, [COMPRESSION_GZIP, TILE_TYPE_MVT])?;
        let read = |file: &mut File, offset: u64, length: u64| -> Result<Vec<u8>, PackageError> {
            if offset.checked_add(length).is_none_or(|end| end > size) {
                return Err(PackageError::Format("a part beyond the file".into()));
            }
            let mut bytes = vec![0_u8; length as usize];
            file.seek(SeekFrom::Start(offset))?;
            file.read_exact(&mut bytes)?;
            Ok(bytes)
        };
        let root = decode_directory(&read(&mut file, header.root_offset, header.root_length)?)?;
        let metadata: serde_json::Value = serde_json::from_slice(&gunzip(&read(
            &mut file,
            header.metadata_offset,
            header.metadata_length,
        )?)?)?;
        Ok(Self {
            file: Mutex::new(file),
            header,
            root,
            metadata,
        })
    }

    fn read_at(&self, offset: u64, length: u64) -> Result<Vec<u8>, PackageError> {
        let mut bytes = vec![0_u8; usize::try_from(length).map_err(|_| too_big())?];
        let mut file = self.file.lock().map_err(|_| too_big())?;
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut bytes)
            .map_err(|_| PackageError::Format("a part beyond the file".into()))?;
        Ok(bytes)
    }

    /// The zoom range and the projection, for drawing the package.
    pub fn view(&self) -> Result<PackageView, PackageError> {
        let projection = self
            .metadata
            .get("projection")
            .cloned()
            .map(serde_json::from_value::<MercatorInfo>)
            .transpose()?
            .ok_or_else(|| PackageError::Format("no projection in the metadata".into()))?;
        if self.header.min_zoom > self.header.max_zoom {
            return Err(PackageError::Format("minimum zoom above maximum".into()));
        }
        // Only where to look first: one that makes no sense is as good as none.
        let home = self
            .metadata
            .get("home")
            .and_then(|v| serde_json::from_value::<HomeBox>(v.clone()).ok())
            .filter(|home| home.is_within(&projection.projection));
        Ok(PackageView {
            min_zoom: self.header.min_zoom,
            max_zoom: self.header.max_zoom,
            projection: projection.projection,
            home,
        })
    }

    /// A metadata value as text (a string as it is, anything else as JSON).
    pub fn metadata(&self, name: &str) -> Result<Option<String>, PackageError> {
        Ok(self.metadata.get(name).map(|v| match v {
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        }))
    }

    /// The gzip-compressed MVT bytes of a tile (`id` is XYZ), if the package has it.
    pub fn tile(&self, id: TileId) -> Result<Option<Vec<u8>>, PackageError> {
        let want = tile_id(id)?;
        let mut leaf: Vec<Entry>;
        let mut entries: &[Entry] = &self.root;
        // A leaf of leaves is not written; three levels is the format's limit.
        for _ in 0..3 {
            let idx = entries.partition_point(|e| e.tile_id <= want);
            let Some(entry) = idx.checked_sub(1).map(|i| entries[i]) else {
                return Ok(None);
            };
            if entry.run_length == 0 {
                let bytes = self.read_at(
                    self.header.leaves_offset + entry.offset,
                    u64::from(entry.length),
                )?;
                leaf = decode_directory(&bytes)?;
                entries = &leaf;
                continue;
            }
            if want >= entry.tile_id + u64::from(entry.run_length) {
                return Ok(None);
            }
            if entry.offset + u64::from(entry.length) > self.header.data_length {
                return Err(PackageError::Format("a tile beyond the tile data".into()));
            }
            return Ok(Some(self.read_at(
                self.header.data_offset + entry.offset,
                u64::from(entry.length),
            )?));
        }
        Err(PackageError::Format("directories nested too deep".into()))
    }

    /// The picture stored under `name`, if any.
    pub fn image(&self, name: &str) -> Result<Option<Vec<u8>>, PackageError> {
        let Some(at) = self.metadata.get(IMAGES_KEY).and_then(|i| i.get(name)) else {
            return Ok(None);
        };
        let (Some(offset), Some(length)) = (
            at.get(0).and_then(serde_json::Value::as_u64),
            at.get(1).and_then(serde_json::Value::as_u64),
        ) else {
            return Err(PackageError::Format(format!(
                "picture {name} is not indexed"
            )));
        };
        if length > MAX_IMAGE_BYTES {
            return Err(PackageError::Format(format!("picture {name} is too large")));
        }
        let at = (self.header.data_offset + self.header.data_length)
            .checked_add(offset)
            .ok_or_else(too_big)?;
        Ok(Some(self.read_at(at, length)?))
    }

    /// The names of the pictures the package holds, in no order that means anything.
    pub fn image_names(&self) -> impl Iterator<Item = &str> {
        self.metadata
            .get(IMAGES_KEY)
            .and_then(serde_json::Value::as_object)
            .into_iter()
            .flat_map(|images| images.keys().map(String::as_str))
    }

    /// The archive of the heights of the ground, if the package has them.
    pub fn heights(&self) -> Result<Option<Vec<u8>>, PackageError> {
        let Some((start, length)) = self.extent_of(Archive::Heights)? else {
            return Ok(None);
        };
        Ok(Some(self.read_at(start, length)?))
    }

    /// The bytes `first..=last` of an archive, for a PMTiles client that reads by range,
    /// or what there is of them before its end. `None` if the package has no such archive.
    pub fn archive_range(
        &self,
        archive: Archive,
        first: u64,
        last: u64,
    ) -> Result<Option<Vec<u8>>, PackageError> {
        let Some((start, length)) = self.extent_of(archive)? else {
            return Ok(None);
        };
        if first > last || first >= length {
            return Err(PackageError::Format("a range beyond the archive".into()));
        }
        let wanted = last.min(length - 1) - first + 1;
        if wanted > MAX_RANGE_BYTES {
            return Err(too_big());
        }
        Ok(Some(self.read_at(start + first, wanted)?))
    }

    /// Where an archive begins in the file and how long it is, checked against the file's size.
    fn extent_of(&self, archive: Archive) -> Result<Option<(u64, u64)>, PackageError> {
        let size = self.file.lock().map_err(|_| too_big())?.metadata()?.len();
        if archive == Archive::Map {
            return Ok(Some((0, size)));
        }
        let Some(at) = self.metadata.get(HEIGHTS_KEY) else {
            return Ok(None);
        };
        let number = |k: usize| at.get(k).and_then(serde_json::Value::as_u64);
        let (Some(offset), Some(length)) = (number(0), number(1)) else {
            return Err(PackageError::Format("the heights are not indexed".into()));
        };
        let start = (self.header.data_offset + self.header.data_length)
            .checked_add(offset)
            .ok_or_else(too_big)?;
        if start.checked_add(length).is_none_or(|end| end > size) {
            return Err(PackageError::Format("heights beyond the file".into()));
        }
        Ok(Some((start, length)))
    }

    /// How many tiles the package addresses.
    pub fn tile_count(&self) -> Result<u64, PackageError> {
        Ok(self.header.addressed)
    }
}

fn too_big() -> PackageError {
    PackageError::Format("too big to read".into())
}

/// An archive of [`height_archive`] opened for tests.
#[cfg(test)]
pub(crate) struct HeightArchive {
    bytes: Vec<u8>,
    header: Header,
    entries: Vec<Entry>,
}

#[cfg(test)]
impl HeightArchive {
    pub(crate) fn open(bytes: Vec<u8>) -> Result<Self, PackageError> {
        let header = Header::parse(&bytes, [COMPRESSION_NONE, TILE_TYPE_WEBP])?;
        let root = header.root_offset as usize;
        let entries = decode_directory(&bytes[root..root + header.root_length as usize])?;
        assert_eq!(header.leaves_length, 0, "few tiles need no leaves");
        assert_eq!(header.data_offset + header.data_length, bytes.len() as u64);
        Ok(Self {
            bytes,
            header,
            entries,
        })
    }

    pub(crate) fn zooms(&self) -> (u8, u8) {
        (self.header.min_zoom, self.header.max_zoom)
    }

    pub(crate) fn tile(&self, id: TileId) -> Result<Option<Vec<u8>>, PackageError> {
        let want = tile_id(id)?;
        Ok(self.entries.iter().find(|e| e.tile_id == want).map(|e| {
            let at = (self.header.data_offset + e.offset) as usize;
            self.bytes[at..at + e.length as usize].to_vec()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(zoom: u8, x: u32, y: u32) -> u64 {
        tile_id(TileId { zoom, x, y }).unwrap()
    }

    #[test]
    fn tile_ids_follow_the_hilbert_curve_of_the_format() {
        // The values of the format's own documentation and reference code.
        assert_eq!(id(0, 0, 0), 0);
        assert_eq!(id(1, 0, 0), 1);
        assert_eq!(id(1, 0, 1), 2);
        assert_eq!(id(1, 1, 1), 3);
        assert_eq!(id(1, 1, 0), 4);
        assert_eq!(id(2, 0, 0), 5);
        assert_eq!(id(2, 3, 0), 20);
        // Consecutive ids are neighbors, over a whole zoom.
        let mut by_id = vec![(0, 0); 64];
        for x in 0..8 {
            for y in 0..8 {
                by_id[(id(3, x, y) - 21) as usize] = (x as i64, y as i64);
            }
        }
        for pair in by_id.windows(2) {
            let d = (pair[0].0 - pair[1].0).abs() + (pair[0].1 - pair[1].1).abs();
            assert_eq!(d, 1, "{pair:?}");
        }
        assert!(
            tile_id(TileId {
                zoom: 2,
                x: 4,
                y: 0
            })
            .is_err()
        );
    }

    #[test]
    fn a_directory_encodes_and_decodes_to_the_same_entries() {
        let entries = vec![
            Entry {
                tile_id: 3,
                offset: 0,
                length: 10,
                run_length: 1,
            },
            Entry {
                tile_id: 4,
                offset: 10,
                length: 20,
                run_length: 3,
            },
            Entry {
                tile_id: 90,
                offset: 0,
                length: 10,
                run_length: 1,
            },
            Entry {
                tile_id: 91,
                offset: 500,
                length: 7,
                run_length: 1,
            },
        ];
        assert_eq!(
            decode_directory(&encode_directory(&entries).unwrap()).unwrap(),
            entries
        );
    }

    #[test]
    fn a_bad_directory_is_an_error_never_a_panic() {
        assert!(decode_directory(&[1, 2, 3]).is_err());
        assert!(decode_directory(&gzip(&[0xff; 12]).unwrap()).is_err());
        assert!(decode_directory(&gzip(&[5]).unwrap()).is_err());
    }

    #[test]
    fn many_tiles_split_into_leaf_directories_that_are_found_again() {
        // Enough tiles that the root alone is over its budget.
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let (mut id, mut offset) = (0_u64, 0_u64);
        let entries: Vec<Entry> = (0..40_000)
            .map(|_| {
                id += 1 + next() % 50;
                offset += next() % 9000;
                Entry {
                    tile_id: id,
                    offset,
                    length: 1 + (next() % 5000) as u32,
                    run_length: 1,
                }
            })
            .collect();
        let (root, leaves) = directories(&entries).unwrap();
        assert!(root.len() <= ROOT_BUDGET && !leaves.is_empty());
        let pointers = decode_directory(&root).unwrap();
        assert!(pointers.iter().all(|p| p.run_length == 0));
        let mut found = Vec::new();
        for p in &pointers {
            let at = p.offset as usize;
            found.extend(decode_directory(&leaves[at..at + p.length as usize]).unwrap());
        }
        assert_eq!(found, entries);
    }
}
