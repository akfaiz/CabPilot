//! The text definitions that name a prefab and point at its descriptor:
//!
//! ```text
//! prefab_model : prefab.share_02
//! {
//!     name: "..."
//!     prefab_desc: "/asset/props/road/gate_ai_player.ppd"
//! }
//! ```
//!
//! They live in `def/world/prefab*.sii`, spread over the base game, every DLC
//! and mods. A map item names its prefab by the token of `share_02`.

use crate::sii::{quoted, strip_comment};
use crate::token::string_to_token;

/// One prefab definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefabDef {
    /// The part after `prefab.`, for example `share_02`.
    pub name: String,
    /// Its token, which prefab items refer to.
    pub token: u64,
    /// Path of the descriptor, without a leading slash.
    pub descriptor: String,
}

/// Whether a descriptor path names a roundabout. The folder alone hides them:
/// roundabouts sit among the crossroads, so the file name is read: a part `round`, `rbt`, or one that
/// starts with `roundabout`.
pub fn descriptor_is_roundabout(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    file.trim_end_matches(".ppd")
        .split('_')
        .any(|part| part == "round" || part.starts_with("roundabout") || part == "rbt")
}

/// Reads every `prefab_model` block of a definition file. Text that does not
/// fit the shape is skipped, not an error: definition files are edited by
/// hand and mods are not always tidy.
pub fn parse_prefab_defs(text: &str) -> Vec<PrefabDef> {
    let mut defs = Vec::new();
    let mut current: Option<(String, u64)> = None;
    let mut descriptor: Option<String> = None;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("prefab_model") {
            // "prefab_model : prefab.share_02" (the brace may follow on this line)
            let unit = rest.split(':').nth(1).unwrap_or("").trim();
            let unit = unit.trim_end_matches('{').trim();
            current = unit
                .strip_prefix("prefab.")
                .filter(|name| !name.is_empty())
                .and_then(|name| string_to_token(name).map(|t| (name.to_ascii_lowercase(), t)));
            descriptor = None;
            continue;
        }
        if current.is_some() {
            if let Some(path) = line.strip_prefix("prefab_desc").and_then(quoted) {
                descriptor = Some(path.trim_start_matches('/').to_owned());
            }
            if line.contains('}') {
                if let (Some((name, token)), Some(path)) = (current.take(), descriptor.take()) {
                    defs.push(PrefabDef {
                        name,
                        token,
                        descriptor: path,
                    });
                }
                current = None;
            }
        }
    }
    defs
}

#[cfg(test)]
mod roundabout_tests {
    use super::descriptor_is_roundabout;

    #[test]
    fn the_file_name_says_roundabout_not_the_folder() {
        assert!(descriptor_is_roundabout("prefab2/round_temp/round_3_a.ppd"));
        assert!(descriptor_is_roundabout(
            "prefab2/cross_temp/roundabout_x.ppd"
        ));
        assert!(descriptor_is_roundabout("prefab2/cross_temp/Dk_RBT_2.ppd"));
        assert!(!descriptor_is_roundabout(
            "prefab2/round_temp/cross_3_a.ppd"
        ));
        assert!(!descriptor_is_roundabout(
            "prefab2/cross_temp/surround_1.ppd"
        ));
        assert!(!descriptor_is_roundabout(""));
    }
}
