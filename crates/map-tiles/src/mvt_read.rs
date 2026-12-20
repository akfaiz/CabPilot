//! A small Mapbox Vector Tile (version 2) reader: the counterpart of the
//! encoder in `mvt.rs`, for a program that draws a package itself (the desktop
//! map preview). It reads what the tiler writes: point, line-string and polygon
//! features with string attributes. Other value types read as empty text and
//! other fields are skipped, so a tile from another writer does not fail.
//!
//! Tile data in a package is gzip-compressed; [`decode_tile`] accepts that or
//! the bare protobuf.

use std::io::Read as _;

use flate2::read::GzDecoder;

use crate::mvt::TilePoint;
use crate::package::PackageError;

/// A tile bigger than this once decompressed is refused (a real tile is a few
/// hundred KB), so a damaged file cannot ask for gigabytes.
const MAX_TILE_BYTES: u64 = 64 * 1024 * 1024;
/// The extent the format assumes when a layer does not say.
const DEFAULT_EXTENT: u32 = 4096;

/// What a feature's geometry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeometryKind {
    Point,
    Line,
    Polygon,
}

/// One feature: its geometry in tile units and its attributes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedFeature {
    kind: GeometryKind,
    /// A point feature has one single-point part per point; a line feature one
    /// part per line; a polygon feature one part per ring (not repeated at the
    /// end, closed implicitly).
    parts: Vec<Vec<TilePoint>>,
    tags: Vec<(String, String)>,
}

impl DecodedFeature {
    #[must_use]
    pub fn kind(&self) -> GeometryKind {
        self.kind
    }

    #[must_use]
    pub fn parts(&self) -> &[Vec<TilePoint>] {
        &self.parts
    }

    /// The value of attribute `key`, if the feature has it.
    #[must_use]
    pub fn tag(&self, key: &str) -> Option<&str> {
        self.tags
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }
}

/// One layer of a tile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedLayer {
    name: String,
    extent: u32,
    features: Vec<DecodedFeature>,
}

impl DecodedLayer {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Tile units across the tile: coordinates run from 0 to this.
    #[must_use]
    pub fn extent(&self) -> u32 {
        self.extent
    }

    #[must_use]
    pub fn features(&self) -> &[DecodedFeature] {
        &self.features
    }
}

/// A tile read from its bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecodedTile {
    layers: Vec<DecodedLayer>,
}

impl DecodedTile {
    #[must_use]
    pub fn layers(&self) -> &[DecodedLayer] {
        &self.layers
    }

    /// The layer called `name`, if the tile has it.
    #[must_use]
    pub fn layer(&self, name: &str) -> Option<&DecodedLayer> {
        self.layers.iter().find(|layer| layer.name == name)
    }
}

/// Reads a tile from its bytes, gzip-compressed or not.
pub fn decode_tile(bytes: &[u8]) -> Result<DecodedTile, PackageError> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut plain = Vec::new();
        GzDecoder::new(bytes)
            .take(MAX_TILE_BYTES + 1)
            .read_to_end(&mut plain)
            .map_err(|e| bad(format!("tile is not gzip: {e}")))?;
        if plain.len() as u64 > MAX_TILE_BYTES {
            return Err(bad("tile is too big".into()));
        }
        decode_plain(&plain)
    } else {
        decode_plain(bytes)
    }
}

fn decode_plain(bytes: &[u8]) -> Result<DecodedTile, PackageError> {
    let mut layers = Vec::new();
    let mut reader = Reader::new(bytes);
    while let Some((field, wire)) = reader.key()? {
        if field == 3 && wire == WIRE_LEN {
            layers.push(decode_layer(reader.bytes()?)?);
        } else {
            reader.skip(wire)?;
        }
    }
    Ok(DecodedTile { layers })
}

fn decode_layer(bytes: &[u8]) -> Result<DecodedLayer, PackageError> {
    let mut name = String::new();
    let mut extent = DEFAULT_EXTENT;
    let mut keys: Vec<String> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    let mut raw_features: Vec<&[u8]> = Vec::new();
    let mut reader = Reader::new(bytes);
    while let Some((field, wire)) = reader.key()? {
        match (field, wire) {
            (1, WIRE_LEN) => name = reader.string()?,
            (2, WIRE_LEN) => raw_features.push(reader.bytes()?),
            (3, WIRE_LEN) => keys.push(reader.string()?),
            (4, WIRE_LEN) => values.push(decode_value(reader.bytes()?)?),
            (5, WIRE_VARINT) => {
                extent =
                    u32::try_from(reader.varint()?).map_err(|_| bad("extent too big".into()))?;
            }
            _ => reader.skip(wire)?,
        }
    }
    let features = raw_features
        .into_iter()
        .map(|raw| decode_feature(raw, &keys, &values))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect();
    Ok(DecodedLayer {
        name,
        extent,
        features,
    })
}

/// A value message as text: a string as it is, anything else as empty text.
fn decode_value(bytes: &[u8]) -> Result<String, PackageError> {
    let mut reader = Reader::new(bytes);
    let mut text = String::new();
    while let Some((field, wire)) = reader.key()? {
        if field == 1 && wire == WIRE_LEN {
            text = reader.string()?;
        } else {
            reader.skip(wire)?;
        }
    }
    Ok(text)
}

/// One feature, or `None` for a type this reader does not draw (unknown).
fn decode_feature(
    bytes: &[u8],
    keys: &[String],
    values: &[String],
) -> Result<Option<DecodedFeature>, PackageError> {
    let mut kind = None;
    let mut tag_ids: &[u8] = &[];
    let mut geometry: &[u8] = &[];
    let mut reader = Reader::new(bytes);
    while let Some((field, wire)) = reader.key()? {
        match (field, wire) {
            (2, WIRE_LEN) => tag_ids = reader.bytes()?,
            (3, WIRE_VARINT) => {
                kind = match reader.varint()? {
                    1 => Some(GeometryKind::Point),
                    2 => Some(GeometryKind::Line),
                    3 => Some(GeometryKind::Polygon),
                    _ => None,
                };
            }
            (4, WIRE_LEN) => geometry = reader.bytes()?,
            _ => reader.skip(wire)?,
        }
    }
    let Some(kind) = kind else {
        return Ok(None);
    };
    let mut tags = Vec::new();
    let mut ids = Reader::new(tag_ids);
    while !ids.is_done() {
        let key = ids.varint()?;
        let value = ids.varint()?;
        let (Some(key), Some(value)) = (
            usize::try_from(key).ok().and_then(|i| keys.get(i)),
            usize::try_from(value).ok().and_then(|i| values.get(i)),
        ) else {
            return Err(bad("a tag points past the layer's keys or values".into()));
        };
        tags.push((key.clone(), value.clone()));
    }
    Ok(Some(DecodedFeature {
        kind,
        parts: decode_geometry(geometry, kind)?,
        tags,
    }))
}

const MOVE_TO: u64 = 1;
const LINE_TO: u64 = 2;
const CLOSE_PATH: u64 = 7;

fn decode_geometry(bytes: &[u8], kind: GeometryKind) -> Result<Vec<Vec<TilePoint>>, PackageError> {
    let mut parts: Vec<Vec<TilePoint>> = Vec::new();
    let mut cursor = [0_i64; 2];
    let mut reader = Reader::new(bytes);
    while !reader.is_done() {
        let word = reader.varint()?;
        let (id, count) = (word & 7, word >> 3);
        match id {
            MOVE_TO | LINE_TO => {
                for _ in 0..count {
                    for axis in &mut cursor {
                        *axis = axis
                            .checked_add(unzigzag(reader.varint()?))
                            .ok_or_else(|| bad("a coordinate overflows".into()))?;
                    }
                    let point = [to_unit(cursor[0])?, to_unit(cursor[1])?];
                    match (id, kind, parts.last_mut()) {
                        // A line or a ring continues the part the last MoveTo began.
                        (LINE_TO, GeometryKind::Line | GeometryKind::Polygon, Some(part)) => {
                            part.push(point);
                        }
                        (LINE_TO, _, _) => return Err(bad("a LineTo before any MoveTo".into())),
                        // Every MoveTo begins a part: a point, a line or a ring.
                        _ => parts.push(vec![point]),
                    }
                }
            }
            CLOSE_PATH => {}
            _ => return Err(bad(format!("unknown geometry command {id}"))),
        }
    }
    Ok(parts)
}

fn to_unit(value: i64) -> Result<i32, PackageError> {
    i32::try_from(value).map_err(|_| bad("a coordinate is out of range".into()))
}

fn unzigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}

fn bad(what: String) -> PackageError {
    PackageError::Format(format!("vector tile: {what}"))
}

const WIRE_VARINT: u8 = 0;
const WIRE_64: u8 = 1;
const WIRE_LEN: u8 = 2;
const WIRE_32: u8 = 5;

/// A cursor over protobuf bytes.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn is_done(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn varint(&mut self) -> Result<u64, PackageError> {
        let mut value = 0_u64;
        for shift in (0..64).step_by(7) {
            let byte = *self
                .bytes
                .get(self.at)
                .ok_or_else(|| bad("ends inside a number".into()))?;
            self.at += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(bad("a number is too long".into()))
    }

    /// The next field's number and wire type, or `None` at the end.
    fn key(&mut self) -> Result<Option<(u32, u8)>, PackageError> {
        if self.is_done() {
            return Ok(None);
        }
        let key = self.varint()?;
        let field = u32::try_from(key >> 3).map_err(|_| bad("a field number is too big".into()))?;
        Ok(Some((field, (key & 7) as u8)))
    }

    fn bytes(&mut self) -> Result<&'a [u8], PackageError> {
        let length =
            usize::try_from(self.varint()?).map_err(|_| bad("a part is too long".into()))?;
        let end = self
            .at
            .checked_add(length)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| bad("a part runs past the end".into()))?;
        let part = &self.bytes[self.at..end];
        self.at = end;
        Ok(part)
    }

    fn string(&mut self) -> Result<String, PackageError> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| bad("text is not UTF-8".into()))
    }

    fn skip(&mut self, wire: u8) -> Result<(), PackageError> {
        match wire {
            WIRE_VARINT => {
                self.varint()?;
            }
            WIRE_64 => self.advance(8)?,
            WIRE_LEN => {
                self.bytes()?;
            }
            WIRE_32 => self.advance(4)?,
            other => return Err(bad(format!("unknown wire type {other}"))),
        }
        Ok(())
    }

    fn advance(&mut self, count: usize) -> Result<(), PackageError> {
        if self.bytes.len() - self.at < count {
            return Err(bad("ends inside a field".into()));
        }
        self.at += count;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;
    use crate::mvt::{LayerBuilder, TileBuilder};

    fn sample_tile() -> Vec<u8> {
        let mut roads = LayerBuilder::new("roads", 4096);
        roads.add_line_string(
            &[vec![[0, 0], [100, 50], [90, 400]], vec![[10, 10], [20, 30]]],
            &[("class", "motorway"), ("secret", "no")],
        );
        let mut areas = LayerBuilder::new("prefabs", 4096);
        areas.add_polygon(
            &[vec![[0, 0], [200, 0], [200, 100], [0, 100]]],
            &[("color", "grass")],
        );
        let mut places = LayerBuilder::new("places", 4096);
        places.add_point([2048, 1024], &[("name", "Köln")]);
        let mut tile = TileBuilder::new();
        tile.add_layer(roads);
        tile.add_layer(areas);
        tile.add_layer(places);
        tile.encode()
    }

    #[test]
    fn reads_what_the_encoder_wrote() {
        let tile = decode_tile(&sample_tile()).unwrap();
        assert_eq!(tile.layers().len(), 3);

        let roads = tile.layer("roads").unwrap();
        assert_eq!(roads.extent(), 4096);
        let road = &roads.features()[0];
        assert_eq!(road.kind(), GeometryKind::Line);
        assert_eq!(
            road.parts(),
            &[vec![[0, 0], [100, 50], [90, 400]], vec![[10, 10], [20, 30]]]
        );
        assert_eq!(road.tag("class"), Some("motorway"));
        assert_eq!(road.tag("missing"), None);

        let area = &tile.layer("prefabs").unwrap().features()[0];
        assert_eq!(area.kind(), GeometryKind::Polygon);
        assert_eq!(area.parts().len(), 1);
        assert_eq!(area.parts()[0].len(), 4);
        assert_eq!(area.tag("color"), Some("grass"));

        let place = &tile.layer("places").unwrap().features()[0];
        assert_eq!(place.kind(), GeometryKind::Point);
        assert_eq!(place.parts(), &[vec![[2048, 1024]]]);
        assert_eq!(place.tag("name"), Some("Köln"));
    }

    #[test]
    fn reads_a_gzip_compressed_tile_the_same() {
        let plain = sample_tile();
        let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
        gzip.write_all(&plain).unwrap();
        let packed = gzip.finish().unwrap();
        assert_eq!(decode_tile(&packed).unwrap(), decode_tile(&plain).unwrap());
    }

    #[test]
    fn an_empty_tile_has_no_layers() {
        assert!(decode_tile(&[]).unwrap().layers().is_empty());
    }

    #[test]
    fn damaged_bytes_are_an_error_and_never_a_panic() {
        let tile = sample_tile();
        for cut in 1..tile.len() {
            // Any prefix is either a tile or an error.
            let _ = decode_tile(&tile[..cut]);
        }
        assert!(decode_tile(&[0x1a, 0xff, 0xff, 0xff, 0xff, 0x0f]).is_err());
        assert!(decode_tile(&[0x1f, 0x8b, 0x00]).is_err());
    }

    #[test]
    fn a_tag_that_points_nowhere_is_an_error() {
        // Layer { name "x", Feature { tags [5, 9], type 2 } } with no keys or values.
        let feature = [0x12, 0x02, 0x05, 0x09, 0x18, 0x02];
        let mut layer = vec![0x0a, 0x01, b'x', 0x12, feature.len() as u8];
        layer.extend_from_slice(&feature);
        let mut tile = vec![0x1a, layer.len() as u8];
        tile.extend_from_slice(&layer);
        assert!(decode_tile(&tile).is_err());
    }

    #[test]
    fn zigzag_round_trips_small_values() {
        assert_eq!(unzigzag(0), 0);
        assert_eq!(unzigzag(1), -1);
        assert_eq!(unzigzag(2), 1);
        assert_eq!(unzigzag(3), -2);
        assert_eq!(unzigzag(u64::MAX), i64::MIN);
    }
}
