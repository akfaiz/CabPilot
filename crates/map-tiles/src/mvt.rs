//! A small Mapbox Vector Tile (version 2) encoder: point, line-string and polygon
//! layers with string attributes, which is all the map needs. Written from the public
//! spec (<https://mapbox.github.io/vector-tile-spec/>), not from a crate: the
//! format is a few protobuf messages.
//!
//! ```text
//! Tile    { repeated Layer layers = 3; }
//! Layer   { string name = 1; repeated Feature features = 2; repeated string keys = 3;
//!           repeated Value values = 4; uint32 extent = 5; uint32 version = 15; }
//! Feature { packed uint32 tags = 2; GeomType type = 3 (2 = LINESTRING, 3 = POLYGON);
//!           packed uint32 geometry = 4; }   (GeomType 1 = POINT)
//! Value   { string string_value = 1; }
//! ```
//!
//! Geometry is a list of command integers (`id | count << 3`: MoveTo 1, LineTo 2)
//! followed by zigzag-encoded coordinate deltas from the cursor, which starts at
//! (0, 0) for every feature and is carried across the parts of a feature. The
//! y axis grows downward, in tile units of `1 / extent` of the tile.
//!
//! A polygon ring is MoveTo, LineTo and ClosePath (command 7, no parameters; the
//! cursor stays at the last vertex). The first point is not repeated. Exterior
//! rings must have a positive area by the shoelace formula in these y-down
//! coordinates, which is what [`LayerBuilder::add_polygon`] guarantees.

use std::collections::HashMap;

/// Geometry type code of a point in a feature.
const POINT: u64 = 1;
/// Geometry type code of a line string in a feature.
const LINESTRING: u64 = 2;
/// Geometry type code of a polygon in a feature.
const POLYGON: u64 = 3;
const MOVE_TO: u32 = 1;
const LINE_TO: u32 = 2;
const CLOSE_PATH: u32 = 7;

/// A point in tile units (x east, y south).
pub type TilePoint = [i32; 2];

/// One layer under construction.
#[derive(Debug)]
pub struct LayerBuilder {
    name: String,
    extent: u32,
    keys: Vec<String>,
    key_index: HashMap<String, u32>,
    values: Vec<String>,
    value_index: HashMap<String, u32>,
    features: Vec<Vec<u8>>,
}

impl LayerBuilder {
    #[must_use]
    pub fn new(name: &str, extent: u32) -> Self {
        Self {
            name: name.to_owned(),
            extent,
            keys: Vec::new(),
            key_index: HashMap::new(),
            values: Vec::new(),
            value_index: HashMap::new(),
            features: Vec::new(),
        }
    }

    /// True while no feature has been added.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.features.is_empty()
    }

    /// Adds one point feature, tagged with string attributes.
    pub fn add_point(&mut self, point: TilePoint, tags: &[(&str, &str)]) {
        let mut tag_ids = Vec::with_capacity(tags.len() * 2);
        for (key, value) in tags {
            let key = intern(&mut self.keys, &mut self.key_index, key);
            let value = intern(&mut self.values, &mut self.value_index, value);
            tag_ids.push(key);
            tag_ids.push(value);
        }
        let mut geometry = Vec::new();
        command(&mut geometry, MOVE_TO, 1);
        delta(&mut geometry, &mut [0, 0], point);
        let mut feature = Vec::new();
        if !tag_ids.is_empty() {
            put_packed(&mut feature, 2, &tag_ids);
        }
        put_varint_field(&mut feature, 3, POINT);
        put_bytes_field(&mut feature, 4, &geometry);
        self.features.push(feature);
    }

    /// Adds one feature made of the given line parts (a multi-line-string when
    /// there are several), tagged with string attributes. A part needs two or
    /// more points; shorter parts are skipped. Returns false (and adds nothing)
    /// if no part is usable.
    pub fn add_line_string(&mut self, parts: &[Vec<TilePoint>], tags: &[(&str, &str)]) -> bool {
        let parts: Vec<&Vec<TilePoint>> = parts.iter().filter(|p| p.len() >= 2).collect();
        if parts.is_empty() {
            return false;
        }
        let mut tag_ids = Vec::with_capacity(tags.len() * 2);
        for (key, value) in tags {
            let key = intern(&mut self.keys, &mut self.key_index, key);
            let value = intern(&mut self.values, &mut self.value_index, value);
            tag_ids.push(key);
            tag_ids.push(value);
        }
        let mut geometry = Vec::new();
        let mut cursor = [0_i32, 0_i32];
        for part in parts {
            command(&mut geometry, MOVE_TO, 1);
            delta(&mut geometry, &mut cursor, part[0]);
            command(&mut geometry, LINE_TO, (part.len() - 1) as u32);
            for point in &part[1..] {
                delta(&mut geometry, &mut cursor, *point);
            }
        }
        let mut feature = Vec::new();
        if !tag_ids.is_empty() {
            put_packed(&mut feature, 2, &tag_ids);
        }
        put_varint_field(&mut feature, 3, LINESTRING);
        // `geometry` already holds the varint-encoded command integers and deltas.
        put_bytes_field(&mut feature, 4, &geometry);
        self.features.push(feature);
        true
    }

    /// Adds one feature made of the given polygons (a multi-polygon when there
    /// are several), each a ring of three or more distinct points without holes,
    /// tagged with string attributes. A ring is written closed (the first point
    /// is not repeated) with the winding the format requires for an exterior
    /// ring, whichever way it was given. A ring with fewer than three points or
    /// no area is skipped. Returns false (and adds nothing) if no ring is usable.
    pub fn add_polygon(&mut self, rings: &[Vec<TilePoint>], tags: &[(&str, &str)]) -> bool {
        let rings: Vec<Vec<TilePoint>> = rings
            .iter()
            .filter_map(|ring| turned(ring, false))
            .collect();
        self.push_polygon(&rings, tags)
    }

    /// Adds one feature that is one polygon: its outline and then its holes, each with
    /// the winding the format requires for it, whichever way it was given. A hole that
    /// is no ring is skipped. Returns false (and adds nothing) if the outline is none.
    pub fn add_polygon_with_holes(
        &mut self,
        rings: &[Vec<TilePoint>],
        tags: &[(&str, &str)],
    ) -> bool {
        let Some(outline) = rings.first().and_then(|ring| turned(ring, false)) else {
            return false;
        };
        let holes = rings[1..].iter().filter_map(|ring| turned(ring, true));
        let rings: Vec<Vec<TilePoint>> = std::iter::once(outline).chain(holes).collect();
        self.push_polygon(&rings, tags)
    }

    /// Adds a feature of rings that are ready to be written.
    fn push_polygon(&mut self, rings: &[Vec<TilePoint>], tags: &[(&str, &str)]) -> bool {
        if rings.is_empty() {
            return false;
        }
        let mut tag_ids = Vec::with_capacity(tags.len() * 2);
        for (key, value) in tags {
            let key = intern(&mut self.keys, &mut self.key_index, key);
            let value = intern(&mut self.values, &mut self.value_index, value);
            tag_ids.push(key);
            tag_ids.push(value);
        }
        let mut geometry = Vec::new();
        let mut cursor = [0_i32, 0_i32];
        for ring in rings {
            command(&mut geometry, MOVE_TO, 1);
            delta(&mut geometry, &mut cursor, ring[0]);
            command(&mut geometry, LINE_TO, (ring.len() - 1) as u32);
            for point in &ring[1..] {
                delta(&mut geometry, &mut cursor, *point);
            }
            command(&mut geometry, CLOSE_PATH, 1);
        }
        let mut feature = Vec::new();
        if !tag_ids.is_empty() {
            put_packed(&mut feature, 2, &tag_ids);
        }
        put_varint_field(&mut feature, 3, POLYGON);
        put_bytes_field(&mut feature, 4, &geometry);
        self.features.push(feature);
        true
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_bytes_field(&mut out, 1, self.name.as_bytes());
        for feature in &self.features {
            put_bytes_field(&mut out, 2, feature);
        }
        for key in &self.keys {
            put_bytes_field(&mut out, 3, key.as_bytes());
        }
        for value in &self.values {
            // Value { string_value = 1 }
            let mut message = Vec::new();
            put_bytes_field(&mut message, 1, value.as_bytes());
            put_bytes_field(&mut out, 4, &message);
        }
        put_varint_field(&mut out, 5, u64::from(self.extent));
        put_varint_field(&mut out, 15, 2);
        out
    }
}

/// A tile: its layers, in order.
#[derive(Debug, Default)]
pub struct TileBuilder {
    layers: Vec<LayerBuilder>,
}

impl TileBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a layer. Empty layers are not written.
    pub fn add_layer(&mut self, layer: LayerBuilder) {
        if !layer.is_empty() {
            self.layers.push(layer);
        }
    }

    /// True while there is no layer with a feature.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
    }

    /// The encoded tile (uncompressed protobuf).
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for layer in &self.layers {
            put_bytes_field(&mut out, 3, &layer.encode());
        }
        out
    }
}

fn intern(list: &mut Vec<String>, index: &mut HashMap<String, u32>, text: &str) -> u32 {
    if let Some(&at) = index.get(text) {
        return at;
    }
    let at = list.len() as u32;
    list.push(text.to_owned());
    index.insert(text.to_owned(), at);
    at
}

/// The ring without its closing point and with the winding of an outline or a hole, or
/// `None` if it has fewer than three points or no area.
fn turned(ring: &[TilePoint], hole: bool) -> Option<Vec<TilePoint>> {
    let mut ring = ring.to_vec();
    if ring.len() > 1 && ring.first() == ring.last() {
        ring.pop(); // the closing point is implicit
    }
    let area = shoelace(&ring);
    if ring.len() < 3 || area == 0 {
        return None;
    }
    if (area < 0) != hole {
        ring.reverse();
    }
    Some(ring)
}

/// Twice the signed area of a ring by the shoelace formula, in y-down tile
/// units: positive is the winding the format wants for an exterior ring.
fn shoelace(ring: &[TilePoint]) -> i64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            i64::from(a[0]) * i64::from(b[1]) - i64::from(b[0]) * i64::from(a[1])
        })
        .sum()
}

fn command(geometry: &mut Vec<u8>, id: u32, count: u32) {
    put_varint(geometry, u64::from(id | (count << 3)));
}

fn delta(geometry: &mut Vec<u8>, cursor: &mut [i32; 2], to: TilePoint) {
    for axis in 0..2 {
        let d = i64::from(to[axis]) - i64::from(cursor[axis]);
        put_varint(geometry, zigzag(d));
        cursor[axis] = to[axis];
    }
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8 & 0x7f) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_key(out: &mut Vec<u8>, field: u32, wire_type: u8) {
    put_varint(out, u64::from(field << 3 | u32::from(wire_type)));
}

fn put_varint_field(out: &mut Vec<u8>, field: u32, v: u64) {
    put_key(out, field, 0);
    put_varint(out, v);
}

fn put_bytes_field(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
    put_key(out, field, 2);
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

/// A packed repeated field of small unsigned integers (tags).
fn put_packed(out: &mut Vec<u8>, field: u32, values: &[u32]) {
    let mut body = Vec::new();
    for v in values {
        put_varint(&mut body, u64::from(*v));
    }
    put_bytes_field(out, field, &body);
}
