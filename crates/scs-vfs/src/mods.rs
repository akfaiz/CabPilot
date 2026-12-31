//! Which mods the game had active, in the order it mounted them.
//!
//! The game writes `game.log.txt` in the user folder. Near the end of start-up
//! it lists the active mods (`[mods] Active local mod ...`, `Active workshop
//! mod ID ...`) and then mounts them one after the other in that order. The
//! log is plain text; what it describes is the **last game session**,
//! not necessarily the profile selected now.
//!
//! The log is untrusted text: a package name or workshop id is checked before
//! it is used as part of a path, and nothing is written to disk.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use crate::Game;

/// The most read of a Workshop item's `versions.sii`, which lists a few packages.
const MAX_VERSIONS_BYTES: u64 = 64 * 1024;

/// Where an active mod came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModSource {
    /// A file in the user's `mod` folder; the id is its package name.
    Local,
    /// A Steam Workshop item; the id is the decimal workshop id.
    Workshop,
}

/// One entry of the game's list of active mods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveMod {
    pub source: ModSource,
    /// Package name (local) or workshop id (workshop), as the log gives it.
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
}

/// What `game.log.txt` says about the last session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameLog {
    /// The game's pack-set version, for example `1.62.4.2`.
    pub game_version: Option<String>,
    /// Active mods in the order the game mounted them. Of several sessions in
    /// one file, the last list is the one kept.
    pub mods: Vec<ActiveMod>,
}

/// Reads the version and the active mods out of the text of `game.log.txt`.
/// Lines it does not know are ignored; nothing here can fail.
#[must_use]
pub fn parse_game_log(text: &str) -> GameLog {
    let mut log = GameLog::default();
    for line in text.lines() {
        if line.contains(" : log created on :") {
            log = GameLog::default();
        } else if let Some(rest) = after(line, "[ufs] Loaded pack set version ") {
            let version = rest.split_whitespace().next().unwrap_or("");
            if !version.is_empty() {
                log.game_version = Some(version.to_owned());
            }
        } else if after(line, "[mods] Active ").is_some_and(|r| r.contains(" mods (")) {
            // A new list begins: "[mods] Active 11 mods (local: 6, workshop: 5)".
            log.mods.clear();
        } else if let Some(rest) = after(line, "[mods] Active local mod ") {
            if let Some(m) = entry(ModSource::Local, rest) {
                log.mods.push(m);
            }
        } else if let Some(rest) = after(line, "[mods] Active workshop mod ID ")
            && let Some(m) = entry(ModSource::Workshop, rest)
        {
            log.mods.push(m);
        }
    }
    log
}

fn after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.split_once(marker).map(|(_, rest)| rest)
}

/// `ID (name: N, version: V, author: A)`.
fn entry(source: ModSource, rest: &str) -> Option<ActiveMod> {
    let (id, tail) = rest.split_once(" (name: ")?;
    let tail = tail.trim_end().strip_suffix(')')?;
    let (name, tail) = tail.split_once(", version: ")?;
    let (version, author) = tail.split_once(", author: ")?;
    Some(ActiveMod {
        source,
        id: id.trim().to_owned(),
        name: name.to_owned(),
        version: version.to_owned(),
        author: author.to_owned(),
    })
}

/// What became of one active mod when it was looked up on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolution {
    /// An archive file to mount (`.scs` or `.zip`).
    File(PathBuf),
    /// The mod is an unpacked folder, which is not mounted: only archives are.
    Folder(PathBuf),
    /// The mod is not installed: the folder it belongs in is there and holds nothing of its name, so the game cannot
    /// load it either. The text says what was looked for.
    Missing(String),
    /// The Workshop item is there and offers no package for this version of the game. The text says so.
    Outdated(String),
    /// Nothing usable was found; the text says why.
    Unresolved(String),
}

impl Resolution {
    /// Whether there is nothing on disk the game is known to mount for the mod.
    pub(crate) fn has_no_file(&self) -> bool {
        matches!(self, Self::Missing(_) | Self::Outdated(_))
    }
}

/// An active mod and what was found for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedMod {
    pub active: ActiveMod,
    pub resolution: Resolution,
}

/// The Steam Workshop folder that belongs to the game folder
/// `<library>/steamapps/common/<game>`:
/// `<library>/steamapps/workshop/content/<app id>`.
#[must_use]
pub fn workshop_folder(game_folder: &Path) -> Option<PathBuf> {
    let steamapps = game_folder.parent()?.parent()?;
    let app_id = Game::of_installation(game_folder).steam_app_id();
    (steamapps.file_name()? == "steamapps")
        .then(|| steamapps.join("workshop").join("content").join(app_id))
}

/// A name that may be used as one path component: no separators, no `..`, no
/// drive or stream marker, nothing empty.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':' | '\0') || c.is_control())
}

/// Whether `dir` can be looked into and has nothing called any of `names`. A folder that is not there, or an entry that
/// cannot be inspected, proves nothing.
fn holds_none(dir: &Path, names: &[&str]) -> bool {
    dir.is_dir()
        && names.iter().all(|name| {
            std::fs::symlink_metadata(dir.join(name))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
}

/// Finds each active mod on disk. `local_dir` is the user's `mod` folder and
/// `workshop_dir` the game's workshop content folder. `game_version` selects the
/// package of a workshop item that lists several.
#[must_use]
pub fn resolve_mods(
    mods: &[ActiveMod],
    game_version: Option<&str>,
    local_dir: &Path,
    workshop_dir: &Path,
) -> Vec<ResolvedMod> {
    mods.iter()
        .map(|active| {
            let resolution = match active.source {
                ModSource::Local => resolve_local(&active.id, local_dir),
                ModSource::Workshop => resolve_workshop(&active.id, game_version, workshop_dir),
            };
            ResolvedMod {
                active: active.clone(),
                resolution,
            }
        })
        .collect()
}

fn resolve_local(package: &str, dir: &Path) -> Resolution {
    if !safe_name(package) {
        return Resolution::Unresolved(format!("unusable package name {package:?}"));
    }
    for extension in ["scs", "zip"] {
        let path = dir.join(format!("{package}.{extension}"));
        if path.is_file() {
            return Resolution::File(path);
        }
    }
    let folder = dir.join(package);
    if folder.is_dir() {
        return Resolution::Folder(folder);
    }
    let (scs, zip) = (format!("{package}.scs"), format!("{package}.zip"));
    let why = format!("no {scs} or {zip} in the mod folder");
    if holds_none(dir, &[&scs, &zip, package]) {
        Resolution::Missing(why)
    } else {
        Resolution::Unresolved(why)
    }
}

fn resolve_workshop(id: &str, game_version: Option<&str>, workshop_dir: &Path) -> Resolution {
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Resolution::Unresolved(format!("unusable workshop id {id:?}"));
    }
    let item = workshop_dir.join(id);
    if !item.is_dir() {
        let why = format!("workshop item {id} is not downloaded");
        return if holds_none(workshop_dir, &[id]) {
            Resolution::Missing(why)
        } else {
            Resolution::Unresolved(why)
        };
    }
    let versions = read_bounded(&item.join("versions.sii")).unwrap_or_default();
    let packages = parse_versions(&versions);
    let Some(package) = packages
        .iter()
        .find(|p| !p.informational && p.fits(game_version))
    else {
        return Resolution::Outdated(format!(
            "workshop item {id} has no package for game version {}",
            game_version.unwrap_or("(unknown)")
        ));
    };
    if !safe_name(&package.name) {
        return Resolution::Unresolved(format!("unusable package name {:?}", package.name));
    }
    for extension in ["scs", "zip"] {
        let path = item.join(format!("{}.{extension}", package.name));
        if path.is_file() {
            return Resolution::File(path);
        }
    }
    let folder = item.join(&package.name);
    if folder.is_dir() {
        return Resolution::Folder(folder);
    }
    Resolution::Unresolved(format!(
        "workshop item {id}: package {} is missing",
        package.name
    ))
}

/// The text of the file at `path`, or `None` if it cannot be read, is not UTF-8 or is larger than
/// [`MAX_VERSIONS_BYTES`]: a mod's file never decides how much memory is used.
fn read_bounded(path: &Path) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_VERSIONS_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= MAX_VERSIONS_BYTES).then_some(text)
}

/// One `package_version_info` block of a workshop item's `versions.sii`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Package {
    name: String,
    /// Patterns such as `1.62.*`; none means the package fits every version.
    compatible: Vec<String>,
    informational: bool,
}

impl Package {
    fn fits(&self, game_version: Option<&str>) -> bool {
        if self.compatible.is_empty() {
            return true;
        }
        game_version.is_some_and(|v| self.compatible.iter().any(|p| version_matches(p, v)))
    }
}

fn parse_versions(text: &str) -> Vec<Package> {
    let mut packages = Vec::new();
    let mut current: Option<Package> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with("package_version_info") {
            packages.extend(current.take());
            current = Some(Package::default());
        } else if let Some(package) = current.as_mut()
            && let Some((key, value)) = line.split_once(':')
        {
            let value = value.trim().trim_matches('"');
            match key.trim() {
                "package_name" => value.clone_into(&mut package.name),
                "compatible_versions[]" => package.compatible.push(value.to_owned()),
                "informational" => package.informational = value != "false",
                _ => {}
            }
        }
    }
    packages.extend(current);
    packages.retain(|p| !p.name.is_empty());
    packages
}

/// `1.62.*` against `1.62.4.2`: dot-separated parts must be equal, and a `*`
/// part matches whatever is left.
fn version_matches(pattern: &str, version: &str) -> bool {
    let mut parts = version.split('.');
    for want in pattern.split('.') {
        if want == "*" {
            return true;
        }
        if parts.next() != Some(want) {
            return false;
        }
    }
    parts.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_oversized_versions_file_is_not_read() {
        let file = std::env::temp_dir().join(format!("cabpilot-versions-{}", std::process::id()));
        std::fs::write(&file, "x".repeat(MAX_VERSIONS_BYTES as usize)).unwrap();
        assert!(read_bounded(&file).is_some());
        std::fs::write(&file, "x".repeat(MAX_VERSIONS_BYTES as usize + 1)).unwrap();
        assert!(read_bounded(&file).is_none());
        let _ = std::fs::remove_file(&file);
    }
}
