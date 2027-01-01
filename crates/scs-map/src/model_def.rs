//! What a building model is and how big it is, and which models are speed cameras.
//!
//! A model item names its model by a token. The text definitions in
//! `def/world/model*.sii` map that token to a description file:
//!
//! ```text
//! model_def : model.3
//! {
//!     model_desc: "/model/panorama/frankfurt/messeturm.pmd"
//! }
//! ```
//!
//! The model's `.pmg` file next to it starts with a header that holds the
//! bounding box. That box is all the map needs: a rectangle on the ground and
//! a height.
//!
//! Road signs are defined the same way, as `sign_model : sign.1011` in
//! `def/world/sign*.sii`. A speed camera is a sign (now and then a model) whose
//! `.pmg` has a locator for it.

use crate::error::MapError;
use crate::reader::Reader;
use crate::sii::{quoted, strip_comment};
use crate::token::string_to_token;

/// One model or sign definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelDef {
    /// Its token, which the items on the map refer to.
    pub token: u64,
    /// Path of the `.pmg` geometry file, without a leading slash.
    pub geometry: String,
}

/// Whether a description path is a building (the same test TsMap uses): a
/// model under `model/building/` or a panorama model with `building` in its
/// path. `model2/` is the same tree in the newer packs.
fn is_building_path(path: &str) -> bool {
    let path = path.trim_start_matches('/');
    let Some(rest) = path
        .strip_prefix("model/")
        .or_else(|| path.strip_prefix("model2/"))
    else {
        return false;
    };
    rest.starts_with("building/")
        || rest
            .strip_prefix("panorama/")
            .is_some_and(|r| r.contains("building"))
}

/// Reads every `model_def` block of a definition file that describes a
/// building. Text that does not fit the shape is skipped, not an error.
pub fn parse_model_defs(text: &str) -> Vec<ModelDef> {
    parse_defs(text, "model_def", "model.", is_building_path)
}

/// Reads every `sign_model` block of a definition file, as [`parse_model_defs`] does.
pub fn parse_sign_defs(text: &str) -> Vec<ModelDef> {
    parse_defs(text, "sign_model", "sign.", |_| true)
}

/// Reads every `model_def` block that is a speed camera by its path, as
/// [`parse_model_defs`] does. [`has_speed_camera`] says which of them are one: a game
/// has thousands of other models, of gigabytes, so those are not looked into.
pub fn parse_camera_model_defs(text: &str) -> Vec<ModelDef> {
    parse_defs(text, "model_def", "model.", |path| {
        path.contains("speedcam") || path.contains("speed_cam")
    })
}

/// The blocks of `unit`, named with `prefix`, whose description path `is_wanted`.
fn parse_defs(
    text: &str,
    unit_type: &str,
    prefix: &str,
    is_wanted: fn(&str) -> bool,
) -> Vec<ModelDef> {
    let mut defs = Vec::new();
    let mut current: Option<u64> = None;
    let mut desc: Option<String> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix(unit_type) {
            let unit = rest.split(':').nth(1).unwrap_or("").trim();
            let unit = unit.trim_end_matches('{').trim();
            current = unit
                .strip_prefix(prefix)
                .filter(|name| !name.is_empty())
                .and_then(string_to_token);
            desc = None;
            continue;
        }
        if current.is_some() {
            if let Some(path) = line.strip_prefix("model_desc").and_then(quoted) {
                desc = Some(path.trim_start_matches('/').to_owned());
            }
            if line.contains('}') {
                if let (Some(token), Some(path)) = (current.take(), desc.take())
                    && path.ends_with(".pmd")
                    && is_wanted(&path)
                {
                    defs.push(ModelDef {
                        token,
                        geometry: format!("{}.pmg", path.trim_end_matches(".pmd")),
                    });
                }
                current = None;
            }
        }
    }
    defs
}

/// Opens a `.pmg` file (version 21).
fn geometry(data: &[u8]) -> Result<Reader<'_>, MapError> {
    let r = Reader::new(data);
    let version = r.u8(0)?;
    if version != 21 {
        return Err(MapError::Corrupt(format!(
            "model geometry version {version} is not supported"
        )));
    }
    if data.get(1..4) != Some(b"gmP") {
        return Err(MapError::Corrupt("not a model geometry file".into()));
    }
    Ok(r)
}

/// Whether the model of a `.pmg` file fines a speeding driver: it has a locator, on the
/// road, whose hookup is `speedcam.20` or the like. A sign that warns of a camera has
/// none, nor has a dummy. `speedcam.toll` is the camera of a toll without a gate.
pub fn has_speed_camera(data: &[u8]) -> Result<bool, MapError> {
    const LOCATOR: usize = 0x2c;
    let r = geometry(data)?;
    let offset = |at: usize| r.u32(at).map(|v| v as usize);
    let (locators, names) = (offset(0x50)?, offset(0x58)?);
    // A count that is too high ends at the end of the file.
    for i in 0..offset(0x14)? {
        let Ok(hookup) = usize::try_from(r.i32(locators + i * LOCATOR + 0x28)?) else {
            continue;
        };
        let name = data.get(names + hookup..).unwrap_or_default();
        if name.starts_with(b"speedcam.") && !name.starts_with(b"speedcam.toll\0") {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The bounding box of a model, in the model's own axes (meters).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelBounds {
    /// `[x, z]` of the box's corner with the smallest coordinates.
    pub start: [f32; 2],
    /// `[x, z]` of the opposite corner.
    pub end: [f32; 2],
    /// Height of the box (its `y` extent).
    pub height: f32,
}

impl ModelBounds {
    /// Reads the header of a `.pmg` file (version 21).
    pub fn parse(data: &[u8]) -> Result<Self, MapError> {
        let r = geometry(data)?;
        // piece, part, bone, weight and locator counts (5 x 4), the skeleton
        // hash (8), the box center (12) and diagonal (4) precede the corners.
        let at = 48;
        let (sx, sy, sz) = (r.f32(at)?, r.f32(at + 4)?, r.f32(at + 8)?);
        let (ex, ey, ez) = (r.f32(at + 12)?, r.f32(at + 16)?, r.f32(at + 20)?);
        let values = [sx, sy, sz, ex, ey, ez];
        if values.iter().any(|v| !v.is_finite()) {
            return Err(MapError::Corrupt("model box has a non-finite value".into()));
        }
        Ok(Self {
            start: [sx, sz],
            end: [ex, ez],
            height: ey - sy,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_building_models_are_kept() {
        let text = r#"
SiiNunit
{
model_def : model.3
{
    model_desc: "/model/panorama/frankfurt/messeturm_building.pmd"
}
model_def : model.4
{
    model_desc: "/model/building/house/h1.pmd" # comment
}
model_def : model.5
{
    model_desc: "/model/prop/lamp.pmd"
}
model_def : model.6 {
    model_desc: "/model2/building/b.pmd"
}
}
"#;
        let defs = parse_model_defs(text);
        let tokens: Vec<u64> = defs.iter().map(|d| d.token).collect();
        assert_eq!(
            tokens,
            [
                string_to_token("3").unwrap(),
                string_to_token("4").unwrap(),
                string_to_token("6").unwrap()
            ]
        );
        assert_eq!(defs[1].geometry, "model/building/house/h1.pmg");
    }

    #[test]
    fn signs_and_camera_models_are_kept_apart() {
        let text = r#"
sign_model : sign.1011
{
    sign_name: "Speedcamera hw cz"
    model_desc: "/model/speedcamera/cz.pmd"
    model_coll: "/model/speedcamera/cz.pmc"
}
model_def : model.474
{
    model_desc: "/model/sign/speedcamera/pole.pmd"
}
model_def : model.5
{
    model_desc: "/model/prop/lamp.pmd"
}
"#;
        let def = |name: &str, path: &str| ModelDef {
            token: string_to_token(name).unwrap(),
            geometry: path.to_owned(),
        };
        let signs = [def("1011", "model/speedcamera/cz.pmg")];
        assert_eq!(parse_sign_defs(text), signs);
        let models = [def("474", "model/sign/speedcamera/pole.pmg")];
        assert_eq!(parse_camera_model_defs(text), models);
    }

    /// A `.pmg` with a locator for each of the `hookups`, or for none where it is empty.
    fn with_locators(hookups: &[&str]) -> Vec<u8> {
        let names_at = 0x70 + hookups.len() * 0x2c;
        let mut data = vec![0_u8; names_at];
        data[0] = 21;
        data[1..4].copy_from_slice(b"gmP");
        let mut put = |at: usize, v: i32| data[at..at + 4].copy_from_slice(&v.to_le_bytes());
        put(0x14, hookups.len() as i32);
        put(0x50, 0x70);
        put(0x58, names_at as i32);
        let mut names = Vec::new();
        for (i, hookup) in hookups.iter().enumerate() {
            let none = hookup.is_empty();
            put(
                0x70 + i * 0x2c + 0x28,
                if none { -1 } else { names.len() as i32 },
            );
            names.extend(hookup.bytes().chain([0]));
        }
        data.extend(names);
        data
    }

    #[test]
    fn a_speed_camera_is_known_by_its_locator() {
        let is_camera = |hookups: &[&str]| has_speed_camera(&with_locators(hookups)).unwrap();
        assert!(is_camera(&["speedcam.20"]));
        assert!(is_camera(&["", "flare.red", "speedcam.r"]));
        assert!(!is_camera(&[]), "a warning sign");
        assert!(!is_camera(&["", "flare.speedcam.20"]));
        assert!(!is_camera(&["speedcam.toll"]), "a toll");
    }

    #[test]
    fn a_damaged_locator_table_is_an_error_or_no_camera() {
        let mut data = with_locators(&["speedcam.20"]);
        data[0x98..0x9c].copy_from_slice(&i32::MAX.to_le_bytes());
        assert_eq!(has_speed_camera(&data), Ok(false), "a name past the end");
        data[0x14..0x18].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(has_speed_camera(&data).is_err(), "a count past the end");
        data[0] = 20;
        assert!(has_speed_camera(&data).is_err(), "another version");
    }

    #[test]
    fn a_header_gives_the_box() {
        let mut data = vec![0_u8; 72];
        data[0] = 21;
        data[1..4].copy_from_slice(b"gmP");
        for (i, v) in [-2.0_f32, 0.0, -3.0, 4.0, 10.0, 5.0].iter().enumerate() {
            data[48 + 4 * i..52 + 4 * i].copy_from_slice(&v.to_le_bytes());
        }
        let b = ModelBounds::parse(&data).unwrap();
        assert_eq!(b.start, [-2.0, -3.0]);
        assert_eq!(b.end, [4.0, 5.0]);
        assert_eq!(b.height, 10.0);
        assert!(ModelBounds::parse(&data[..60]).is_err());
        data[0] = 20;
        assert!(ModelBounds::parse(&data).is_err());
    }
}
