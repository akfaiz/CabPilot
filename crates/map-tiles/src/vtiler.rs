//! Turns road lines and prefab area outlines into the gzip-compressed vector
//! tiles of one zoom level: chain, simplify for the zoom, clip to the
//! tile with a buffer so joins stay seamless, quantize to tile units, encode as
//! MVT. The MVT format
//! itself does none of the clipping or simplification, so it is done here.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::sync::Mutex;

use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay::IntOverlayOptions;
use i_overlay::core::simplify::Simplify;
use i_overlay::i_float::int::point::IntPoint;

use rayon::prelude::*;

use crate::contour::ContourBand;
use crate::mercator::MercatorProjection;
use crate::mvt::{LayerBuilder, TileBuilder, TilePoint};
use crate::road::RoadClass;
use crate::tile::{ProjectionError, TileId};
use crate::world::Border;

/// One straight piece of road, in game coordinates (x east, z south, meters).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub a: [f64; 2],
    pub b: [f64; 2],
    pub class: RoadClass,
    /// A road the game flags as secret: the style draws it dashed, and the tile
    /// feature carries `secret` = `1`.
    pub secret: bool,
    /// How many roads it passes over: 0 on the ground, 1 over a road that is
    /// on the ground, 2 over one that is itself over another and so on. Capped at
    /// [`MAX_ROAD_LEVEL`]. Above 0 the tile feature carries `level` and the
    /// style draws it over the roads under it.
    pub level: u8,
}

/// A stretch of road near a crossing, to be drawn once more over the roads of its
/// level: in the shade its `rise` gives it, and without a casing.
#[derive(Clone, Debug, PartialEq)]
pub struct Fade {
    /// In game coordinates (x east, z south, meters).
    pub points: Vec<[f64; 2]>,
    pub class: RoadClass,
    /// As [`Line::level`].
    pub level: u8,
    /// How far the road is above (more than 0) or below (less than 0) the one it
    /// crosses: [`MAX_ROAD_RISE`] at the crossing, fading to 0 along the road.
    pub rise: i8,
}

/// The most a road can rise, and minus it the most it can sink. It fades out in this
/// many steps, too many to tell one from the next.
pub const MAX_ROAD_RISE: i8 = 16;

/// The `level` attribute of each level above the ground.
const LEVEL_TEXT: [&str; MAX_ROAD_LEVEL as usize + 1] = ["0", "1", "2", "3"];

/// The highest road level that is written; a road over more than this is drawn as this one.
pub const MAX_ROAD_LEVEL: u8 = 3;

/// Name of the road layer.
pub const LAYER_ROADS: &str = "roads";

/// Name of the layer of the shades of roads near a crossing.
pub const LAYER_FADES: &str = "fades";

/// Name of the layer of filled prefab areas (depots, service areas, parking, grass).
pub const LAYER_PREFABS: &str = "prefabs";

/// Name of the layer of ferry and train routes.
pub const LAYER_ROUTES: &str = "routes";

/// Name of the layer of building footprints, with their height.
pub const LAYER_BUILDINGS: &str = "buildings";

/// Name of the layer of elevation bands.
pub const LAYER_CONTOURS: &str = "contours";

/// Name of the layer of the coast line.
pub const LAYER_COAST: &str = "coast";

/// Name of the layer of the borders between countries and states.
pub const LAYER_BORDERS: &str = "borders";

/// Name of the layer of rivers, lakes and canals on the land.
pub const LAYER_WATER: &str = "water";

/// The first zoom whose tiles carry buildings: below it they are too small to
/// see and a map of 180,000 of them would only add bytes.
pub const BUILDINGS_MIN_ZOOM: u8 = 12;

/// Name of the layer of labelled places (cities).
pub const LAYER_PLACES: &str = "places";

/// Raise when a layer, an attribute or its meaning changes, or when the same game files give more on the map: it is part
/// of the map identity, so maps are built again.
pub const LAYER_SCHEMA_REVISION: u32 = 6;

/// Name of the layer of icons (gas stations, places to sleep).
pub const LAYER_POIS: &str = "pois";

/// Name of the layer of company logos.
pub const LAYER_LOGOS: &str = "logos";

/// What a road feature is grouped by: its class, whether it is secret, and its level.
type RoadKey = (RoadClass, bool, u8);

/// Tile units per tile side.
pub const DEFAULT_EXTENT: u32 = 4096;

/// Below this zoom the roads are an overview: the style draws every road as a thin
/// line, and a tile holds the roads of a whole region.
const OVERVIEW_BELOW_ZOOM: u8 = ROAD_LEVELS_MIN_ZOOM;
/// The first zoom whose tiles tell which road passes over which. Below it the roads are
/// too thin for it: there are no `fades`, and the roads are to come from
/// [`chain_flat`], in long runs.
pub const ROAD_LEVELS_MIN_ZOOM: u8 = 12;
/// Below this zoom, where the map is a small part of the world, a tile holds only
/// main roads and motorways.
const LOCAL_ROADS_MIN_ZOOM: u8 = 6;
/// The most points of a coast line or a border in one piece: a tile is cut from every piece whose
/// box it touches, and the coast of a continent has a box as big as the map.
const STROKE_PIECE_POINTS: usize = 64;
/// How far a road may move when simplified in an overview, in tile units (a tile is
/// drawn 512 px wide, 4096 units: 8 units are a pixel).
const OVERVIEW_TOLERANCE_UNITS: f64 = 2.0;
/// How far a road may move when simplified nearer than an overview, in tile units.
const NEAR_TOLERANCE_UNITS: f64 = 0.2;
/// A piece of road shorter than this in an overview is left out: it would be a
/// dot, and the roads it touches go on without it.
const OVERVIEW_MIN_PART_UNITS: f64 = 6.0;
/// Water smaller than this at a zoom, in square tile units, is left out: half a pixel.
const WATER_MIN_AREA_UNITS: f64 = 32.0;

/// A connected run of road in game coordinates (x east, z south, meters).
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline {
    pub points: Vec<[f64; 2]>,
    pub class: RoadClass,
    pub secret: bool,
    pub level: u8,
}

/// [`chain`] with every road on the ground, for the zooms below [`ROAD_LEVELS_MIN_ZOOM`].
#[must_use]
pub fn chain_flat(lines: &[Line]) -> Vec<Polyline> {
    chain_lines(lines.iter().map(|l| Line { level: 0, ..*l }))
}

/// Joins straight pieces of one class that meet end to start (exactly) into
/// polylines: first the ones that follow each other in `lines`, then the runs that
/// meet anywhere in it, at a point where exactly two runs of the same class, secrecy
/// and level end (a junction of three or more is left as it is). Pieces that do not
/// meet start a new polyline, and so does a piece of a road over another that turns
/// back on the one before it ([`FOLD_COS`]): joined, the two would be drawn with a
/// round tip. Long runs matter: simplifying cannot thin a road that is a hundred
/// pieces of two points.
/// Hidden roads (`RoadClass::Hidden`) are left out: they are not on the game's
/// map, so no tile carries them.
#[must_use]
pub fn chain(lines: &[Line]) -> Vec<Polyline> {
    chain_lines(lines.iter().copied())
}

fn chain_lines(lines: impl Iterator<Item = Line>) -> Vec<Polyline> {
    let mut out: Vec<Polyline> = Vec::new();
    for line in lines.filter(|l| l.class != RoadClass::Hidden) {
        if let Some(last) = out.last_mut()
            && last.class == line.class
            && last.secret == line.secret
            && last.level == line.level
            && last.points.last() == Some(&line.a)
            && !(line.level > 0 && folds_back(&last.points, line.b))
        {
            last.points.push(line.b);
            continue;
        }
        out.push(Polyline {
            points: vec![line.a, line.b],
            class: line.class,
            secret: line.secret,
            level: line.level,
        });
    }
    join_at_ends(out)
}

/// The most rounds of [`join_at_ends`]: each joins runs in pairs, so a road of
/// n pieces is whole in about log2(n) rounds.
const MAX_JOIN_ROUNDS: usize = 40;

/// Joins the polylines that meet end to end where no other of their kind ends.
/// The order of the result follows the first polyline of each join, so the same
/// input gives the same output.
fn join_at_ends(mut lines: Vec<Polyline>) -> Vec<Polyline> {
    type End = (RoadClass, bool, u8, [u64; 2]);
    // Only a pair can be joined. Keep it in the map without allocating a
    // separate list at every road end.
    enum Runs {
        One(usize),
        Pair(usize, usize),
        Junction,
    }
    // `+ 0.0` makes -0.0 and 0.0 one point, as `==` has them.
    let end_of = |line: &Polyline, p: [f64; 2]| -> End {
        (
            line.class,
            line.secret,
            line.level,
            [(p[0] + 0.0).to_bits(), (p[1] + 0.0).to_bits()],
        )
    };
    for _ in 0..MAX_JOIN_ROUNDS {
        // Which polylines end at each point (a closed one is there twice).
        let mut ends: HashMap<End, Runs> = HashMap::with_capacity(lines.len() * 2);
        for (i, line) in lines.iter().enumerate() {
            let (Some(first), Some(last)) = (line.points.first(), line.points.last()) else {
                continue;
            };
            for point in [first, last] {
                ends.entry(end_of(line, *point))
                    .and_modify(|runs| {
                        *runs = match *runs {
                            Runs::One(j) => Runs::Pair(j, i),
                            _ => Runs::Junction,
                        };
                    })
                    .or_insert(Runs::One(i));
            }
        }
        let mut joined = false;
        let mut used = vec![false; lines.len()];
        for i in 0..lines.len() {
            for at_end in [true, false] {
                if used[i] || lines[i].points.len() < 2 {
                    break;
                }
                let point = if at_end {
                    lines[i].points[lines[i].points.len() - 1]
                } else {
                    lines[i].points[0]
                };
                let Some(&Runs::Pair(first, second)) = ends.get(&end_of(&lines[i], point)) else {
                    continue;
                };
                let j = if first == i { second } else { first };
                if j == i || used[j] || lines[j].points.len() < 2 {
                    continue;
                }
                // The first run ends at `point`, the second starts there.
                let mut head = std::mem::take(&mut lines[i].points);
                if !at_end {
                    head.reverse();
                }
                let mut tail = std::mem::take(&mut lines[j].points);
                if tail[0] != point {
                    tail.reverse();
                }
                if tail[0] != point || (lines[i].level > 0 && folds_back(&head, tail[1])) {
                    // Not a clean meeting (or a fold over another road): put them back.
                    if !at_end {
                        head.reverse();
                    }
                    lines[i].points = head;
                    lines[j].points = tail;
                    continue;
                }
                head.extend_from_slice(&tail[1..]);
                lines[i].points = head;
                used[i] = true;
                used[j] = true;
                joined = true;
            }
        }
        lines.retain(|line| !line.points.is_empty());
        if !joined {
            break;
        }
    }
    lines
}

/// How long a line is, in the units of its points.
fn length_of(points: &[[f64; 2]]) -> f64 {
    points
        .windows(2)
        .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
        .sum()
}

/// Cosine of the turn from which a road over another is cut in two: past 120
/// degrees it turns back on itself (a prefab's fork, walked out one branch and
/// back along the other).
const FOLD_COS: f64 = -0.5;

/// Whether going on from the end of `points` to `next` turns back sharply.
fn folds_back(points: &[[f64; 2]], next: [f64; 2]) -> bool {
    let [.., before, end] = points else {
        return false;
    };
    let from = [end[0] - before[0], end[1] - before[1]];
    let to = [next[0] - end[0], next[1] - end[1]];
    let (a, b) = (from[0].hypot(from[1]), to[0].hypot(to[1]));
    a > 0.0 && b > 0.0 && (from[0] * to[0] + from[1] * to[1]) / (a * b) < FOLD_COS
}

/// The color the game's own map gives a prefab area, from the prefab's color
/// flags (bit 0 "drawn over roads" is not kept). By the SCS Blender Tools `Light` is
/// for areas one can enter, `Dark` for buildings, and `Green` for grass and what is
/// closed off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AreaColor {
    Light,
    Dark,
    Green,
    Other,
}

impl AreaColor {
    #[must_use]
    pub fn from_flags(flags: u8) -> Self {
        if flags & 0b0010 != 0 {
            Self::Light
        } else if flags & 0b0100 != 0 {
            Self::Dark
        } else if flags & 0b1000 != 0 {
            Self::Green
        } else {
            Self::Other
        }
    }

    /// The color of a map area item from the game's color index: 0 road
    /// (the same fill as a prefab with no color flag), 1 light, 2 dark, 3
    /// green. The navigation colors (4 to 8) are not on the map: `None`.
    #[must_use]
    pub fn from_map_area(index: u32) -> Option<Self> {
        match index {
            0 => Some(Self::Other),
            1 => Some(Self::Light),
            2 => Some(Self::Dark),
            3 => Some(Self::Green),
            _ => None,
        }
    }

    /// The value of the `color` attribute in the `prefabs` layer.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Green => "green",
            Self::Other => "other",
        }
    }
}

/// A filled area in game coordinates (x east, z south, meters): the outline of a
/// placed prefab. The ring is closed implicitly (the first point is not
/// repeated) and has no holes.
#[derive(Clone, Debug, PartialEq)]
pub struct Area {
    pub ring: Vec<[f64; 2]>,
    pub color: AreaColor,
}

/// The footprint of a building in game coordinates (x east, z south, meters),
/// closed implicitly, and how tall it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Building {
    pub ring: Vec<[f64; 2]>,
    /// Whole meters.
    pub height: u16,
}

/// A ferry or train line in game coordinates (x east, z south, meters).
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub points: Vec<[f64; 2]>,
    /// `ferry` or `train`.
    pub kind: String,
    /// The ends, for example `Calais – Dover` (may be empty).
    pub name: String,
}

/// A named point in game coordinates (x east, z south, meters): a city label.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub position: [f64; 2],
    pub name: String,
    /// 1 is the most important. Written as the string attribute `rank`.
    pub rank: u8,
    /// The first zoom level that carries the place: lesser places are left out of
    /// the small zooms so a tile does not hold labels nobody can read there.
    pub min_zoom: u8,
}

/// A place that gets an icon in game coordinates (x east, z south, meters).
#[derive(Clone, Debug, PartialEq)]
pub struct Poi {
    pub position: [f64; 2],
    /// What it is (`gas`, `parking`, `service`, ...): the string attribute `kind`.
    pub kind: String,
    /// What the map writes beside the icon: the string attribute `name`, left out when empty.
    pub name: String,
    /// The first zoom level that carries it.
    pub min_zoom: u8,
}

/// The point layers of a tile.
#[derive(Clone, Copy, Debug, Default)]
pub struct Points<'a> {
    pub places: &'a [Place],
    pub pois: &'a [Poi],
    /// Company logos: `kind` is the image name, written as the attribute `logo`.
    pub logos: &'a [Poi],
    /// Building footprints: the `buildings` layer, from [`BUILDINGS_MIN_ZOOM`].
    pub buildings: &'a [Building],
    /// The shades of roads near a crossing: the `fades` layer, from [`ROAD_LEVELS_MIN_ZOOM`].
    pub fades: &'a [Fade],
    /// Ferry and train lines: the `routes` layer.
    pub routes: &'a [Route],
    /// Elevation bands for this zoom (the caller cuts them at a resolution that suits it):
    /// the `contours` layer, the string attribute `elevation` in meters.
    pub contours: &'a [ContourBand],
    /// The coast and the banks of water as lines (a closed ring repeats its first point), in game
    /// meters: the `coast` layer, simplified for the zoom.
    pub coast: &'a [Vec<[f64; 2]>],
    /// The borders of the countries and states in game meters: the `borders` layer,
    /// simplified for the zoom, the string attribute `kind`.
    pub borders: &'a [Border],
    /// Water on the land, each the rings of its outline and its islands (closed
    /// implicitly), in game meters: the `water` layer, simplified for the zoom.
    pub water: &'a [Vec<Vec<[f64; 2]>>],
    /// The sea as rings that meet and do not overlap (the caller cuts them at a
    /// resolution that suits the zoom): one more feature of the `water` layer.
    pub sea: &'a [Vec<[f64; 2]>],
}

/// How tiles are cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VectorSettings {
    /// Tile units per tile side.
    pub extent: u32,
    /// Extra units kept around each tile so lines continue across its edge.
    pub buffer: u32,
    /// Simplification tolerance, in tile units at the zoom being built.
    pub tolerance_units: f64,
}

impl Default for VectorSettings {
    fn default() -> Self {
        Self {
            extent: DEFAULT_EXTENT,
            buffer: 64,
            tolerance_units: 0.75,
        }
    }
}

/// A finished tile: its place (XYZ, row 0 north) and its gzip-compressed MVT bytes.
#[derive(Clone, Debug)]
pub struct VectorTile {
    pub id: TileId,
    pub data: Vec<u8>,
}

/// Why a zoom level could not be built.
#[derive(Debug)]
pub enum VectorBuildError<E> {
    Projection(ProjectionError),
    Compress(std::io::Error),
    /// The receiver of the tiles failed.
    Sink(E),
}

impl<E: std::fmt::Display> std::fmt::Display for VectorBuildError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Projection(e) => write!(f, "{e}"),
            Self::Compress(e) => write!(f, "cannot compress a tile: {e}"),
            Self::Sink(e) => write!(f, "{e}"),
        }
    }
}

impl<E: std::fmt::Debug + std::fmt::Display> std::error::Error for VectorBuildError<E> {}

/// Builds every tile of `zoom` that has something in it and hands each to
/// `sink`, row by row (north to south, west to east). Polylines with a
/// non-finite coordinate are ignored. Returns the number of tiles written.
pub fn build_zoom<E>(
    projection: &MercatorProjection,
    lines: &[Polyline],
    zoom: u8,
    settings: &VectorSettings,
    sink: impl FnMut(VectorTile) -> Result<(), E>,
) -> Result<usize, VectorBuildError<E>> {
    build_zoom_with_areas(projection, lines, &[], zoom, settings, sink)
}

/// Where a point lands: its tile (row, column) and its fractional tile coordinates.
type Spot = ((u32, u32), [f64; 2]);

/// The area inside a ring that is closed implicitly.
fn ring_area(ring: &[[f64; 2]]) -> f64 {
    let next = ring.iter().cycle().skip(1);
    let twice: f64 = ring
        .iter()
        .zip(next)
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum();
    twice.abs() / 2.0
}

/// What a line that is no road is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stroke {
    Coast,
    StateBorder,
    CountryBorder,
}

/// What one tile holds: indices into the road shapes and the area shapes.
#[derive(Default)]
struct Bucket {
    lines: Vec<u32>,
    fades: Vec<u32>,
    areas: Vec<u32>,
    places: Vec<u32>,
    pois: Vec<u32>,
    logos: Vec<u32>,
    buildings: Vec<u32>,
    routes: Vec<u32>,
    contours: Vec<u32>,
    strokes: Vec<u32>,
    water: Vec<u32>,
    sea: Vec<u32>,
}

/// [`build_zoom`] with a `prefabs` layer of filled areas under the roads.
/// Areas with a non-finite coordinate, or that collapse to nothing at this
/// zoom, are ignored.
pub fn build_zoom_with_areas<E>(
    projection: &MercatorProjection,
    lines: &[Polyline],
    areas: &[Area],
    zoom: u8,
    settings: &VectorSettings,
    sink: impl FnMut(VectorTile) -> Result<(), E>,
) -> Result<usize, VectorBuildError<E>> {
    build_zoom_full(
        projection,
        lines,
        areas,
        &Points::default(),
        zoom,
        settings,
        sink,
    )
}

/// How many tiles are made before they are handed on.
const TILES_AT_ONCE: usize = 1024;

/// Most repeated tiles are small patches of level land or sea. Cache by the
/// exact MVT bytes for one zoom, across batches. The writer still deduplicates
/// all tiles, including large ones and those evicted from this cache.
struct TileCache {
    hash: RandomState,
    slots: Vec<Mutex<Option<CachedTile>>>,
}

struct CachedTile {
    raw: Vec<u8>,
    gzip: Vec<u8>,
}

impl TileCache {
    const MAX_BYTES: usize = 256;
    fn new() -> Self {
        Self {
            hash: RandomState::new(),
            slots: (0..4096).map(|_| Mutex::new(None)).collect(),
        }
    }

    fn compress(&self, raw: Vec<u8>) -> std::io::Result<Vec<u8>> {
        if raw.len() > Self::MAX_BYTES {
            return gzip_tile(&raw);
        }
        // Lock only this slot so unrelated tiles can compress in parallel.
        // A collision replaces one entry and never changes the output.
        let at = self.hash.hash_one(&raw) as usize % self.slots.len();
        let mut slot = self.slots[at].lock().expect("tile cache poisoned");
        if let Some(tile) = &*slot
            && tile.raw == raw
        {
            return Ok(tile.gzip.clone());
        }
        let data = gzip_tile(&raw)?;
        *slot = Some(CachedTile {
            raw,
            gzip: data.clone(),
        });
        Ok(data)
    }
}

/// Reuse the deflate workspace on each Rayon worker. GzEncoder has no reset,
/// so wrap the raw deflate stream with its default gzip header and trailer.
fn gzip_tile(raw: &[u8]) -> std::io::Result<Vec<u8>> {
    thread_local! {
        static ENCODER: Cell<Option<DeflateEncoder<Vec<u8>>>> = const { Cell::new(None) };
    }
    // RFC 1952: deflate, no optional fields, zero timestamp, default level, unknown OS.
    const HEADER: [u8; 10] = [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255];
    let mut encoder = ENCODER
        .take()
        .unwrap_or_else(|| DeflateEncoder::new(Vec::new(), Compression::default()));
    encoder.get_mut().extend_from_slice(&HEADER);
    encoder.write_all(raw)?;
    // Finish this tile and reset the dictionary before handing the encoder back.
    let mut data = encoder.reset(Vec::new())?;
    ENCODER.set(Some(encoder));
    let mut crc = Crc::new();
    crc.update(raw);
    data.extend_from_slice(&crc.sum().to_le_bytes());
    data.extend_from_slice(&crc.amount().to_le_bytes());
    Ok(data)
}

/// [`build_zoom_with_areas`] with a `places` layer of named points and a `pois`
/// layer of icons on top. A
/// point is written once, in the tile that holds it (labels are placed across
/// tile edges by the renderer, so no buffer copy is needed). Places with an
/// empty name or a non-finite coordinate, or whose `min_zoom` is above `zoom`,
/// are ignored.
pub fn build_zoom_full<E>(
    projection: &MercatorProjection,
    lines: &[Polyline],
    areas: &[Area],
    points: &Points<'_>,
    zoom: u8,
    settings: &VectorSettings,
    mut sink: impl FnMut(VectorTile) -> Result<(), E>,
) -> Result<usize, VectorBuildError<E>> {
    let unit_meters = projection
        .meters_per_unit(zoom, settings.extent)
        .map_err(VectorBuildError::Projection)?;
    let tolerance = settings.tolerance_units * unit_meters;
    let overview = zoom < OVERVIEW_BELOW_ZOOM;
    let road_tolerance = if overview {
        tolerance.max(OVERVIEW_TOLERANCE_UNITS * unit_meters)
    } else {
        // A shade lies on its road only if both keep to the same points, so few may go.
        tolerance.min(NEAR_TOLERANCE_UNITS * unit_meters)
    };
    let side = 1_u32 << zoom;
    let extent = f64::from(settings.extent);
    let pad = f64::from(settings.buffer) / extent;

    // The tiles a shape reaches, with the buffer, or None if it is off the map.
    let reach = |shape: &[[f64; 2]]| -> Option<(u32, u32, u32, u32)> {
        let range = |axis: usize| -> Option<(u32, u32)> {
            let lo = shape.iter().map(|p| p[axis]).fold(f64::MAX, f64::min) - pad;
            let hi = shape.iter().map(|p| p[axis]).fold(f64::MIN, f64::max) + pad;
            let last = f64::from(side) - f64::EPSILON;
            (hi >= 0.0 && lo < f64::from(side))
                .then(|| (lo.floor().max(0.0) as u32, hi.floor().min(last) as u32))
        };
        let (x0, x1) = range(0)?;
        let (y0, y1) = range(1)?;
        Some((x0, x1, y0, y1))
    };

    // Shapes in fractional tile coordinates, and which tiles each one reaches.
    let mut shapes: Vec<(RoadKey, Vec<[f64; 2]>)> = Vec::new();
    let mut area_shapes: Vec<(AreaColor, Vec<[f64; 2]>)> = Vec::new();
    let mut buckets: BTreeMap<(u32, u32), Bucket> = BTreeMap::new();
    for line in lines {
        // `chain` leaves these out already; a caller's own polylines are held to it too.
        if line.class == RoadClass::Hidden {
            continue;
        }
        if zoom < LOCAL_ROADS_MIN_ZOOM
            && !matches!(line.class, RoadClass::Main | RoadClass::Motorway)
        {
            continue;
        }
        if line.points.len() < 2 || !line.points.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        let simplified = simplify(&line.points, road_tolerance);
        if simplified.len() < 2 {
            continue;
        }
        let mut shape = Vec::with_capacity(simplified.len());
        for p in &simplified {
            let (fx, fy) = projection
                .tile_position(p[0], p[1], zoom)
                .map_err(VectorBuildError::Projection)?;
            shape.push([fx, fy]);
        }
        let Some((x0, x1, y0, y1)) = reach(&shape) else {
            continue;
        };
        let index = shapes.len() as u32;
        shapes.push((
            (line.class, line.secret, line.level.min(MAX_ROAD_LEVEL)),
            shape,
        ));
        for y in y0..=y1 {
            for x in x0..=x1 {
                buckets.entry((y, x)).or_default().lines.push(index);
            }
        }
    }
    for area in areas {
        if area.ring.len() < 3 || !area.ring.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        // Simplify the closed loop, then drop the repeated closing point.
        let mut closed = area.ring.clone();
        closed.push(area.ring[0]);
        let mut simplified = simplify(&closed, tolerance);
        simplified.pop();
        if simplified.len() < 3 {
            continue;
        }
        let mut shape = Vec::with_capacity(simplified.len());
        for p in &simplified {
            let (fx, fy) = projection
                .tile_position(p[0], p[1], zoom)
                .map_err(VectorBuildError::Projection)?;
            shape.push([fx, fy]);
        }
        let Some((x0, x1, y0, y1)) = reach(&shape) else {
            continue;
        };
        let index = area_shapes.len() as u32;
        area_shapes.push((area.color, shape));
        for y in y0..=y1 {
            for x in x0..=x1 {
                buckets.entry((y, x)).or_default().areas.push(index);
            }
        }
    }

    let mut fade_shapes: Vec<(usize, Vec<[f64; 2]>)> = Vec::new();
    for (fade_index, fade) in points.fades.iter().enumerate() {
        if zoom < ROAD_LEVELS_MIN_ZOOM || !fade.points.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        let simplified = simplify(&fade.points, road_tolerance);
        let mut shape = Vec::with_capacity(simplified.len());
        for p in &simplified {
            let (fx, fy) = projection
                .tile_position(p[0], p[1], zoom)
                .map_err(VectorBuildError::Projection)?;
            shape.push([fx, fy]);
        }
        let Some((x0, x1, y0, y1)) = reach(&shape) else {
            continue;
        };
        let index = fade_shapes.len() as u32;
        fade_shapes.push((fade_index, shape));
        for y in y0..=y1 {
            for x in x0..=x1 {
                buckets.entry((y, x)).or_default().fades.push(index);
            }
        }
    }

    // Ferry and train lines.
    let mut route_shapes: Vec<(usize, Vec<[f64; 2]>)> = Vec::new();
    for (route_index, route) in points.routes.iter().enumerate() {
        if route.points.len() < 2 || !route.points.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        let simplified = simplify(&route.points, tolerance);
        let mut shape = Vec::with_capacity(simplified.len());
        for p in &simplified {
            let (fx, fy) = projection
                .tile_position(p[0], p[1], zoom)
                .map_err(VectorBuildError::Projection)?;
            shape.push([fx, fy]);
        }
        let Some((x0, x1, y0, y1)) = reach(&shape) else {
            continue;
        };
        let index = route_shapes.len() as u32;
        route_shapes.push((route_index, shape));
        for y in y0..=y1 {
            for x in x0..=x1 {
                buckets.entry((y, x)).or_default().routes.push(index);
            }
        }
    }

    // Building footprints, from the zoom they are worth carrying.
    let mut building_shapes: Vec<(u16, Vec<[f64; 2]>)> = Vec::new();
    if zoom >= BUILDINGS_MIN_ZOOM {
        for building in points.buildings {
            if building.ring.len() < 3 || !building.ring.iter().flatten().all(|v| v.is_finite()) {
                continue;
            }
            let mut shape = Vec::with_capacity(building.ring.len());
            for p in &building.ring {
                let (fx, fy) = projection
                    .tile_position(p[0], p[1], zoom)
                    .map_err(VectorBuildError::Projection)?;
                shape.push([fx, fy]);
            }
            let Some((x0, x1, y0, y1)) = reach(&shape) else {
                continue;
            };
            let index = building_shapes.len() as u32;
            building_shapes.push((building.height, shape));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    buckets.entry((y, x)).or_default().buildings.push(index);
                }
            }
        }
    }

    // Elevation bands: pieces already cut for this zoom, so no simplifying.
    let mut contour_shapes: Vec<(i32, Vec<[f64; 2]>)> = Vec::new();
    for band in points.contours {
        if band.ring.len() < 3 || !band.ring.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        let mut shape = Vec::with_capacity(band.ring.len());
        for p in &band.ring {
            let (fx, fy) = projection
                .tile_position(p[0], p[1], zoom)
                .map_err(VectorBuildError::Projection)?;
            shape.push([fx, fy]);
        }
        let Some((x0, x1, y0, y1)) = reach(&shape) else {
            continue;
        };
        let index = contour_shapes.len() as u32;
        contour_shapes.push((band.elevation, shape));
        for y in y0..=y1 {
            for x in x0..=x1 {
                buckets.entry((y, x)).or_default().contours.push(index);
            }
        }
    }

    // The coast and the borders: lines like the routes, simplified for the zoom.
    let mut stroke_shapes: Vec<(Stroke, Vec<[f64; 2]>)> = Vec::new();
    let coast = points.coast.iter().map(|line| (Stroke::Coast, line));
    let borders = (points.borders.iter()).map(|border| {
        let stroke = if border.is_of_states() {
            Stroke::StateBorder
        } else {
            Stroke::CountryBorder
        };
        (stroke, &border.points)
    });
    for (stroke, line) in coast.chain(borders) {
        if line.len() < 2 || !line.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        let simplified = simplify(line, tolerance);
        if simplified.len() < 2 {
            continue;
        }
        let mut shape = Vec::with_capacity(simplified.len());
        for p in &simplified {
            let (fx, fy) = projection
                .tile_position(p[0], p[1], zoom)
                .map_err(VectorBuildError::Projection)?;
            shape.push([fx, fy]);
        }
        // Pieces that share their end points.
        for start in (0..shape.len() - 1).step_by(STROKE_PIECE_POINTS - 1) {
            let piece = &shape[start..(start + STROKE_PIECE_POINTS).min(shape.len())];
            let Some((x0, x1, y0, y1)) = reach(piece) else {
                continue;
            };
            let index = stroke_shapes.len() as u32;
            stroke_shapes.push((stroke, piece.to_vec()));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    buckets.entry((y, x)).or_default().strokes.push(index);
                }
            }
        }
    }

    // Water: outlines like the areas, but for the ones too small to see.
    let mut water_shapes: Vec<Vec<Vec<[f64; 2]>>> = Vec::new();
    for rings in points.water {
        let mut shape: Vec<Vec<[f64; 2]>> = Vec::with_capacity(rings.len());
        for (at, ring) in rings.iter().enumerate() {
            let usable = ring.len() >= 3 && ring.iter().flatten().all(|v| v.is_finite());
            let mut simplified = Vec::new();
            if usable {
                let mut closed = ring.clone();
                closed.push(ring[0]);
                simplified = simplify(&closed, tolerance);
                simplified.pop();
            }
            if ring_area(&simplified) < WATER_MIN_AREA_UNITS * unit_meters * unit_meters {
                // Without its outline there is nothing for an island to be in.
                if at == 0 {
                    break;
                }
                continue;
            }
            let mut placed = Vec::with_capacity(simplified.len());
            for p in &simplified {
                let (fx, fy) = projection
                    .tile_position(p[0], p[1], zoom)
                    .map_err(VectorBuildError::Projection)?;
                placed.push([fx, fy]);
            }
            shape.push(placed);
        }
        let Some((x0, x1, y0, y1)) = shape.first().and_then(|outline| reach(outline)) else {
            continue;
        };
        let index = water_shapes.len() as u32;
        water_shapes.push(shape);
        for y in y0..=y1 {
            for x in x0..=x1 {
                buckets.entry((y, x)).or_default().water.push(index);
            }
        }
    }

    // The sea: pieces like the elevation bands.
    let mut sea_shapes: Vec<Vec<[f64; 2]>> = Vec::new();
    for ring in points.sea {
        if ring.len() < 3 || !ring.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        let mut shape = Vec::with_capacity(ring.len());
        for p in ring {
            let (fx, fy) = projection
                .tile_position(p[0], p[1], zoom)
                .map_err(VectorBuildError::Projection)?;
            shape.push([fx, fy]);
        }
        let Some((x0, x1, y0, y1)) = reach(&shape) else {
            continue;
        };
        let index = sea_shapes.len() as u32;
        sea_shapes.push(shape);
        for y in y0..=y1 {
            for x in x0..=x1 {
                buckets.entry((y, x)).or_default().sea.push(index);
            }
        }
    }

    // Points: the tile that holds each one, and its place in that tile.
    let locate = |position: [f64; 2]| -> Result<Option<Spot>, _> {
        let (fx, fy) = projection
            .tile_position(position[0], position[1], zoom)
            .map_err(VectorBuildError::Projection)?;
        if fx < 0.0 || fy < 0.0 || fx >= f64::from(side) || fy >= f64::from(side) {
            return Ok(None);
        }
        Ok(Some(((fy.floor() as u32, fx.floor() as u32), [fx, fy])))
    };
    let mut place_spots: Vec<(usize, [f64; 2])> = Vec::new();
    for (index, place) in points.places.iter().enumerate() {
        if place.name.trim().is_empty()
            || place.min_zoom > zoom
            || !place.position.iter().all(|v| v.is_finite())
        {
            continue;
        }
        if let Some((key, at)) = locate(place.position)? {
            buckets
                .entry(key)
                .or_default()
                .places
                .push(place_spots.len() as u32);
            place_spots.push((index, at));
        }
    }
    let mut poi_spots: Vec<(usize, [f64; 2])> = Vec::new();
    let mut logo_spots: Vec<(usize, [f64; 2])> = Vec::new();
    for (list, spots, is_logo) in [
        (points.pois, &mut poi_spots, false),
        (points.logos, &mut logo_spots, true),
    ] {
        for (index, poi) in list.iter().enumerate() {
            if poi.kind.trim().is_empty()
                || poi.min_zoom > zoom
                || !poi.position.iter().all(|v| v.is_finite())
            {
                continue;
            }
            if let Some((key, at)) = locate(poi.position)? {
                let bucket = buckets.entry(key).or_default();
                let slot = spots.len() as u32;
                if is_logo {
                    bucket.logos.push(slot);
                } else {
                    bucket.pois.push(slot);
                }
                spots.push((index, at));
            }
        }
    }

    let low = -f64::from(settings.buffer);
    let high = extent + f64::from(settings.buffer);
    let cache = TileCache::new();
    let make = |((y, x), bucket): ((u32, u32), Bucket)| -> std::io::Result<Option<VectorTile>> {
        let (left, top) = (f64::from(x), f64::from(y));
        let to_tile = |shape: &[[f64; 2]]| -> Vec<[f64; 2]> {
            shape
                .iter()
                .map(|p| [(p[0] - left) * extent, (p[1] - top) * extent])
                .collect()
        };
        let mut by_class: BTreeMap<RoadKey, Vec<Vec<TilePoint>>> = BTreeMap::new();
        for index in bucket.lines {
            let (class, shape) = &shapes[index as usize];
            for part in clip_polyline(&to_tile(shape), low, high) {
                if overview && length_of(&part) < OVERVIEW_MIN_PART_UNITS {
                    continue;
                }
                let points = quantize(&part);
                if points.len() >= 2 {
                    by_class.entry(*class).or_default().push(points);
                }
            }
        }
        let mut by_color: BTreeMap<AreaColor, Vec<Vec<TilePoint>>> = BTreeMap::new();
        for index in bucket.areas {
            let (color, shape) = &area_shapes[index as usize];
            let mut ring = quantize(&clip_polygon(&to_tile(shape), low, high));
            if ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            if ring.len() >= 3 {
                by_color.entry(*color).or_default().push(ring);
            }
        }
        let mut by_height: BTreeMap<u16, Vec<Vec<TilePoint>>> = BTreeMap::new();
        for index in bucket.buildings {
            let (height, shape) = &building_shapes[index as usize];
            let mut ring = quantize(&clip_polygon(&to_tile(shape), low, high));
            if ring.len() > 1 && ring.first() == ring.last() {
                ring.pop();
            }
            if ring.len() >= 3 {
                by_height.entry(*height).or_default().push(ring);
            }
        }
        let mut sea = LayerBuilder::new(LAYER_ROUTES, settings.extent);
        for index in bucket.routes {
            let (route_index, shape) = &route_shapes[index as usize];
            let route = &points.routes[*route_index];
            let parts: Vec<Vec<TilePoint>> = clip_polyline(&to_tile(shape), low, high)
                .iter()
                .map(|part| quantize(part))
                .filter(|part| part.len() >= 2)
                .collect();
            if !parts.is_empty() {
                sea.add_line_string(&parts, &[("kind", &route.kind), ("name", &route.name)]);
            }
        }
        let mut layer = LayerBuilder::new(LAYER_ROADS, settings.extent);
        for ((class, secret, level), parts) in &by_class {
            let mut tags = vec![("class", class.name())];
            if *secret {
                tags.push(("secret", "1"));
            }
            if *level > 0 {
                tags.push(("level", LEVEL_TEXT[usize::from(*level)]));
            }
            layer.add_line_string(parts, &tags);
        }
        // In the order of the rise, so where two overlap the one that has sunk less is on top.
        let mut by_rise: BTreeMap<(u8, i8, RoadClass), Vec<Vec<TilePoint>>> = BTreeMap::new();
        for index in bucket.fades {
            let (fade_index, shape) = &fade_shapes[index as usize];
            let fade = &points.fades[*fade_index];
            let key = (
                fade.level.min(MAX_ROAD_LEVEL),
                fade.rise.clamp(-MAX_ROAD_RISE, MAX_ROAD_RISE),
                fade.class,
            );
            for part in clip_polyline(&to_tile(shape), low, high) {
                let points = quantize(&part);
                if points.len() >= 2 {
                    by_rise.entry(key).or_default().push(points);
                }
            }
        }
        let mut shades = LayerBuilder::new(LAYER_FADES, settings.extent);
        for ((level, rise, class), parts) in &by_rise {
            let rise = rise.to_string();
            let mut tags = vec![("class", class.name()), ("rise", rise.as_str())];
            if *level > 0 {
                tags.push(("level", LEVEL_TEXT[usize::from(*level)]));
            }
            shades.add_line_string(parts, &tags);
        }
        let mut by_elevation: BTreeMap<i32, Vec<Vec<TilePoint>>> = BTreeMap::new();
        for index in bucket.contours {
            let (elevation, shape) = &contour_shapes[index as usize];
            let ring = quantize(&clip_polygon(&to_tile(shape), low, high));
            if ring.len() >= 3 {
                by_elevation.entry(*elevation).or_default().push(ring);
            }
        }
        let mut ground = LayerBuilder::new(LAYER_CONTOURS, settings.extent);
        for (elevation, rings) in &by_elevation {
            ground.add_polygon(rings, &[("elevation", &elevation.to_string())]);
        }
        let mut inland = LayerBuilder::new(LAYER_WATER, settings.extent);
        let at_sea: Vec<Vec<TilePoint>> = (bucket.sea.iter())
            .map(|index| {
                quantize(&clip_polygon(
                    &to_tile(&sea_shapes[*index as usize]),
                    low,
                    high,
                ))
            })
            .collect();
        inland.add_polygon(&at_sea, &[]);
        for index in bucket.water {
            let rings: Vec<Vec<TilePoint>> = water_shapes[index as usize]
                .iter()
                .map(|ring| quantize(&clip_polygon(&to_tile(ring), low, high)))
                .collect();
            for shape in untangled(&rings) {
                inland.add_polygon_with_holes(&shape, &[]);
            }
        }
        let mut by_stroke: BTreeMap<Stroke, Vec<Vec<TilePoint>>> = BTreeMap::new();
        for index in bucket.strokes {
            let (stroke, shape) = &stroke_shapes[index as usize];
            for part in clip_polyline(&to_tile(shape), low, high) {
                let points = quantize(&part);
                if points.len() >= 2 {
                    by_stroke.entry(*stroke).or_default().push(points);
                }
            }
        }
        let mut shore = LayerBuilder::new(LAYER_COAST, settings.extent);
        let mut borders = LayerBuilder::new(LAYER_BORDERS, settings.extent);
        for (stroke, parts) in &by_stroke {
            match stroke {
                Stroke::Coast => shore.add_line_string(parts, &[]),
                Stroke::StateBorder => borders.add_line_string(parts, &[("kind", "state")]),
                Stroke::CountryBorder => borders.add_line_string(parts, &[("kind", "country")]),
            };
        }
        let mut blocks = LayerBuilder::new(LAYER_BUILDINGS, settings.extent);
        for (height, rings) in &by_height {
            // One feature per ring: a polygon feature holds the rings of one
            // shape (outer, then holes), and these are separate buildings.
            for ring in rings {
                blocks.add_polygon(
                    std::slice::from_ref(ring),
                    &[("height", &height.to_string())],
                );
            }
        }
        let mut fills = LayerBuilder::new(LAYER_PREFABS, settings.extent);
        for (color, rings) in &by_color {
            fills.add_polygon(rings, &[("color", color.name())]);
        }
        // A point on the far edge rounds to the extent: keep it inside the tile.
        let unit = |v: f64, origin: f64| -> i32 {
            (((v - origin) * extent).round() as i32).clamp(0, settings.extent as i32 - 1)
        };
        let mut labels = LayerBuilder::new(LAYER_PLACES, settings.extent);
        for spot in bucket.places {
            let (index, [fx, fy]) = place_spots[spot as usize];
            let place = &points.places[index];
            labels.add_point(
                [unit(fx, left), unit(fy, top)],
                &[("name", &place.name), ("rank", &place.rank.to_string())],
            );
        }
        let mut icons = LayerBuilder::new(LAYER_POIS, settings.extent);
        for spot in bucket.pois {
            let (index, [fx, fy]) = poi_spots[spot as usize];
            let poi = &points.pois[index];
            if poi.name.is_empty() {
                icons.add_point([unit(fx, left), unit(fy, top)], &[("kind", &poi.kind)]);
            } else {
                icons.add_point(
                    [unit(fx, left), unit(fy, top)],
                    &[("kind", &poi.kind), ("name", &poi.name)],
                );
            }
        }
        let mut logos = LayerBuilder::new(LAYER_LOGOS, settings.extent);
        for spot in bucket.logos {
            let (index, [fx, fy]) = logo_spots[spot as usize];
            logos.add_point(
                [unit(fx, left), unit(fy, top)],
                &[("logo", &points.logos[index].kind)],
            );
        }
        let mut tile = TileBuilder::new();
        tile.add_layer(ground);
        tile.add_layer(inland);
        tile.add_layer(shore);
        tile.add_layer(borders);
        tile.add_layer(fills);
        tile.add_layer(blocks);
        tile.add_layer(sea);
        tile.add_layer(layer);
        tile.add_layer(shades);
        tile.add_layer(icons);
        tile.add_layer(logos);
        tile.add_layer(labels);
        if tile.is_empty() {
            return Ok(None);
        }
        Ok(Some(VectorTile {
            id: TileId { zoom, x, y },
            data: cache.compress(tile.encode())?,
        }))
    };

    let mut written = 0;
    let mut buckets = buckets.into_iter();
    loop {
        // Some at a time on all cores, so that the tiles of a zoom are never all in memory.
        let some: Vec<_> = buckets.by_ref().take(TILES_AT_ONCE).collect();
        if some.is_empty() {
            break;
        }
        let tiles: Vec<_> = some.into_par_iter().map(&make).collect();
        for tile in tiles {
            if let Some(tile) = tile.map_err(VectorBuildError::Compress)? {
                sink(tile).map_err(VectorBuildError::Sink)?;
                written += 1;
            }
        }
    }
    Ok(written)
}

/// A shape (its outline, then its holes) as shapes whose rings do not cross. Smoothing and
/// simplifying move an island over the bank beside it, and a client that fills such a shape
/// may color half a tile.
fn untangled(rings: &[Vec<TilePoint>]) -> Vec<Vec<Vec<TilePoint>>> {
    let turned: Vec<Vec<IntPoint<i32>>> = (rings.iter().enumerate())
        .filter(|(_, ring)| ring.len() >= 3)
        .map(|(at, ring)| {
            let next = ring.iter().cycle().skip(1);
            let area: i64 = ring.iter().zip(next).fold(0, |sum, (a, b)| {
                sum + i64::from(a[0]) * i64::from(b[1]) - i64::from(b[0]) * i64::from(a[1])
            });
            let mut points: Vec<_> = ring.iter().map(|p| IntPoint::new(p[0], p[1])).collect();
            // The outline counts for one, and a hole takes it away again.
            if (area > 0) != (at == 0) {
                points.reverse();
            }
            points
        })
        .collect();
    let options = IntOverlayOptions {
        ogc: true, // two rings that touch along more than a point become one
        ..IntOverlayOptions::default()
    };
    let shapes = turned.simplify(FillRule::Positive, options);
    let ring = |points: Vec<IntPoint<i32>>| points.into_iter().map(|p| [p.x, p.y]).collect();
    shapes
        .into_iter()
        .map(|shape| shape.into_iter().map(ring).collect())
        .collect()
}

/// Rounds to tile units and drops points that repeat their predecessor.
fn quantize(points: &[[f64; 2]]) -> Vec<TilePoint> {
    let mut out: Vec<TilePoint> = Vec::with_capacity(points.len());
    for p in points {
        let q = [p[0].round() as i32, p[1].round() as i32];
        if out.last() != Some(&q) {
            out.push(q);
        }
    }
    out
}

/// Douglas-Peucker: keeps the end points and every point that is farther than
/// `tolerance` from the simplified line.
#[must_use]
pub fn simplify(points: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    let n = points.len();
    if n < 3 || tolerance <= 0.0 || !tolerance.is_finite() {
        return points.to_vec();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0_usize, n - 1)];
    while let Some((start, end)) = stack.pop() {
        let mut far = (0.0_f64, start);
        for i in start + 1..end {
            let d = distance_to_segment(points[i], points[start], points[end]);
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.0 > tolerance {
            keep[far.1] = true;
            stack.push((start, far.1));
            stack.push((far.1, end));
        }
    }
    points
        .iter()
        .zip(&keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

fn distance_to_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    };
    let (qx, qy) = (a[0] + t * dx, a[1] + t * dy);
    ((p[0] - qx).powi(2) + (p[1] - qy).powi(2)).sqrt()
}

/// Clips a polyline to the square `[low, high]` on both axes. A line that
/// leaves and comes back becomes several parts.
#[must_use]
pub fn clip_polyline(points: &[[f64; 2]], low: f64, high: f64) -> Vec<Vec<[f64; 2]>> {
    let mut parts = Vec::new();
    let mut current: Vec<[f64; 2]> = Vec::new();
    let mut flush = |current: &mut Vec<[f64; 2]>| {
        if current.len() >= 2 {
            parts.push(std::mem::take(current));
        } else {
            current.clear();
        }
    };
    for pair in points.windows(2) {
        match clip_segment(pair[0], pair[1], low, high) {
            None => flush(&mut current),
            Some((a, b, t0, t1)) => {
                if t0 > 0.0 || current.is_empty() {
                    flush(&mut current);
                    current.push(a);
                }
                current.push(b);
                if t1 < 1.0 {
                    flush(&mut current);
                }
            }
        }
    }
    flush(&mut current);
    parts
}

/// Liang-Barsky: the part of segment `a`-`b` inside the square, with the
/// parameters (0 to 1) where it enters and leaves.
fn clip_segment(
    a: [f64; 2],
    b: [f64; 2],
    low: f64,
    high: f64,
) -> Option<([f64; 2], [f64; 2], f64, f64)> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (p, q) in [
        (-d[0], a[0] - low),
        (d[0], high - a[0]),
        (-d[1], a[1] - low),
        (d[1], high - a[1]),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                t0 = t0.max(r);
            } else {
                if r < t0 {
                    return None;
                }
                t1 = t1.min(r);
            }
        }
    }
    // Touching the box at a single point leaves nothing to draw.
    if t1 <= t0 {
        return None;
    }
    Some((
        [a[0] + t0 * d[0], a[1] + t0 * d[1]],
        [a[0] + t1 * d[0], a[1] + t1 * d[1]],
        t0,
        t1,
    ))
}

/// Sutherland-Hodgman: a polygon clipped to the square `[low, high]` on both
/// axes. A concave polygon can leave zero-width bridges along the square's edge,
/// which a fill does not show. Empty if nothing is inside.
#[must_use]
pub fn clip_polygon(ring: &[[f64; 2]], low: f64, high: f64) -> Vec<[f64; 2]> {
    let mut current = ring.to_vec();
    // (axis, bound, keep points at or above the bound)
    for (axis, bound, keep_above) in [
        (0, low, true),
        (0, high, false),
        (1, low, true),
        (1, high, false),
    ] {
        if current.is_empty() {
            break;
        }
        let inside = |p: &[f64; 2]| {
            if keep_above {
                p[axis] >= bound
            } else {
                p[axis] <= bound
            }
        };
        let mut next = Vec::with_capacity(current.len() + 4);
        for i in 0..current.len() {
            let (a, b) = (current[i], current[(i + 1) % current.len()]);
            let (a_in, b_in) = (inside(&a), inside(&b));
            if a_in != b_in {
                let t = (bound - a[axis]) / (b[axis] - a[axis]);
                let mut cut = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                cut[axis] = bound; // exactly on the edge, not a rounding away from it
                next.push(cut);
            }
            if b_in {
                next.push(b);
            }
        }
        current = next;
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;

    fn fresh_gzip(raw: &[u8]) -> Vec<u8> {
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        gzip.write_all(raw).unwrap();
        gzip.finish().unwrap()
    }

    #[test]
    fn reused_deflate_streams_match_fresh_gzip_members_byte_for_byte() {
        // A large input spanning several deflate windows, then short tiles on
        // the same worker. No previous tile may affect the next dictionary.
        let data: Vec<_> = (0..150_000_u32)
            .map(|i| i.wrapping_mul(2_654_435_761).rotate_left(i % 32) as u8)
            .collect();
        for size in [256, data.len(), 0, 1, 257, 65_536, 256] {
            let raw = &data[..size];
            assert_eq!(gzip_tile(raw).unwrap(), fresh_gzip(raw));
        }
    }

    #[test]
    fn small_tiles_share_compression_only_for_identical_bytes() {
        let mut cache = TileCache::new();
        cache.slots.truncate(1); // Force a collision.
        let a = vec![1; TileCache::MAX_BYTES];
        let mut b = a.clone();
        b[0] = 2;
        let large = vec![3; TileCache::MAX_BYTES + 1];
        for raw in [&a, &a, &b, &a, &large] {
            assert_eq!(cache.compress(raw.clone()).unwrap(), fresh_gzip(raw));
        }
        assert_eq!(cache.slots[0].get_mut().unwrap().as_ref().unwrap().raw, a);
    }
}
