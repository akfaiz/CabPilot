//! Prefab descriptors (`.ppd`): the shape of a junction, ramp or other
//! pre-built road piece in its own coordinates, and how to place it on the
//! nodes of a map item.
//!
//! Layout (learned from the MIT-licensed TsMap, commit `ae8b4c0e`, and
//! checked against the game's files), version 21 and later:
//!
//! ```text
//! 0x00 i32 version        0x04 i32 node count      0x08 i32 nav curve count
//! 0x10 i32 semaphores     0x14 i32 spawn points   0x20 i32 map point count 0x24 i32 trigger points
//! offsets (version > 21):  node table 0x30, semaphores 0x3c, spawn 0x40, map points 0x50, triggers 0x54
//! offsets (version = 21):  node table 0x2c, spawn 0x3c, map points 0x4c, triggers 0x50
//! node (0x68 bytes): f32 x at 0x10, z at 0x18; direction x at 0x1c, z at 0x24;
//!      16 lane slots at 0x28 (-1 = unused): the first 8 name the navigation
//!      curves that start at the node (traffic entering the prefab), the last 8
//!      those that end at it (traffic leaving)
//! nav curve table (offset at 0x34 for version > 21, 0x30 for 21):
//!      entry 0x84 bytes: u32 flags at 0x08 (bits 5 and 6: who the lane is for); f32 start x at 0x10, z at 0x18; end x at 0x1c, z at 0x24;
//!      start rotation w, x, y, z at 0x28; end rotation at 0x38; length at 0x48;
//!      4 next-curve indices at 0x4c (-1 = none), their count at 0x6c;
//!      i32 id of the semaphore the lane obeys at 0x74 (-1 = none)
//! semaphore (0x54 bytes, version 25): f32 x at 0x00, z at 0x08; u32 type at 0x1c, i32 id at 0x20;
//!      profile token at 0x38
//! map point (0x30 bytes): road look byte at 1, color flags at 2, nav flags at 5,
//!      f32 x at 0x08, z at 0x10; neighbour indices at 0x14 (up to 6), their count at 0x2c
//! spawn point (0x20 bytes): u32 type at 0x1c (what the point is for; see this crate's `README.md`)
//! ```
//!
//! Descriptors are untrusted input: every table is checked against the file's
//! length before it is read.

use std::collections::HashSet;

use crate::error::MapError;
use crate::reader::Reader;
use crate::sector::Node;

const NODE_LEN: usize = 0x68;
const MAP_POINT_LEN: usize = 0x30;
/// One navigation curve in the descriptor's table.
const NAV_CURVE_LEN: usize = 0x84;
/// Lane slots per prefab node: the first half are inputs, the second half outputs.
const LANE_SLOTS: usize = 16;
const MIN_VERSION: i32 = 0x15;
/// Lane type value meaning "not a road" (an area such as grass or a building
/// footprint).
pub const LANE_TYPE_AREA: u8 = 13;

/// A navigation curve: the path one lane of traffic follows inside a prefab,
/// in the prefab's own coordinates. Curves are directed: traffic goes from the
/// start to the end, and on to one of the `next` curves.
#[derive(Clone, Debug, PartialEq)]
pub struct NavCurve {
    /// `[x, z]`.
    pub start: [f32; 2],
    pub end: [f32; 2],
    /// Orientation at the start and end as a quaternion `[w, x, y, z]`, like a node's.
    pub start_rotation: [f32; 4],
    pub end_rotation: [f32; 4],
    /// Length in meters, as the game stores it.
    pub length: f32,
    /// Indices of the curves traffic can continue on.
    pub next: Vec<u32>,
    /// The curve's flags, as the game stores them.
    pub flags: u32,
    /// The id of the semaphore (a traffic light or a barrier) its traffic obeys.
    pub semaphore: Option<u32>,
}

/// The flag bits that say which vehicles a lane is for: both set for all of them.
const VEHICLES_MASK: u32 = 0x60;
const SMALL_VEHICLES: u32 = 0x20;

impl NavCurve {
    /// Whether the lane is for small vehicles only, so not for trucks.
    pub fn small_vehicles_only(&self) -> bool {
        self.flags & VEHICLES_MASK == SMALL_VEHICLES
    }
}

/// A connection point of the prefab, in the prefab's own coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrefabNode {
    /// `[x, z]`.
    pub position: [f32; 2],
    /// Direction vector `[x, z]`.
    pub direction: [f32; 2],
    /// How many of the node's lane slots are in use.
    pub lanes: u8,
}

/// The navigation curves a prefab node starts and ends, as indices into
/// [`PrefabDescriptor::curves`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodeLanes {
    /// Curves that start at the node: traffic entering the prefab through it.
    pub inputs: Vec<u32>,
    /// Curves that end at the node: traffic leaving the prefab through it.
    pub outputs: Vec<u32>,
}

/// A point of the prefab's drawn shape, linked to its neighbours.
#[derive(Clone, Debug, PartialEq)]
pub struct MapPoint {
    /// `[x, z]` in the prefab's own coordinates.
    pub position: [f32; 2],
    pub neighbours: Vec<u32>,
    /// A control point that is not part of the road itself.
    pub hidden: bool,
    /// The lane type code (low nibble of the road look byte);
    /// [`LANE_TYPE_AREA`] marks an area, not a road.
    pub lane_type: u8,
    pub color_flags: u8,
}

/// A spawn point: a place inside the prefab where something happens, by type
/// (`SPAWN_*` constants): a gas pump, a service bay, a company's loading spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpawnPoint {
    /// In the prefab's own coordinates.
    pub position: [f32; 2],
    pub kind: u32,
}

/// A trigger point: a place inside the prefab that fires an action, named by
/// a token (`hud_parking` marks a place to park and sleep).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriggerPoint {
    pub position: [f32; 2],
    pub action: u64,
}

/// A semaphore: one traffic light or barrier of the prefab. Several can share an
/// id; they show the same signal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Semaphore {
    /// In the prefab's own coordinates.
    pub position: [f32; 2],
    /// `SEMAPHORE_*`, or another type the map has no use for.
    pub kind: u32,
    pub id: Option<u32>,
    /// Token of the profile the prefab comes with.
    pub profile: u64,
}

/// Semaphore types of the game (from SCS's Blender tools), the ones the map
/// tells apart. For the first the profile says what it is.
const SEMAPHORE_BY_PROFILE: u32 = 0;
const SEMAPHORE_LIGHT: u32 = 2;
const SEMAPHORE_LIGHT_MINOR: u32 = 3;
const SEMAPHORE_LIGHT_MAJOR: u32 = 4;
const SEMAPHORE_LIGHT_BLOCKABLE: u32 = 7;

/// The only version whose semaphore table was seen in the game's files.
const SEMAPHORE_VERSION: i32 = 25;
const SEMAPHORE_LEN: usize = 0x54;

/// Spawn point types of the game (from SCS's Blender tools), the ones the map
/// draws.
pub const SPAWN_GAS: u32 = 3;
pub const SPAWN_SERVICE: u32 = 4;
pub const SPAWN_WEIGH_STATION: u32 = 6;
pub const SPAWN_TRUCK_DEALER: u32 = 7;
pub const SPAWN_COMPANY: u32 = 13;
pub const SPAWN_BUY_GARAGE: u32 = 15;
pub const SPAWN_RECRUITMENT: u32 = 16;
pub const SPAWN_BUS_STATION: u32 = 18;

/// A spawn point is 0x20 bytes, plus 4 unused ones from version 24.
const SPAWN_LEN: usize = 0x20;
const SPAWN_LEN_V24: usize = 0x24;
const TRIGGER_LEN: usize = 0x30;
/// Most spawn or trigger points read from one descriptor.
const MAX_POINTS: usize = 10_000;

/// A parsed descriptor.
#[derive(Clone, Debug, PartialEq)]
pub struct PrefabDescriptor {
    pub version: i32,
    pub nodes: Vec<PrefabNode>,
    pub map_points: Vec<MapPoint>,
    /// Number of navigation curves the header announces.
    pub nav_curves: usize,
    /// The navigation curves, if the table is present and fits the file (it is
    /// empty otherwise, and then the descriptor has no traffic directions).
    pub curves: Vec<NavCurve>,
    /// For each node, the curves that start and end at it. As long as `nodes`.
    pub node_lanes: Vec<NodeLanes>,
    /// Empty if the table is missing or does not fit the file: these tables are
    /// not worth refusing a descriptor for.
    pub spawn_points: Vec<SpawnPoint>,
    pub trigger_points: Vec<TriggerPoint>,
    pub semaphores: Vec<Semaphore>,
}

impl Semaphore {
    /// Whether it is a traffic light, by its own type or, where that leaves it open, by the profile.
    fn is_light(&self, by_profile: impl Fn(u32) -> bool) -> bool {
        match self.kind {
            SEMAPHORE_BY_PROFILE => self.id.is_some_and(by_profile),
            SEMAPHORE_LIGHT
            | SEMAPHORE_LIGHT_MINOR
            | SEMAPHORE_LIGHT_MAJOR
            | SEMAPHORE_LIGHT_BLOCKABLE => true,
            _ => false,
        }
    }
}

impl PrefabDescriptor {
    /// The ids of the semaphores that are traffic lights; `by_profile` answers
    /// for an id whose type is left to the profile.
    pub fn light_ids(&self, by_profile: impl Fn(u32) -> bool) -> HashSet<u32> {
        let lights = self.semaphores.iter().filter(|s| s.is_light(&by_profile));
        lights.filter_map(|s| s.id).collect()
    }

    pub fn parse(data: &[u8]) -> Result<Self, MapError> {
        let r = Reader::new(data);
        let version = r.i32(0)?;
        if version < MIN_VERSION {
            return Err(MapError::UnsupportedVersion(version));
        }
        let shift = usize::from(version > MIN_VERSION) * 4;
        let nodes_at = table(&r, 0x04, 0x2c + shift, NODE_LEN)?;
        let points_at = table(&r, 0x20, 0x4c + shift, MAP_POINT_LEN)?;
        let node_count = r.count_at(0x04)?;
        let point_count = r.count_at(0x20)?;
        let nav_curves = r.count_at(0x08)?;

        let curves = read_curves(&r, nav_curves, 0x30 + shift);
        let mut nodes = Vec::with_capacity(node_count);
        let mut node_lanes = Vec::with_capacity(node_count);
        for i in 0..node_count {
            let n = nodes_at + i * NODE_LEN;
            let mut lanes = 0_u8;
            let mut slots = NodeLanes::default();
            for slot in 0..LANE_SLOTS {
                let value = r.i32(n + 0x28 + 4 * slot)?;
                if value != -1 {
                    lanes += 1;
                }
                // A slot naming a curve that is not there is dropped.
                if let Some(curve) = u32::try_from(value)
                    .ok()
                    .filter(|c| (*c as usize) < curves.len())
                {
                    if slot < LANE_SLOTS / 2 {
                        slots.inputs.push(curve);
                    } else {
                        slots.outputs.push(curve);
                    }
                }
            }
            node_lanes.push(slots);
            nodes.push(PrefabNode {
                position: [r.f32(n + 0x10)?, r.f32(n + 0x18)?],
                direction: [r.f32(n + 0x1c)?, r.f32(n + 0x24)?],
                lanes,
            });
        }

        let mut map_points = Vec::with_capacity(point_count);
        for i in 0..point_count {
            let p = points_at + i * MAP_POINT_LEN;
            let neighbour_count = r.i32(p + 0x2c)?;
            let neighbour_count = usize::try_from(neighbour_count)
                .ok()
                .filter(|n| *n <= 6)
                .ok_or_else(|| {
                    MapError::Corrupt(format!(
                        "map point {i} lists {neighbour_count} neighbours, at most 6 fit"
                    ))
                })?;
            let mut neighbours = Vec::with_capacity(neighbour_count);
            for k in 0..neighbour_count {
                let index = r.i32(p + 0x14 + 4 * k)?;
                let index = u32::try_from(index)
                    .ok()
                    .filter(|v| (*v as usize) < point_count)
                    .ok_or_else(|| {
                        MapError::Corrupt(format!(
                            "map point {i} links to {index}, but there are {point_count} points"
                        ))
                    })?;
                neighbours.push(index);
            }
            map_points.push(MapPoint {
                position: [r.f32(p + 0x08)?, r.f32(p + 0x10)?],
                neighbours,
                hidden: r.u8(p + 0x05)? & 0x02 != 0,
                lane_type: r.u8(p + 0x01)? & 0x0f,
                color_flags: r.u8(p + 0x02)?,
            });
        }
        // Spawn points (count at 0x14) and trigger points (count at 0x24), whose
        // tables are found through the pointers next to the node table's.
        let spawn_points = read_table(
            &r,
            0x14,
            0x3c + shift,
            if version >= 24 {
                SPAWN_LEN_V24
            } else {
                SPAWN_LEN
            },
            |at| {
                Some(SpawnPoint {
                    position: [r.f32(at).ok()?, r.f32(at + 8).ok()?],
                    kind: r.u32(at + 0x1c).ok()?,
                })
            },
        );
        let trigger_points = read_table(&r, 0x24, 0x50 + shift, TRIGGER_LEN, |at| {
            Some(TriggerPoint {
                position: [r.f32(at + 0x1c).ok()?, r.f32(at + 0x24).ok()?],
                action: r.u64(at + 4).ok()?,
            })
        });
        let semaphores = if version == SEMAPHORE_VERSION {
            read_table(&r, 0x10, 0x3c, SEMAPHORE_LEN, |at| {
                Some(Semaphore {
                    position: [r.f32(at).ok()?, r.f32(at + 8).ok()?],
                    kind: r.u32(at + 0x1c).ok()?,
                    id: u32::try_from(r.i32(at + 0x20).ok()?).ok(),
                    profile: r.u64(at + 0x38).ok()?,
                })
            })
        } else {
            Vec::new()
        };
        Ok(Self {
            version,
            nodes,
            map_points,
            nav_curves,
            curves,
            node_lanes,
            spawn_points,
            trigger_points,
            semaphores,
        })
    }

    /// The straight pieces of the drawn shape that are roads: every link
    /// between two points of a road lane type, once, as index pairs.
    pub fn road_links(&self) -> Vec<(usize, usize)> {
        let mut links = Vec::new();
        for (i, point) in self.map_points.iter().enumerate() {
            if point.lane_type == LANE_TYPE_AREA {
                continue;
            }
            for &j in &point.neighbours {
                let j = j as usize;
                let other = &self.map_points[j];
                if other.lane_type == LANE_TYPE_AREA {
                    continue;
                }
                // Links are listed from both ends; keep one.
                if i < j || !other.neighbours.contains(&(i as u32)) {
                    links.push((i, j));
                }
            }
        }
        links
    }
}

impl PrefabDescriptor {
    /// Whether a lane leads into the prefab at node `from` and out of it at node `to`.
    pub fn leads(&self, from: usize, to: usize) -> bool {
        let (Some(from), Some(to)) = (self.node_lanes.get(from), self.node_lanes.get(to)) else {
            return false;
        };
        let mut seen = vec![false; self.curves.len()];
        let mut ahead = from.inputs.clone();
        while let Some(curve) = ahead.pop() {
            let index = curve as usize;
            if let Some(seen) = seen.get_mut(index)
                && !std::mem::replace(seen, true)
            {
                if to.outputs.contains(&curve) {
                    return true;
                }
                ahead.extend(&self.curves[index].next);
            }
        }
        false
    }

    /// Is the link between map points `i` and `j` a control link rather than
    /// road? Points flagged hidden are control points, but only when the
    /// descriptor has a second, visible skeleton to show instead: a
    /// descriptor with no more than `nodes + 1` points (a plain T with its
    /// centre) has nothing else, and its hidden-flagged links are the road.
    ///
    /// This is the rule the MIT-licensed TsMap draws by; here it was checked
    /// against real junctions.
    pub fn is_control_link(&self, i: usize, j: usize) -> bool {
        self.map_points.len() > self.nodes.len() + 1
            && (self.map_points[i].hidden || self.map_points[j].hidden)
    }
}

/// Checks that `count` entries of `size` bytes at the offset stored at
/// `offset_at` fit in the file; returns where the table starts.
fn table(
    r: &Reader<'_>,
    count_at: usize,
    offset_at: usize,
    size: usize,
) -> Result<usize, MapError> {
    let count = r.count_at(count_at)?;
    let offset = r.u32(offset_at)? as usize;
    let end = count
        .checked_mul(size)
        .and_then(|bytes| offset.checked_add(bytes));
    match end {
        Some(end) if end <= r.data_len() => Ok(offset),
        _ => Err(MapError::Corrupt(format!(
            "a table of {count} entries at {offset} does not fit in the file"
        ))),
    }
}

/// Where a prefab sits in the world: a rotation about the vertical axis and a
/// translation, found by pinning one prefab node to the world node it is
/// attached to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    sin: f64,
    cos: f64,
    local: [f64; 2],
    world: [f64; 2],
}

impl Placement {
    /// Pins `local` (a node of the prefab) to `world` (the map node it is
    /// attached to). `reversed` turns the prefab half a turn: whether a prefab
    /// node and its map node face the same way or opposite ways is a property
    /// of the data, found by measurement.
    pub fn pin(local: &PrefabNode, world: &Node, reversed: bool) -> Self {
        let [fx, fz] = world.forward();
        let mut angle =
            fz.atan2(fx) - f64::from(local.direction[1]).atan2(f64::from(local.direction[0]));
        if reversed {
            angle += std::f64::consts::PI;
        }
        Self {
            sin: angle.sin(),
            cos: angle.cos(),
            local: [f64::from(local.position[0]), f64::from(local.position[1])],
            world: [world.position[0], world.position[2]],
        }
    }

    /// A point of the prefab's own coordinates, in the world.
    pub fn apply(&self, point: [f32; 2]) -> [f64; 2] {
        let x = f64::from(point[0]) - self.local[0];
        let z = f64::from(point[1]) - self.local[1];
        [
            x * self.cos - z * self.sin + self.world[0],
            x * self.sin + z * self.cos + self.world[1],
        ]
    }
}

/// The navigation curves, or none when the table does not fit the file. Each
/// curve's `next` indices that point outside the table are dropped.
fn read_curves(r: &Reader<'_>, count: usize, pointer_at: usize) -> Vec<NavCurve> {
    let Ok(offset) = r.u32(pointer_at) else {
        return Vec::new();
    };
    let offset = offset as usize;
    let fits = count
        .checked_mul(NAV_CURVE_LEN)
        .and_then(|bytes| offset.checked_add(bytes))
        .is_some_and(|end| end <= r.data_len());
    if count == 0 || count > MAX_POINTS || !fits {
        return Vec::new();
    }
    let read = |at: usize| -> Option<NavCurve> {
        let quaternion = |at: usize| -> Option<[f32; 4]> {
            Some([
                r.f32(at).ok()?,
                r.f32(at + 4).ok()?,
                r.f32(at + 8).ok()?,
                r.f32(at + 12).ok()?,
            ])
        };
        let next_count = usize::try_from(r.i32(at + 0x6c).ok()?).ok()?.min(4);
        let mut next = Vec::new();
        for k in 0..next_count {
            if let Some(i) = u32::try_from(r.i32(at + 0x4c + 4 * k).ok()?)
                .ok()
                .filter(|i| (*i as usize) < count)
            {
                next.push(i);
            }
        }
        let curve = NavCurve {
            start: [r.f32(at + 0x10).ok()?, r.f32(at + 0x18).ok()?],
            end: [r.f32(at + 0x1c).ok()?, r.f32(at + 0x24).ok()?],
            start_rotation: quaternion(at + 0x28)?,
            end_rotation: quaternion(at + 0x38)?,
            length: r.f32(at + 0x48).ok()?,
            next,
            flags: r.u32(at + 0x08).ok()?,
            semaphore: u32::try_from(r.i32(at + 0x74).ok()?).ok(),
        };
        let finite = curve
            .start
            .iter()
            .chain(&curve.end)
            .chain(&curve.start_rotation)
            .chain(&curve.end_rotation)
            .all(|v| v.is_finite());
        (finite && curve.length.is_finite() && curve.length >= 0.0).then_some(curve)
    };
    let curves: Vec<NavCurve> = (0..count)
        .filter_map(|i| read(offset + i * NAV_CURVE_LEN))
        .collect();
    // One unreadable curve would shift every index: take all or none.
    if curves.len() == count {
        curves
    } else {
        Vec::new()
    }
}

/// Reads a table of fixed-size entries whose count is at `count_at` and whose
/// offset is at `pointer_at`. A table that is absent, absurd or does not fit
/// the file reads as empty; an entry that cannot be read is skipped.
fn read_table<T>(
    r: &Reader<'_>,
    count_at: usize,
    pointer_at: usize,
    entry_len: usize,
    entry: impl Fn(usize) -> Option<T>,
) -> Vec<T> {
    let (Ok(count), Ok(offset)) = (r.count_at(count_at), r.u32(pointer_at)) else {
        return Vec::new();
    };
    let offset = offset as usize;
    let fits = count
        .checked_mul(entry_len)
        .and_then(|bytes| offset.checked_add(bytes))
        .is_some_and(|end| end <= r.data_len());
    if count > MAX_POINTS || !fits {
        return Vec::new();
    }
    (0..count)
        .filter_map(|i| entry(offset + i * entry_len))
        .collect()
}
