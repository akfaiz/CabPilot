//! The `.base` file of a map sector: a header, a run of variable-size items,
//! then the nodes the items refer to.
//!
//! The format is reverse engineered and has no public specification. The
//! layout below was learned from the MIT-licensed TsMap project (read for the
//! format only, commit `ae8b4c0e`) and is checked against real files: the only
//! reliable test that every item was sized correctly is that the walk ends
//! exactly at the end of the file, which this parser demands.
//!
//! ```text
//! 0x00 i32  version              0x10 u32  item count        0x14 items...
//! item:  u32 type, u64 uid, f32 x, y, z (at 0x0c), ..., u32 flags at 0x34,
//!        then a type-specific body; its size depends on the type, the
//!        version and counts inside the body
//! after the items: i32 node count, then 0x38 bytes per node
//!        (u64 uid, i32 x, y, z in 1/256 m, f32 quaternion w, x, y, z, ...)
//! then, from version 891: i32 count and that many u64 uids.
//! ```
//!
//! Versions 880 to 907 (the current game) are read; others return
//! [`MapError::UnsupportedVersion`] so callers can report and skip them.

use crate::error::MapError;
use crate::reader::Reader;

/// The newest sector version read, that of the current game.
pub const SUPPORTED_VERSION: i32 = 907;

/// The oldest sector version read. Versions from here to [`SUPPORTED_VERSION`]
/// are parsed with the layout each item kind had in that version; a sector
/// outside the range is reported, not guessed. Which versions have been checked
/// against real files is listed in this crate's `README.md`.
pub const OLDEST_SUPPORTED_VERSION: i32 = 880;

pub(crate) const ITEM_HEADER: usize = 0x34;
const NODE_LEN: usize = 0x38;
const FIRST_ITEM: usize = 0x14;

/// The kind of a map item. Only kinds the parser can size are listed; any
/// other makes the sector unparseable (see [`MapError::UnknownItem`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    Terrain,
    Building,
    Road,
    Prefab,
    Model,
    Company,
    Service,
    CutPlane,
    City,
    MapOverlay,
    Ferry,
    Garage,
    Trigger,
    FuelPump,
    RoadSide,
    BusStop,
    TrafficRule,
    BezierPatch,
    Trajectory,
    MapArea,
    Curve,
    Cutscene,
    VisibilityArea,
    Mover,
    Walker,
    NoWeather,
    Hinge,
    CameraPoint,
    Compound,
    FarModel,
    CameraPath,
    Hookup,
    Gate,
}

impl ItemKind {
    fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            1 => Self::Terrain,
            2 => Self::Building,
            3 => Self::Road,
            4 => Self::Prefab,
            5 => Self::Model,
            6 => Self::Company,
            7 => Self::Service,
            8 => Self::CutPlane,
            9 => Self::Mover,
            11 => Self::NoWeather,
            13 => Self::Hinge,
            23 => Self::CameraPoint,
            28 => Self::Walker,
            40 => Self::Compound,
            43 => Self::FarModel,
            45 => Self::CameraPath,
            47 => Self::Hookup,
            49 => Self::Gate,
            12 => Self::City,
            18 => Self::MapOverlay,
            19 => Self::Ferry,
            22 => Self::Garage,
            34 => Self::Trigger,
            35 => Self::FuelPump,
            36 => Self::RoadSide,
            37 => Self::BusStop,
            38 => Self::TrafficRule,
            39 => Self::BezierPatch,
            41 => Self::Trajectory,
            42 => Self::MapArea,
            44 => Self::Curve,
            46 => Self::Cutscene,
            48 => Self::VisibilityArea,
            _ => return None,
        })
    }
}

/// What a road item says about itself: which two nodes it joins and what it
/// looks like (a token naming an entry in the road look definitions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadItem {
    pub look: u64,
    pub start_node: u64,
    pub end_node: u64,
    /// The "secret" flag (bit 16): a road the game keeps off its map's normal view.
    pub secret: bool,
    /// Tokens naming the lane variant of the right and the left side, 0 for the look's own lanes.
    /// One look serves for a street and for a motorway, and this says which it is here.
    pub variants: [u64; 2],
}

/// A prefab: a junction, ramp or other pre-built piece, placed on nodes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefabItem {
    /// Token naming the prefab definition.
    pub prefab: u64,
    /// Node uids, one per prefab connection point, in the prefab's order.
    pub nodes: Vec<u64>,
    /// Which node is the origin of the prefab's own coordinates.
    pub origin: u8,
    /// The "secret" flag (bit 5), as for a road.
    pub secret: bool,
    /// Whether its traffic lights and barriers are there (bit 19): most junctions have places for lights and none in use.
    pub semaphores: bool,
    /// Token of the profile of those; 0 for the one the prefab comes with.
    pub semaphore_profile: u64,
}

/// A city: the label anchor of a town on the map. The item only names the city
/// by token; the display name is in the definitions (`def/city`, see
/// [`crate::parse_city_defs`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityItem {
    /// Token of the city's unit name (`dusseldorf` for `city.dusseldorf`).
    pub city: u64,
}

/// A company site: where a company has its depot. Its logo is on the in-game
/// map. The item names the company by token (`itcc`); logos are found by that
/// name (`material/ui/company/small/itcc.tobj`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompanyItem {
    /// Token of the city the site belongs to.
    pub city: u64,
    /// Uid of the prefab the site belongs to: its yard.
    pub prefab: u64,
    /// Token of the company's unit name.
    pub company: u64,
    /// The nodes the item lists, each with a marker saying what it is for
    /// (0xF1, 0xF2, 0xF3 and 0xF5 are the ones the game's data has).
    pub nodes: Vec<(u64, u32)>,
}

/// Overlay types (the low nibble of the flags) that the map draws an icon for.
pub const OVERLAY_ROAD: u8 = 0;
pub const OVERLAY_PARKING: u8 = 1;
pub const OVERLAY_LANDMARK: u8 = 4;

/// A map overlay: an icon the map pins to a node. Road overlays carry a token
/// naming the icon (a road shield, `toll_ico`); a parking overlay is a place
/// to park and sleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayItem {
    /// The low nibble of the item's flags (`OVERLAY_*`).
    pub kind: u8,
    /// Token naming the icon; empty (0) for parking.
    pub token: u64,
    pub node: u64,
}

/// A ferry or train terminal: where the ferry line or the train starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FerryItem {
    /// Token of the port (see `FerryName`).
    pub port: u64,
    /// Bit 0 of the flags: a train terminal, not a ferry port.
    pub train: bool,
    /// Uid of the node the terminal is placed on.
    pub node: u64,
}

/// A stop of the game's coaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusStopItem {
    pub flags: u32,
    /// Token of the city it serves; 0 for a stop outside of any.
    pub city: u64,
    /// Uid of the prefab it belongs to.
    pub prefab: u64,
    /// Uid of the node it is placed on.
    pub node: u64,
}

/// A cutscene item. The map shows the ones whose low flag byte is 0 as
/// viewpoints; the others are scripted scenes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CutsceneItem {
    pub flags: u32,
}

impl CutsceneItem {
    /// Whether the map marks this item as a viewpoint.
    pub fn is_viewpoint(self) -> bool {
        self.flags & 0xFF == 0
    }
}

/// A trigger: an area that fires actions, named by tokens. `hud_parking`
/// marks a parking place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerItem {
    pub actions: Vec<u64>,
}

/// A service: a place the game's map marks with an icon (gas station, rest
/// area, ...). The item hangs on a node and carries a type number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServiceItem {
    /// The first byte of the body (0, 1, 2, 4, 5 and 7 are seen in the real game).
    pub kind: u8,
    /// Uid of the node the service is placed on.
    pub node: u64,
}

/// A map area: a flat polygon the game's map fills, joined to nodes (a rest
/// area's paved ground, a car park, a green space). `color` is the game's
/// color index (0 road, 1 light, 2 dark, 3 green, 4 to 8 navigation colors the
/// map never shows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapAreaItem {
    /// Node uids of the outline, in order; the ring closes implicitly.
    pub nodes: Vec<u64>,
    pub color: u32,
    /// The item's flags (bit 0: drawn over roads; `0x1000_0010`: secret).
    pub flags: u32,
}

/// A model: a 3D object (a building, a prop) placed on a node and scaled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelItem {
    /// Token naming the model definition.
    pub model: u64,
    pub node: u64,
    /// Scale along the model's own `[x, y (up), z]` axes.
    pub scale: [f32; 3],
}

/// A road side item: a sign, or what else stands there, placed on a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignItem {
    /// Token naming the sign definition.
    pub model: u64,
    pub node: u64,
}

/// The parts of an item this crate reads beyond its size.
#[derive(Clone, Debug, PartialEq)]
pub enum Detail {
    None,
    Model(ModelItem),
    Sign(SignItem),
    MapArea(MapAreaItem),
    Road(RoadItem),
    Prefab(PrefabItem),
    City(CityItem),
    Company(CompanyItem),
    Service(ServiceItem),
    Overlay(OverlayItem),
    Trigger(TriggerItem),
    Ferry(FerryItem),
    Cutscene(CutsceneItem),
    BusStop(BusStopItem),
}

/// One item of a sector.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: ItemKind,
    pub uid: u64,
    /// The item's own position in world meters (x east, y up, z south).
    pub position: [f32; 3],
    /// Offset and length of the item in the file.
    pub offset: usize,
    pub len: usize,
    /// Roads and prefabs only: the map's "hidden" flag. Hidden items are not
    /// shown on the in-game map.
    pub hidden: bool,
    pub detail: Detail,
}

/// The bits of [`Node::closed_ahead`] and [`Node::closed_behind`].
pub const CLOSED_TO_TRUCKS: u8 = 1;
pub const CLOSED_TO_BUSES: u8 = 2;
pub const CLOSED_TO_CARS: u8 = 4;

/// A node: a point with an orientation that items hang on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    pub uid: u64,
    /// World meters (x east, y up, z south).
    pub position: [f64; 3],
    /// Orientation as a quaternion `[w, x, y, z]`.
    pub rotation: [f32; 4],
    /// The node's flags (at 0x34). Bits 8 to 15 hold the id of the country the
    /// node lies in, see [`Node::country`]; bits 5 to 7 and 28 to 30 the vehicles
    /// kept off the items at it, see [`Node::closed_ahead`].
    pub flags: u32,
}

impl Node {
    /// The id of the country this node is in (`country_id` of `def/country`).
    pub fn country(&self) -> u32 {
        (self.flags >> 8) & 0xff
    }

    /// Which of the player's vehicles are kept off the item that begins at this
    /// node (`CLOSED_TO_*`), as at a border with lanes of their own for trucks.
    pub fn closed_ahead(&self) -> u8 {
        (self.flags >> 5 & 7) as u8
    }

    /// [`closed_ahead`](Self::closed_ahead) for the item that ends at this node.
    pub fn closed_behind(&self) -> u8 {
        (self.flags >> 28 & 7) as u8
    }
}

/// A parsed sector.
#[derive(Clone, Debug, PartialEq)]
pub struct Sector {
    pub version: i32,
    pub items: Vec<Item>,
    pub nodes: Vec<Node>,
    /// Uids of the visibility-area children listed after the nodes.
    pub visibility_children: Vec<u64>,
}

impl Sector {
    /// Parses the bytes of a `.base` file.
    pub fn parse(data: &[u8]) -> Result<Self, MapError> {
        let r = Reader::new(data);
        let version = r.i32(0)?;
        if !(OLDEST_SUPPORTED_VERSION..=SUPPORTED_VERSION).contains(&version) {
            return Err(MapError::UnsupportedVersion(version));
        }
        let count = r.u32(0x10)? as usize;
        if count > data.len().saturating_sub(FIRST_ITEM) / ITEM_HEADER {
            return Err(MapError::Corrupt(format!(
                "{count} items cannot fit in {} bytes",
                data.len()
            )));
        }

        let mut items = Vec::with_capacity(count);
        let mut extra_nodes: Vec<Node> = Vec::new();
        let mut at = FIRST_ITEM;
        for _ in 0..count {
            let (item, inner_items, inner_nodes) = read_item(&r, at, version)?;
            at += item.len;
            items.push(item);
            items.extend(inner_items);
            extra_nodes.extend(inner_nodes);
        }

        let node_count = r.count(at, 0, NODE_LEN)?;
        let mut nodes = Vec::with_capacity(node_count);
        for i in 0..node_count {
            nodes.push(read_node(&r, at + 4 + i * NODE_LEN)?);
        }
        nodes.extend(extra_nodes);
        at += 4 + node_count * NODE_LEN;

        // The list of visibility-area children after the nodes exists from 891.
        let mut visibility_children = Vec::new();
        if version >= 891 {
            let children = r.count(at, 0, 8)?;
            visibility_children = (0..children)
                .map(|i| r.u64(at + 4 + 8 * i))
                .collect::<Result<Vec<_>, _>>()?;
            at += 4 + 8 * children;
        }

        if at != data.len() {
            return Err(MapError::SizeMismatch {
                walked: at,
                len: data.len(),
            });
        }
        Ok(Self {
            version,
            items,
            nodes,
            visibility_children,
        })
    }
}

/// Where a string stored as a `u64` length and then that many bytes, starting
/// at `at`, ends.
fn string_end(r: &Reader<'_>, at: usize) -> Result<usize, MapError> {
    usize::try_from(r.u64(at)?)
        .ok()
        .and_then(|len| at.checked_add(8)?.checked_add(len))
        .filter(|end| *end <= r.data_len())
        .ok_or_else(|| MapError::Corrupt(format!("string at {at} does not fit in the file")))
}

/// One node record at `n`.
fn read_node(r: &Reader<'_>, n: usize) -> Result<Node, MapError> {
    Ok(Node {
        uid: r.u64(n)?,
        position: [
            f64::from(r.i32(n + 8)?) / 256.0,
            f64::from(r.i32(n + 0x0c)?) / 256.0,
            f64::from(r.i32(n + 0x10)?) / 256.0,
        ],
        rotation: [
            r.f32(n + 0x14)?,
            r.f32(n + 0x18)?,
            r.f32(n + 0x1c)?,
            r.f32(n + 0x20)?,
        ],
        flags: r.u32(n + 0x34)?,
    })
}

/// The item at `at`, and the items and nodes a compound item carries inside.
fn read_item(
    r: &Reader<'_>,
    at: usize,
    version: i32,
) -> Result<(Item, Vec<Item>, Vec<Node>), MapError> {
    let code = r.u32(at)?;
    let kind = ItemKind::from_code(code).ok_or(MapError::UnknownItem {
        kind: code,
        offset: at,
    })?;
    let sized = size_item(r, kind, at, version)?;
    let end = at.checked_add(sized.len);
    if sized.len < ITEM_HEADER || end.is_none_or(|e| e > r.data_len()) {
        return Err(MapError::Corrupt(format!(
            "item at {at} has size {} in a file of {} bytes",
            sized.len,
            r.data_len()
        )));
    }
    let item = Item {
        kind,
        uid: r.u64(at + 4)?,
        position: [r.f32(at + 0x0c)?, r.f32(at + 0x10)?, r.f32(at + 0x14)?],
        offset: at,
        len: sized.len,
        hidden: sized.hidden,
        detail: sized.detail,
    };
    Ok((item, sized.inner_items, sized.inner_nodes))
}

struct Sized {
    len: usize,
    hidden: bool,
    detail: Detail,
    /// Items and nodes a compound item carries inside itself.
    inner_items: Vec<Item>,
    inner_nodes: Vec<Node>,
}

/// The size of the item starting at `start`, and what is read from it.
fn size_item(
    r: &Reader<'_>,
    kind: ItemKind,
    start: usize,
    version: i32,
) -> Result<Sized, MapError> {
    // The body begins at the item's flags; most fields are counted from there.
    let base = start + ITEM_HEADER;
    if let Some(first_verified) = first_verified_version(kind)
        && version < first_verified
    {
        return Err(MapError::UnverifiedLayout { kind, version });
    }
    let mut hidden = false;
    let mut detail = Detail::None;
    let mut inner_items = Vec::new();
    let mut inner_nodes = Vec::new();
    let end = match kind {
        ItemKind::Road => {
            hidden = r.u8(base + 3)? & 0x02 != 0;
            let secret = r.u8(base + 2)? & 0x01 != 0;
            let look = r.u64(base + 9)?;
            let nodes = base + 9 + 8 + 0xB4;
            detail = Detail::Road(RoadItem {
                look,
                start_node: r.u64(nodes)?,
                end_node: r.u64(nodes + 8)?,
                secret,
                variants: [r.u64(base + 0x11)?, r.u64(base + 0x19)?],
            });
            nodes + 8 + 8 + 4
        }
        ItemKind::Prefab => {
            hidden = r.u8(base + 2)? & 0x02 != 0;
            let secret = r.u8(base)? & 0x20 != 0;
            let prefab = r.u64(base + 5)?;
            let parts_at = base + 5 + 0x10;
            let parts = r.count(parts_at, 0, 8)?;
            let nodes_at = parts_at + 4 + 8 * parts;
            let node_count = r.count(nodes_at, 0, 8 + 0x0C)?;
            let nodes = (0..node_count)
                .map(|i| r.u64(nodes_at + 4 + 8 * i))
                .collect::<Result<Vec<_>, _>>()?;
            let conn_at = nodes_at + 4 + 8 * node_count;
            let conn = r.count(conn_at, 0, 8)?;
            let origin_at = conn_at + 4 + 8 * conn + 8;
            let origin = r.u8(origin_at)?;
            let profile_at = origin_at + 2 + node_count * 0x0C;
            detail = Detail::Prefab(PrefabItem {
                prefab,
                nodes,
                origin,
                secret,
                semaphores: r.u8(base + 2)? & 0x08 != 0,
                semaphore_profile: r.u64(profile_at)?,
            });
            profile_at + 8
        }
        ItemKind::Terrain => {
            let veg_at = base + 5 + terrain_field(version, 0xEE);
            let veg = r.count(veg_at, 0, 0x14)?;
            let p = quad_info(r, veg_at + 4 + 0x14 * veg)?;
            quad_info(r, p)? + 0x20
        }
        ItemKind::Building => {
            let at = base + 5 + 0x2C;
            at + 4 + 4 * r.count(at, 0, 4)?
        }
        ItemKind::Model => {
            let at = base + 5 + 0x18;
            let node_at = at + 4 + 8 * r.count(at, 0, 8)?;
            detail = Detail::Model(ModelItem {
                model: r.u64(base + 5)?,
                node: r.u64(node_at)?,
                scale: [
                    r.f32(node_at + 8)?,
                    r.f32(node_at + 12)?,
                    r.f32(node_at + 16)?,
                ],
            });
            node_at + 0x24
        }
        ItemKind::Company => {
            // After 5 bytes of flags: the city token, the prefab's uid at 0x0D,
            // the company token at 0x15, and the list of nodes at 0x25.
            let at = base + 0x25;
            let n = r.count(at, 0, 0x0C)?;
            // The nodes, then one u32 for each: what that node is for.
            let mut nodes = Vec::with_capacity(n);
            for k in 0..n {
                nodes.push((r.u64(at + 4 + 8 * k)?, r.u32(at + 4 + 8 * n + 4 * k)?));
            }
            detail = Detail::Company(CompanyItem {
                city: r.u64(base + 5)?,
                prefab: r.u64(base + 0x0D)?,
                company: r.u64(base + 0x15)?,
                nodes,
            });
            at + 4 + 0x0C * r.count(at, 0, 0x0C)?
        }
        ItemKind::Service => {
            // The type is the first byte of the body and the node uid is
            // 5 bytes in; the node list follows at 0x10 like for the kinds below.
            detail = Detail::Service(ServiceItem {
                kind: r.u8(base)?,
                node: r.u64(base + 5)?,
            });
            let at = base + 5 + 0x10;
            at + 4 + 8 * r.count(at, 0, 8)?
        }
        ItemKind::FuelPump | ItemKind::VisibilityArea => {
            let at = base + 5 + 0x10;
            at + 4 + 8 * r.count(at, 0, 8)?
        }
        ItemKind::Garage => {
            let at = base + 5 + 0x1C;
            at + 4 + 8 * r.count(at, 0, 8)?
        }
        ItemKind::CutPlane => {
            let at = base + 5;
            at + 4 + 8 * r.count(at, 0, 8)?
        }
        ItemKind::City => {
            // After 5 bytes of flags: the city token, then width and height
            // (f32 each) and the node uid, 0x1D bytes in all.
            detail = Detail::City(CityItem {
                city: r.u64(base + 5)?,
            });
            base + 0x1D
        }
        ItemKind::BusStop => {
            detail = Detail::BusStop(BusStopItem {
                flags: r.u32(base)?,
                city: r.u64(base + 5)?,
                prefab: r.u64(base + 0x0D)?,
                node: r.u64(base + 0x15)?,
            });
            base + 0x1D
        }
        ItemKind::MapOverlay => {
            detail = Detail::Overlay(OverlayItem {
                kind: r.u8(base)? & 0x0F,
                token: r.u64(base + 5)?,
                node: r.u64(base + 0x0D)?,
            });
            base + 0x15
        }
        ItemKind::Ferry => {
            detail = Detail::Ferry(FerryItem {
                port: r.u64(base + 5)?,
                train: r.u8(base)? & 0x01 != 0,
                node: r.u64(base + 0x15)?,
            });
            base + 0x29
        }
        ItemKind::Trigger => {
            let (end, actions) = trigger(r, base)?;
            detail = Detail::Trigger(TriggerItem { actions });
            end
        }
        ItemKind::RoadSide => {
            detail = Detail::Sign(SignItem {
                model: r.u64(base + 5)?,
                node: r.u64(base + 0x0D)?,
            });
            if version >= 906 {
                road_side(r, base)?
            } else {
                road_side_875(r, base)?
            }
        }
        ItemKind::TrafficRule => {
            let tags = r.count(base + 5, 0, 8)?;
            let nodes_at = base + 5 + 4 + 8 * tags;
            nodes_at + 4 + 8 * r.count(nodes_at, 0, 8)? + 0x0C
        }
        ItemKind::BezierPatch => {
            let veg_at = base + 5 + 0xF1;
            let veg = r.count(veg_at, 0, 0x14)?;
            quad_info(r, veg_at + 4 + 0x14 * veg)?
        }
        ItemKind::Trajectory => {
            let nodes = r.count(base + 5, 0, 8)?;
            let rules_at = base + 5 + 4 + 8 * nodes + 8;
            let rules = r.count(rules_at, 0, 0x1C)?;
            let checkpoints_at = rules_at + 4 + 0x1C * rules;
            let checkpoints = r.count(checkpoints_at, 0, 0x10)?;
            let tags_at = checkpoints_at + 4 + 0x10 * checkpoints;
            tags_at + 4 + 8 * r.count(tags_at, 0, 8)?
        }
        ItemKind::MapArea => {
            let count = r.count(base + 5, 0, 8)?;
            let flags = r.u32(base)?;
            hidden = flags & 0x08 != 0;
            let nodes = (0..count)
                .map(|i| r.u64(base + 5 + 4 + 8 * i))
                .collect::<Result<Vec<_>, _>>()?;
            let color = r.u32(base + 5 + 4 + 8 * count)?;
            detail = Detail::MapArea(MapAreaItem {
                nodes,
                color,
                flags,
            });
            base + 5 + 4 + 8 * count + 4
        }
        ItemKind::Mover => {
            let tags_at = base + 5;
            let tags = r.count(tags_at, 0, 8)?;
            let lengths_at = tags_at + 4 + 8 * tags + 0x18 + 0x10;
            let lengths = r.count(lengths_at, 0, 4)?;
            let nodes_at = lengths_at + 4 + 4 * lengths;
            nodes_at + 4 + 8 * r.count(nodes_at, 0, 8)?
        }
        ItemKind::Walker => {
            // The name of its models, its speed and four more numbers, then the lengths of
            // its way and the nodes of it.
            let lengths_at = base + 5 + 8 + 5 * 4;
            let lengths = r.count(lengths_at, 0, 4)?;
            let nodes_at = lengths_at + 4 + 4 * lengths;
            nodes_at + 4 + 8 * r.count(nodes_at, 0, 8)?
        }
        ItemKind::NoWeather if version < 901 => base + 5 + 12 + 8,
        ItemKind::NoWeather => base + 5 + 12 + 16 + 8,
        ItemKind::Hinge => base + 5 + 0x20,
        ItemKind::CameraPoint => {
            let tags_at = base + 5;
            tags_at + 4 + 8 * r.count(tags_at, 0, 8)? + 8
        }
        ItemKind::Compound => {
            let children_at = base + 5 + 8;
            let children = r.count(children_at, 0, ITEM_HEADER)?;
            let mut at = children_at + 4;
            for _ in 0..children {
                // The game never nests compounds; refusing it bounds the recursion.
                if r.u32(at)? == 40 {
                    return Err(MapError::Corrupt(format!(
                        "compound inside compound at {at}"
                    )));
                }
                let (item, items, nodes) = read_item(r, at, version)?;
                at += item.len;
                inner_items.push(item);
                inner_items.extend(items);
                inner_nodes.extend(nodes);
            }
            let nodes = r.count(at, 0, NODE_LEN)?;
            for i in 0..nodes {
                inner_nodes.push(read_node(r, at + 4 + i * NODE_LEN)?);
            }
            at + 4 + NODE_LEN * nodes
        }
        ItemKind::FarModel => {
            let models_at = base + 5 + 8;
            let models = r.count(models_at, 0, 0x14)?;
            let children_at = models_at + 4 + 0x14 * models;
            let children = r.count(children_at, 0, 8)?;
            let nodes_at = children_at + 4 + 8 * children;
            nodes_at + 4 + 8 * r.count(nodes_at, 0, 8)?
        }
        ItemKind::CameraPath => {
            let mut at = base + 5;
            for _ in 0..4 {
                at += 4 + 8 * r.count(at, 0, 8)?;
            }
            let frames = r.count(at, 0, 0x28)?;
            at + 4 + 0x28 * frames + 4
        }
        ItemKind::Hookup => string_end(r, base + 5)? + 8,
        ItemKind::Gate => {
            let nodes_at = base + 5 + 8;
            let mut at = nodes_at + 4 + 8 * r.count(nodes_at, 0, 8)?;
            for _ in 0..2 {
                at = string_end(r, at)? + 4;
            }
            at
        }
        ItemKind::Curve if version < 907 => {
            let heights_at = base + 5 + 0x6C;
            heights_at + 4 + 4 * r.count(heights_at, 0, 4)?
        }
        ItemKind::Curve => {
            let mask = r.u32(base + 5 + 4 * 8 + 4)?;
            let mut at = base + 5 + 4 * 8 + 4 + 4;
            for _ in 0..mask.count_ones() {
                let heights_at = at + 0x4C;
                let heights = r.count(heights_at, 0, 4)?;
                at = heights_at + 4 + 4 * heights + 0x14;
            }
            at
        }
        ItemKind::Cutscene => {
            detail = Detail::Cutscene(CutsceneItem {
                flags: r.u32(base)?,
            });
            cutscene(r, base)?
        }
    };
    Ok(Sized {
        len: end - start,
        hidden,
        detail,
        inner_items,
        inner_nodes,
    })
}

/// The oldest sector version whose layout of `kind` is confirmed, for the kinds
/// that changed between 880 and 907 and are in no real older sector that was
/// available. `None` means the kind's layout is the same in every supported
/// version (or its older layouts are confirmed by real files).
///
/// The older layouts the TsMap reference describes (road items before 895,
/// companies before 900, trajectories before 895; the reference has no older layout
/// at all for models before 895 or visibility areas before 891) are deliberately not
/// implemented: no real file has them.
fn first_verified_version(kind: ItemKind) -> Option<i32> {
    match kind {
        ItemKind::Road | ItemKind::Trajectory | ItemKind::Model => Some(895),
        ItemKind::VisibilityArea => Some(891),
        ItemKind::NoWeather | ItemKind::Company | ItemKind::Terrain | ItemKind::Curve => Some(900),
        _ => None,
    }
}

/// Where a field of a terrain item is that lies at `at` in today's layout, both from the end
/// of the flags: before 903 the four bytes at 0x2C were not there.
pub(crate) fn terrain_field(version: i32, at: usize) -> usize {
    if version < 903 && at >= 0x30 {
        at - 4
    } else {
        at
    }
}

/// A quad block's materials, colors, size, quads, moved corners and normals; returns
/// the position after it. What it holds is read by `surface`.
pub(crate) fn quad_info(r: &Reader<'_>, at: usize) -> Result<usize, MapError> {
    let materials = usize::from(r.u16(at)?);
    let colors_at = at + 2 + 0x0A * materials;
    let colors = usize::from(r.u16(colors_at)?);
    let storage_at = colors_at + 2 + 4 * colors + 4;
    let storage = r.count(storage_at, 0, 4)?;
    let offsets_at = storage_at + 4 + 4 * storage;
    let offsets = r.count(offsets_at, 0, 0x10)?;
    let normals_at = offsets_at + 4 + 0x10 * offsets;
    let normals = r.count(normals_at, 0, 0x10)?;
    Ok(normals_at + 4 + 0x10 * normals)
}

/// The end of a trigger item and the tokens of its actions.
fn trigger(r: &Reader<'_>, base: usize) -> Result<(usize, Vec<u64>), MapError> {
    let tags = r.count(base + 5, 0, 8)?;
    let nodes_at = base + 5 + 4 + 8 * tags;
    let nodes = r.count(nodes_at, 0, 8)?;
    let actions_at = nodes_at + 4 + 8 * nodes;
    let actions = r.count(actions_at, 0, 8 + 4)?;
    let mut p = actions_at + 4;
    let mut tokens = Vec::with_capacity(actions);
    for _ in 0..actions {
        tokens.push(r.u64(p)?);
        let overrides_at = p + 8;
        let overrides = r.i32(overrides_at)?;
        p = overrides_at + 4;
        if overrides < 0 {
            continue;
        }
        let overrides = r.count(overrides_at, 0, 4)?;
        p += 4 * overrides;
        let params = r.count(p, 0, 8)?;
        p += 4;
        for _ in 0..params {
            let length = r.count(p, 4, 1)?;
            p += 8 + length;
        }
        let targets = r.count(p, 0, 8)?;
        p += 4 + 8 * targets + 8;
    }
    if nodes == 1 {
        p += 4;
    }
    Ok((p, tokens))
}

fn road_side(r: &Reader<'_>, base: usize) -> Result<usize, MapError> {
    let boards_at = base + 5 + 0x20;
    let boards = usize::from(r.u8(boards_at)?);
    let mut p = boards_at + 1 + boards * 0x18;
    let template = r.count(p, 4, 1)?;
    p += 8;
    if template != 0 {
        p += template;
        let board_overrides = r.count(p, 0, 9)?;
        p += 4;
        for _ in 0..board_overrides {
            let flags = r.u8(p + 8)?;
            p += 8 + 1;
            if flags & 0x01 != 0 {
                p += 2;
            }
            if flags & 0x02 != 0 {
                p += 8;
            }
        }
        p = sign_overrides(r, p)?;
    }
    Ok(p)
}

/// The road side item of versions 875 to 905: no board overrides, and the sign
/// overrides are read whether or not there is a template text.
fn road_side_875(r: &Reader<'_>, base: usize) -> Result<usize, MapError> {
    let boards_at = base + 5 + 0x20;
    let boards = usize::from(r.u8(boards_at)?);
    let p = boards_at + 1 + boards * 0x18;
    let template = r.count(p, 4, 1)?;
    // A template text is followed by four bytes of padding; no text, no padding.
    let overrides_at = if template == 0 {
        p + 4
    } else {
        p + 4 + template + 4
    };
    sign_overrides(r, overrides_at)
}

/// The sign overrides list that starts with its count at `p`; returns the
/// position after it.
fn sign_overrides(r: &Reader<'_>, mut p: usize) -> Result<usize, MapError> {
    let overrides = r.count(p, 0, 0x10)?;
    p += 4;
    for _ in 0..overrides {
        let attributes_at = p + 0x0C;
        let attributes = r.count(attributes_at, 0, 6)?;
        p = attributes_at + 4;
        for _ in 0..attributes {
            let kind = r.u16(p)?;
            p += 2 + 4;
            match kind {
                0x05 => {
                    let text = r.count(p, 4, 1)?;
                    p += 8 + text;
                }
                0x06 => p += 8,
                0x01 => p += 1,
                _ => p += 4,
            }
        }
    }
    Ok(p)
}

fn cutscene(r: &Reader<'_>, base: usize) -> Result<usize, MapError> {
    let tags = r.count(base + 5, 0, 8)?;
    let actions_at = base + 5 + 4 + 8 * tags + 8;
    let actions = r.count(actions_at, 0, 12)?;
    let mut p = actions_at + 4;
    for _ in 0..actions {
        let numbers = r.count(p, 0, 4)?;
        let strings_at = p + 4 + 4 * numbers;
        let strings = r.count(strings_at, 0, 8)?;
        p = strings_at + 4;
        for _ in 0..strings {
            let length = r.count(p, 4, 1)?;
            p += 8 + length;
        }
        let targets = r.count(p, 0, 8)?;
        p += 4 + 8 * targets + 8;
    }
    Ok(p)
}
