//! The definitions behind the ground: which file each terrain material is, and how
//! wide and how high the columns of each terrain profile are.
//!
//! ```text
//! material_def : terrain_mat.17 { path: "/umatlib/.../water_river.mat" }
//! terrain_profile : terrain.profile0 { height[]: 0  step[]: 1  ... }
//! ```

use crate::sii::{key_value, quoted, strip_comment, unit_name};
use crate::token::string_to_token;

/// The token and the material file (no leading slash) of every `material_def` block.
#[must_use]
pub fn parse_terrain_materials(text: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut current = None;
    for line in text.lines().map(|raw| strip_comment(raw).trim()) {
        if let Some(name) = unit_name(line, "material_def") {
            current = string_to_token(name);
        } else if let Some(path) = line.strip_prefix("path").and_then(quoted)
            && let Some(token) = current.take()
        {
            out.push((token, path.trim_start_matches('/').to_owned()));
        }
    }
    out
}

/// How the ground goes on beside a line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerrainProfile {
    /// The width of each column in meters. The last one goes on repeating.
    pub widths: Vec<f64>,
    /// The height where each column begins, from the line, in meters.
    pub heights: Vec<f64>,
}

impl TerrainProfile {
    /// The height so far from the line, in meters. Past the last column it stays.
    #[must_use]
    pub fn height(&self, away: f64) -> f64 {
        let mut begin = 0.0;
        for (heights, width) in self.heights.windows(2).zip(&self.widths) {
            if away < begin + width {
                let share = ((away - begin) / width).max(0.0);
                return heights[0] + (heights[1] - heights[0]) * share;
            }
            begin += width;
        }
        self.heights.last().copied().unwrap_or(0.0)
    }
}

/// The token and the columns of every `terrain_profile` block.
#[must_use]
pub fn parse_terrain_profiles(text: &str) -> Vec<(u64, TerrainProfile)> {
    let mut out: Vec<(u64, TerrainProfile)> = Vec::new();
    let mut open = false;
    for line in text.lines().map(|raw| strip_comment(raw).trim()) {
        if let Some(name) = unit_name(line, "terrain_profile") {
            let token = string_to_token(name);
            open = token.is_some();
            out.extend(token.map(|token| (token, TerrainProfile::default())));
        } else if open
            && let Some((key, value)) = key_value(line)
            && let Ok(value) = value.parse::<f64>()
            && value.is_finite()
            && let Some((_, profile)) = out.last_mut()
        {
            if key.starts_with("step[") && value >= 0.0 {
                profile.widths.push(value);
            } else if key.starts_with("height[") {
                profile.heights.push(value);
            }
        }
    }
    out
}

/// Whether the text of a `.mat` file is that of water: its effect says so
/// (`effect : "eut2.water.rfx"`, `"eut2.water.stream.rfx"` and the like).
#[must_use]
pub fn is_water_material(text: &str) -> bool {
    text.lines()
        .map(|raw| strip_comment(raw).trim())
        .filter_map(|line| {
            line.strip_prefix("effect")
                .or_else(|| line.strip_prefix("material"))
        })
        .find_map(|rest| quoted(rest))
        .is_some_and(|effect| effect == "eut2.water" || effect.starts_with("eut2.water."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_material_is_its_token_and_its_file() {
        let text = "SiiNunit\n{\nmaterial_def : terrain_mat.wtr_1\n{\n\tpath: \"/a/water.mat\"\n\tname: \"w\"\n}\n\
                    #material_def : terrain_mat.off\nmaterial_def : terrain_mat.2 {\n path: \"/a/grass.mat\" # x\n}\n}";
        let token = |name| string_to_token(name).unwrap();
        assert_eq!(
            parse_terrain_materials(text),
            [
                (token("wtr_1"), "a/water.mat".to_owned()),
                (token("2"), "a/grass.mat".to_owned())
            ]
        );
    }

    #[test]
    fn a_profile_is_the_widths_and_heights_of_its_columns() {
        let text = "terrain_profile : terrain.profile0\n{\n\tname: \"plain\"\n\theight[]: 5\n\tstep[]: 1\n\
                    \theight[]: 0\n\tstep[]: 2.5\n\tstep[]: nan\n}\nterrain_profile : terrain.b {\nstep[0]: 16\n}";
        let token = |name| string_to_token(name).unwrap();
        assert_eq!(
            parse_terrain_profiles(text),
            [
                (token("profile0"), profile(&[1.0, 2.5], &[5.0, 0.0])),
                (token("b"), profile(&[16.0], &[]))
            ]
        );
    }

    fn profile(widths: &[f64], heights: &[f64]) -> TerrainProfile {
        TerrainProfile {
            widths: widths.to_vec(),
            heights: heights.to_vec(),
        }
    }

    #[test]
    fn the_ground_rises_evenly_between_the_heights_of_a_profile_and_then_stays() {
        let slope = profile(&[1.0, 2.0, 8.0], &[0.0, 1.0, -3.0]);
        let heights = [0.0, 0.5, 1.0, 2.0, 3.0, 50.0].map(|away| slope.height(away));
        assert_eq!(heights, [0.0, 0.5, 1.0, -1.0, -3.0, -3.0]);
        assert_eq!(TerrainProfile::default().height(4.0), 0.0);
    }

    #[test]
    fn water_is_told_by_the_effect_not_by_a_name() {
        assert!(is_water_material("effect : \"eut2.water.rfx\" {\n}"));
        assert!(is_water_material(
            "effect : \"eut2.water.transparent.stream.rfx\" {"
        ));
        assert!(is_water_material("material : \"eut2.water\" {"));
        assert!(!is_water_material(
            "effect : \"eut2.dif.spec.rfx\" {\n texture : \"t\" { source : \"/water_mud.tobj\" }"
        ));
        assert!(!is_water_material("effect : \"eut2.watermelon.rfx\" {"));
        assert!(!is_water_material(""));
    }
}
