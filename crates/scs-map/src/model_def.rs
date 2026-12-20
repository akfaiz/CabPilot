//! What a building model is and how big it is.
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

use crate::error::MapError;
use crate::reader::Reader;
use crate::sii::{quoted, strip_comment};
use crate::token::string_to_token;

/// One model definition that looks like a building.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelDef {
    /// Its token, which model items refer to.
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
    let mut defs = Vec::new();
    let mut current: Option<u64> = None;
    let mut desc: Option<String> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("model_def") {
            let unit = rest.split(':').nth(1).unwrap_or("").trim();
            let unit = unit.trim_end_matches('{').trim();
            current = unit
                .strip_prefix("model.")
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
                    && is_building_path(&path)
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
