//! Offline map inputs from a game installation and a profile.

use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use scs_archive::Limits;

use crate::active_map::{
    ActiveMap, MapArchive, REQUIRED_BASE, archive_path, folder_carries_map_data, folder_path,
    profile_mod,
};
use crate::{Profile, ProfileFile, Resolution, resolve_mods, valid_subdir, workshop_folder};

const EXTRA_BASE: &[&str] = &[
    "base_cfg.scs",
    "base_share.scs",
    "base_vehicle.scs",
    "core.scs",
    "effect.scs",
    "locale.scs",
];

/// The installed base and DLC packs. This describes files on disk; only the
/// live resolver can tell whether the running game used that same set.
#[derive(Debug)]
pub struct InstalledGame {
    dir: PathBuf,
    version: String,
    archives: Vec<MapArchive>,
    dlcs: BTreeSet<String>,
}

impl InstalledGame {
    pub fn open(dir: &Path) -> Result<Self, String> {
        let dir = fs::canonicalize(dir).map_err(|e| format!("game folder unavailable: {e}"))?;
        let mut archives = Vec::new();
        let mut dlcs = BTreeSet::new();
        for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            let dlc = name.strip_suffix(".scs").filter(|stem| is_dlc(stem));
            if dlc.is_none() && !REQUIRED_BASE.contains(&name) && !EXTRA_BASE.contains(&name) {
                continue;
            }
            let path = archive_path(&entry.path()).map_err(|why| format!("{name}: {why}"))?;
            if path.parent() != Some(dir.as_path())
                || path.file_name() != Some(file_name.as_os_str())
            {
                return Err(format!("{name}: archive does not match the installation"));
            }
            if let Some(dlc) = dlc {
                dlcs.insert(dlc.to_owned());
            }
            archives.push(MapArchive { path, subdir: None });
        }
        for required in REQUIRED_BASE {
            if !archives
                .iter()
                .any(|archive| archive.path.ends_with(required))
            {
                return Err(format!("the game folder is missing {required}"));
            }
        }
        archives.sort_by(|a, b| a.path.cmp(&b.path));
        let version = read_version(&dir)?;
        Ok(Self {
            dir,
            version,
            archives,
            dlcs,
        })
    }

    /// The profile supplies its own module and mod order, independent of any
    /// game session. DLC-aware ZIP mods use the parts for the installed DLCs.
    /// A mod that is not installed is left out and named in `missing_mods`: the
    /// game cannot load it either. Any other fault of a mod is an error.
    pub fn plan(
        &self,
        user_dir: &Path,
        profile: &Profile,
        file: &ProfileFile,
    ) -> Result<ActiveMap, String> {
        let module = file
            .map_module
            .clone()
            .ok_or("the profile does not say which map it plays")?;
        let local = user_dir.join("mod");
        let workshop = workshop_folder(&self.dir).unwrap_or_else(|| self.dir.join("no-workshop"));
        let mods = file
            .active_mods
            .iter()
            .map(|m| {
                profile_mod(&m.name).ok_or_else(|| format!("the mod {} has a bad name", m.name))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut archives = self.archives.clone();
        let mut seen = HashSet::new();
        let mut folder_mods = Vec::new();
        let mut missing_mods = Vec::new();
        let resolved = resolve_mods(&mods, Some(&self.version), &local, &workshop);
        for (listed, m) in file.active_mods.iter().zip(resolved) {
            let name: String = m.active.name.chars().take(80).collect();
            let failed = |why: &str| format!("the mod {name} cannot be used: {why}");
            match m.resolution {
                Resolution::File(path) => {
                    let path = archive_path(&path).map_err(|why| failed(&why))?;
                    if !seen.insert(path.clone()) || self.archives.iter().any(|a| a.path == path) {
                        return Err(format!("the mod {name} is listed twice"));
                    }
                    match self.zip_parts(&path).map_err(|why| failed(&why))? {
                        None => archives.push(MapArchive { path, subdir: None }),
                        Some(parts) => {
                            archives.extend(parts.into_iter().map(|subdir| MapArchive {
                                path: path.clone(),
                                subdir: Some(subdir),
                            }))
                        }
                    }
                }
                Resolution::Folder(dir) => {
                    if self.check_folder(&dir).map_err(|why| failed(&why))? {
                        let path = folder_path(&dir).map_err(|why| failed(&why))?;
                        if !seen.insert(path.clone()) {
                            return Err(format!("the mod {name} is listed twice"));
                        }
                        archives.push(MapArchive { path, subdir: None });
                    } else {
                        folder_mods.push(dir);
                    }
                }
                Resolution::Missing(_) => missing_mods.push(listed.shown()),
                Resolution::Unresolved(why) => return Err(failed(&why)),
            }
        }
        Ok(ActiveMap {
            game_dir: self.dir.clone(),
            version: self.version.clone(),
            module,
            archives,
            folder_mods,
            missing_mods,
            profile: Some(profile.clone()),
            base_count: self.archives.len(),
            session: None,
            start_ns: None,
        })
    }

    fn part_enabled(&self, name: &str) -> bool {
        name == "base" || self.dlcs.contains(name)
    }

    /// Whether an unpacked mod is to be mounted. DLC parts that would mount
    /// only for some installations are read from a ZIP, not from a folder.
    fn check_folder(&self, dir: &Path) -> Result<bool, String> {
        const PARTS: &str = "DLC parts in an unpacked mod are not supported";
        let carries = folder_carries_map_data(dir)?;
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if is_part(name)
                && entry.path().is_dir()
                && (carries || (self.part_enabled(name) && folder_carries_map_data(&entry.path())?))
            {
                return Err(PARTS.into());
            }
            if name
                .strip_suffix(".zip")
                .is_some_and(|part| self.part_enabled(part))
            {
                return Err("nested DLC ZIP parts are not supported".into());
            }
        }
        Ok(carries)
    }

    /// `None` means an ordinary archive. For a DLC-aware ZIP, only the
    /// eligible root parts mount, even if no parts apply to this installation.
    fn zip_parts(&self, path: &Path) -> Result<Option<BTreeSet<String>>, String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let mut magic = [0; 4];
        file.read_exact(&mut magic).map_err(|e| e.to_string())?;
        match &magic {
            b"SCS#" => return Ok(None),
            b"PK\x03\x04" | b"PK\x05\x06" => (),
            _ => return Err("not a supported SCS or ZIP archive".into()),
        }
        file.rewind().map_err(|e| e.to_string())?;
        // Only examine the central directory here. Archive contents are read
        // by the map-build process.
        let zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        if zip.len() > Limits::default().max_entries as usize {
            return Err("ZIP entry count exceeds the archive limit".into());
        }
        let mut conditional = false;
        let mut parts = BTreeSet::new();
        for name in zip.file_names().filter_map(|name| name.ok()) {
            let name = name.trim_start_matches(['/', '\\']);
            if let Some((part, _)) = name.split_once(['/', '\\']) {
                if is_part(part) {
                    conditional = true;
                    if self.part_enabled(part) {
                        parts.insert(part.to_owned());
                    }
                }
            } else if let Some(part) = name.strip_suffix(".zip").filter(|part| is_part(part)) {
                conditional = true;
                if self.part_enabled(part) {
                    return Err("nested DLC ZIP parts are not supported".into());
                }
            }
        }
        Ok(conditional.then_some(parts))
    }
}

fn is_dlc(name: &str) -> bool {
    name.strip_prefix("dlc_")
        .is_some_and(|suffix| !suffix.is_empty())
        && valid_subdir(name)
}

fn is_part(name: &str) -> bool {
    name == "base" || is_dlc(name)
}

fn read_version(dir: &Path) -> Result<String, String> {
    let limits = Limits {
        max_entries: 64,
        max_table_bytes: 64 * 1024,
        max_entry_bytes: 64 * 1024,
        ..Limits::default()
    };
    let error = |e| format!("cannot read the game version from version.scs: {e}");
    let mut archive = scs_archive::open(&dir.join("version.scs"), limits).map_err(error)?;
    let bytes = archive.read("version.sii").map_err(error)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "version.sii is not UTF-8")?;
    let version = text
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.trim() == "version")
        .and_then(|(_, value)| value.trim().strip_prefix('"')?.strip_suffix('"'))
        .filter(|version| {
            version.split('.').all(|part| part.parse::<u32>().is_ok()) && version.contains('.')
        })
        .ok_or("version.sii does not name a game version")?;
    Ok(version.to_owned())
}
