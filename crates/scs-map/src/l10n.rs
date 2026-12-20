//! Text the map shows that the game keeps in its localization files, and the
//! album that names viewpoints and landmarks.
//!
//! ```text
//! key[]: "at_cut_grossglockner"        # locale/en_us/photoalbum.sui
//! val[]: "Grossglockner"
//!
//! photo_album_item : album.viewpoints.atgrossglock    # def/photo_album/*.sui
//! {
//!     name: "@@at_cut_grossglockner@@"
//!     objects_uid[]: 0x42BF29DCC4CF97AB
//! }
//! ```

use crate::sii::{quoted, strip_comment};

/// The `key[]` / `val[]` pairs of a localization file, in order. Keys and
/// values are matched by position; a file whose counts differ gives only the
/// pairs both sides have.
pub fn parse_localization(text: &str) -> Vec<(String, String)> {
    let (mut keys, mut values) = (Vec::new(), Vec::new());
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if let Some(rest) = line.strip_prefix("key[]") {
            if let Some(v) = quoted(rest) {
                keys.push(v.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("val[]")
            && let Some(v) = quoted(rest)
        {
            values.push(v.replace("\\n", " "));
        }
    }
    keys.into_iter().zip(values).collect()
}

/// The `photo_album_item` blocks of an album file: for each object uid, the
/// localization key of the item's name.
pub fn parse_photo_album(text: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut open = false;
    let mut key: Option<String> = None;
    let mut uids: Vec<u64> = Vec::new();
    for raw in text.lines() {
        let line = strip_comment(raw).trim();
        if line.starts_with("photo_album_item") {
            open = true;
            key = None;
            uids.clear();
            continue;
        }
        if !open {
            continue;
        }
        if let Some(rest) = line.strip_prefix("name:") {
            key = quoted(&format!(":{}", rest.trim()))
                .map(|n| n.trim_start_matches("@@").trim_end_matches("@@").to_owned());
        } else if let Some(rest) = line.strip_prefix("objects_uid[]:") {
            let v = rest.trim();
            let parsed = v
                .strip_prefix("0x")
                .map_or_else(|| v.parse().ok(), |h| u64::from_str_radix(h, 16).ok());
            if let Some(uid) = parsed {
                uids.push(uid);
            }
        } else if line.contains('}') {
            if let Some(key) = key.take() {
                out.extend(uids.iter().map(|u| (*u, key.clone())));
            }
            uids.clear();
            open = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_values_pair_up_in_order() {
        let text = "#+ Names\n key[]: \"a\"\n val[]: \"Alpha\"\n\n key[]: \"b\"\n val[]: \"Two\\nlines\" # x\n key[]: \"lonely\"\n";
        assert_eq!(
            parse_localization(text),
            [
                ("a".into(), "Alpha".into()),
                ("b".into(), "Two lines".into())
            ]
        );
    }

    #[test]
    fn an_album_item_gives_its_uids_and_name_key() {
        let text = "photo_album_item : album.viewpoints.x\n{\n\tname: \"@@at_cut_brenner@@\"\n\tdlc_id: base\n\tobjects_uid[]: 0x43F0085871570000\n\tobjects_uid[]: 0x10\n}\n";
        assert_eq!(
            parse_photo_album(text),
            [
                (0x43F0_0858_7157_0000, "at_cut_brenner".into()),
                (0x10, "at_cut_brenner".into())
            ]
        );
    }
}
