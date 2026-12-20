//! The player's game profiles: their folder names, and from the game log the
//! profile that was selected.
//!
//! The **folder name** is made by the game from the profile name by writing
//! its UTF-8 bytes as hex (`Driver` is `447269766572`). The **game log**
//! names the profile that was selected before it lists the active mods (see
//! `active_map`). A profile's mods and map module come from its own
//! `profile.sii` (see `profile_sii`).
//!
//! A profile name comes from a file or a folder that a person or a mod
//! controls, so it is checked before use: not empty, not long, no control
//! characters.

use std::fs;
use std::path::PathBuf;

/// Longest profile name taken, in characters. The game itself allows far fewer.
const MAX_NAME_CHARS: usize = 40;
/// How many profiles one listing returns.
const MAX_PROFILES: usize = 64;

/// A game profile: its folder name and the name shown to the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// The profile's folder name: its name as upper-case hex. Stable, ASCII
    /// and safe to use in a file name.
    pub id: String,
    /// The profile's name as the player typed it.
    pub name: String,
}

impl Profile {
    /// The profile called `name`, or `None` if the name cannot be one.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim();
        let ok = !name.is_empty()
            && name.chars().count() <= MAX_NAME_CHARS
            && !name.chars().any(char::is_control);
        ok.then(|| Self {
            id: name.bytes().map(|b| format!("{b:02X}")).collect(),
            name: name.to_owned(),
        })
    }

    /// The profile whose folder is called `id`: hex of the UTF-8 name, in either
    /// case. `None` for anything else, so a folder that is not a profile is skipped.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        if id.is_empty()
            || !id.len().is_multiple_of(2)
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let bytes: Vec<u8> = (0..id.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&id[i..i + 2], 16))
            .collect::<Result<_, _>>()
            .ok()?;
        let profile = Self::from_name(std::str::from_utf8(&bytes).ok()?)?;
        // A name with spaces round-trips differently; only a faithful id counts.
        profile.id.eq_ignore_ascii_case(id).then_some(profile)
    }
}

/// A profile found in a profile folder, with its `profile.sii` if it has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundProfile {
    pub profile: Profile,
    /// The newest `profile.sii` of this profile among the roots (a profile can
    /// be in the Documents folder and in the Steam Cloud folder at once).
    pub file: Option<PathBuf>,
}

/// The profiles found in the profile folders `roots` (each holds one folder per
/// profile), without repeats, by name. A root that cannot be read is skipped.
#[must_use]
pub fn find_profiles(roots: &[PathBuf]) -> Vec<FoundProfile> {
    let mut found: Vec<(FoundProfile, Option<std::time::SystemTime>)> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let Some(profile) = entry.file_name().to_str().and_then(Profile::from_id) else {
                continue;
            };
            let file = entry.path().join("profile.sii");
            let modified = fs::metadata(&file)
                .ok()
                .filter(std::fs::Metadata::is_file)
                .map(|meta| meta.modified().ok());
            let file = modified.is_some().then_some(file);
            let modified = modified.flatten();
            match found.iter_mut().find(|(f, _)| f.profile.id == profile.id) {
                Some((known, known_time)) => {
                    // Keep the newest file; a copy with a file beats one without.
                    if file.is_some() && (known.file.is_none() || modified > *known_time) {
                        known.file = file;
                        *known_time = modified;
                    }
                }
                None => found.push((FoundProfile { profile, file }, modified)),
            }
        }
    }
    let mut found: Vec<FoundProfile> = found.into_iter().map(|(f, _)| f).collect();
    found.sort_by_key(|f| (f.profile.name.to_lowercase(), f.profile.id.clone()));
    found.truncate(MAX_PROFILES);
    found
}

/// The profile named by a log line `New profile selected: 'NAME'`.
pub(crate) fn selected_in(message: &str) -> Option<Profile> {
    let name = message
        .strip_prefix("New profile selected: '")?
        .trim_end()
        .strip_suffix('\'')?;
    Profile::from_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_is_the_name_as_hex_and_back() {
        let ahmad = Profile::from_name("Ahmad").unwrap();
        assert_eq!(ahmad.id, "41686D6164");
        assert_eq!(Profile::from_id("41686D6164"), Some(ahmad.clone()));
        assert_eq!(Profile::from_id("41686d6164"), Some(ahmad));
        let accented = Profile::from_name("Zoë").unwrap();
        assert_eq!(Profile::from_id(&accented.id), Some(accented));
    }

    #[test]
    fn what_is_not_a_profile_name_is_refused() {
        assert_eq!(Profile::from_name(""), None);
        assert_eq!(Profile::from_name("   "), None);
        assert_eq!(Profile::from_name("two\nlines"), None);
        assert_eq!(Profile::from_name(&"x".repeat(41)), None);
        assert!(Profile::from_name(&"x".repeat(40)).is_some());
        // Not hex, odd length, not UTF-8, a control character, or not canonical.
        for id in ["", "XYZ1", "416", "FF", "0A", "2041686D6164", "../.."] {
            assert_eq!(Profile::from_id(id), None, "{id}");
        }
    }

    #[test]
    fn a_selected_profile_line_gives_its_name() {
        let line = |name: &str| selected_in(&format!("New profile selected: '{name}'"));
        assert_eq!(line("Ahmad").unwrap().name, "Ahmad");
        assert_eq!(line("O'Brien").unwrap().name, "O'Brien");
        assert_eq!(line(""), None);
        assert_eq!(selected_in("Set profile finished: 'Ahmad'"), None);
        assert_eq!(selected_in("New profile selected: Ahmad"), None);
    }

    #[test]
    fn folders_are_listed_by_name_without_repeats() {
        let base = std::env::temp_dir().join(format!("cabpilot-profiles-{}", std::process::id()));
        let (a, b) = (base.join("a"), base.join("b"));
        for dir in [
            a.join("4661697A"),
            a.join("41686D6164"),
            a.join("not-a-profile"),
            b.join("41686d6164"),
            b.join("5A6F"),
        ] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(a.join("5A6F61"), b"a file, not a folder").unwrap();
        // Ahmad has a file in both places; the newer one is the profile's.
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for (file, time) in [
            (a.join("41686D6164/profile.sii"), old),
            (
                b.join("41686d6164/profile.sii"),
                std::time::SystemTime::now(),
            ),
        ] {
            let f = fs::File::create(&file).unwrap();
            f.set_modified(time).unwrap();
        }
        let found = find_profiles(&[a, b.clone(), base.join("missing")]);
        let names: Vec<&str> = found.iter().map(|f| f.profile.name.as_str()).collect();
        assert_eq!(names, ["Ahmad", "Faiz", "Zo"]);
        assert_eq!(
            found[0].file.as_deref(),
            Some(b.join("41686d6164/profile.sii").as_path())
        );
        assert!(found[1].file.is_none() && found[2].file.is_none());
        let _ = fs::remove_dir_all(base);
    }
}
