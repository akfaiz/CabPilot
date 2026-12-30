//! The vector tile generator: the MVT encoder against bytes worked out by hand
//! from the spec's own example, chaining, simplification, clipping, tiling and
//! the gzip layer. Tiles are read back with a small decoder written here from
//! the spec, apart from the encoder.

use std::io::Read;

use flate2::read::GzDecoder;
use map_tiles::{
    Area, AreaColor, BUILDINGS_MIN_ZOOM, Border, Building, ContourBand, DEFAULT_EXTENT, Fade, Line,
    MercatorProjection, Place, Poi, Points, Polyline, ROAD_LEVELS_MIN_ZOOM, RoadClass, TileBuilder,
    TileId, TilePoint, VectorSettings, VectorTile, WORLD_SPAN_M, build_zoom, build_zoom_full,
    build_zoom_with_areas, chain, chain_flat, clip_polygon, clip_polyline, simplify,
};

// ---- a decoder, from the spec ----

#[derive(Debug)]
struct Feature {
    tags: Vec<(String, String)>,
    geom_type: u64,
    parts: Vec<Vec<TilePoint>>,
}

#[derive(Debug)]
struct Layer {
    name: String,
    extent: u64,
    version: u64,
    features: Vec<Feature>,
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn done(&self) -> bool {
        self.0.is_empty()
    }
    fn varint(&mut self) -> u64 {
        let (mut v, mut shift) = (0_u64, 0);
        loop {
            let b = self.0[0];
            self.0 = &self.0[1..];
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return v;
            }
            shift += 7;
        }
    }
    fn bytes(&mut self) -> &'a [u8] {
        let len = self.varint() as usize;
        let (head, rest) = self.0.split_at(len);
        self.0 = rest;
        head
    }
    /// (field number, wire type)
    fn key(&mut self) -> (u64, u64) {
        let k = self.varint();
        (k >> 3, k & 7)
    }
}

fn unzigzag(v: u64) -> i64 {
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

fn decode(tile: &[u8]) -> Vec<Layer> {
    let mut layers = Vec::new();
    let mut r = Reader(tile);
    while !r.done() {
        let (field, wire) = r.key();
        assert_eq!((field, wire), (3, 2), "a tile holds only layers");
        layers.push(decode_layer(r.bytes()));
    }
    layers
}

fn decode_layer(bytes: &[u8]) -> Layer {
    let (mut name, mut extent, mut version) = (String::new(), 0, 0);
    let (mut keys, mut values, mut raw_features) = (Vec::new(), Vec::new(), Vec::new());
    let mut r = Reader(bytes);
    while !r.done() {
        match r.key() {
            (1, 2) => name = String::from_utf8(r.bytes().to_vec()).unwrap(),
            (2, 2) => raw_features.push(r.bytes()),
            (3, 2) => keys.push(String::from_utf8(r.bytes().to_vec()).unwrap()),
            (4, 2) => {
                let mut v = Reader(r.bytes());
                assert_eq!(v.key(), (1, 2), "values are strings");
                values.push(String::from_utf8(v.bytes().to_vec()).unwrap());
            }
            (5, 0) => extent = r.varint(),
            (15, 0) => version = r.varint(),
            other => panic!("unexpected layer field {other:?}"),
        }
    }
    let features = raw_features
        .into_iter()
        .map(|f| {
            let mut r = Reader(f);
            let (mut tags, mut geom_type, mut parts) = (Vec::new(), 0, Vec::new());
            while !r.done() {
                match r.key() {
                    (2, 2) => {
                        let mut t = Reader(r.bytes());
                        while !t.done() {
                            let (k, v) = (t.varint() as usize, t.varint() as usize);
                            tags.push((keys[k].clone(), values[v].clone()));
                        }
                    }
                    (3, 0) => geom_type = r.varint(),
                    (4, 2) => parts = decode_geometry(r.bytes()),
                    other => panic!("unexpected feature field {other:?}"),
                }
            }
            Feature {
                tags,
                geom_type,
                parts,
            }
        })
        .collect();
    Layer {
        name,
        extent,
        version,
        features,
    }
}

fn decode_geometry(bytes: &[u8]) -> Vec<Vec<TilePoint>> {
    let mut r = Reader(bytes);
    let (mut cursor, mut parts): ([i64; 2], Vec<Vec<TilePoint>>) = ([0, 0], Vec::new());
    while !r.done() {
        let command = r.varint();
        let (id, count) = (command & 7, command >> 3);
        if id == 7 {
            // ClosePath has no parameters and leaves the cursor where it is.
            assert_eq!(count, 1);
            continue;
        }
        for _ in 0..count {
            cursor[0] += unzigzag(r.varint());
            cursor[1] += unzigzag(r.varint());
            let point = [cursor[0] as i32, cursor[1] as i32];
            match id {
                1 => parts.push(vec![point]),
                2 => parts.last_mut().unwrap().push(point),
                other => panic!("unexpected command {other}"),
            }
        }
    }
    parts
}

fn gunzip(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    GzDecoder::new(data).read_to_end(&mut out).unwrap();
    out
}

// ---- the encoder ----

#[test]
fn a_line_string_encodes_to_the_bytes_worked_out_by_hand() {
    // The spec's line-string example: MoveTo(2,2) LineTo(2,10) LineTo(10,10)
    // is the geometry 9 4 4 18 0 16 16 0.
    let mut layer = map_tiles::LayerBuilder::new("a", 4096);
    assert!(layer.add_line_string(&[vec![[2, 2], [2, 10], [10, 10]]], &[("class", "local")]));
    let mut tile = TileBuilder::new();
    tile.add_layer(layer);
    #[rustfmt::skip]
    let layer_bytes: Vec<u8> = [
        &[0x0a, 0x01, b'a'][..],                                  // name = "a"
        &[0x12, 0x10,                                             // feature, 16 bytes
          0x12, 0x02, 0x00, 0x00,                                 //   tags (key 0, value 0)
          0x18, 0x02,                                             //   type = LINESTRING
          0x22, 0x08, 9, 4, 4, 18, 0, 16, 16, 0][..],             //   geometry
        &[0x1a, 0x05, b'c', b'l', b'a', b's', b's'][..],          // key "class"
        &[0x22, 0x07, 0x0a, 0x05, b'l', b'o', b'c', b'a', b'l'][..], // value { string "local" }
        &[0x28, 0x80, 0x20][..],                                  // extent = 4096
        &[0x78, 0x02][..],                                        // version = 2
    ].concat();
    let mut expected = vec![0x1a, layer_bytes.len() as u8];
    expected.extend(layer_bytes);
    assert_eq!(tile.encode(), expected);
}

#[test]
fn what_is_encoded_decodes_back() {
    let mut layer = map_tiles::LayerBuilder::new("roads", 4096);
    let a = vec![vec![[0, 0], [100, 50], [-20, 4000]], vec![[5, 5], [6, 6]]];
    let b = vec![vec![[4096, 4096], [4100, -64]]];
    assert!(layer.add_line_string(&a, &[("class", "motorway")]));
    // A part with one point is skipped; a feature with no usable part adds nothing.
    assert!(!layer.add_line_string(&[vec![[1, 1]]], &[("class", "local")]));
    assert!(layer.add_line_string(&b, &[("class", "motorway")]));
    let mut tile = TileBuilder::new();
    tile.add_layer(layer);
    tile.add_layer(map_tiles::LayerBuilder::new("empty", 4096)); // not written
    let layers = decode(&tile.encode());
    assert_eq!(layers.len(), 1);
    let layer = &layers[0];
    assert_eq!(
        (layer.name.as_str(), layer.extent, layer.version),
        ("roads", 4096, 2)
    );
    assert_eq!(layer.features.len(), 2);
    assert_eq!(layer.features[0].geom_type, 2);
    assert_eq!(
        layer.features[0].parts, a,
        "the cursor carries across parts"
    );
    assert_eq!(layer.features[1].parts, b);
    assert_eq!(
        layer.features[1].tags,
        vec![("class".to_owned(), "motorway".to_owned())]
    );
}

// ---- chain, simplify, clip ----

fn line(a: [f64; 2], b: [f64; 2], class: RoadClass) -> Line {
    Line {
        a,
        b,
        class,
        secret: false,
        level: 0,
    }
}

#[test]
fn pieces_that_meet_are_chained_and_others_are_not() {
    let l = RoadClass::Local;
    let lines = [
        line([0.0, 0.0], [1.0, 0.0], l),
        line([1.0, 0.0], [2.0, 1.0], l),
        line([2.0, 1.0], [3.0, 1.0], RoadClass::Motorway), // same place, another class
        line([9.0, 9.0], [10.0, 9.0], RoadClass::Motorway), // a gap
        line([10.0, 9.0], [10.0, 10.0], RoadClass::Motorway),
    ];
    let chains = chain(&lines);
    assert_eq!(chains.len(), 3);
    assert_eq!(chains[0].points, vec![[0.0, 0.0], [1.0, 0.0], [2.0, 1.0]]);
    assert_eq!(chains[1].points.len(), 2);
    assert_eq!(
        chains[2].points,
        vec![[9.0, 9.0], [10.0, 9.0], [10.0, 10.0]]
    );
    assert!(chain(&[]).is_empty());
}

#[test]
fn simplification_keeps_the_ends_and_what_sticks_out() {
    let line = [
        [0.0, 0.0],
        [5.0, 0.01],
        [10.0, 0.0],
        [15.0, 6.0],
        [20.0, 0.0],
    ];
    let out = simplify(&line, 0.5);
    assert_eq!(out, vec![[0.0, 0.0], [10.0, 0.0], [15.0, 6.0], [20.0, 0.0]]);
    // No tolerance or a short line: unchanged.
    assert_eq!(simplify(&line, 0.0), line.to_vec());
    assert_eq!(simplify(&line[..2], 5.0), line[..2].to_vec());
    // A closed loop (a roundabout) keeps its far side.
    let ring = [
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 10.0],
        [0.0, 10.0],
        [0.0, 0.0],
    ];
    assert!(simplify(&ring, 1.0).len() >= 4);
}

#[test]
fn clipping_cuts_at_the_box_and_splits_a_line_that_leaves_and_returns() {
    // Inside: unchanged.
    let inside = [[1.0, 1.0], [5.0, 5.0]];
    assert_eq!(clip_polyline(&inside, 0.0, 10.0), vec![inside.to_vec()]);
    // Wholly outside: nothing.
    assert!(clip_polyline(&[[20.0, 20.0], [30.0, 25.0]], 0.0, 10.0).is_empty());
    // Crossing out of the box: cut exactly at the edge.
    let out = clip_polyline(&[[5.0, 5.0], [15.0, 5.0]], 0.0, 10.0);
    assert_eq!(out, vec![vec![[5.0, 5.0], [10.0, 5.0]]]);
    // Leaves at the top and comes back: two parts, each ending on the edge.
    let out = clip_polyline(
        &[[2.0, 5.0], [2.0, -5.0], [8.0, -5.0], [8.0, 5.0]],
        0.0,
        10.0,
    );
    assert_eq!(
        out,
        vec![vec![[2.0, 5.0], [2.0, 0.0]], vec![[8.0, 0.0], [8.0, 5.0]]]
    );
    // Passing straight through the box.
    let out = clip_polyline(&[[-5.0, 5.0], [15.0, 5.0]], 0.0, 10.0);
    assert_eq!(out, vec![vec![[0.0, 5.0], [10.0, 5.0]]]);
    // A line that only touches a corner is a point, not a part.
    assert!(clip_polyline(&[[-5.0, 5.0], [5.0, -5.0]], 0.0, 10.0).is_empty());
}

// ---- tiles ----

/// The center of this projection is tile (8192, 8192)'s north-west corner at zoom 14.
fn projection() -> MercatorProjection {
    MercatorProjection::new(-2048.0, -2048.0, 4096.0).unwrap()
}

fn road(points: &[[f64; 2]], class: RoadClass) -> Polyline {
    Polyline {
        points: points.to_vec(),
        class,
        secret: false,
        level: 0,
    }
}

fn collect(
    lines: &[Polyline],
    zoom: u8,
    settings: &VectorSettings,
) -> Vec<(TileId, Vec<Layer>, Vec<u8>)> {
    let mut tiles = Vec::new();
    build_zoom::<()>(&projection(), lines, zoom, settings, |t: VectorTile| {
        let raw = gunzip(&t.data);
        tiles.push((t.id, decode(&raw), t.data));
        Ok(())
    })
    .unwrap();
    tiles
}

#[test]
fn a_road_across_a_tile_edge_continues_into_both_tiles_by_the_buffer() {
    // 100 m west to 100 m east, 1 m north of the center: tiles 8191 and 8192 in row 8191.
    let lines = [road(&[[-100.0, -1.0], [100.0, -1.0]], RoadClass::Main)];
    let settings = VectorSettings {
        tolerance_units: 0.0,
        ..VectorSettings::default()
    };
    let tiles = collect(&lines, 14, &settings);
    // The road is 1 m north of the row boundary and the buffer is 38 m, so the
    // two rows on either side of the boundary both hold it: four tiles.
    let ids: Vec<_> = tiles.iter().map(|t| t.0).collect();
    let at = |x: u32, y: u32| TileId { zoom: 14, x, y };
    assert_eq!(
        ids,
        vec![
            at(8191, 8191),
            at(8192, 8191),
            at(8191, 8192),
            at(8192, 8192)
        ]
    );
    let unit = WORLD_SPAN_M / (16384.0 * 4096.0);
    let y = (4096.0 - 1.0 / unit).round() as i32; // 1 m north of the tile's south edge
    let (west, east) = (&tiles[0].1[0], &tiles[1].1[0]);
    // The row below holds the same road in its buffer, just above its north edge (y < 0).
    let below = (-1.0 / unit).round() as i32;
    for tile in &tiles[2..] {
        assert!(tile.1[0].features[0].parts[0].iter().all(|p| p[1] == below));
    }
    assert_eq!(west.extent, u64::from(DEFAULT_EXTENT));
    assert_eq!(
        west.features[0].tags,
        vec![("class".to_owned(), "main".to_owned())]
    );
    let west_part = &west.features[0].parts[0];
    let east_part = &east.features[0].parts[0];
    // West tile: from 100 m west of the edge to the buffer's end (4096 + 64) on the road's row.
    assert_eq!(west_part.last().unwrap(), &[4096 + 64, y]);
    assert!((west_part[0][0] - (4096.0 - 100.0 / unit).round() as i32).abs() <= 1);
    // East tile: from the buffer's start (-64) to 100 m east of the edge.
    assert_eq!(east_part[0], [-64, y]);
    assert!((east_part.last().unwrap()[0] - (100.0 / unit).round() as i32).abs() <= 1);
    // Where the tiles meet, both describe the same place: tile units of the
    // west tile past its edge line up with the east tile's from its edge.
    assert!(west_part.iter().all(|p| p[1] == y) && east_part.iter().all(|p| p[1] == y));
}

#[test]
fn low_zoom_simplifies_and_every_tile_is_valid_gzip_of_a_valid_tile() {
    // A wavy road of 2 m amplitude: kept at zoom 14 (unit 0.6 m), flattened at zoom 8 (38 m per unit).
    let wavy: Vec<[f64; 2]> = (0..200)
        .map(|i| {
            [
                f64::from(i) * 5.0 - 500.0,
                if i % 2 == 0 { 0.0 } else { 2.0 },
            ]
        })
        .collect();
    let lines = [road(&wavy, RoadClass::Local)];
    let settings = VectorSettings::default();
    let near = collect(&lines, 14, &settings);
    let far = collect(&lines, 8, &settings);
    let points = |tiles: &[(TileId, Vec<Layer>, Vec<u8>)]| -> usize {
        tiles
            .iter()
            .flat_map(|t| &t.1)
            .flat_map(|l| &l.features)
            .flat_map(|f| &f.parts)
            .map(Vec::len)
            .sum()
    };
    assert!(points(&near) > 150, "{} points at zoom 14", points(&near));
    assert!(points(&far) < 13, "{} points at zoom 8", points(&far));
    for (_, layers, data) in near.iter().chain(&far) {
        assert_eq!(&data[..2], &[0x1f, 0x8b], "gzip magic");
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].name, "roads");
        assert!(layers[0].features.iter().all(|f| f.geom_type == 2));
    }
}

#[test]
fn features_are_grouped_by_class_and_each_class_is_its_own_feature() {
    let lines = [
        road(&[[0.0, 0.0], [50.0, 0.0]], RoadClass::Motorway),
        road(&[[0.0, 10.0], [50.0, 10.0]], RoadClass::Local),
        road(&[[0.0, 20.0], [50.0, 20.0]], RoadClass::Local),
    ];
    let tiles = collect(&lines, 14, &VectorSettings::default());
    let classes: Vec<String> = tiles
        .iter()
        .flat_map(|t| &t.1[0].features)
        .map(|f| f.tags[0].1.clone())
        .collect();
    assert!(classes.contains(&"local".to_owned()) && classes.contains(&"motorway".to_owned()));
    // Two local roads in one tile are one feature with two parts.
    let local: Vec<&Feature> = tiles
        .iter()
        .flat_map(|t| &t.1[0].features)
        .filter(|f| f.tags[0].1 == "local")
        .collect();
    assert_eq!(local.len(), tiles.len());
    assert_eq!(local[0].parts.len(), 2);
}

#[test]
fn bad_input_is_ignored_and_output_is_deterministic() {
    let good = road(&[[0.0, 0.0], [300.0, 50.0], [600.0, 0.0]], RoadClass::Main);
    let lines = [
        road(&[[f64::NAN, 0.0], [1.0, 1.0]], RoadClass::Local),
        road(&[[0.0, f64::INFINITY], [1.0, 1.0]], RoadClass::Local),
        road(&[[1.0, 1.0]], RoadClass::Local), // one point
        good.clone(),
    ];
    let first = collect(&lines, 12, &VectorSettings::default());
    let second = collect(&[good], 12, &VectorSettings::default());
    assert!(!first.is_empty());
    let bytes = |t: &[(TileId, Vec<Layer>, Vec<u8>)]| -> Vec<(TileId, Vec<u8>)> {
        t.iter().map(|x| (x.0, x.2.clone())).collect()
    };
    assert_eq!(
        bytes(&first),
        bytes(&second),
        "bad lines change nothing, same bytes"
    );
    // A zoom above the maximum is an error, not a panic.
    assert!(
        build_zoom::<()>(&projection(), &[], 25, &VectorSettings::default(), |_| Ok(
            ()
        ))
        .is_err()
    );
}

#[test]
fn a_failing_sink_stops_the_build_with_its_error() {
    let lines = [road(&[[0.0, 0.0], [300.0, 50.0]], RoadClass::Main)];
    let result = build_zoom(
        &projection(),
        &lines,
        14,
        &VectorSettings::default(),
        |_| Err("disk full"),
    );
    assert!(result.is_err_and(|e| e.to_string().contains("disk full")));
}

// ---- polygons ----

/// Twice the signed area by the shoelace formula (positive = an exterior ring in MVT's y-down plane).
fn shoelace(ring: &[TilePoint]) -> i64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            i64::from(a[0]) * i64::from(b[1]) - i64::from(b[0]) * i64::from(a[1])
        })
        .sum()
}

fn area_of(ring: &[[f64; 2]]) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

/// Even-odd ray cast.
fn contains(ring: &[TilePoint], p: [f64; 2]) -> bool {
    let mut inside = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let (ax, ay, bx, by) = (
            f64::from(a[0]),
            f64::from(a[1]),
            f64::from(b[0]),
            f64::from(b[1]),
        );
        if (ay > p[1]) != (by > p[1]) && p[0] < ax + (p[1] - ay) / (by - ay) * (bx - ax) {
            inside = !inside;
        }
    }
    inside
}

#[test]
fn a_polygon_encodes_to_the_bytes_of_the_specs_own_example() {
    // The spec's polygon example: MoveTo(3,6) LineTo(8,12) LineTo(20,34) ClosePath
    // is the geometry 9 6 12 18 10 12 24 44 15 (shoelace area 38 > 0: an exterior ring).
    let mut layer = map_tiles::LayerBuilder::new("a", 4096);
    assert!(layer.add_polygon(&[vec![[3, 6], [8, 12], [20, 34]]], &[("k", "v")]));
    let mut tile = TileBuilder::new();
    tile.add_layer(layer);
    #[rustfmt::skip]
    let layer_bytes: Vec<u8> = [
        &[0x0a, 0x01, b'a'][..],
        &[0x12, 0x11,
          0x12, 0x02, 0x00, 0x00,
          0x18, 0x03,                                    // type = POLYGON
          0x22, 0x09, 9, 6, 12, 18, 10, 12, 24, 44, 15][..],
        &[0x1a, 0x01, b'k'][..],
        &[0x22, 0x03, 0x0a, 0x01, b'v'][..],
        &[0x28, 0x80, 0x20][..],
        &[0x78, 0x02][..],
    ].concat();
    let mut expected = vec![0x1a, layer_bytes.len() as u8];
    expected.extend(layer_bytes);
    assert_eq!(tile.encode(), expected);
}

#[test]
fn a_ring_is_written_closed_with_the_required_winding_and_bad_rings_are_refused() {
    let mut layer = map_tiles::LayerBuilder::new("fills", 4096);
    // Clockwise in a y-up plane = negative shoelace here: it must be turned around.
    let backwards = vec![[0, 0], [0, 10], [10, 10], [10, 0]];
    assert!(shoelace(&backwards) < 0);
    // A repeated closing point is dropped; collinear and two-point rings add nothing.
    let closed = vec![[20, 20], [30, 20], [30, 30], [20, 20]];
    let flat = vec![[0, 0], [5, 5], [10, 10]];
    let line = vec![[1, 1], [2, 2]];
    assert!(!layer.add_polygon(&[flat.clone(), line.clone()], &[("color", "dark")]));
    assert!(layer.add_polygon(&[backwards, closed, flat, line], &[("color", "dark")]));
    let mut tile = TileBuilder::new();
    tile.add_layer(layer);
    let layers = decode(&tile.encode());
    let feature = &layers[0].features[0];
    assert_eq!(feature.geom_type, 3);
    assert_eq!(
        feature.parts.len(),
        2,
        "two usable rings, one multi-polygon"
    );
    assert_eq!(feature.parts[0].len(), 4);
    assert_eq!(feature.parts[1], vec![[20, 20], [30, 20], [30, 30]]);
    assert!(feature.parts.iter().all(|r| shoelace(r) > 0));
    assert_eq!(feature.tags, vec![("color".to_owned(), "dark".to_owned())]);
}

#[test]
fn polygon_clipping_keeps_what_is_inside_the_square() {
    let square = |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let inside = clip_polygon(&square(10.0, 10.0, 20.0, 20.0), 0.0, 100.0);
    assert!((area_of(&inside) - 100.0).abs() < 1e-9);
    assert!(clip_polygon(&square(200.0, 200.0, 300.0, 300.0), 0.0, 100.0).is_empty());
    // Across one edge: 50 by 10 of a 100 by 10 strip.
    let strip = clip_polygon(&square(-50.0, 10.0, 50.0, 20.0), 0.0, 100.0);
    assert!((area_of(&strip) - 500.0).abs() < 1e-9);
    assert!(strip.iter().flatten().all(|v| (0.0..=100.0).contains(v)));
    // Covering the whole square: the square.
    let covering = clip_polygon(&square(-10.0, -10.0, 200.0, 200.0), 0.0, 100.0);
    assert!((area_of(&covering) - 10_000.0).abs() < 1e-9);
    // A triangle with a corner cut off by two edges: 60 by 60 minus a corner triangle of legs 20.
    let triangle = clip_polygon(&[[0.0, 0.0], [100.0, 0.0], [0.0, 100.0]], 0.0, 60.0);
    assert!(
        (area_of(&triangle) - (3600.0 - 200.0)).abs() < 1e-9,
        "{}",
        area_of(&triangle)
    );
}

#[test]
fn area_colors_follow_the_game_maps_flags() {
    assert_eq!(AreaColor::from_flags(0b0010), AreaColor::Light);
    assert_eq!(AreaColor::from_flags(0b0100), AreaColor::Dark);
    assert_eq!(AreaColor::from_flags(0b1000), AreaColor::Green);
    assert_eq!(AreaColor::from_flags(0), AreaColor::Other);
    // Bit 0 ("drawn over roads") is not a color; light wins over dark when both are set.
    assert_eq!(AreaColor::from_flags(0b0011), AreaColor::Light);
    assert_eq!(AreaColor::from_flags(0b0110), AreaColor::Light);
    assert_eq!(AreaColor::Dark.name(), "dark");
}

fn collect_with_areas(
    lines: &[Polyline],
    areas: &[Area],
    zoom: u8,
) -> Vec<(TileId, Vec<Layer>, Vec<u8>)> {
    let mut tiles = Vec::new();
    build_zoom_with_areas::<()>(
        &projection(),
        lines,
        areas,
        zoom,
        &VectorSettings::default(),
        |t: VectorTile| {
            tiles.push((t.id, decode(&gunzip(&t.data)), t.data));
            Ok(())
        },
    )
    .unwrap();
    tiles
}

fn square_area(half: f64, color: AreaColor) -> Area {
    Area {
        ring: vec![[-half, -half], [half, -half], [half, half], [-half, half]],
        color,
    }
}

#[test]
fn an_area_over_a_tile_corner_fills_all_four_tiles_and_holds_the_points_inside_it() {
    let unit = WORLD_SPAN_M / (16384.0 * 4096.0); // meters per tile unit at zoom 14
    let tiles = collect_with_areas(&[], &[square_area(100.0, AreaColor::Light)], 14);
    let ids: Vec<_> = tiles.iter().map(|t| (t.0.x, t.0.y)).collect();
    assert_eq!(
        ids,
        vec![(8191, 8191), (8192, 8191), (8191, 8192), (8192, 8192)]
    );
    for (_, layers, data) in &tiles {
        assert_eq!(&data[..2], &[0x1f, 0x8b]);
        assert_eq!(layers.len(), 1, "no roads, so only the prefabs layer");
        assert_eq!(layers[0].name, "prefabs");
        let feature = &layers[0].features[0];
        assert_eq!(feature.geom_type, 3);
        assert_eq!(feature.tags, vec![("color".to_owned(), "light".to_owned())]);
        for ring in &feature.parts {
            assert!(shoelace(ring) > 0, "exterior winding");
            assert!(ring.iter().flatten().all(|v| (-64..=4160).contains(v)));
        }
    }
    // Game point (50, 50) is 50 m south and east of the center: in tile (8192, 8192) at 50 / unit.
    let local = |tile: (u32, u32)| {
        &tiles.iter().find(|t| (t.0.x, t.0.y) == tile).unwrap().1[0].features[0].parts[0]
    };
    let (near, far) = (50.0 / unit, 150.0 / unit);
    assert!(contains(local((8192, 8192)), [near, near]));
    assert!(
        !contains(local((8192, 8192)), [far, far]),
        "150 m is outside a 100 m half-side"
    );
    // (-50, -50) is in tile (8191, 8191), 50 m before its south-east corner.
    assert!(contains(
        local((8191, 8191)),
        [4096.0 - near, 4096.0 - near]
    ));
    // Either direction of the ring gives the same tiles.
    let mut reversed = square_area(100.0, AreaColor::Light);
    reversed.ring.reverse();
    let again = collect_with_areas(&[], &[reversed], 14);
    assert_eq!(again.len(), 4);
    assert!(
        again
            .iter()
            .all(|t| t.1[0].features[0].parts.iter().all(|r| shoelace(r) > 0))
    );
}

#[test]
fn roads_and_areas_share_a_tile_and_each_color_is_its_own_feature() {
    let lines = [road(&[[-30.0, 0.0], [30.0, 0.0]], RoadClass::Local)];
    let areas = [
        square_area(20.0, AreaColor::Dark),
        square_area(10.0, AreaColor::Green),
        square_area(15.0, AreaColor::Dark),
    ];
    let tiles = collect_with_areas(&lines, &areas, 14);
    assert!(!tiles.is_empty());
    for (_, layers, _) in &tiles {
        let names: Vec<&str> = layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, vec!["prefabs", "roads"]);
        let colors: Vec<&str> = layers[0]
            .features
            .iter()
            .map(|f| f.tags[0].1.as_str())
            .collect();
        assert_eq!(colors, vec!["dark", "green"]);
        assert_eq!(
            layers[0].features[0].parts.len(),
            2,
            "two dark areas, one feature"
        );
    }
}

#[test]
fn tiny_broken_and_collapsed_areas_are_ignored() {
    let nan = Area {
        ring: vec![[0.0, 0.0], [f64::NAN, 1.0], [5.0, 5.0]],
        color: AreaColor::Other,
    };
    let two_points = Area {
        ring: vec![[0.0, 0.0], [5.0, 5.0]],
        color: AreaColor::Other,
    };
    // A 5 m square is far below one tile unit at zoom 6 (about 150 m): nothing to draw.
    let tiny = square_area(2.5, AreaColor::Light);
    assert!(collect_with_areas(&[], &[nan, two_points, tiny.clone()], 6).is_empty());
    // The same square at zoom 14 (0.6 m units) is drawn.
    assert_eq!(collect_with_areas(&[], &[tiny], 14).len(), 4);
}

// ---- places ----

/// The spec's own point example: MoveTo(1) to (25, 17) is `9 50 34`.
#[test]
fn a_point_encodes_to_the_bytes_of_the_spec_example() {
    let mut layer = map_tiles::LayerBuilder::new("p", 4096);
    layer.add_point([25, 17], &[("name", "A")]);
    let mut tile = TileBuilder::new();
    tile.add_layer(layer);
    let bytes = tile.encode();
    let needle = [9_u8, 50, 34];
    assert!(bytes.windows(3).any(|w| w == needle), "{bytes:?}");
    let layers = decode(&bytes);
    assert_eq!(layers[0].features[0].geom_type, 1);
    assert_eq!(layers[0].features[0].parts, [vec![[25, 17]]]);
    assert_eq!(
        layers[0].features[0].tags,
        [("name".to_owned(), "A".to_owned())]
    );
}

fn place(x: f64, z: f64, name: &str, rank: u8, min_zoom: u8) -> Place {
    Place {
        position: [x, z],
        name: name.to_owned(),
        rank,
        min_zoom,
    }
}

fn collect_places(places: &[Place], zoom: u8) -> Vec<(TileId, Vec<Layer>)> {
    let mut tiles = Vec::new();
    build_zoom_full::<()>(
        &projection(),
        &[],
        &[],
        &Points {
            places,
            ..Points::default()
        },
        zoom,
        &VectorSettings::default(),
        |t: VectorTile| {
            tiles.push((t.id, decode(&gunzip(&t.data))));
            Ok(())
        },
    )
    .unwrap();
    tiles
}

#[test]
fn repeated_tiles_keep_their_ids_and_order_across_batches() {
    let side = WORLD_SPAN_M / 16384.0;
    let places: Vec<_> = (0..1100)
        .map(|i| place((f64::from(i) + 0.5) * side, side / 2.0, "Town", 1, 6))
        .collect();
    let mut first = None;
    let mut next = 8192;
    let count = build_zoom_full::<()>(
        &projection(),
        &[],
        &[],
        &Points {
            places: &places,
            ..Points::default()
        },
        14,
        &VectorSettings::default(),
        |tile| {
            assert_eq!(
                tile.id,
                TileId {
                    zoom: 14,
                    x: next,
                    y: 8192
                }
            );
            next += 1;
            if let Some(data) = &first {
                assert_eq!(&tile.data, data);
            } else {
                first = Some(tile.data);
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(count, places.len());
    assert_eq!(next, 8192 + places.len() as u32);
}

#[test]
fn a_place_is_written_once_with_its_name_and_rank_where_it_is() {
    // 1 m east and 1 m south of the projection's center, which is a tile corner at zoom 14.
    let tiles = collect_places(&[place(1.0, 1.0, "Düsseldorf", 1, 6)], 14);
    assert_eq!(tiles.len(), 1);
    let (id, layers) = &tiles[0];
    assert_eq!(
        *id,
        TileId {
            zoom: 14,
            x: 8192,
            y: 8192
        }
    );
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].name, "places");
    let feature = &layers[0].features[0];
    assert_eq!(feature.geom_type, 1);
    assert_eq!(
        feature.tags,
        [
            ("name".to_owned(), "Düsseldorf".to_owned()),
            ("rank".to_owned(), "1".to_owned())
        ]
    );
    let [x, y] = feature.parts[0][0];
    assert!((0..4096).contains(&x) && (0..4096).contains(&y), "{x} {y}");
    // About 1 m is under 2 tile units at zoom 14.
    assert!(x <= 3 && y <= 3, "{x} {y}");
}

#[test]
fn a_place_waits_for_its_zoom_and_bad_places_are_dropped() {
    let places = [
        place(0.0, 0.0, "Big", 1, 6),
        place(0.0, 0.0, "Small", 3, 12),
        place(0.0, 0.0, "  ", 1, 6),
        place(f64::NAN, 0.0, "Nowhere", 1, 6),
        place(1.0e9, 0.0, "Off the map", 1, 6),
    ];
    let names = |zoom| -> Vec<String> {
        collect_places(&places, zoom)
            .iter()
            .flat_map(|(_, layers)| layers.iter().flat_map(|l| &l.features))
            .map(|f| f.tags[0].1.clone())
            .collect()
    };
    assert_eq!(names(10), ["Big"]);
    assert_eq!(names(12), ["Big", "Small"]);
}

#[test]
fn an_icon_is_written_with_its_kind_from_its_zoom() {
    let pois = [
        Poi {
            position: [1.0, 1.0],
            kind: "fuel".to_owned(),
            name: String::new(),
            min_zoom: 11,
        },
        Poi {
            position: [1.0, 1.0],
            kind: String::new(),
            name: String::new(),
            min_zoom: 0,
        },
    ];
    let at = |zoom: u8| -> Vec<Layer> {
        let mut out = Vec::new();
        build_zoom_full::<()>(
            &projection(),
            &[],
            &[],
            &Points {
                pois: &pois,
                ..Points::default()
            },
            zoom,
            &VectorSettings::default(),
            |t: VectorTile| {
                out.extend(decode(&gunzip(&t.data)));
                Ok(())
            },
        )
        .unwrap();
        out
    };
    assert!(at(10).is_empty());
    let layers = at(12);
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].name, "pois");
    assert_eq!(
        layers[0].features.len(),
        1,
        "the icon with no kind is dropped"
    );
    assert_eq!(
        layers[0].features[0].tags,
        [("kind".to_owned(), "fuel".to_owned())]
    );
}

#[test]
fn a_logo_is_written_with_its_image_name_from_its_zoom() {
    let logos = [
        Poi {
            position: [1.0, 1.0],
            kind: "itcc".to_owned(),
            name: String::new(),
            min_zoom: 12,
        },
        Poi {
            position: [1.0, 1.0],
            kind: " ".to_owned(),
            name: String::new(),
            min_zoom: 0,
        },
    ];
    let at = |zoom: u8| -> Vec<Layer> {
        let mut out = Vec::new();
        build_zoom_full::<()>(
            &projection(),
            &[],
            &[],
            &Points {
                logos: &logos,
                ..Points::default()
            },
            zoom,
            &VectorSettings::default(),
            |t: VectorTile| {
                out.extend(decode(&gunzip(&t.data)));
                Ok(())
            },
        )
        .unwrap();
        out
    };
    assert!(at(11).is_empty());
    let layers = at(13);
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].name, "logos");
    assert_eq!(layers[0].features.len(), 1, "the unnamed logo is dropped");
    assert_eq!(
        layers[0].features[0].tags,
        [("logo".to_owned(), "itcc".to_owned())]
    );
}

#[test]
fn hidden_roads_are_left_out_and_secret_roads_are_kept() {
    let secret = Polyline {
        secret: true,
        level: 0,
        ..road(&[[-3000.0, 40.0], [3000.0, 40.0]], RoadClass::Local)
    };
    let lines = [
        road(&[[-3000.0, 0.0], [3000.0, 0.0]], RoadClass::Hidden),
        road(&[[-3000.0, 20.0], [3000.0, 20.0]], RoadClass::Local),
        secret,
    ];
    let settings = VectorSettings {
        tolerance_units: 0.0,
        ..VectorSettings::default()
    };
    let features = |zoom: u8| -> Vec<String> {
        let tiles = collect(&lines, zoom, &settings);
        let mut tags: Vec<String> = tiles
            .iter()
            .flat_map(|t| &t.1)
            .flat_map(|l| &l.features)
            .map(|f| format!("{:?}", f.tags))
            .collect();
        tags.sort();
        tags.dedup();
        tags
    };
    for zoom in [8, 12, 16] {
        let found = features(zoom);
        assert!(
            found.iter().all(|t| !t.contains("hidden")),
            "{zoom}: {found:?}"
        );
        assert!(
            found
                .iter()
                .any(|t| t.contains("local") && !t.contains("secret")),
            "{zoom}: {found:?}"
        );
        assert!(
            found.iter().any(|t| t.contains("secret")),
            "{zoom}: {found:?}"
        );
    }
    // A hidden road is not chained into the lines that are drawn either.
    let joined = chain(&[
        Line {
            a: [0.0, 0.0],
            b: [10.0, 0.0],
            class: RoadClass::Local,
            secret: false,
            level: 0,
        },
        Line {
            a: [10.0, 0.0],
            b: [20.0, 0.0],
            class: RoadClass::Hidden,
            secret: false,
            level: 0,
        },
    ]);
    assert_eq!(joined.len(), 1);
    assert_eq!(joined[0].class, RoadClass::Local);
    assert_eq!(joined[0].points, [[0.0, 0.0], [10.0, 0.0]]);
    assert_eq!(RoadClass::Hidden.name(), "hidden");
}

#[test]
fn a_road_over_another_is_cut_where_it_turns_back_but_a_road_on_the_ground_is_not() {
    let line = |a: [f64; 2], b: [f64; 2], level: u8| Line {
        a,
        b,
        class: RoadClass::Main,
        secret: false,
        level,
    };
    // Out along one branch of a fork and back along the other (about 160 degrees).
    let fork = |level| {
        chain(&[
            line([100.0, 20.0], [0.0, 0.0], level),
            line([0.0, 0.0], [100.0, -20.0], level),
        ])
    };
    assert_eq!(fork(1).len(), 2, "a fold over another road is cut");
    assert_eq!(fork(0).len(), 1, "on the ground it stays one line");
    // A bend of 90 degrees is no fold.
    let bend = chain(&[
        line([0.0, 0.0], [50.0, 0.0], 1),
        line([50.0, 0.0], [50.0, 50.0], 1),
    ]);
    assert_eq!(bend.len(), 1);
}

#[test]
fn a_road_over_another_carries_its_level_and_is_not_chained_across_levels() {
    let line = |a: [f64; 2], b: [f64; 2], level: u8| Line {
        a,
        b,
        class: RoadClass::Main,
        secret: false,
        level,
    };
    // One road that climbs onto a bridge, then onto a second one, then back down.
    let joined = chain(&[
        line([0.0, 0.0], [10.0, 0.0], 0),
        line([10.0, 0.0], [20.0, 0.0], 1),
        line([20.0, 0.0], [30.0, 0.0], 1),
        line([30.0, 0.0], [40.0, 0.0], 2),
        line([40.0, 0.0], [50.0, 0.0], 0),
    ]);
    let levels: Vec<u8> = joined.iter().map(|p| p.level).collect();
    assert_eq!(levels, [0, 1, 2, 0]);
    assert_eq!(
        joined[1].points.len(),
        3,
        "the pieces of one level are joined"
    );

    let lines = [
        road(&[[-100.0, 0.0], [100.0, 0.0]], RoadClass::Main),
        Polyline {
            level: 1,
            ..road(&[[-100.0, 20.0], [100.0, 20.0]], RoadClass::Main)
        },
        // Past the highest level written: drawn as that level.
        Polyline {
            level: 9,
            ..road(&[[-100.0, 40.0], [100.0, 40.0]], RoadClass::Main)
        },
    ];
    let settings = VectorSettings {
        tolerance_units: 0.0,
        ..VectorSettings::default()
    };
    let tiles = collect(&lines, 14, &settings);
    let mut found: Vec<String> = tiles
        .iter()
        .flat_map(|t| &t.1)
        .flat_map(|l| &l.features)
        .map(|f| format!("{:?}", f.tags))
        .collect();
    found.sort();
    found.dedup();
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().any(|t| !t.contains("level")), "{found:?}");
    assert!(
        found.iter().any(|t| t.contains("\"level\", \"1\"")),
        "{found:?}"
    );
    assert!(
        found.iter().any(|t| t.contains("\"level\", \"3\"")),
        "{found:?}"
    );
    assert!(found.iter().all(|t| !t.contains("\"9\"")), "{found:?}");
}

#[test]
fn far_away_every_road_is_one_line_whatever_it_passes_over() {
    let line = |x: f64, level: u8| Line {
        a: [x, 0.0],
        b: [x + 10.0, 0.0],
        class: RoadClass::Main,
        secret: false,
        level,
    };
    let lines = [line(0.0, 0), line(10.0, 1), line(20.0, 0)];
    assert_eq!(chain(&lines).len(), 3);
    let flat = chain_flat(&lines);
    assert_eq!((flat.len(), flat[0].points.len(), flat[0].level), (1, 4, 0));
}

/// The shades of roads near a crossing are a layer of their own, from the zoom that shows
/// levels, in the order of their rise.
#[test]
fn shades_are_written_by_level_and_rise_from_their_first_zoom() {
    let fade = |z: f64, level: u8, rise: i8| Fade {
        points: vec![[-100.0, z], [100.0, z]],
        class: RoadClass::Main,
        level,
        rise,
    };
    let fades = [fade(0.0, 0, 5), fade(20.0, 0, -100), fade(40.0, 1, 0)];
    let at = |zoom: u8| -> Vec<String> {
        let mut found = Vec::new();
        let points = Points {
            fades: &fades,
            ..Points::default()
        };
        let settings = VectorSettings::default();
        build_zoom_full::<()>(&projection(), &[], &[], &points, zoom, &settings, |tile| {
            for layer in decode(&gunzip(&tile.data)) {
                assert_eq!(layer.name, "fades");
                let tags = layer.features.iter().map(|f| format!("{:?}", f.tags));
                found.push(tags.collect::<Vec<_>>().join(" "));
            }
            Ok(())
        })
        .unwrap();
        found.sort();
        found.dedup();
        found
    };
    assert!(at(ROAD_LEVELS_MIN_ZOOM - 1).is_empty());
    let found = at(ROAD_LEVELS_MIN_ZOOM);
    assert_eq!(found.len(), 1, "{found:?}");
    let places: Vec<Option<usize>> = ["\"-16\"", "\"5\"", "\"0\"", "\"level\", \"1\""]
        .iter()
        .map(|tag| found[0].find(tag))
        .collect();
    assert!(places.iter().all(Option::is_some), "{found:?}");
    assert!(places.is_sorted(), "{found:?}");
}

/// Buildings are separate features with their height, and only from the zoom
/// they are worth carrying.
#[test]
fn buildings_are_written_one_by_one_with_their_height_from_the_first_building_zoom() {
    let at = |zoom: u8, buildings: &[Building]| -> Vec<Layer> {
        let mut out = Vec::new();
        build_zoom_full::<()>(
            &projection(),
            &[],
            &[],
            &Points {
                buildings,
                ..Points::default()
            },
            zoom,
            &VectorSettings::default(),
            |t: VectorTile| {
                out.extend(decode(&gunzip(&t.data)));
                Ok(())
            },
        )
        .unwrap();
        out
    };
    let square = |x: f64, z: f64, height: u16| Building {
        ring: vec![[x, z], [x + 20.0, z], [x + 20.0, z + 20.0], [x, z + 20.0]],
        height,
    };
    let buildings = [
        square(5.0, 5.0, 12),
        square(60.0, 5.0, 12),
        square(5.0, 60.0, 30),
    ];

    let layers = at(BUILDINGS_MIN_ZOOM, &buildings);
    let layer = layers
        .iter()
        .find(|l| l.name == "buildings")
        .expect("a buildings layer");
    assert_eq!(layer.features.len(), 3, "one feature per building");
    let mut heights: Vec<&str> = layer
        .features
        .iter()
        .map(|f| {
            f.tags
                .iter()
                .find(|(k, _)| k == "height")
                .unwrap()
                .1
                .as_str()
        })
        .collect();
    heights.sort_unstable();
    assert_eq!(heights, ["12", "12", "30"]);
    assert!(layer.features.iter().all(|f| f.geom_type == 3));

    // Below that zoom none is carried, and a ring with a bad coordinate is ignored.
    assert!(
        at(BUILDINGS_MIN_ZOOM - 1, &buildings)
            .iter()
            .all(|l| l.name != "buildings")
    );
    let bad = Building {
        ring: vec![[f64::NAN, 0.0], [1.0, 0.0], [1.0, 1.0]],
        height: 5,
    };
    assert!(
        at(BUILDINGS_MIN_ZOOM, &[bad])
            .iter()
            .all(|l| l.name != "buildings")
    );
}

#[test]
fn a_secret_road_is_its_own_feature_with_the_secret_attribute() {
    let mut secret = road(&[[-100.0, 20.0], [100.0, 20.0]], RoadClass::Local);
    secret.secret = true;
    let lines = [
        road(&[[-100.0, 0.0], [100.0, 0.0]], RoadClass::Local),
        secret,
    ];
    let settings = VectorSettings {
        tolerance_units: 0.0,
        ..VectorSettings::default()
    };
    let tiles = collect(&lines, 14, &settings);
    let tags: Vec<_> = tiles
        .iter()
        .flat_map(|t| &t.1)
        .flat_map(|l| &l.features)
        .map(|f| f.tags.clone())
        .collect();
    let has = |secret: bool| {
        tags.iter()
            .any(|t| t.iter().any(|(k, v)| k == "secret" && v == "1") == secret)
    };
    assert!(has(true), "{tags:?}");
    assert!(has(false), "{tags:?}");
}

#[test]
fn elevation_bands_are_written_with_their_elevation_as_an_attribute() {
    let square = |x: f64, elevation: i32| ContourBand {
        ring: vec![[x, 5.0], [x + 20.0, 5.0], [x + 20.0, 25.0], [x, 25.0]],
        elevation,
    };
    let bands = [square(0.0, 50), square(30.0, 50), square(60.0, 75)];
    let mut layers = Vec::new();
    build_zoom_full::<()>(
        &projection(),
        &[],
        &[],
        &Points {
            contours: &bands,
            ..Points::default()
        },
        14,
        &VectorSettings::default(),
        |t: VectorTile| {
            layers.extend(decode(&gunzip(&t.data)));
            Ok(())
        },
    )
    .unwrap();
    // The tiles are small here, so the bands may be spread over several; a band
    // that is in one tile only is still one feature there.
    let mut levels: Vec<String> = layers
        .iter()
        .filter(|l| l.name == "contours")
        .flat_map(|l| &l.features)
        .map(|f| {
            f.tags
                .iter()
                .find(|(k, _)| k == "elevation")
                .unwrap()
                .1
                .clone()
        })
        .collect();
    levels.sort();
    levels.dedup();
    assert_eq!(levels, ["50", "75"], "the heights found");
}

#[test]
fn the_coast_is_written_as_untagged_lines_that_follow_the_ring() {
    // A closed ring of 60 m by 40 m inside one tile at zoom 14, the first point repeated.
    let ring = vec![
        vec![
            [5.0, 5.0],
            [65.0, 5.0],
            [65.0, 45.0],
            [5.0, 45.0],
            [5.0, 5.0],
        ],
        // Off the map: no tile has it.
        vec![[1e9, 1e9], [1e9 + 10.0, 1e9], [1e9, 1e9 + 10.0], [1e9, 1e9]],
    ];
    let mut layers = Vec::new();
    build_zoom_full::<()>(
        &projection(),
        &[],
        &[],
        &Points {
            coast: &ring,
            ..Points::default()
        },
        14,
        &VectorSettings::default(),
        |t: VectorTile| {
            layers.extend(decode(&gunzip(&t.data)));
            Ok(())
        },
    )
    .unwrap();
    let lines: Vec<&Feature> = layers
        .iter()
        .filter(|l| l.name == "coast")
        .flat_map(|l| &l.features)
        .collect();
    assert!(!lines.is_empty(), "{layers:?}");
    for f in &lines {
        assert_eq!(f.geom_type, 2, "a line string");
        assert!(f.tags.is_empty(), "{:?}", f.tags);
    }
    // The ring keeps its corners: at least four distinct points in the tile that holds it.
    let points: usize = lines.iter().flat_map(|f| &f.parts).map(Vec::len).sum();
    assert!(points >= 5, "{points}");
}

#[test]
fn a_long_coast_is_whole_though_it_is_cut_into_pieces() {
    // A jagged ring of 1000 corners that no simplification takes away.
    let mut ring: Vec<[f64; 2]> = (0..1000)
        .map(|k| {
            let turn = f64::from(k) / 1000.0 * std::f64::consts::TAU;
            let r = if k % 2 == 0 { 300.0 } else { 400.0 };
            [r * turn.cos(), r * turn.sin()]
        })
        .collect();
    ring.push(ring[0]);
    let length = |points: &[[f64; 2]]| -> f64 {
        points
            .windows(2)
            .map(|p| (p[0][0] - p[1][0]).hypot(p[0][1] - p[1][1]))
            .sum()
    };
    let wanted = length(&ring);
    let mut found = 0.0;
    build_zoom_full::<()>(
        &projection(),
        &[],
        &[],
        &Points {
            coast: &[ring],
            ..Points::default()
        },
        14,
        &VectorSettings {
            buffer: 0,
            ..VectorSettings::default()
        },
        |t: VectorTile| {
            for layer in decode(&gunzip(&t.data)) {
                for part in layer.features.iter().flat_map(|f| &f.parts) {
                    let unit = WORLD_SPAN_M / f64::from(1 << 14) / f64::from(DEFAULT_EXTENT);
                    let points: Vec<[f64; 2]> = part
                        .iter()
                        .map(|p| [f64::from(p[0]) * unit, f64::from(p[1]) * unit])
                        .collect();
                    found += length(&points);
                }
            }
            Ok(())
        },
    )
    .unwrap();
    assert!((found / wanted - 1.0).abs() < 0.01, "{found} of {wanted}");
}

#[test]
fn borders_say_whether_they_are_of_countries_or_of_states() {
    let border = |sides: [&str; 2], z: f64| Border {
        sides: sides.map(str::to_owned),
        points: vec![[5.0, z], [65.0, z]],
    };
    let mut layers = Vec::new();
    build_zoom_full::<()>(
        &projection(),
        &[],
        &[],
        &Points {
            borders: &[
                border(["deu", "pol"], 5.0),
                border(["usnv", "usca"], 15.0),
                border(["usca", "mex"], 25.0),
            ],
            ..Points::default()
        },
        14,
        &VectorSettings::default(),
        |t: VectorTile| {
            layers.extend(decode(&gunzip(&t.data)));
            Ok(())
        },
    )
    .unwrap();
    let mut kinds: Vec<(String, usize)> = layers
        .iter()
        .inspect(|l| assert_eq!(l.name, "borders"))
        .flat_map(|l| &l.features)
        .map(|f| (format!("{:?}", f.tags), f.parts.len()))
        .collect();
    kinds.sort();
    kinds.dedup_by(|a, b| a.0 == b.0);
    assert_eq!(kinds.len(), 2, "{kinds:?}");
    assert!(
        kinds[0].0.contains("country") && kinds[0].1 == 2,
        "{kinds:?}"
    );
    assert!(kinds[1].0.contains("state") && kinds[1].1 == 1, "{kinds:?}");
}

#[test]
fn far_out_only_the_bigger_roads_are_drawn() {
    let road = |z: f64, class: RoadClass| Polyline {
        points: vec![[-30_000.0, z], [30_000.0, z]],
        class,
        secret: false,
        level: 0,
    };
    let roads = [
        road(0.0, RoadClass::Local),
        road(9000.0, RoadClass::Main),
        road(-9000.0, RoadClass::Motorway),
    ];
    let square = MercatorProjection::new(-40_000.0, -40_000.0, 80_000.0).unwrap();
    let classes = |zoom: u8| {
        let mut found = std::collections::BTreeSet::new();
        build_zoom::<()>(&square, &roads, zoom, &VectorSettings::default(), |t| {
            for layer in decode(&gunzip(&t.data)) {
                for (key, value) in layer.features.into_iter().flat_map(|f| f.tags) {
                    if key == "class" {
                        found.insert(value);
                    }
                }
            }
            Ok(())
        })
        .unwrap();
        found.into_iter().collect::<Vec<_>>()
    };
    assert_eq!(classes(5), ["main", "motorway"]);
    assert_eq!(classes(6), ["local", "main", "motorway"]);
}

#[test]
fn pieces_that_meet_anywhere_in_the_list_become_one_road_but_not_at_a_junction() {
    let line = |a: [f64; 2], b: [f64; 2], class: RoadClass| Line {
        a,
        b,
        class,
        secret: false,
        level: 0,
    };
    let l = RoadClass::Local;
    // One road in three pieces, with another road's pieces between them.
    let joined = chain(&[
        line([0.0, 0.0], [10.0, 0.0], l),
        line([100.0, 100.0], [110.0, 100.0], RoadClass::Main),
        line([20.0, 0.0], [30.0, 0.0], l),
        line([10.0, 0.0], [20.0, 0.0], l),
    ]);
    let local: Vec<_> = joined.iter().filter(|p| p.class == l).collect();
    assert_eq!(local.len(), 1, "{joined:?}");
    let mut xs: Vec<f64> = local[0].points.iter().map(|p| p[0]).collect();
    if xs[0] > xs[3] {
        xs.reverse();
    }
    assert_eq!(xs, [0.0, 10.0, 20.0, 30.0]);
    // A piece may meet the next one at its end instead of its start.
    let backwards = chain(&[
        line([0.0, 0.0], [10.0, 0.0], l),
        line([50.0, 5.0], [60.0, 5.0], RoadClass::Main),
        line([20.0, 0.0], [10.0, 0.0], l),
    ]);
    assert_eq!(backwards.iter().filter(|p| p.class == l).count(), 1);
    // Three roads of one kind that meet at one point stay three.
    let fork = chain(&[
        line([0.0, 0.0], [10.0, 0.0], l),
        line([50.0, 5.0], [60.0, 5.0], RoadClass::Main),
        line([10.0, 0.0], [20.0, 10.0], l),
        line([60.0, 5.0], [70.0, 5.0], RoadClass::Main),
        line([10.0, 0.0], [20.0, -10.0], l),
    ]);
    assert_eq!(fork.iter().filter(|p| p.class == l).count(), 3);
    // A closed loop is not joined to itself.
    let ring = chain(&[
        line([0.0, 0.0], [10.0, 0.0], l),
        line([5.0, 5.0], [6.0, 6.0], RoadClass::Main),
        line([10.0, 0.0], [10.0, 10.0], l),
        line([5.0, 5.0], [6.0, 7.0], RoadClass::Main),
        line([10.0, 10.0], [0.0, 0.0], l),
    ]);
    assert_eq!(ring.iter().filter(|p| p.class == l).count(), 1);
}

#[test]
fn an_overview_leaves_out_roads_too_short_to_see_and_thins_the_rest_but_a_close_zoom_keeps_them() {
    // A road of 40 m, and a long road with a bend of 5 m in it.
    let lines = [
        road(&[[0.0, 0.0], [40.0, 0.0]], RoadClass::Local),
        road(
            &[
                [0.0, 500.0],
                [3000.0, 500.0],
                [6000.0, 505.0],
                [9000.0, 500.0],
            ],
            RoadClass::Main,
        ),
    ];
    let settings = VectorSettings::default();
    let counts = |zoom: u8| -> (usize, usize) {
        let tiles = collect(&lines, zoom, &settings);
        let features: Vec<_> = tiles
            .iter()
            .flat_map(|t| &t.1)
            .flat_map(|l| &l.features)
            .collect();
        let locals = features
            .iter()
            .filter(|f| f.tags.iter().any(|t| t.1 == "local"))
            .count();
        (locals, features.len())
    };
    assert_eq!(counts(8).0, 0, "a dot in an overview");
    assert!(counts(14).0 > 0, "the road is there when close");
    assert!(counts(8).1 > 0, "the long road stays");
}

#[test]
fn water_is_a_layer_of_its_own_and_a_pond_too_small_to_see_is_left_out() {
    let square = |x: f64, side: f64| {
        vec![
            [x, 5.0],
            [x + side, 5.0],
            [x + side, 5.0 + side],
            [x, 5.0 + side],
        ]
    };
    let island: Vec<[f64; 2]> = (square(20.0, 20.0).iter())
        .map(|[x, z]| [*x, z + 20.0])
        .collect();
    // At zoom 14 a tile unit is about 0.6 m: the lake is seen with its island, but not
    // the rock of 2 m in it, nor the pond of 2 m with an island as big as itself.
    let water = [
        vec![square(5.0, 60.0), island, square(50.0, 2.0)],
        vec![square(100.0, 2.0), square(100.0, 20.0)],
    ];
    let mut layers = Vec::new();
    build_zoom_full::<()>(
        &projection(),
        &[],
        &[],
        &Points {
            water: &water,
            ..Points::default()
        },
        14,
        &VectorSettings {
            buffer: 0,
            ..VectorSettings::default()
        },
        |t: VectorTile| {
            layers.extend(decode(&gunzip(&t.data)));
            Ok(())
        },
    )
    .unwrap();
    assert!(layers.iter().all(|l| l.name == "water"), "{layers:?}");
    let features: Vec<&Feature> = layers.iter().flat_map(|l| &l.features).collect();
    assert_eq!(features.len(), 1, "{features:?}");
    assert_eq!(features[0].geom_type, 3, "a polygon");
    assert!(features[0].tags.is_empty());
    let turns = |ring: &Vec<[i32; 2]>| -> i32 {
        let next = ring.iter().cycle().skip(1);
        let twice = |(a, b): (&[i32; 2], &[i32; 2])| a[0] * b[1] - b[0] * a[1];
        ring.iter().zip(next).map(twice).sum::<i32>().signum()
    };
    let winding: Vec<i32> = features[0].parts.iter().map(turns).collect();
    assert_eq!(winding, [1, -1], "the lake and its island");
}

#[test]
fn an_island_that_crosses_the_bank_of_a_river_is_cut_off_at_it() {
    let rect = |x: f64, z: f64, width: f64, height: f64| {
        vec![
            [x, z],
            [x + width, z],
            [x + width, z + height],
            [x, z + height],
        ]
    };
    // A river 60 m long and 20 m wide, an island in it, one half on its bank, and one
    // that is all on the land.
    let water = [vec![
        rect(5.0, 20.0, 60.0, 20.0),
        rect(15.0, 25.0, 10.0, 10.0),
        rect(40.0, 30.0, 10.0, 20.0),
        rect(40.0, 60.0, 10.0, 10.0),
    ]];
    let mut layers = Vec::new();
    build_zoom_full::<()>(
        &projection(),
        &[],
        &[],
        &Points {
            water: &water,
            ..Points::default()
        },
        14,
        &VectorSettings {
            buffer: 0,
            ..VectorSettings::default()
        },
        |t: VectorTile| {
            layers.extend(decode(&gunzip(&t.data)));
            Ok(())
        },
    )
    .unwrap();
    let features: Vec<&Feature> = layers.iter().flat_map(|l| &l.features).collect();
    assert_eq!(features.len(), 1, "{features:?}");
    let parts = &features[0].parts;
    // The bank with a bay in it, and the island that is in the river.
    assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [8, 4]);
    let deepest = |ring: &Vec<[i32; 2]>| ring.iter().map(|p| p[1]).max();
    let (bank, island) = (deepest(&parts[0]), deepest(&parts[1]));
    assert!(bank > island, "nothing past the bank: {parts:?}");
}

#[test]
fn the_sea_is_one_feature_of_the_water_with_the_pieces_as_they_are() {
    // Two squares that share a side, one of them with a corner cut by the coast, and a
    // damaged piece.
    let sea = [
        vec![[0.0, 0.0], [50.0, 0.0], [50.0, 50.0], [0.0, 50.0]],
        vec![[50.0, 0.0], [90.0, 0.0], [90.0, 49.0], [50.0, 50.0]],
        vec![[0.0, f64::NAN], [50.0, 0.0], [50.0, 50.0]],
    ];
    let mut layers = Vec::new();
    build_zoom_full::<()>(
        &projection(),
        &[],
        &[],
        &Points {
            sea: &sea,
            ..Points::default()
        },
        14,
        &VectorSettings {
            buffer: 0,
            ..VectorSettings::default()
        },
        |t: VectorTile| {
            layers.extend(decode(&gunzip(&t.data)));
            Ok(())
        },
    )
    .unwrap();
    let features: Vec<&Feature> = layers.iter().flat_map(|l| &l.features).collect();
    assert_eq!(layers[0].name, "water");
    assert_eq!(features.len(), 1, "{features:?}");
    assert!(features[0].tags.is_empty());
    let [west, east] = &features[0].parts[..] else {
        panic!("{features:?}");
    };
    // Nothing is simplified, so they still meet.
    assert_eq!(east.iter().filter(|p| west.contains(p)).count(), 2);
}
