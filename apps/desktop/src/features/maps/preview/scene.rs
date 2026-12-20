//! A tile made ready to draw: its features sorted by how the style draws them,
//! in tile-relative coordinates, each with the box it lies in so that what is
//! off screen is skipped without looking at its points.
//!
//! Made once when a tile is loaded, off the UI thread; drawing only reads it.

use map_tiles::{
    DecodedFeature, DecodedLayer, DecodedTile, GeometryKind, LAYER_BUILDINGS, LAYER_COAST,
    LAYER_CONTOURS, LAYER_PLACES, LAYER_PREFABS, LAYER_ROADS, LAYER_ROUTES,
};

/// A point in a tile: `0.0` to `1.0` from its west to its east and north to south
/// (a little beyond at the edges, where the tiler keeps a margin).
pub type TilePos = [f32; 2];

/// The box a shape lies in: west, north, east, south.
pub type TileBox = [f32; 4];

/// How the game colors a prefab area (the `color` attribute).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AreaKind {
    Light,
    Dark,
    Green,
    Other,
}

/// The class of a road (the `class` attribute), in the order they are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RoadKind {
    Hidden,
    Local,
    Junction,
    Main,
    Motorway,
}

/// Polygons of one kind: rings, each closed implicitly.
#[derive(Clone, Debug, PartialEq)]
pub struct Area<K> {
    pub kind: K,
    pub bounds: TileBox,
    pub rings: Vec<Vec<TilePos>>,
}

/// Lines of one kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Strokes<K> {
    pub kind: K,
    /// The road is one the game keeps off its map (drawn dashed).
    pub secret: bool,
    pub bounds: TileBox,
    pub parts: Vec<Vec<TilePos>>,
}

/// A name to put on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    /// 0 is a country, then 1 (largest city) and up.
    pub rank: u8,
    pub at: TilePos,
}

/// What of a tile the preview draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreparedTile {
    pub contours: Vec<Area<i32>>,
    pub coast: Vec<Strokes<()>>,
    pub prefabs: Vec<Area<AreaKind>>,
    pub buildings: Vec<Area<()>>,
    pub routes: Vec<Strokes<()>>,
    pub roads: Vec<Strokes<RoadKind>>,
    pub places: Vec<Place>,
}

impl PreparedTile {
    /// Sorts what the tile holds into what the preview draws. Layers the
    /// preview does not draw (pictures and icons) are left out.
    #[must_use]
    pub fn from_decoded(tile: &DecodedTile) -> Self {
        let mut prepared = Self::default();
        for layer in tile.layers() {
            match layer.name() {
                LAYER_CONTOURS => prepared.contours.extend(areas(layer, |f| {
                    f.tag("elevation")
                        .and_then(|e| e.parse::<f32>().ok())
                        .map_or(0, |e| e.round() as i32)
                })),
                LAYER_COAST => prepared.coast.extend(strokes(layer, |_| ())),
                LAYER_PREFABS => prepared
                    .prefabs
                    .extend(areas(layer, |f| match f.tag("color") {
                        Some("light") => AreaKind::Light,
                        Some("dark") => AreaKind::Dark,
                        Some("green") => AreaKind::Green,
                        _ => AreaKind::Other,
                    })),
                LAYER_BUILDINGS => prepared.buildings.extend(areas(layer, |_| ())),
                LAYER_ROUTES => prepared.routes.extend(strokes(layer, |_| ())),
                LAYER_ROADS => prepared
                    .roads
                    .extend(strokes(layer, |f| match f.tag("class") {
                        Some("hidden") => RoadKind::Hidden,
                        Some("junction") => RoadKind::Junction,
                        Some("main") => RoadKind::Main,
                        Some("motorway") => RoadKind::Motorway,
                        _ => RoadKind::Local,
                    })),
                LAYER_PLACES => prepared.places.extend(places(layer)),
                _ => {}
            }
        }
        prepared
    }

    /// True when there is nothing in the tile to draw.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.contours.is_empty()
            && self.coast.is_empty()
            && self.prefabs.is_empty()
            && self.buildings.is_empty()
            && self.routes.is_empty()
            && self.roads.is_empty()
            && self.places.is_empty()
    }
}

fn scale(layer: &DecodedLayer) -> f32 {
    1.0 / layer.extent().max(1) as f32
}

fn bounds_of<'a>(parts: impl IntoIterator<Item = &'a Vec<TilePos>>) -> TileBox {
    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for [x, y] in parts.into_iter().flatten() {
        bounds = [
            bounds[0].min(*x),
            bounds[1].min(*y),
            bounds[2].max(*x),
            bounds[3].max(*y),
        ];
    }
    bounds
}

fn convert(feature: &DecodedFeature, factor: f32) -> Vec<Vec<TilePos>> {
    feature
        .parts()
        .iter()
        .map(|part| {
            part.iter()
                .map(|p| [p[0] as f32 * factor, p[1] as f32 * factor])
                .collect()
        })
        .collect()
}

fn areas<K>(layer: &DecodedLayer, kind: impl Fn(&DecodedFeature) -> K) -> Vec<Area<K>> {
    let factor = scale(layer);
    layer
        .features()
        .iter()
        .filter(|f| f.kind() == GeometryKind::Polygon)
        .filter_map(|feature| {
            let rings: Vec<Vec<TilePos>> = convert(feature, factor)
                .into_iter()
                .filter(|ring| ring.len() >= 3)
                .map(upright)
                .collect();
            (!rings.is_empty()).then(|| Area {
                kind: kind(feature),
                bounds: bounds_of(&rings),
                rings,
            })
        })
        .collect()
}

/// The ring turned to the winding the tiler writes for every ring (the package
/// has no holes), so that rings which overlap are filled together and not
/// punched out of one another.
fn upright(mut ring: Vec<TilePos>) -> Vec<TilePos> {
    let n = ring.len();
    let twice_area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if twice_area < 0.0 {
        ring.reverse();
    }
    ring
}

fn strokes<K>(layer: &DecodedLayer, kind: impl Fn(&DecodedFeature) -> K) -> Vec<Strokes<K>> {
    let factor = scale(layer);
    layer
        .features()
        .iter()
        .filter(|f| f.kind() == GeometryKind::Line)
        .filter_map(|feature| {
            let parts: Vec<Vec<TilePos>> = convert(feature, factor)
                .into_iter()
                .filter(|part| part.len() >= 2)
                .collect();
            (!parts.is_empty()).then(|| Strokes {
                kind: kind(feature),
                secret: feature.tag("secret").is_some(),
                bounds: bounds_of(&parts),
                parts,
            })
        })
        .collect()
}

fn places(layer: &DecodedLayer) -> Vec<Place> {
    let factor = scale(layer);
    layer
        .features()
        .iter()
        .filter(|f| f.kind() == GeometryKind::Point)
        .filter_map(|feature| {
            let name = feature.tag("name").filter(|n| !n.is_empty())?;
            let at = feature.parts().first()?.first()?;
            Some(Place {
                name: name.to_owned(),
                rank: feature
                    .tag("rank")
                    .and_then(|r| r.parse().ok())
                    .unwrap_or(9),
                at: [at[0] as f32 * factor, at[1] as f32 * factor],
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use map_tiles::{LayerBuilder, TileBuilder, decode_tile};

    use super::*;

    fn tile() -> PreparedTile {
        let mut roads = LayerBuilder::new(LAYER_ROADS, 4096);
        roads.add_line_string(&[vec![[0, 0], [2048, 1024]]], &[("class", "motorway")]);
        roads.add_line_string(
            &[vec![[100, 100], [200, 100]]],
            &[("class", "local"), ("secret", "1")],
        );
        roads.add_line_string(&[vec![[0, 0], [5, 5]]], &[("class", "something-new")]);
        let mut prefabs = LayerBuilder::new(LAYER_PREFABS, 4096);
        prefabs.add_polygon(
            &[vec![[0, 0], [2048, 0], [2048, 2048], [0, 2048]]],
            &[("color", "green")],
        );
        let mut contours = LayerBuilder::new(LAYER_CONTOURS, 4096);
        contours.add_polygon(
            &[vec![[0, 0], [4096, 0], [4096, 4096]]],
            &[("elevation", "40")],
        );
        let mut places = LayerBuilder::new(LAYER_PLACES, 4096);
        places.add_point([1024, 3072], &[("name", "Köln"), ("rank", "1")]);
        places.add_point([5, 5], &[("name", ""), ("rank", "2")]);
        let mut other = LayerBuilder::new("logos", 4096);
        other.add_point([1, 1], &[("logo", "itcc")]);
        let mut builder = TileBuilder::new();
        for layer in [roads, prefabs, contours, places, other] {
            builder.add_layer(layer);
        }
        PreparedTile::from_decoded(&decode_tile(&builder.encode()).unwrap())
    }

    #[test]
    fn features_are_sorted_by_how_the_style_draws_them() {
        let tile = tile();
        assert_eq!(tile.roads.len(), 3);
        assert_eq!(tile.roads[0].kind, RoadKind::Motorway);
        assert!(!tile.roads[0].secret);
        assert_eq!(tile.roads[1].kind, RoadKind::Local);
        assert!(tile.roads[1].secret);
        // A class this program does not know is drawn as a local road.
        assert_eq!(tile.roads[2].kind, RoadKind::Local);
        assert_eq!(tile.prefabs[0].kind, AreaKind::Green);
        assert_eq!(tile.contours[0].kind, 40);
        assert!(!tile.is_empty());
    }

    #[test]
    fn coordinates_are_a_share_of_the_tile_and_boxes_hold_the_shape() {
        let tile = tile();
        assert_eq!(tile.roads[0].parts[0], vec![[0.0, 0.0], [0.5, 0.25]]);
        assert_eq!(tile.roads[0].bounds, [0.0, 0.0, 0.5, 0.25]);
        assert_eq!(tile.prefabs[0].bounds, [0.0, 0.0, 0.5, 0.5]);
    }

    #[test]
    fn a_place_needs_a_name_and_keeps_its_rank() {
        let tile = tile();
        assert_eq!(tile.places.len(), 1);
        assert_eq!(tile.places[0].name, "Köln");
        assert_eq!(tile.places[0].rank, 1);
        assert_eq!(tile.places[0].at, [0.25, 0.75]);
    }

    #[test]
    fn rings_all_wind_the_same_way() {
        for ring in tile().prefabs[0]
            .rings
            .iter()
            .chain(&tile().contours[0].rings)
        {
            let n = ring.len();
            let area: f32 = (0..n)
                .map(|i| {
                    let (a, b) = (ring[i], ring[(i + 1) % n]);
                    a[0] * b[1] - b[0] * a[1]
                })
                .sum();
            assert!(area > 0.0);
        }
        let backwards = vec![[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        let turned = upright(backwards.clone());
        assert_eq!(turned[0], backwards[3]);
    }

    #[test]
    fn an_empty_tile_is_empty() {
        let tile = PreparedTile::from_decoded(&decode_tile(&[]).unwrap());
        assert!(tile.is_empty());
    }
}
