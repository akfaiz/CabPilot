//! A tile made ready to draw: its features sorted by how the style draws them,
//! in tile-relative coordinates, each with the box it lies in so that what is
//! off screen is skipped without looking at its points.
//!
//! Made once when a tile is loaded, off the UI thread; drawing only reads it.

use map_tiles::{
    DecodedFeature, DecodedLayer, DecodedTile, GeometryKind, LAYER_BUILDINGS, LAYER_COAST,
    LAYER_CONTOURS, LAYER_FADES, LAYER_LOGOS, LAYER_PLACES, LAYER_POIS, LAYER_PREFABS, LAYER_ROADS,
    LAYER_ROUTES, LAYER_WATER,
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
    Local,
    Junction,
    Main,
    Motorway,
}

/// What a road is drawn by: its level over other roads first (the higher is
/// drawn later), then its class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Road {
    /// 0 on the ground; from 1 on it passes over other roads (the `level` attribute).
    pub level: u8,
    pub class: RoadKind,
}

/// What the shade of a road near a crossing is drawn by: its level, then its rise (the
/// road that has sunk less is drawn later), then its class.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shade {
    pub level: u8,
    /// Above 0 where the road passes over another, below 0 where it passes under one.
    pub rise: i8,
    pub class: RoadKind,
}

/// What a picture on the map shows, the most important first: where two would
/// cover one another, the earlier one is kept (the tablet's layer order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum IconKind {
    /// A company, a road shield or a road sign (the `logos` layer).
    Logo,
    TrafficLight,
    /// A gas station, a garage and the like (the `pois` layer).
    Facility,
}

/// A picture of the package to put on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    pub kind: IconKind,
    /// The name the package stores the picture under.
    pub picture: String,
    /// The words beside it, for a facility that has them.
    pub name: Option<String>,
    pub at: TilePos,
}

/// The name of a ferry or train line, and the line it may be written on.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedLine {
    pub name: String,
    pub parts: Vec<Vec<TilePos>>,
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
    pub water: Vec<Area<()>>,
    pub coast: Vec<Strokes<()>>,
    pub prefabs: Vec<Area<AreaKind>>,
    pub buildings: Vec<Area<()>>,
    pub routes: Vec<Strokes<()>>,
    pub route_names: Vec<NamedLine>,
    pub roads: Vec<Strokes<Road>>,
    pub fades: Vec<Strokes<Shade>>,
    pub icons: Vec<Icon>,
    pub places: Vec<Place>,
}

impl PreparedTile {
    /// Sorts what the tile holds into what the preview draws.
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
                LAYER_WATER => prepared.water.extend(water(layer)),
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
                LAYER_ROUTES => {
                    prepared.routes.extend(strokes(layer, |_| ()));
                    prepared.route_names.extend(route_names(layer));
                }
                LAYER_ROADS => prepared.roads.extend(strokes(layer, |f| Road {
                    level: level(f),
                    class: road_kind(f),
                })),
                LAYER_FADES => prepared.fades.extend(strokes(layer, |f| Shade {
                    level: level(f),
                    rise: f.tag("rise").and_then(|r| r.parse().ok()).unwrap_or(0),
                    class: road_kind(f),
                })),
                LAYER_POIS => prepared.icons.extend(icons(layer, |f| {
                    let kind = f.tag("kind").filter(|k| !k.is_empty())?;
                    let name = f.tag("name").filter(|n| !n.is_empty());
                    Some((
                        IconKind::Facility,
                        format!("facility-{kind}"),
                        name.map(str::to_owned),
                    ))
                })),
                LAYER_LOGOS => prepared.icons.extend(icons(layer, |f| {
                    let picture = f.tag("logo").filter(|l| !l.is_empty())?;
                    let kind = if picture == "traffic-light" {
                        IconKind::TrafficLight
                    } else {
                        IconKind::Logo
                    };
                    Some((kind, picture.to_owned(), None))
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
            && self.water.is_empty()
            && self.coast.is_empty()
            && self.prefabs.is_empty()
            && self.buildings.is_empty()
            && self.routes.is_empty()
            && self.roads.is_empty()
            && self.icons.is_empty()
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

/// Water with its islands: they wind the other way than the outline, and the fill
/// leaves them out by that, so no ring is turned.
fn water(layer: &DecodedLayer) -> Vec<Area<()>> {
    let factor = scale(layer);
    layer
        .features()
        .iter()
        .filter(|f| f.kind() == GeometryKind::Polygon)
        .map(|feature| convert(feature, factor))
        .filter(|rings| !rings.is_empty())
        .map(|rings| Area {
            kind: (),
            bounds: bounds_of(&rings),
            rings,
        })
        .collect()
}

/// The ring turned to the winding the tiler writes for every outline (only the water
/// has holes), so that rings which overlap are filled together and not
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

/// How many roads the road passes over.
fn level(feature: &DecodedFeature) -> u8 {
    feature
        .tag("level")
        .and_then(|l| l.parse().ok())
        .unwrap_or(0)
}

fn road_kind(feature: &DecodedFeature) -> RoadKind {
    match feature.tag("class") {
        Some("junction") => RoadKind::Junction,
        Some("main") => RoadKind::Main,
        Some("motorway") => RoadKind::Motorway,
        _ => RoadKind::Local,
    }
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

fn route_names(layer: &DecodedLayer) -> Vec<NamedLine> {
    let factor = scale(layer);
    layer
        .features()
        .iter()
        .filter(|f| f.kind() == GeometryKind::Line)
        .filter_map(|feature| {
            let name = feature.tag("name").filter(|n| !n.is_empty())?;
            Some(NamedLine {
                name: name.to_owned(),
                parts: convert(feature, factor),
            })
        })
        .collect()
}

/// The points of a layer that `picture` says have a picture.
fn icons(
    layer: &DecodedLayer,
    picture: impl Fn(&DecodedFeature) -> Option<(IconKind, String, Option<String>)>,
) -> Vec<Icon> {
    let factor = scale(layer);
    layer
        .features()
        .iter()
        .filter(|f| f.kind() == GeometryKind::Point)
        .filter_map(|feature| {
            let at = feature.parts().first()?.first()?;
            let (kind, picture, name) = picture(feature)?;
            Some(Icon {
                kind,
                picture,
                name,
                at: [at[0] as f32 * factor, at[1] as f32 * factor],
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
        roads.add_line_string(
            &[vec![[0, 0], [5, 5]]],
            &[("class", "something-new"), ("level", "2")],
        );
        let mut fades = LayerBuilder::new(LAYER_FADES, 4096);
        fades.add_line_string(
            &[vec![[0, 0], [2048, 1024]]],
            &[("class", "main"), ("rise", "-7")],
        );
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
        let mut water = LayerBuilder::new(LAYER_WATER, 4096);
        water.add_polygon_with_holes(
            &[
                vec![[0, 0], [1024, 0], [1024, 1024]],
                vec![[700, 100], [900, 100], [900, 200]],
            ],
            &[],
        );
        let mut places = LayerBuilder::new(LAYER_PLACES, 4096);
        places.add_point([1024, 3072], &[("name", "Köln"), ("rank", "1")]);
        places.add_point([5, 5], &[("name", ""), ("rank", "2")]);
        let mut logos = LayerBuilder::new(LAYER_LOGOS, 4096);
        logos.add_point([1, 1], &[("logo", "itcc")]);
        logos.add_point([2, 2], &[("logo", "traffic-light")]);
        let mut pois = LayerBuilder::new(LAYER_POIS, 4096);
        pois.add_point([2048, 2048], &[("kind", "dealer"), ("name", "Volvo")]);
        pois.add_point([3, 3], &[("kind", "gas")]);
        let mut routes = LayerBuilder::new(LAYER_ROUTES, 4096);
        routes.add_line_string(
            &[vec![[0, 0], [4096, 0]]],
            &[("kind", "ferry"), ("name", "Calais - Dover")],
        );
        let mut builder = TileBuilder::new();
        for layer in [
            roads, fades, prefabs, contours, water, places, logos, pois, routes,
        ] {
            builder.add_layer(layer);
        }
        PreparedTile::from_decoded(&decode_tile(&builder.encode()).unwrap())
    }

    #[test]
    fn features_are_sorted_by_how_the_style_draws_them() {
        let tile = tile();
        assert_eq!(tile.roads.len(), 3);
        assert_eq!(tile.roads[0].kind.class, RoadKind::Motorway);
        assert_eq!(tile.roads[0].kind.level, 0);
        assert!(!tile.roads[0].secret);
        assert_eq!(tile.roads[1].kind.class, RoadKind::Local);
        assert!(tile.roads[1].secret);
        // A class this program does not know is drawn as a local road.
        assert_eq!(tile.roads[2].kind.class, RoadKind::Local);
        assert_eq!(tile.roads[2].kind.level, 2);
        let shade = Shade {
            level: 0,
            rise: -7,
            class: RoadKind::Main,
        };
        assert_eq!(tile.fades[0].kind, shade);
        assert_eq!(tile.prefabs[0].kind, AreaKind::Green);
        assert_eq!(tile.contours[0].kind, 40);
        assert_eq!(tile.water[0].bounds, [0.0, 0.0, 0.25, 0.25]);
        let turns = |ring: &Vec<TilePos>| *ring == upright(ring.clone());
        assert!(turns(&tile.water[0].rings[0]));
        assert!(!turns(&tile.water[0].rings[1]), "an island winds back");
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
    fn pictures_and_line_names_are_kept() {
        let tile = tile();
        let icons: Vec<(IconKind, &str, Option<&str>)> = tile
            .icons
            .iter()
            .map(|i| (i.kind, i.picture.as_str(), i.name.as_deref()))
            .collect();
        for expected in [
            (IconKind::Logo, "itcc", None),
            (IconKind::TrafficLight, "traffic-light", None),
            (IconKind::Facility, "facility-dealer", Some("Volvo")),
            (IconKind::Facility, "facility-gas", None),
        ] {
            assert!(icons.contains(&expected), "{expected:?} in {icons:?}");
        }
        assert_eq!(icons.len(), 4);
        assert_eq!(tile.route_names[0].name, "Calais - Dover");
        assert_eq!(tile.routes.len(), 1);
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
