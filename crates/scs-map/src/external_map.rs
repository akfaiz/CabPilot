//! The further maps a game loads beside the one it plays.

use crate::sii::{key_value, quoted, strip_comment};

/// A game loads one or two of them; more than this is no real file.
const MOST: usize = 16;

/// The folders named by the `external_map_data` blocks of a `map/<module>.external.sii`,
/// as `map/<name>`. The game keeps places there that are not part of its world, such as
/// the winter land of its yearly event. A path that is no folder right below `map` is left out.
pub fn parse_external_maps(text: &str) -> Vec<String> {
    let mut folders = Vec::new();
    let mut open = false;
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.starts_with("external_map_data") {
            open = true;
        } else if line.starts_with('}') {
            open = false;
        } else if open
            && let Some(("map_root_path", value)) = key_value(line)
            && let Some(path) = quoted(&format!(":{value}"))
            && let Some(name) = path.trim_matches('/').strip_prefix("map/")
            && !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            let folder = format!("map/{name}");
            if folders.len() < MOST && !folders.contains(&folder) {
                folders.push(folder);
            }
        }
    }
    folders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_of_the_further_maps_are_read() {
        let text = "SiiNunit\n{\nexternal_map_data : .one\n{\n\tmap_root_path: \"/map/winter\" # comment\n\tui_map_camera_min: (-1.0, 2.0)\n}\nexternal_map_data : .two {\n map_root_path: \"/map/fair_1\"\n}\nexternal_map_data : .again {\n map_root_path: \"/map/winter\"\n}\n}\n";
        assert_eq!(parse_external_maps(text), ["map/winter", "map/fair_1"]);
    }

    #[test]
    fn a_path_that_is_no_folder_of_maps_is_left_out() {
        for path in ["/map/../def", "/map/", "/def/world", "/map/a/b", "map", ""] {
            let text = format!("external_map_data : .x {{\n map_root_path: \"{path}\"\n}}\n");
            assert_eq!(parse_external_maps(&text), [""; 0], "{path}");
        }
        let elsewhere = "other : .x {\n map_root_path: \"/map/winter\"\n}\n";
        assert_eq!(parse_external_maps(elsewhere), [""; 0]);
    }
}
