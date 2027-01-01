//! The route graph file (`<package>.cabroute`), all numbers little-endian:
//!
//! ```text
//! "CABROUTE"  u32 version (1)  u32 id length, id (UTF-8)
//! u32 vertices  u32 edges  u32 shape points
//! vertices:      f32 x, f32 z                        each
//! edges:         u32 from, u32 to, f32 cost, f32 length, f32 penalty, u8 road class
//!                (0 unknown, 1 local, 2 divided, 3 highway), u8 kind, u8 exit   each, sorted by from
//! shape starts:  u32 x (edges + 1)
//! shape points:  f32 x, f32 z                        each
//! u32 places, then each: u64 city token, u64 company token (0 for a city), f32 x, f32 z
//! u32 stops, then each: u8 kind (0 fuel, 1 rest, 2 repair, 3 garage),
//!                       f32 x, f32 z
//! u32 names, then each: u8 of (0 city, 1 company, 2 the country of a city),
//!                       u64 token, u16 length, name (UTF-8)
//! u32 crossings, then each: u32 edge (a ferry or train line, ascending),
//!                       f32 meters, f32 seconds, as the game counts them
//! u32 traffic lights, then each: u32 edge, u32 point of its shape where traffic
//!                       waits, ascending
//! u32 yards, then each: u8 corners, u8 gates, corners: f32 x, f32 z, gates:
//!                       u32 vertex
//! u32 line kinds, then each: u32 edge (a ferry or train line, ascending),
//!                       u8 kind (0 ferry, 1 train)
//! u32 coach stops, then each: u8 of (0 city, 1 viewpoint), u64 token,
//!                       f32 x, f32 z
//! u32 lanes, then each: u32 edge (a way through a junction or roundabout, ascending),
//!                       u8 lanes at its start (2 to 8, or 1 on a ring), u8 lanes at its end,
//!                       lanes from left to right: u8 directions, u8 lanes it
//!                       comes out in (see `Lane`)
//! u32 points of interest, then each: u8 kind (0 dealer, 1 landmark), f32 x, f32 z,
//!                       u16 length, name (UTF-8)
//! u32 closed roads, then each: u32 edge (ascending), u8 the vehicles kept off it
//!                       (1 trucks, 2 buses, 4 cars, added up)
//! ```
//!
//! The last two sections may be absent: a file that ends before one has none of it.
//!
//! A file of any other version is refused: the map is built again.
//!
//! The file is the service's own output, but it is read defensively: every
//! count is checked against the bytes that are left before it is used, and
//! every index against its table.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::graph::{
    ALL_VEHICLES, CoachStop, Crossing, Edge, EdgeKind, LineKind, MAX_NAME_BYTES, Place, Poi,
    PoiKind, RoadClass, RouteGraph, Stop, StopKind, Yard, least_lanes,
};
use crate::lanes::{Lane, Lanes};

/// The first eight bytes of a graph file.
pub const MAGIC: &[u8; 8] = b"CABROUTE";
/// The one version written and read.
const VERSION: u32 = 1;
/// The size of an edge in the file.
const EDGE_BYTES: usize = 23;
const MAX_ID_BYTES: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatError {
    NotAGraph,
    UnsupportedVersion(u32),
    Truncated,
    Corrupt(&'static str),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAGraph => write!(f, "not a route graph file"),
            Self::UnsupportedVersion(v) => write!(f, "route graph version {v} is not supported"),
            Self::Truncated => write!(f, "the route graph file is cut short"),
            Self::Corrupt(what) => write!(f, "the route graph file is damaged: {what}"),
        }
    }
}

impl std::error::Error for FormatError {}

struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], FormatError> {
        let end = self.at.checked_add(len).ok_or(FormatError::Truncated)?;
        let bytes = self.data.get(self.at..end).ok_or(FormatError::Truncated)?;
        self.at = end;
        Ok(bytes)
    }

    fn u32(&mut self) -> Result<u32, FormatError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }

    fn f32(&mut self) -> Result<f32, FormatError> {
        Ok(f32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }

    fn left(&self) -> usize {
        self.data.len() - self.at
    }
}

/// The identity of the map a graph file was built for, read from its first bytes
/// ([`HEAD_BYTES`] are enough) without loading it. `None` for a file of another
/// version, which cannot be read either.
pub fn peek_source_map_id(head: &[u8]) -> Option<String> {
    let mut c = Cursor { data: head, at: 0 };
    if c.take(8).ok()? != MAGIC.as_slice() || c.u32().ok()? != VERSION {
        return None;
    }
    let len = c.u32().ok()? as usize;
    (len <= MAX_ID_BYTES)
        .then(|| String::from_utf8(c.take(len).ok()?.to_vec()).ok())
        .flatten()
}

/// How many bytes of a graph file [`peek_source_map_id`] needs.
pub const HEAD_BYTES: usize = 8 + 4 + 4 + MAX_ID_BYTES;

impl RouteGraph {
    pub fn to_bytes(&self) -> Vec<u8> {
        let id = self.source_map_id.as_bytes();
        let mut out = Vec::with_capacity(
            64 + id.len()
                + self.vertices.len() * 8
                + self.edges.len() * EDGE_BYTES
                + self.shape_points.len() * 8,
        );
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(id.len() as u32).to_le_bytes());
        out.extend_from_slice(id);
        out.extend_from_slice(&(self.vertices.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.edges.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.shape_points.len() as u32).to_le_bytes());
        for v in &self.vertices {
            out.extend_from_slice(&v[0].to_le_bytes());
            out.extend_from_slice(&v[1].to_le_bytes());
        }
        for e in &self.edges {
            out.extend_from_slice(&e.from.to_le_bytes());
            out.extend_from_slice(&e.to.to_le_bytes());
            out.extend_from_slice(&e.cost_s.to_le_bytes());
            out.extend_from_slice(&e.length_m.to_le_bytes());
            out.extend_from_slice(&e.penalty.to_le_bytes());
            out.push(e.class.to_byte());
            out.push(e.kind.to_byte());
            out.push(e.exit);
        }
        for s in &self.shape_start {
            out.extend_from_slice(&s.to_le_bytes());
        }
        for p in &self.shape_points {
            out.extend_from_slice(&p[0].to_le_bytes());
            out.extend_from_slice(&p[1].to_le_bytes());
        }
        out.extend_from_slice(&(self.places.len() as u32).to_le_bytes());
        for p in &self.places {
            out.extend_from_slice(&p.city.to_le_bytes());
            out.extend_from_slice(&p.company.to_le_bytes());
            out.extend_from_slice(&p.position[0].to_le_bytes());
            out.extend_from_slice(&p.position[1].to_le_bytes());
        }
        out.extend_from_slice(&(self.stops.len() as u32).to_le_bytes());
        for s in &self.stops {
            out.push(s.kind.to_byte());
            out.extend_from_slice(&s.position[0].to_le_bytes());
            out.extend_from_slice(&s.position[1].to_le_bytes());
        }
        let count = self.city_names.len() + self.city_countries.len() + self.company_names.len();
        out.extend_from_slice(&(count as u32).to_le_bytes());
        for (of, names) in [
            (0_u8, &self.city_names),
            (1, &self.company_names),
            (2, &self.city_countries),
        ] {
            for (token, name) in names {
                out.push(of);
                out.extend_from_slice(&token.to_le_bytes());
                out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                out.extend_from_slice(name.as_bytes());
            }
        }
        out.extend_from_slice(&(self.crossings.len() as u32).to_le_bytes());
        for (edge, crossing) in &self.crossings {
            out.extend_from_slice(&edge.to_le_bytes());
            out.extend_from_slice(&crossing.distance_m.to_le_bytes());
            out.extend_from_slice(&crossing.time_s.to_le_bytes());
        }
        out.extend_from_slice(&(self.lights.len() as u32).to_le_bytes());
        for (edge, point) in &self.lights {
            out.extend_from_slice(&edge.to_le_bytes());
            out.extend_from_slice(&point.to_le_bytes());
        }
        out.extend_from_slice(&(self.yards.len() as u32).to_le_bytes());
        for yard in &self.yards {
            out.push(yard.outline.len() as u8);
            out.push(yard.gates.len() as u8);
            for p in &yard.outline {
                out.extend_from_slice(&p[0].to_le_bytes());
                out.extend_from_slice(&p[1].to_le_bytes());
            }
            for gate in &yard.gates {
                out.extend_from_slice(&gate.to_le_bytes());
            }
        }
        out.extend_from_slice(&(self.line_kinds.len() as u32).to_le_bytes());
        for (edge, kind) in &self.line_kinds {
            out.extend_from_slice(&edge.to_le_bytes());
            out.push(kind.to_byte());
        }
        out.extend_from_slice(&(self.coach_stops.len() as u32).to_le_bytes());
        for stop in &self.coach_stops {
            out.push(u8::from(stop.viewpoint));
            out.extend_from_slice(&stop.id.to_le_bytes());
            out.extend_from_slice(&stop.position[0].to_le_bytes());
            out.extend_from_slice(&stop.position[1].to_le_bytes());
        }
        out.extend_from_slice(&(self.lanes.len() as u32).to_le_bytes());
        for (edge, lanes) in &self.lanes {
            out.extend_from_slice(&edge.to_le_bytes());
            out.push(lanes.lanes.len() as u8);
            out.push(lanes.leaving);
            for lane in &lanes.lanes {
                out.push(lane.ways);
                out.push(lane.leads_to);
            }
        }
        // Left out when nothing follows, as a file may end without them.
        if !self.pois.is_empty() || !self.closed.is_empty() {
            out.extend_from_slice(&(self.pois.len() as u32).to_le_bytes());
        }
        for poi in &self.pois {
            out.push(poi.kind.to_byte());
            out.extend_from_slice(&poi.position[0].to_le_bytes());
            out.extend_from_slice(&poi.position[1].to_le_bytes());
            out.extend_from_slice(&(poi.name.len() as u16).to_le_bytes());
            out.extend_from_slice(poi.name.as_bytes());
        }
        if !self.closed.is_empty() {
            out.extend_from_slice(&(self.closed.len() as u32).to_le_bytes());
        }
        for (edge, vehicles) in &self.closed {
            out.extend_from_slice(&edge.to_le_bytes());
            out.push(*vehicles);
        }
        out
    }

    pub fn from_bytes(data: &[u8]) -> Result<Self, FormatError> {
        let mut c = Cursor { data, at: 0 };
        if c.take(8).ok() != Some(MAGIC.as_slice()) {
            return Err(FormatError::NotAGraph);
        }
        let version = c.u32()?;
        if version != VERSION {
            return Err(FormatError::UnsupportedVersion(version));
        }
        let id_len = c.u32()? as usize;
        if id_len > MAX_ID_BYTES {
            return Err(FormatError::Corrupt("the map id is too long"));
        }
        let source_map_id = String::from_utf8(c.take(id_len)?.to_vec())
            .map_err(|_| FormatError::Corrupt("the map id is not text"))?;
        let (vertex_count, edge_count, point_count) =
            (c.u32()? as usize, c.u32()? as usize, c.u32()? as usize);
        // 8 bytes per vertex and point, `EDGE_BYTES` per edge, 4 per shape start.
        // The places follow, checked below once their count is read.
        let need = vertex_count
            .checked_mul(8)
            .and_then(|n| n.checked_add(edge_count.checked_mul(EDGE_BYTES)?))
            .and_then(|n| n.checked_add(edge_count.checked_add(1)?.checked_mul(4)?))
            .and_then(|n| n.checked_add(point_count.checked_mul(8)?))
            .ok_or(FormatError::Truncated)?;
        if need > c.left() {
            return Err(FormatError::Truncated);
        }
        let mut vertices = Vec::with_capacity(vertex_count);
        for _ in 0..vertex_count {
            vertices.push([c.f32()?, c.f32()?]);
        }
        let mut edges = Vec::with_capacity(edge_count);
        for _ in 0..edge_count {
            edges.push(Edge {
                from: c.u32()?,
                to: c.u32()?,
                cost_s: c.f32()?,
                length_m: c.f32()?,
                penalty: c.f32()?,
                class: RoadClass::from_byte(c.take(1)?[0])
                    .ok_or(FormatError::Corrupt("an edge is of an unknown class"))?,
                kind: EdgeKind::from_byte(c.take(1)?[0])
                    .ok_or(FormatError::Corrupt("an edge has an unknown kind"))?,
                exit: c.take(1)?[0],
            });
        }
        let mut shape_start = Vec::with_capacity(edge_count + 1);
        for _ in 0..=edge_count {
            shape_start.push(c.u32()?);
        }
        let mut shape_points = Vec::with_capacity(point_count);
        for _ in 0..point_count {
            shape_points.push([c.f32()?, c.f32()?]);
        }
        validate(&vertices, &edges, &shape_start, point_count)?;
        let place_count = c.u32()? as usize;
        if place_count.checked_mul(24).is_none_or(|n| n > c.left()) {
            return Err(FormatError::Truncated);
        }
        let mut places = Vec::with_capacity(place_count);
        for _ in 0..place_count {
            let city = u64::from_le_bytes(c.take(8)?.try_into().expect("8 bytes"));
            let company = u64::from_le_bytes(c.take(8)?.try_into().expect("8 bytes"));
            let position = [c.f32()?, c.f32()?];
            if !position.iter().all(|v| v.is_finite()) {
                return Err(FormatError::Corrupt("a place is not a position"));
            }
            places.push(Place {
                city,
                company,
                position,
            });
        }
        let stop_count = c.u32()? as usize;
        if stop_count.checked_mul(9).is_none_or(|n| n > c.left()) {
            return Err(FormatError::Truncated);
        }
        let mut stops = Vec::with_capacity(stop_count);
        for _ in 0..stop_count {
            let kind = StopKind::from_byte(c.take(1)?[0])
                .ok_or(FormatError::Corrupt("a stop has an unknown kind"))?;
            let position = [c.f32()?, c.f32()?];
            if !position.iter().all(|v| v.is_finite()) {
                return Err(FormatError::Corrupt("a stop is not a position"));
            }
            stops.push(Stop { kind, position });
        }
        let name_count = c.u32()? as usize;
        if name_count.checked_mul(11).is_none_or(|n| n > c.left()) {
            return Err(FormatError::Truncated);
        }
        let (mut city_names, mut company_names, mut city_countries) =
            (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        for _ in 0..name_count {
            let names = match c.take(1)?[0] {
                0 => &mut city_names,
                1 => &mut company_names,
                2 => &mut city_countries,
                _ => return Err(FormatError::Corrupt("a name is of an unknown thing")),
            };
            let token = u64::from_le_bytes(c.take(8)?.try_into().expect("8 bytes"));
            let len = usize::from(u16::from_le_bytes(c.take(2)?.try_into().expect("2 bytes")));
            if len > MAX_NAME_BYTES {
                return Err(FormatError::Corrupt("a name is too long"));
            }
            let name = String::from_utf8(c.take(len)?.to_vec())
                .map_err(|_| FormatError::Corrupt("a name is not text"))?;
            names.insert(token, name);
        }
        let crossing_count = c.u32()? as usize;
        if crossing_count.checked_mul(12).is_none_or(|n| n > c.left()) {
            return Err(FormatError::Truncated);
        }
        let mut crossings = BTreeMap::new();
        for _ in 0..crossing_count {
            let edge = c.u32()?;
            let crossing = Crossing {
                distance_m: c.f32()?,
                time_s: c.f32()?,
            };
            if edges.get(edge as usize).map(|e| e.kind) != Some(EdgeKind::Line) {
                return Err(FormatError::Corrupt("a crossing is of no line"));
            }
            if !crossing.is_possible() {
                return Err(FormatError::Corrupt("a crossing has impossible figures"));
            }
            crossings.insert(edge, crossing);
        }
        let light_count = c.u32()? as usize;
        if light_count.checked_mul(8).is_none_or(|n| n > c.left()) {
            return Err(FormatError::Truncated);
        }
        let mut lights = BTreeSet::new();
        for _ in 0..light_count {
            let (edge, point) = (c.u32()?, c.u32()?);
            let shape = shape_start.get(edge as usize..).and_then(|s| s.get(..2));
            if shape.is_none_or(|s| point >= s[1] - s[0]) {
                return Err(FormatError::Corrupt("a traffic light is on no edge"));
            }
            lights.insert((edge, point));
        }
        let yard_count = c.u32()? as usize;
        // The smallest yard: two counts, three corners and one gate.
        if yard_count.checked_mul(30).is_none_or(|n| n > c.left()) {
            return Err(FormatError::Truncated);
        }
        let mut yards = Vec::with_capacity(yard_count);
        for _ in 0..yard_count {
            let (corners, gates) = (c.take(1)?[0], c.take(1)?[0]);
            let yard = Yard {
                outline: (0..corners)
                    .map(|_| Ok([c.f32()?, c.f32()?]))
                    .collect::<Result<_, FormatError>>()?,
                gates: (0..gates).map(|_| c.u32()).collect::<Result<_, _>>()?,
            };
            if !yard.is_possible(vertex_count) {
                return Err(FormatError::Corrupt("a yard has no ground or no gate"));
            }
            yards.push(yard);
        }
        let kind_count = c.u32()? as usize;
        if kind_count.checked_mul(5).is_none_or(|n| n > c.left()) {
            return Err(FormatError::Truncated);
        }
        let mut line_kinds = BTreeMap::new();
        for _ in 0..kind_count {
            let edge = c.u32()?;
            if edges.get(edge as usize).map(|e| e.kind) != Some(EdgeKind::Line) {
                return Err(FormatError::Corrupt("a line kind is of no line"));
            }
            let kind = LineKind::from_byte(c.take(1)?[0])
                .ok_or(FormatError::Corrupt("a line has an unknown kind"))?;
            line_kinds.insert(edge, kind);
        }
        let coach_stop_count = c.u32()? as usize;
        if coach_stop_count
            .checked_mul(17)
            .is_none_or(|n| n > c.left())
        {
            return Err(FormatError::Truncated);
        }
        let mut coach_stops = Vec::with_capacity(coach_stop_count);
        for _ in 0..coach_stop_count {
            let viewpoint = match c.take(1)?[0] {
                0 => false,
                1 => true,
                _ => return Err(FormatError::Corrupt("a coach stop is of an unknown thing")),
            };
            let id = u64::from_le_bytes(c.take(8)?.try_into().expect("8 bytes"));
            let position = [c.f32()?, c.f32()?];
            if !position.iter().all(|v| v.is_finite()) {
                return Err(FormatError::Corrupt("a coach stop is not a position"));
            }
            coach_stops.push(CoachStop {
                viewpoint,
                id,
                position,
            });
        }
        let lanes_count = c.u32()? as usize;
        // The smallest: an edge, two counts and a lane.
        if lanes_count.checked_mul(8).is_none_or(|n| n > c.left()) {
            return Err(FormatError::Truncated);
        }
        let mut lanes = BTreeMap::new();
        for _ in 0..lanes_count {
            let edge = c.u32()?;
            let (count, leaving) = (c.take(1)?[0], c.take(1)?[0]);
            let least = edges.get(edge as usize).map(|e| least_lanes(e.kind));
            if least.is_none_or(|least| usize::from(count) < least) {
                return Err(FormatError::Corrupt("lanes are of no junction"));
            }
            let of_edge = Lanes {
                lanes: (0..count)
                    .map(|_| {
                        let lane = c.take(2)?;
                        Ok(Lane {
                            ways: lane[0],
                            leads_to: lane[1],
                        })
                    })
                    .collect::<Result<_, FormatError>>()?,
                leaving,
            };
            if !of_edge.is_possible() {
                return Err(FormatError::Corrupt("a junction has impossible lanes"));
            }
            lanes.insert(edge, of_edge);
        }
        let pois = read_pois(&mut c)?;
        let closed = read_closed(&mut c, edges.len())?;
        Ok(RouteGraph::from_parts(
            source_map_id,
            vertices,
            edges,
            shape_start,
            shape_points,
            places,
            stops,
            pois,
            city_names,
            city_countries,
            company_names,
            crossings,
            line_kinds,
            lights,
            lanes,
            closed,
            yards,
            coach_stops,
        ))
    }
}

/// The points of interest, which a file may end without.
fn read_pois(c: &mut Cursor<'_>) -> Result<Vec<Poi>, FormatError> {
    if c.left() == 0 {
        return Ok(Vec::new());
    }
    let count = c.u32()? as usize;
    // The smallest: a kind, a position and a name length.
    if count.checked_mul(11).is_none_or(|n| n > c.left()) {
        return Err(FormatError::Truncated);
    }
    let mut pois = Vec::with_capacity(count);
    for _ in 0..count {
        let kind = PoiKind::from_byte(c.take(1)?[0]).ok_or(FormatError::Corrupt(
            "a point of interest has an unknown kind",
        ))?;
        let position = [c.f32()?, c.f32()?];
        if !position.iter().all(|v| v.is_finite()) {
            return Err(FormatError::Corrupt(
                "a point of interest is not a position",
            ));
        }
        let len = usize::from(u16::from_le_bytes(c.take(2)?.try_into().expect("2 bytes")));
        if len > MAX_NAME_BYTES {
            return Err(FormatError::Corrupt("a name is too long"));
        }
        let name = String::from_utf8(c.take(len)?.to_vec())
            .map_err(|_| FormatError::Corrupt("a name is not text"))?;
        pois.push(Poi {
            kind,
            position,
            name,
        });
    }
    Ok(pois)
}

/// The last section, the vehicles kept off each road, which a file may end without.
fn read_closed(c: &mut Cursor<'_>, edges: usize) -> Result<BTreeMap<u32, u8>, FormatError> {
    if c.left() == 0 {
        return Ok(BTreeMap::new());
    }
    let count = c.u32()? as usize;
    if count.checked_mul(5).is_none_or(|n| n > c.left()) {
        return Err(FormatError::Truncated);
    }
    let mut closed = BTreeMap::new();
    for _ in 0..count {
        let (edge, vehicles) = (c.u32()?, c.take(1)?[0]);
        if edge as usize >= edges || !(1..=ALL_VEHICLES).contains(&vehicles) {
            return Err(FormatError::Corrupt("a road is closed to nothing"));
        }
        closed.insert(edge, vehicles);
    }
    Ok(closed)
}

fn validate(
    vertices: &[[f32; 2]],
    edges: &[Edge],
    shape_start: &[u32],
    point_count: usize,
) -> Result<(), FormatError> {
    if vertices.iter().flatten().any(|v| !v.is_finite()) {
        return Err(FormatError::Corrupt("a vertex is not a number"));
    }
    let mut previous_from = 0;
    for e in edges {
        if e.from as usize >= vertices.len() || e.to as usize >= vertices.len() {
            return Err(FormatError::Corrupt("an edge names a missing vertex"));
        }
        if e.from < previous_from {
            return Err(FormatError::Corrupt("the edges are not sorted"));
        }
        previous_from = e.from;
        if !(e.cost_s.is_finite() && e.cost_s >= 0.0 && e.length_m.is_finite() && e.length_m >= 0.0)
        {
            return Err(FormatError::Corrupt("an edge has an impossible cost"));
        }
        if !(e.penalty.is_finite() && e.penalty >= 1.0) {
            return Err(FormatError::Corrupt("an edge has an impossible penalty"));
        }
    }
    let mut previous = 0;
    for (i, &s) in shape_start.iter().enumerate() {
        if s < previous || s as usize > point_count {
            return Err(FormatError::Corrupt("a shape lies outside the point table"));
        }
        if i > 0 && s - previous < 2 {
            return Err(FormatError::Corrupt("a shape has fewer than two points"));
        }
        previous = s;
    }
    if shape_start.last().map(|&s| s as usize) != Some(point_count) {
        return Err(FormatError::Corrupt("the shapes do not cover the points"));
    }
    Ok(())
}
