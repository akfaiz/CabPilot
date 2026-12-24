//! Turns road lines and prefab area outlines into the gzip-compressed vector
//! tiles of one zoom level: chain, simplify for the zoom, clip to the
//! tile with a buffer so joins stay seamless, quantize to tile units, encode as
//! MVT. The MVT format
//! itself does none of the clipping or simplification, so it is done here.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;

use flate2::Compression;
use flate2::write::GzEncoder;

use crate::contour::ContourBand;
use crate::mercator::MercatorProjection;
use crate::mvt::{LayerBuilder, TileBuilder, TilePoint};
use crate::road::RoadClass;
use crate::tile::{ProjectionError, TileId};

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
    /// on the ground, 2 over one that is itself over another. Capped at
    /// [`MAX_ROAD_LEVEL`]. Above 0 the tile feature carries `level` and the
    /// style draws it over the roads under it, with a shadow.
    pub level: u8,
}

/// The `level` attribute of each level above the ground.
const LEVEL_TEXT: [&str; MAX_ROAD_LEVEL as usize + 1] = ["0", "1", "2"];

/// The highest road level that is written; a road over more than this is drawn as this one.
pub const MAX_ROAD_LEVEL: u8 = 2;

/// Name of the road layer.
pub const LAYER_ROADS: &str = "roads";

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

/// The first zoom whose tiles carry buildings: below it they are too small to
/// see and a map of 180,000 of them would only add bytes.
pub const BUILDINGS_MIN_ZOOM: u8 = 12;

/// Name of the layer of labelled places (cities).
pub const LAYER_PLACES: &str = "places";

/// Bump when a layer, attribute or its meaning changes: it is part of the map identity.
/// 2: the `prefabs` polygon layer.
/// 3: the `places` point layer (city names).
/// 4: the `pois` point layer (gas stations, parking places).
/// 5: the `logos` point layer (company logos, drawn from the package's images).
/// 6: the `pois` come from the game's service items; `sleep` replaces `parking`.
/// 7: the `pois` come from the spawn and trigger points of placed prefabs and from
///    overlay items (`gas`, `parking`, `service`, `weigh`, `dealer`, `garage`,
///    `recruitment`, `landmark`); their pictures are the game's own icons, in the
///    package's images as `facility-<kind>`; road shields are `logos` named
///    `road-<token>`.
/// 8: the road class `hidden` (roads the game does not show on its map).
/// 28: where the game draws the real world, `contours` and `coast` go on past the game's own
///    picture to the whole world and `places` names its countries; tiles start at zoom 4, and
///    below zoom 6 they hold only main roads and motorways.
/// 27: the `places` layer has the cities whose definitions a mod includes from subfolders, the
///    `freeway` and `divided` lanes of ATS are `motorway` and `main`, and the route graph beside the
///    package has speed limits given in miles per hour right.
/// 26: the `logos` layer also holds the crossings with traffic lights (`traffic-light`, from zoom 13).
/// 25: roads are joined wherever their pieces meet (not only the ones that follow each other), and
///    below zoom 12 they are simplified by 2 tile units and pieces under 6 units are left out.
/// 24: the `places` layer names cities as the English localization has them (Copenhagen, not København).
/// 23: the land the roads add to the game's picture is the cells of roads at its coast only,
///    so a road over a strait (a bridge) leaves the sea under it.
/// 22: the land of the game's picture keeps islands that the mainland's roads reach (Zealand, Funen)
///    where the picture has them, and no longer moves them to a small network of roads near them.
/// 21: the `contours` layer also holds the land from zoom 11, as flat pieces (elevation 0).
/// 20: a road over another is cut where it turns back on itself (past 120 degrees).
/// 19: prefab road shapes are of the class of the roads they join, not `junction`
///    (which only a prefab with no road at any of its nodes keeps).
/// 18: a road feature over another road carries `level` = `1` or `2` (see `Line::level`).
/// 17: no road of class `hidden` is written (revision 8's class, now left out);
///    hidden roads that are secret are written as secret roads of their own class.
/// 16: the `coast` line layer (the coast of the land the roads imply, every zoom);
///    the `contours` bands cover that land and end on its coast.
/// 15: the `contours` polygon layer (elevation bands, zoom 6 to 10).
/// 14: a road feature of a secret road carries `secret` = `1`.
/// 13: the `logos` layer also holds road works and level crossings (pictures drawn by `map-build`).
/// 12: the `pois` layer carries `name` (dealer brand, viewpoint and landmark name).
/// 11: the `routes` line layer (ferry and train lines, with `kind` and `name`).
/// 10: the `buildings` polygon layer (footprints and `height` in meters, from zoom 12).
/// 9: the `prefabs` layer also holds the game's map areas (rest-area ground,
///    car parks, green spaces), with the same `color` values.
pub const LAYER_SCHEMA_REVISION: u32 = 29;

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
const OVERVIEW_BELOW_ZOOM: u8 = 12;
/// Below this zoom, where the map is a small part of the world, a tile holds only
/// main roads and motorways.
const LOCAL_ROADS_MIN_ZOOM: u8 = 6;
/// The most points of a coast line in one piece: a tile is cut from every piece whose
/// box it touches, and the coast of a continent has a box as big as the map.
const COAST_PIECE_POINTS: usize = 64;
/// How far a road may move when simplified in an overview, in tile units (a tile is
/// drawn 512 px wide, 4096 units: 8 units are a pixel).
const OVERVIEW_TOLERANCE_UNITS: f64 = 2.0;
/// A piece of road shorter than this in an overview is left out: it would be a
/// dot, and the roads it touches go on without it.
const OVERVIEW_MIN_PART_UNITS: f64 = 6.0;

/// A connected run of road in game coordinates (x east, z south, meters).
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline {
    pub points: Vec<[f64; 2]>,
    pub class: RoadClass,
    pub secret: bool,
    pub level: u8,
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
    let mut out: Vec<Polyline> = Vec::new();
    for line in lines.iter().filter(|l| l.class != RoadClass::Hidden) {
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
        let mut ends: HashMap<End, Vec<usize>> = HashMap::with_capacity(lines.len() * 2);
        for (i, line) in lines.iter().enumerate() {
            let (Some(first), Some(last)) = (line.points.first(), line.points.last()) else {
                continue;
            };
            ends.entry(end_of(line, *first)).or_default().push(i);
            ends.entry(end_of(line, *last)).or_default().push(i);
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
                let Some(group) = ends.get(&end_of(&lines[i], point)) else {
                    continue;
                };
                let [first, second] = group[..] else {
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
/// flags (bit 0 "drawn over roads" is not kept). This is TsMap's reading of the
/// flags, not something the game documents: `Light` is taken to mean paved.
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
    /// Ferry and train lines: the `routes` layer.
    pub routes: &'a [Route],
    /// Elevation bands for this zoom (the caller cuts them at a resolution that suits it):
    /// the `contours` layer, the string attribute `elevation` in meters.
    pub contours: &'a [ContourBand],
    /// The coast as lines (closed rings, the first point repeated), in game
    /// meters: the `coast` layer, simplified for the zoom.
    pub coast: &'a [Vec<[f64; 2]>],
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

/// What one tile holds: indices into the road shapes and the area shapes.
#[derive(Default)]
struct Bucket {
    lines: Vec<u32>,
    areas: Vec<u32>,
    places: Vec<u32>,
    pois: Vec<u32>,
    logos: Vec<u32>,
    buildings: Vec<u32>,
    routes: Vec<u32>,
    contours: Vec<u32>,
    coast: Vec<u32>,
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
        tolerance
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

    // The coast: lines like the routes, simplified for the zoom.
    let mut coast_shapes: Vec<Vec<[f64; 2]>> = Vec::new();
    for ring in points.coast {
        if ring.len() < 2 || !ring.iter().flatten().all(|v| v.is_finite()) {
            continue;
        }
        let simplified = simplify(ring, tolerance);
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
        for start in (0..shape.len() - 1).step_by(COAST_PIECE_POINTS - 1) {
            let piece = &shape[start..(start + COAST_PIECE_POINTS).min(shape.len())];
            let Some((x0, x1, y0, y1)) = reach(piece) else {
                continue;
            };
            let index = coast_shapes.len() as u32;
            coast_shapes.push(piece.to_vec());
            for y in y0..=y1 {
                for x in x0..=x1 {
                    buckets.entry((y, x)).or_default().coast.push(index);
                }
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
    let mut written = 0;
    for ((y, x), bucket) in buckets {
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
        let mut shore = LayerBuilder::new(LAYER_COAST, settings.extent);
        let parts: Vec<Vec<TilePoint>> = bucket
            .coast
            .iter()
            .flat_map(|index| clip_polyline(&to_tile(&coast_shapes[*index as usize]), low, high))
            .map(|part| quantize(&part))
            .filter(|part| part.len() >= 2)
            .collect();
        if !parts.is_empty() {
            shore.add_line_string(&parts, &[]);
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
        tile.add_layer(shore);
        tile.add_layer(fills);
        tile.add_layer(blocks);
        tile.add_layer(sea);
        tile.add_layer(layer);
        tile.add_layer(icons);
        tile.add_layer(logos);
        tile.add_layer(labels);
        if tile.is_empty() {
            continue;
        }
        let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
        gzip.write_all(&tile.encode())
            .map_err(VectorBuildError::Compress)?;
        let data = gzip.finish().map_err(VectorBuildError::Compress)?;
        sink(VectorTile {
            id: TileId { zoom, x, y },
            data,
        })
        .map_err(VectorBuildError::Sink)?;
        written += 1;
    }
    Ok(written)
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
