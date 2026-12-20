//! Road looks: how wide a road is and how many lanes it has on each side.
//!
//! A road item names its look by token. The definitions are text, spread over
//! `def/world/road_look*.sii` in the base game, DLC and mods:
//!
//! ```text
//! road_look : road.look1
//! {
//!     name: "Road 2 lanes double"
//!     road_size_left: 12.5
//!     road_size_right: 12.5
//!     road_offset: 2.0
//!     lanes_left[]: traffic_lane.road.motorway
//!     lanes_right[]: traffic_lane.road.motorway
//! }
//! ```
//!
//! "Left" and "right" are relative to the road's direction (start node to end
//! node). `road_offset` is the gap in the middle (a central reservation) and
//! `road_size_*` the width of a side. Lane widths are **not** in the lane type
//! definitions, and `road_size` is not simply lanes times a width (it also
//! covers shoulders), so a lane's position is not derived here. Most looks in
//! recent game versions have **no** `road_size_*` at all: they name a road
//! template model (`template_right: "/road_template/....pmd"`) whose geometry
//! holds the width, and that model is not read.

use crate::sii::{key_value, strip_comment, unit_name};
use crate::token::string_to_token;

/// One road look.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadLook {
    /// The part after `road.`, for example `look1`.
    pub name: String,
    /// Its token, which road items refer to.
    pub token: u64,
    /// The look's own description (`name: "Road 1 lane double"`), if it has one.
    pub title: Option<String>,
    /// Lane types left of the road's direction, outermost last as listed.
    pub lanes_left: Vec<String>,
    /// Lane types right of the road's direction.
    pub lanes_right: Vec<String>,
    /// Width of the left and right side in meters, if given.
    pub size_left: Option<f32>,
    pub size_right: Option<f32>,
    /// Gap in the middle in meters (0 if not given).
    pub offset: f32,
}

impl RoadLook {
    /// Width of the whole road in meters: both sides and the middle gap.
    pub fn width(&self) -> f32 {
        self.offset + self.size_left.unwrap_or(0.0) + self.size_right.unwrap_or(0.0)
    }
}

/// Reads every `road_look` block of a definition file; blocks that do not fit
/// the shape are skipped.
pub fn parse_road_looks(text: &str) -> Vec<RoadLook> {
    let mut looks = Vec::new();
    let mut current: Option<RoadLook> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = unit_name(line, "road_look") {
            // A header while another block is open means that one never closed: drop it.
            current = string_to_token(name).map(|token| RoadLook {
                name: name.to_ascii_lowercase(),
                token,
                title: None,
                lanes_left: Vec::new(),
                lanes_right: Vec::new(),
                size_left: None,
                size_right: None,
                offset: 0.0,
            });
            continue;
        }
        let Some(look) = current.as_mut() else {
            continue;
        };
        if let Some((key, value)) = key_value(line) {
            match key {
                "name" => look.title = Some(value.trim_matches('"').to_owned()),
                "lanes_left[]" => look.lanes_left.push(value.to_owned()),
                "lanes_right[]" => look.lanes_right.push(value.to_owned()),
                "road_size_left" => look.size_left = number(value),
                "road_size_right" => look.size_right = number(value),
                "road_offset" => look.offset = number(value).unwrap_or(0.0),
                _ => {}
            }
        }
        if line.contains('}') {
            looks.extend(current.take());
        }
    }
    looks
}

/// A finite number, or `None`.
fn number(text: &str) -> Option<f32> {
    text.parse::<f32>().ok().filter(|v| v.is_finite())
}
