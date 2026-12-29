//! One picture of the map: what to paint, in order, for a viewport and the tiles
//! that are loaded. Building it needs no window, so it is tested as plain data;
//! painting it is a loop over the result.
//!
//! The order is the tablet's style: land, ground, coast, prefab areas, buildings,
//! routes, roads (casings, then the roads, the secret ones dashed, then the roads
//! that pass over others, level by level; each level with the shades of its roads near
//! a crossing), then pictures and names.
//! Every layer is drawn for all tiles before the next one begins, so a tile's
//! ground never covers a neighbour's roads.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui_kit::{
    FillOptions, FillRule, Hsla, LineCap, LineJoin, Path, PathBuilder, PathStyle, Pixels, Point,
    StrokeOptions, point, px, rgb,
};
use map_tiles::{MAX_ROAD_LEVEL, TileId};

use super::scene::{Area, IconKind, PreparedTile, Road, Shade, Strokes, TilePos};
#[cfg(test)]
use super::scene::{AreaKind, RoadKind};
use super::style::{self, MapStyle};
use super::viewport::Viewport;

/// Points closer than this to the one before (in logical pixels, summed over
/// both axes) are left out of a line: they would not show.
const MIN_STEP_PX: f32 = 1.0;
/// A line (not an outline) whose whole length is under this many logical pixels
/// is left out: it would be a dot, and the lines it touches go on without it.
const MIN_LINE_PX: f32 = 0.5;
/// Lines at least this wide get round ends and corners; thinner ones are beveled.
const ROUND_FROM_PX: f32 = 6.0;
/// How far past the view a shape may lie and still be drawn, for its line width.
const MARGIN_PX: f32 = 24.0;
/// Names are limited to this many a picture, however many the tiles hold.
const MAX_LABELS: usize = 400;
/// And the pictures of places likewise.
const MAX_ICONS: usize = 1500;
/// How far outside the view a picture's middle may be while part of it still shows.
const ICON_REACH_PX: f32 = 64.0;

/// One filled or stroked shape and its color.
#[derive(Clone, Debug)]
pub struct DrawItem {
    pub path: Path,
    pub color: Hsla,
}

/// A name to paint, if it does not collide with a more important one.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelSpec {
    pub text: String,
    /// Where the place is, in logical pixels from the window's top left.
    pub at: [f32; 2],
    pub size: f32,
    pub color: Hsla,
    pub halo: Hsla,
    pub rank: u8,
}

/// A picture of the package to paint, if it does not collide with a more important one.
#[derive(Clone, Debug, PartialEq)]
pub struct IconSpec {
    /// The name the package stores it under.
    pub picture: String,
    /// The middle of it, in logical pixels from the window's top left.
    pub at: [f32; 2],
    /// Logical pixels for each pixel of the picture.
    pub scale: f32,
    pub padding: f32,
    /// Words beside it, painted only if the picture is and there is room for them.
    pub name: Option<LabelSpec>,
}

/// What to paint for one viewport.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub items: Vec<DrawItem>,
    /// Places first, then ferry and train lines; most important first.
    pub labels: Vec<LabelSpec>,
    /// Most important first.
    pub icons: Vec<IconSpec>,
}

/// A tile and where it is on screen.
struct Placed<'a> {
    /// The tile's top left in the view.
    origin: [f64; 2],
    side: f64,
    /// Where the view's top left is in the window, added to everything painted.
    shift: [f32; 2],
    tile: &'a PreparedTile,
}

impl Placed<'_> {
    /// A point of the tile, in the view.
    fn local(&self, p: TilePos) -> [f32; 2] {
        [
            (self.origin[0] + f64::from(p[0]) * self.side) as f32,
            (self.origin[1] + f64::from(p[1]) * self.side) as f32,
        ]
    }

    /// A point of the tile, in the window.
    fn at(&self, p: TilePos) -> Point<Pixels> {
        let local = self.local(p);
        point(px(local[0] + self.shift[0]), px(local[1] + self.shift[1]))
    }

    /// True when a shape in `bounds` (tile-relative) is on screen, with room for its width.
    fn shows(&self, bounds: [f32; 4], size: [f32; 2], reach: f32) -> bool {
        let side = self.side as f32;
        let (left, top) = (self.origin[0] as f32, self.origin[1] as f32);
        let (west, north) = (left + bounds[0] * side, top + bounds[1] * side);
        let (east, south) = (left + bounds[2] * side, top + bounds[3] * side);
        let margin = MARGIN_PX + reach;
        east >= -margin && south >= -margin && west <= size[0] + margin && north <= size[1] + margin
    }
}

/// A color from 0xRRGGBB with an opacity.
#[must_use]
pub fn color(hex: u32, alpha: f32) -> Hsla {
    let mut color: Hsla = rgb(hex).into();
    color.a = alpha;
    color
}

/// Builds the picture for `viewport` from the tiles that are loaded. `origin` is
/// where the view's top left is in the window: paths and names are placed there.
#[must_use]
pub fn build(
    viewport: &Viewport,
    tiles: &[(TileId, Arc<PreparedTile>)],
    style: &MapStyle,
    origin: [f32; 2],
) -> Frame {
    let zoom = viewport.zoom() as f32;
    let size = viewport.size().map(|side| side as f32);
    let placed: Vec<Placed<'_>> = tiles
        .iter()
        .map(|(id, tile)| {
            let (at, side) = viewport.tile_rect(*id);
            Placed {
                origin: at,
                side,
                shift: origin,
                tile,
            }
        })
        .filter(|p| p.shows([0.0, 0.0, 1.0, 1.0], size, 0.0))
        .collect();
    let mut frame = Frame::default();

    // The land, flat, under the bands: from zoom 10, where they let more of the
    // background through, which is the sea. It is the pieces of the same layer.
    let land = style::MapStyle::land_opacity(zoom);
    if land > 0.0 {
        for (_, path) in fill_passes(&placed, size, |t| &t.contours) {
            frame.items.push(DrawItem {
                path,
                color: color(style.land, land),
            });
        }
    }

    let opacity = style.contour_opacity(zoom);
    if opacity > 0.0 {
        for (meters, path) in fill_passes(&placed, size, |t| &t.contours) {
            frame.items.push(DrawItem {
                path,
                color: color(style.contour_color(meters), opacity),
            });
        }
    }

    // Water on the land has the color of the sea, and the coast stays on top of it.
    for ((), path) in fill_passes(&placed, size, |t| &t.water) {
        frame.items.push(item(path, style.background, 1.0));
    }

    let coast = style::coast_width(zoom);
    for (_, _, path) in stroke_passes(&placed, size, |t| &t.coast, |(), _| Some(solid(coast))) {
        frame.items.push(item(path, style.coast, 0.9));
    }

    for (kind, path) in fill_passes(&placed, size, |t| &t.prefabs) {
        frame.items.push(item(path, style.prefab_color(kind), 1.0));
    }
    for ((), path) in fill_passes(&placed, size, |t| &t.buildings) {
        frame.items.push(item(path, style.building, 1.0));
    }

    let route = style::route_width(zoom);
    for (_, _, path) in stroke_passes(&placed, size, |t| &t.routes, |(), _| Some(dashed(route))) {
        frame.items.push(item(path, style.route, 0.85));
    }

    // Casings: a wider line under each road that is on the map.
    for (_, _, path) in stroke_passes(
        &placed,
        size,
        |t| &t.roads,
        |road, secret| {
            if secret {
                return None;
            }
            let casing = style::casing_width(zoom)?;
            Some(solid(style::road_width(road.class, zoom) + 2.0 * casing))
        },
    ) {
        frame.items.push(item(path, style.road_casing, 1.0));
    }
    // White fill needs its casing to show: from afar, and for the dashed secret roads, the gray stays.
    let near = zoom >= 11.0;
    // The roads: those on the map first, then the secret ones, dashed.
    let mut roads = stroke_passes(
        &placed,
        size,
        |t| &t.roads,
        |road, secret| {
            let width = style::road_width(road.class, zoom);
            Some(if secret { dashed(width) } else { solid(width) })
        },
    );
    roads.sort_by_key(|(_, secret, _)| *secret);
    for (_, secret, path) in roads {
        let fill = if secret || !near {
            style.road_far
        } else {
            style.road
        };
        frame.items.push(item(path, fill, 1.0));
    }
    shades(&mut frame, &placed, size, zoom, style, 0);
    for level in 1..=MAX_ROAD_LEVEL {
        elevated(&mut frame, &placed, size, zoom, style, level);
    }

    frame.labels = labels(&placed, size, zoom, style);
    frame
        .labels
        .extend(route_labels(&placed, size, zoom, style));
    frame.icons = icons(&placed, size, zoom, style);
    frame
}

/// The roads of one level above the ground, drawn again over everything below
/// them: their casing, themselves and their shades.
fn elevated(
    frame: &mut Frame,
    placed: &[Placed<'_>],
    size: [f32; 2],
    zoom: f32,
    style: &MapStyle,
    level: u8,
) {
    let casing = style::casing_width(zoom);
    let pass = |frame: &mut Frame, extra: f32, hex: u32| {
        let look = |road: Road, secret: bool| {
            (road.level == level && !secret).then(|| Look {
                width: style::road_width(road.class, zoom) + extra,
                dashed: false,
                butt: true,
            })
        };
        for (_, _, path) in stroke_passes(placed, size, |t| &t.roads, look) {
            frame.items.push(item(path, hex, 1.0));
        }
    };
    if let Some(casing) = casing {
        pass(frame, 2.0 * casing, style.road_casing);
        pass(frame, 0.0, style.road);
        shades(frame, placed, size, zoom, style, level);
    }
}

/// The roads of one level near a crossing, in the shade of how far they are over or under
/// the other road.
fn shades(
    frame: &mut Frame,
    placed: &[Placed<'_>],
    size: [f32; 2],
    zoom: f32,
    style: &MapStyle,
    level: u8,
) {
    // A road on the ground that is wide enough ends round, and a flat shade would leave its tip
    // in the color of the road: there the shades come with round ends first.
    for round in [true, false] {
        let look = |shade: Shade, _: bool| {
            let width = style::road_width(shade.class, zoom);
            let wanted = !round || (level == 0 && width >= ROUND_FROM_PX);
            (shade.level == level && wanted).then_some(Look {
                width,
                dashed: false,
                butt: !round,
            })
        };
        for (shade, _, path) in stroke_passes(placed, size, |t| &t.fades, look) {
            let hex = style.road_shade(shade.rise);
            frame.items.push(item(path, hex, 1.0));
        }
    }
}

/// The pictures on screen, most important first.
fn icons(placed: &[Placed<'_>], size: [f32; 2], zoom: f32, style: &MapStyle) -> Vec<IconSpec> {
    let mut found = Vec::new();
    for tile in placed {
        for icon in &tile.tile.icons {
            let [x, y] = tile.local(icon.at);
            let reach = ICON_REACH_PX;
            if x < -reach || y < -reach || x > size[0] + reach || y > size[1] + reach {
                continue;
            }
            found.push((icon, [x + tile.shift[0], y + tile.shift[1]]));
        }
    }
    found.sort_by(|a, b| {
        a.0.kind
            .cmp(&b.0.kind)
            .then(a.1[0].total_cmp(&b.1[0]))
            .then(a.1[1].total_cmp(&b.1[1]))
    });
    found.truncate(MAX_ICONS);
    let (name_from, name_size) = style::FACILITY_NAME;
    found
        .into_iter()
        .map(|(icon, at)| IconSpec {
            picture: icon.picture.clone(),
            at,
            scale: style::icon_scale(zoom),
            padding: style::icon_padding(icon.kind),
            name: icon
                .name
                .as_ref()
                .filter(|_| icon.kind == IconKind::Facility && zoom >= name_from)
                .map(|name| LabelSpec {
                    text: name.clone(),
                    at,
                    size: name_size,
                    color: color(style.place_text, 1.0),
                    halo: color(style.halo, 0.9),
                    rank: u8::MAX,
                }),
        })
        .collect()
}

/// The names of the ferry and train lines on screen, one for each name, written
/// where the line comes nearest the middle of the view.
fn route_labels(
    placed: &[Placed<'_>],
    size: [f32; 2],
    zoom: f32,
    style: &MapStyle,
) -> Vec<LabelSpec> {
    let Some(text_size) = style::route_text_size(zoom) else {
        return Vec::new();
    };
    let middle = [size[0] / 2.0, size[1] / 2.0];
    // For each name, the point found nearest the middle and how far off it is.
    let mut best: BTreeMap<&str, (f32, [f32; 2])> = BTreeMap::new();
    for tile in placed {
        for line in &tile.tile.route_names {
            for segment in line.parts.iter().flat_map(|part| part.windows(2)) {
                let (a, b) = (tile.local(segment[0]), tile.local(segment[1]));
                let at = nearest_on(a, b, middle);
                if at[0] < 0.0 || at[1] < 0.0 || at[0] > size[0] || at[1] > size[1] {
                    continue;
                }
                let off = (at[0] - middle[0]).hypot(at[1] - middle[1]);
                let at = [at[0] + tile.shift[0], at[1] + tile.shift[1]];
                let entry = best.entry(&line.name).or_insert((off, at));
                if off < entry.0 {
                    *entry = (off, at);
                }
            }
        }
    }
    best.into_iter()
        .take(MAX_LABELS)
        .map(|(name, (_, at))| LabelSpec {
            text: name.to_owned(),
            at,
            size: text_size,
            color: color(style.route_text, 1.0),
            halo: color(style.halo, 0.9),
            rank: u8::MAX,
        })
        .collect()
}

/// The point of the segment from `a` to `b` nearest to `to`.
fn nearest_on(a: [f32; 2], b: [f32; 2], to: [f32; 2]) -> [f32; 2] {
    let along = [b[0] - a[0], b[1] - a[1]];
    let length = along[0] * along[0] + along[1] * along[1];
    let share = if length > 0.0 {
        (((to[0] - a[0]) * along[0] + (to[1] - a[1]) * along[1]) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    [a[0] + along[0] * share, a[1] + along[1] * share]
}

fn item(path: Path, hex: u32, alpha: f32) -> DrawItem {
    DrawItem {
        path,
        color: color(hex, alpha),
    }
}

/// How a line is drawn: its width, and dashed or not.
#[derive(Clone, Copy)]
struct Look {
    width: f32,
    dashed: bool,
    /// Square ends, for a road that lies over its own ground line.
    butt: bool,
}

fn solid(width: f32) -> Look {
    Look {
        width,
        dashed: false,
        butt: false,
    }
}

fn dashed(width: f32) -> Look {
    Look {
        width,
        dashed: true,
        butt: false,
    }
}

/// A path under construction, and whether anything was added to it.
struct Pending {
    builder: PathBuilder,
    used: bool,
}

/// Adds a ring or a line to `pending` in screen coordinates, leaving out
/// points that would land on the one before.
fn add(pending: &mut Pending, placed: &Placed<'_>, points: &[TilePos], close: bool) {
    if !close && length_px(placed, points) < MIN_LINE_PX {
        return;
    }
    let mut last: Option<Point<Pixels>> = None;
    let mut emitted = 0;
    for (i, p) in points.iter().enumerate() {
        let at = placed.at(*p);
        let keep = match last {
            None => true,
            Some(before) => {
                let step = (f32::from(at.x) - f32::from(before.x)).abs()
                    + (f32::from(at.y) - f32::from(before.y)).abs();
                step >= MIN_STEP_PX || i == points.len() - 1
            }
        };
        if !keep {
            continue;
        }
        if last.is_none() {
            pending.builder.move_to(at);
        } else {
            pending.builder.line_to(at);
        }
        last = Some(at);
        emitted += 1;
    }
    if emitted >= 2 {
        if close {
            pending.builder.close();
        }
        pending.used = true;
    }
}

/// How long a line is on screen, in logical pixels (the sum of the steps along
/// both axes: cheap, and within a factor of 1.5 of the true length).
fn length_px(placed: &Placed<'_>, points: &[TilePos]) -> f32 {
    let side = placed.side as f32;
    points
        .windows(2)
        .map(|w| ((w[1][0] - w[0][0]).abs() + (w[1][1] - w[0][1]).abs()) * side)
        .sum()
}

/// One path per kind of area, in the kind's order, for the areas on screen.
fn fill_passes<'a, K: Copy + Ord + 'a>(
    placed: &[Placed<'a>],
    size: [f32; 2],
    pick: impl Fn(&'a PreparedTile) -> &'a [Area<K>],
) -> Vec<(K, Path)> {
    let mut passes: BTreeMap<K, Pending> = BTreeMap::new();
    for tile in placed {
        for area in pick(tile.tile) {
            if !tile.shows(area.bounds, size, 0.0) {
                continue;
            }
            let pending = passes.entry(area.kind).or_insert_with(|| Pending {
                // Rings of different areas overlap; the fill is their union.
                builder: PathBuilder::fill().with_style(PathStyle::Fill(FillOptions {
                    fill_rule: FillRule::NonZero,
                })),
                used: false,
            });
            for ring in &area.rings {
                add(pending, tile, ring, true);
            }
        }
    }
    passes
        .into_iter()
        .filter(|(_, pending)| pending.used)
        .filter_map(|(kind, pending)| Some((kind, pending.builder.build().ok()?)))
        .collect()
}

/// One path per kind of line and secrecy, for the lines on screen. `look`
/// says how a kind is drawn, or `None` to leave it out.
fn stroke_passes<'a, K: Copy + Ord + 'a>(
    placed: &[Placed<'a>],
    size: [f32; 2],
    pick: impl Fn(&'a PreparedTile) -> &'a [Strokes<K>],
    look: impl Fn(K, bool) -> Option<Look>,
) -> Vec<(K, bool, Path)> {
    let mut passes: BTreeMap<(K, bool), Pending> = BTreeMap::new();
    for tile in placed {
        for strokes in pick(tile.tile) {
            let Some(look) = look(strokes.kind, strokes.secret) else {
                continue;
            };
            if !tile.shows(strokes.bounds, size, look.width) {
                continue;
            }
            let pending = passes
                .entry((strokes.kind, strokes.secret))
                .or_insert_with(|| Pending {
                    builder: stroke_builder(look),
                    used: false,
                });
            for part in &strokes.parts {
                add(pending, tile, part, false);
            }
        }
    }
    passes
        .into_iter()
        .filter(|(_, pending)| pending.used)
        .filter_map(|((kind, secret), pending)| Some((kind, secret, pending.builder.build().ok()?)))
        .collect()
}

fn stroke_builder(look: Look) -> PathBuilder {
    let width = look.width.max(0.1);
    let rounded = width >= ROUND_FROM_PX && !look.dashed && !look.butt;
    let builder = PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        // Round ends and corners cost many curves a line; they matter only on wide roads,
        // which are seen close up, where there are few lines to draw.
        line_cap: if rounded {
            LineCap::Round
        } else {
            LineCap::Butt
        },
        line_join: if rounded {
            LineJoin::Round
        } else {
            LineJoin::Bevel
        },
        miter_limit: 4.0,
    }));
    if look.dashed {
        // The style's dash is 3 line widths, then a gap of 2.
        builder.dash_array(&[px(3.0 * width), px(2.0 * width)])
    } else {
        builder
    }
}

/// The names on screen, most important first.
fn labels(placed: &[Placed<'_>], size: [f32; 2], zoom: f32, style: &MapStyle) -> Vec<LabelSpec> {
    let mut labels = Vec::new();
    for tile in placed {
        for place in &tile.tile.places {
            let (text_size, hex, text) = if place.rank == 0 {
                let Some(text_size) = style::country_text_size(zoom) else {
                    continue;
                };
                (text_size, style.country_text, place.name.to_uppercase())
            } else {
                (
                    style::place_text_size(place.rank, zoom),
                    style.place_text,
                    place.name.clone(),
                )
            };
            let [x, y] = tile.local(place.at);
            if x < 0.0 || y < 0.0 || x > size[0] || y > size[1] {
                continue;
            }
            labels.push(LabelSpec {
                text,
                at: [x + tile.shift[0], y + tile.shift[1]],
                size: text_size,
                color: color(hex, 1.0),
                halo: color(style.halo, 0.9),
                rank: place.rank,
            });
        }
    }
    // Countries, then the largest cities; equal ranks left to right so the order is steady.
    labels.sort_by(|a, b| {
        a.rank
            .cmp(&b.rank)
            .then(a.at[0].total_cmp(&b.at[0]))
            .then(a.at[1].total_cmp(&b.at[1]))
    });
    labels.truncate(MAX_LABELS);
    labels
}

#[cfg(test)]
mod tests {
    use map_tiles::{LayerBuilder, MercatorProjection, PackageView, TileBuilder, decode_tile};

    use super::*;

    fn package() -> PackageView {
        PackageView {
            min_zoom: 6,
            max_zoom: 14,
            projection: MercatorProjection::new(-1_000_000.0, -1_000_000.0, 2_000_000.0).unwrap(),
            home: None,
        }
    }

    fn prepared() -> Arc<PreparedTile> {
        let mut roads = LayerBuilder::new("roads", 4096);
        roads.add_line_string(&[vec![[0, 0], [4096, 4096]]], &[("class", "motorway")]);
        roads.add_line_string(
            &[vec![[0, 4096], [4096, 0]]],
            &[("class", "local"), ("secret", "1")],
        );
        let mut prefabs = LayerBuilder::new("prefabs", 4096);
        prefabs.add_polygon(
            &[vec![[0, 0], [2048, 0], [2048, 2048], [0, 2048]]],
            &[("color", "green")],
        );
        let mut places = LayerBuilder::new("places", 4096);
        places.add_point([2048, 2048], &[("name", "Köln"), ("rank", "1")]);
        places.add_point([1024, 1024], &[("name", "Bonn"), ("rank", "2")]);
        let mut tile = TileBuilder::new();
        tile.add_layer(roads);
        tile.add_layer(prefabs);
        tile.add_layer(places);
        Arc::new(PreparedTile::from_decoded(
            &decode_tile(&tile.encode()).unwrap(),
        ))
    }

    /// A view at the whole zoom `id` is drawn at, with the middle of the tile in the middle of the view.
    fn looking_at(id: TileId) -> Viewport {
        let mut viewport = Viewport::new([800.0, 600.0], &package());
        viewport.zoom_by_around_center(f64::from(id.zoom) - viewport.zoom());
        let tiles = f64::from(id.zoom).exp2();
        let middle = [
            (f64::from(id.x) + 0.5) / tiles,
            (f64::from(id.y) + 0.5) / tiles,
        ];
        let screen = viewport.to_screen(middle);
        viewport.pan_by([400.0 - screen[0], 300.0 - screen[1]]);
        viewport
    }

    fn tile_in_view() -> (Viewport, TileId) {
        let id = Viewport::new([800.0, 600.0], &package()).visible_tiles()[0];
        (looking_at(id), id)
    }

    #[test]
    fn a_tile_in_view_draws_ground_roads_and_names_in_order() {
        let (viewport, id) = tile_in_view();
        let style = MapStyle::for_mode(false);
        let frame = build(&viewport, &[(id, prepared())], style, [0.0, 0.0]);
        // A prefab area, then the roads: the motorway, and the secret local road after it.
        assert!(frame.items.len() >= 3, "{}", frame.items.len());
        assert_eq!(
            frame.items[0].color,
            color(style.prefab_color(AreaKind::Green), 1.0)
        );
        assert_eq!(
            frame.items.last().unwrap().color,
            color(style.road_far, 1.0)
        );
        assert_eq!(frame.labels.len(), 2);
        // Larger places first.
        assert_eq!(frame.labels[0].text, "Köln");
        assert_eq!(frame.labels[1].text, "Bonn");
    }

    /// A tile with a bridge and its shade, a ferry line and pictures, seen at `zoom`.
    fn busy_frame(zoom: u8) -> Frame {
        let mut roads = LayerBuilder::new("roads", 4096);
        roads.add_line_string(
            &[vec![[0, 2048], [4096, 2048]]],
            &[("class", "main"), ("level", "1")],
        );
        let mut fades = LayerBuilder::new("fades", 4096);
        fades.add_line_string(
            &[vec![[1024, 2048], [3072, 2048]]],
            &[("class", "main"), ("rise", "16"), ("level", "1")],
        );
        let mut routes = LayerBuilder::new("routes", 4096);
        // Two pieces of one line: it is named once.
        for y in [1024, 3072] {
            routes.add_line_string(
                &[vec![[0, y], [4096, y]]],
                &[("kind", "ferry"), ("name", "Calais - Dover")],
            );
        }
        let mut pois = LayerBuilder::new("pois", 4096);
        pois.add_point([2048, 2048], &[("kind", "dealer"), ("name", "Volvo")]);
        let mut logos = LayerBuilder::new("logos", 4096);
        logos.add_point([2100, 2048], &[("logo", "itcc")]);
        let mut tile = TileBuilder::new();
        for layer in [roads, fades, routes, pois, logos] {
            tile.add_layer(layer);
        }
        let tile = Arc::new(PreparedTile::from_decoded(
            &decode_tile(&tile.encode()).unwrap(),
        ));
        let id = TileId {
            zoom,
            x: 1 << (zoom - 1),
            y: 1 << (zoom - 1),
        };
        build(
            &looking_at(id),
            &[(id, tile)],
            MapStyle::for_mode(false),
            [0.0, 0.0],
        )
    }

    #[test]
    fn a_road_over_another_is_drawn_again_with_its_casing_and_shade() {
        let style = MapStyle::for_mode(false);
        let colors: Vec<Hsla> = busy_frame(13).items.iter().map(|i| i.color).collect();
        let last = &colors[colors.len() - 3..];
        assert_eq!(
            last,
            [
                color(style.road_casing, 1.0),
                color(style.road, 1.0),
                color(style.road_shade(16), 1.0),
            ]
        );
    }

    #[test]
    fn pictures_come_by_importance_and_names_from_their_zoom() {
        let near = busy_frame(13);
        let pictures: Vec<&str> = near.icons.iter().map(|i| i.picture.as_str()).collect();
        assert_eq!(pictures, ["itcc", "facility-dealer"]);
        assert_eq!(near.icons[1].name.as_ref().unwrap().text, "Volvo");
        assert_eq!(near.labels.len(), 1);
        assert_eq!(near.labels[0].text, "Calais - Dover");

        let far = busy_frame(7);
        assert!(far.icons.iter().all(|i| i.name.is_none()));
        assert!(far.labels.is_empty(), "{:?}", far.labels);
    }

    #[test]
    fn a_line_too_short_to_see_is_left_out_and_one_you_can_see_is_not() {
        let (viewport, id) = tile_in_view();
        let style = MapStyle::for_mode(false);
        let side = (viewport.tile_rect(id).1) as f32;
        let roads = |length_px: f32| {
            let end = 0.5 + length_px / side;
            PreparedTile {
                roads: vec![Strokes {
                    kind: Road {
                        level: 0,
                        class: RoadKind::Main,
                    },
                    secret: false,
                    bounds: [0.5, 0.5, end, 0.5],
                    parts: vec![vec![[0.5, 0.5], [end, 0.5]]],
                }],
                ..PreparedTile::default()
            }
        };
        let drawn = |length_px: f32| {
            build(
                &viewport,
                &[(id, Arc::new(roads(length_px)))],
                style,
                [0.0, 0.0],
            )
            .items
            .len()
        };
        assert_eq!(drawn(0.2), 0, "a dot");
        assert!(drawn(5.0) > 0, "a short line is still drawn");
    }

    #[test]
    fn a_tile_out_of_view_draws_nothing() {
        let (viewport, id) = tile_in_view();
        let far = TileId {
            zoom: id.zoom,
            x: id.x + 40,
            y: id.y,
        };
        let frame = build(
            &viewport,
            &[(far, prepared())],
            MapStyle::for_mode(false),
            [0.0, 0.0],
        );
        assert!(frame.items.is_empty());
        assert!(frame.labels.is_empty());
    }

    #[test]
    fn no_tiles_is_an_empty_picture() {
        let (viewport, _) = tile_in_view();
        let frame = build(&viewport, &[], MapStyle::for_mode(true), [0.0, 0.0]);
        assert!(frame.items.is_empty() && frame.labels.is_empty());
    }

    /// Reads a real package and times what the preview does with it at several zooms.
    /// `CABPILOT_PREVIEW_PACKAGE=<file.pmtiles> cargo test -p cabpilot-desktop --release -- --ignored --nocapture real_package`
    #[test]
    #[ignore = "needs a real package: set CABPILOT_PREVIEW_PACKAGE"]
    fn real_package_timings() {
        use std::time::Instant;

        let path = std::env::var("CABPILOT_PREVIEW_PACKAGE").expect("CABPILOT_PREVIEW_PACKAGE");
        let package = map_tiles::PmtilesPackage::open(std::path::Path::new(&path)).unwrap();
        let view = package.view().unwrap();
        println!("zoom {}..{}", view.min_zoom, view.max_zoom);
        let style = MapStyle::for_mode(false);
        for zoom in [0.0, 7.0, 9.0, 11.0, 13.0] {
            let mut viewport = Viewport::new([1200.0, 700.0], &view);
            viewport.zoom_by_around_center(zoom - viewport.zoom());
            let wanted = viewport.visible_tiles();
            let started = Instant::now();
            let mut tiles = Vec::new();
            let mut bytes = 0;
            for id in &wanted {
                if let Some(data) = package.tile(*id).unwrap() {
                    bytes += data.len();
                    let decoded = decode_tile(&data).unwrap();
                    tiles.push((*id, Arc::new(PreparedTile::from_decoded(&decoded))));
                }
            }
            let read = started.elapsed();
            let started = Instant::now();
            let frame = build(&viewport, &tiles, style, [0.0, 0.0]);
            let built = started.elapsed();
            println!(
                "zoom {zoom:>4}: {} tiles asked, {} found ({} KB gz), read+decode+prepare {read:?}, \
                 frame {built:?}: {} paths, {} names",
                wanted.len(),
                tiles.len(),
                bytes / 1024,
                frame.items.len(),
                frame.labels.len()
            );
        }
    }

    /// Times a picture where the map is densest, and the pictures of a drag from there:
    /// the busiest tile of each zoom (by size) at the middle of a 1200 x 700 view.
    /// `CABPILOT_PREVIEW_PACKAGE=<file.pmtiles> cargo test -p cabpilot-desktop --release --lib -- --ignored --nocapture real_package_busiest`
    #[test]
    #[ignore = "needs a real package: set CABPILOT_PREVIEW_PACKAGE"]
    fn real_package_busiest_tiles() {
        use std::time::Instant;

        let path = std::env::var("CABPILOT_PREVIEW_PACKAGE").expect("CABPILOT_PREVIEW_PACKAGE");
        let package = map_tiles::PmtilesPackage::open(std::path::Path::new(&path)).unwrap();
        let view = package.view().unwrap();
        let half = view.projection.span / map_tiles::WORLD_SPAN_M / 2.0;
        let style = MapStyle::for_mode(false);
        for zoom in (view.min_zoom + 2)..=view.max_zoom {
            let tiles = f64::from(zoom).exp2();
            let range =
                |v: f64| ((0.5 - v) * tiles).floor() as u32..=((0.5 + v) * tiles).ceil() as u32;
            let mut busiest = (0, TileId { zoom, x: 0, y: 0 });
            for x in range(half) {
                for y in range(half) {
                    let id = TileId { zoom, x, y };
                    if let Some(data) = package.tile(id).unwrap()
                        && data.len() > busiest.0
                    {
                        busiest = (data.len(), id);
                    }
                }
            }
            let id = busiest.1;
            let mut viewport = Viewport::new([1200.0, 700.0], &view);
            viewport.zoom_by_around_center(f64::from(zoom) - viewport.zoom());
            let middle = [
                (f64::from(id.x) + 0.5) / tiles,
                (f64::from(id.y) + 0.5) / tiles,
            ];
            let screen = viewport.to_screen(middle);
            viewport.pan_by([600.0 - screen[0], 350.0 - screen[1]]);
            let mut loaded = Vec::new();
            let started = Instant::now();
            for id in viewport.visible_tiles() {
                if let Some(data) = package.tile(id).unwrap() {
                    let decoded = decode_tile(&data).unwrap();
                    loaded.push((id, Arc::new(PreparedTile::from_decoded(&decoded))));
                }
            }
            let read = started.elapsed();
            let started = Instant::now();
            let frame = build(&viewport, &loaded, style, [0.0, 0.0]);
            let first = started.elapsed();
            // A drag: the view moves by 7 px each time, so every picture is new.
            let mut times = Vec::new();
            for _ in 0..20 {
                viewport.pan_by([7.0, 3.0]);
                let started = Instant::now();
                let _ = build(&viewport, &loaded, style, [0.0, 0.0]);
                times.push(started.elapsed());
            }
            times.sort();
            println!(
                "zoom {zoom:>2}: busiest tile {} KB gz, {} tiles in view, read+prepare {read:?}, \
                 first frame {first:?} ({} paths, {} names), drag frame median {:?} worst {:?}",
                busiest.0 / 1024,
                loaded.len(),
                frame.items.len(),
                frame.labels.len(),
                times[times.len() / 2],
                times[times.len() - 1],
            );
        }
    }

    /// Where the time of a picture goes: the same view built with one layer of its tiles left out.
    /// `CABPILOT_PREVIEW_PACKAGE=<file.pmtiles> cargo test -p cabpilot-desktop --release --lib -- --ignored --nocapture real_package_layers`
    #[test]
    #[ignore = "needs a real package: set CABPILOT_PREVIEW_PACKAGE"]
    fn real_package_layers() {
        use std::time::Instant;

        let path = std::env::var("CABPILOT_PREVIEW_PACKAGE").expect("CABPILOT_PREVIEW_PACKAGE");
        let package = map_tiles::PmtilesPackage::open(std::path::Path::new(&path)).unwrap();
        let view = package.view().unwrap();
        let half = view.projection.span / map_tiles::WORLD_SPAN_M / 2.0;
        let style = MapStyle::for_mode(false);
        let median = |viewport: &Viewport, tiles: &[(TileId, Arc<PreparedTile>)]| {
            let mut times: Vec<_> = (0..5)
                .map(|_| {
                    let started = Instant::now();
                    let _ = build(viewport, tiles, style, [0.0, 0.0]);
                    started.elapsed()
                })
                .collect();
            times.sort();
            times[2]
        };
        type Cut = fn(&mut PreparedTile);
        let cuts: [(&str, Cut); 10] = [
            ("contours+land", |t| t.contours.clear()),
            ("water", |t| t.water.clear()),
            ("coast", |t| t.coast.clear()),
            ("prefabs", |t| t.prefabs.clear()),
            ("buildings", |t| t.buildings.clear()),
            ("routes", |t| t.routes.clear()),
            ("roads", |t| t.roads.clear()),
            ("secret roads (dashed)", |t| t.roads.retain(|r| !r.secret)),
            ("regular roads", |t| t.roads.retain(|r| r.secret)),
            ("places", |t| t.places.clear()),
        ];
        for zoom in [8_u8, 9, 10, 11, 12] {
            let tiles = f64::from(zoom).exp2();
            let range =
                |v: f64| ((0.5 - v) * tiles).floor() as u32..=((0.5 + v) * tiles).ceil() as u32;
            let mut busiest = (0, TileId { zoom, x: 0, y: 0 });
            for x in range(half) {
                for y in range(half) {
                    let id = TileId { zoom, x, y };
                    if let Some(data) = package.tile(id).unwrap()
                        && data.len() > busiest.0
                    {
                        busiest = (data.len(), id);
                    }
                }
            }
            let id = busiest.1;
            let mut viewport = Viewport::new([1200.0, 700.0], &view);
            viewport.zoom_by_around_center(f64::from(zoom) - viewport.zoom());
            let middle = [
                (f64::from(id.x) + 0.5) / tiles,
                (f64::from(id.y) + 0.5) / tiles,
            ];
            let screen = viewport.to_screen(middle);
            viewport.pan_by([600.0 - screen[0], 350.0 - screen[1]]);
            let mut full = Vec::new();
            for id in viewport.visible_tiles() {
                if let Some(data) = package.tile(id).unwrap() {
                    let decoded = decode_tile(&data).unwrap();
                    full.push((id, PreparedTile::from_decoded(&decoded)));
                }
            }
            let share = |tiles: &[(TileId, PreparedTile)]| -> Vec<(TileId, Arc<PreparedTile>)> {
                tiles
                    .iter()
                    .map(|(i, t)| (*i, Arc::new(t.clone())))
                    .collect()
            };
            let all = median(&viewport, &share(&full));
            let mut line = format!("zoom {zoom:>2}: all {all:?};");
            for (name, cut) in cuts {
                let mut without = full.clone();
                for (_, tile) in &mut without {
                    cut(tile);
                }
                let left = median(&viewport, &share(&without));
                line.push_str(&format!(" {name} {:?};", all.saturating_sub(left)));
            }
            let (rings, points) =
                full.iter()
                    .flat_map(|(_, t)| &t.contours)
                    .fold((0, 0), |(r, p), a| {
                        (
                            r + a.rings.len(),
                            p + a.rings.iter().map(Vec::len).sum::<usize>(),
                        )
                    });
            let (lines, road_points) =
                full.iter()
                    .flat_map(|(_, t)| &t.roads)
                    .fold((0, 0), |(l, p), r| {
                        (
                            l + r.parts.len(),
                            p + r.parts.iter().map(Vec::len).sum::<usize>(),
                        )
                    });
            line.push_str(&format!(" [road lines {lines}, points {road_points}]"));
            // How long the lines are on screen (a tile is 512 px at its own zoom).
            let mut hist = [(0_usize, 0_usize); 5];
            for part in full
                .iter()
                .flat_map(|(_, t)| &t.roads)
                .flat_map(|r| &r.parts)
            {
                let length: f32 = part
                    .windows(2)
                    .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) * 512.0)
                    .sum();
                let bin = match length {
                    l if l < 1.0 => 0,
                    l if l < 2.0 => 1,
                    l if l < 4.0 => 2,
                    l if l < 16.0 => 3,
                    _ => 4,
                };
                hist[bin].0 += 1;
                hist[bin].1 += part.len();
            }
            line.push_str(&format!(
                " [lines (points) by length <1px {:?}, <2px {:?}, <4px {:?}, <16px {:?}, more {:?}]",
                hist[0], hist[1], hist[2], hist[3], hist[4]
            ));
            line.push_str(&format!(" [contour rings {rings}, points {points}]"));
            println!("{line}");
        }
    }

    /// How much the look of the roads changes between two packages of one map: the busiest
    /// tile of each zoom drawn as 1 px lines at its own size, and the pixels one has and
    /// the other has not within 1 px.
    /// `CABPILOT_PREVIEW_PACKAGE=<new> CABPILOT_PREVIEW_PACKAGE_OLD=<old> cargo test -p cabpilot-desktop --release --lib -- --ignored --nocapture real_package_roads`
    #[test]
    #[ignore = "needs two real packages: set CABPILOT_PREVIEW_PACKAGE and CABPILOT_PREVIEW_PACKAGE_OLD"]
    fn real_package_roads_look_the_same() {
        let open = |name: &str| {
            let path = std::env::var(name).expect(name);
            map_tiles::PmtilesPackage::open(std::path::Path::new(&path)).unwrap()
        };
        let (new, old) = (
            open("CABPILOT_PREVIEW_PACKAGE"),
            open("CABPILOT_PREVIEW_PACKAGE_OLD"),
        );
        let view = new.view().unwrap();
        let half = view.projection.span / map_tiles::WORLD_SPAN_M / 2.0;
        const N: usize = 512;
        let mask = |package: &map_tiles::PmtilesPackage, id: TileId| -> Vec<bool> {
            let mut mask = vec![false; N * N];
            let Some(data) = package.tile(id).unwrap() else {
                return mask;
            };
            let tile = PreparedTile::from_decoded(&decode_tile(&data).unwrap());
            for road in &tile.roads {
                for part in &road.parts {
                    for w in part.windows(2) {
                        let (a, b) = (w[0], w[1]);
                        let steps = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()) * N as f32).ceil()
                            as usize
                            + 1;
                        for i in 0..=steps {
                            let t = i as f32 / steps as f32;
                            let x = ((a[0] + (b[0] - a[0]) * t) * N as f32) as i32;
                            let y = ((a[1] + (b[1] - a[1]) * t) * N as f32) as i32;
                            if (0..N as i32).contains(&x) && (0..N as i32).contains(&y) {
                                mask[y as usize * N + x as usize] = true;
                            }
                        }
                    }
                }
            }
            mask
        };
        let near = |mask: &[bool], x: usize, y: usize| {
            (y.saturating_sub(1)..=(y + 1).min(N - 1))
                .any(|yy| (x.saturating_sub(1)..=(x + 1).min(N - 1)).any(|xx| mask[yy * N + xx]))
        };
        for zoom in 8..=12_u8 {
            let tiles = f64::from(zoom).exp2();
            let range =
                |v: f64| ((0.5 - v) * tiles).floor() as u32..=((0.5 + v) * tiles).ceil() as u32;
            let mut busiest = (0, TileId { zoom, x: 0, y: 0 });
            for x in range(half) {
                for y in range(half) {
                    let id = TileId { zoom, x, y };
                    if let Some(data) = old.tile(id).unwrap()
                        && data.len() > busiest.0
                    {
                        busiest = (data.len(), id);
                    }
                }
            }
            let (before, after) = (mask(&old, busiest.1), mask(&new, busiest.1));
            let (mut had, mut lost, mut gained) = (0, 0, 0);
            for y in 0..N {
                for x in 0..N {
                    if before[y * N + x] {
                        had += 1;
                        if !near(&after, x, y) {
                            lost += 1;
                        }
                    }
                    if after[y * N + x] && !near(&before, x, y) {
                        gained += 1;
                    }
                }
            }
            println!(
                "zoom {zoom:>2}: old {had} px of road, {lost} px not within 1 px in the new ({:.2} %), {gained} px new ones not within 1 px of the old",
                100.0 * lost as f64 / had.max(1) as f64
            );
        }
    }
}
