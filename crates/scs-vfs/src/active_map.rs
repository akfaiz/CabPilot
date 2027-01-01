//! Conservative identity of a profile's planned inputs or a completed live load.
//! Unlike a package ID, this does not include the renderer, bounds or zoom.
//! The builder and live resolver use the same identity for matching inputs.
//!
//! [`ActiveMap::source_id`] opens the mods to leave out those that change nothing on the
//! map, so only the map-build process calls it. Everyone else has the metadata alone, as
//! [`ActiveMap::loaded_id`], and asks that process which map it stands for.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use scs_archive::{Limits, scan_folder};

use crate::logged_path::logged_path;
use crate::map_data::carries_map_data;
use crate::profile::selected_in;
use crate::subdir::SubdirView;
use crate::{
    ActiveMod, Game, ModSource, Profile, Resolution, parse_game_log, resolve_mods, workshop_folder,
};

const MAX_LOG_BYTES: u64 = 32 * 1024 * 1024;
pub(crate) const REQUIRED_BASE: [&str; 3] = ["base.scs", "base_map.scs", "def.scs"];

/// The inputs to a profile map, planned from disk or observed in a live load.
/// Paths stay on the PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveMap {
    pub game_dir: PathBuf,
    pub version: String,
    pub module: String,
    /// Base archives in our VFS's deterministic order, followed by mods in
    /// the observed mount order. Only archives mounted by the game are used.
    /// A mod the game mounted by subdirectory appears once per subdirectory,
    /// and an unpacked mod that carries map data is here as its folder.
    pub archives: Vec<MapArchive>,
    /// Active mods that are unpacked folders without map data (see
    /// [`folder_carries_map_data`]). None is mounted and none is part of the
    /// source identity.
    pub folder_mods: Vec<PathBuf>,
    /// Active mods that are not installed, by the name to show. The game loads
    /// nothing for them, so they are not part of the source identity.
    pub missing_mods: Vec<String>,
    /// Active Workshop mods that have no package for this version of the game,
    /// by the name to show. They are left out like the missing ones; whether the
    /// game loads one of their other packages is not known.
    pub outdated_mods: Vec<String>,
    /// Planned mods whose archive this reader cannot open, by the name to show.
    /// The game may well load them, so they are among `archives` and in the
    /// source identity. Always empty for a live load, which opens no archive.
    pub unreadable_mods: Vec<String>,
    /// The profile that was selected when the game listed these mods, if the
    /// log says. Not part of the source identity: two profiles with the same
    /// mods load the same map.
    pub profile: Option<Profile>,
    pub base_count: usize,
    /// IPC generation marker emitted by the plugin. A log without it can
    /// describe an offline build, never prove a live match.
    pub session: Option<String>,
    /// Approximate game start from the publisher's timestamp and log elapsed
    /// time. Refuse archive modifications since startup on the live path.
    pub(crate) start_ns: Option<u64>,
}

/// One archive mount of the map; its path is a file, or the folder of an unpacked mod. `subdir` is set when the game mounted only
/// that folder of the archive, which then serves as the root of the mount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapArchive {
    pub path: PathBuf,
    pub subdir: Option<String>,
    /// What to call the mod to a person; `None` for an archive of the game. Not
    /// part of the source identity.
    pub mod_name: Option<String>,
}

/// A mod's mount in the log: the archive and, for a mount by subdirectory, the
/// folders in the order the game mounted them.
struct ModMount<'a> {
    path: &'a str,
    subdirs: Vec<&'a str>,
}

/// Read a bounded, complete log snapshot. A concurrent write invalidates this
/// attempt; the caller may retry on its next poll.
pub fn read_log(path: &Path) -> io::Result<String> {
    let mut file = fs::File::open(path)?;
    let before = file.metadata()?;
    if before.len() > MAX_LOG_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "game log too large",
        ));
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_LOG_BYTES + 1)
        .read_to_end(&mut bytes)?;
    let after = fs::metadata(path)?;
    if bytes.len() as u64 != before.len()
        || after.len() != before.len()
        || after.modified()? != before.modified()?
        || !bytes.ends_with(b"\n")
    {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "game log changed while reading",
        ));
    }
    // Mod display names sometimes contain non-UTF-8 characters. A lossy path
    // cannot pass the subsequent existence and canonical path checks.
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[derive(Default)]
struct Evidence<'a> {
    base: Vec<&'a str>,
    mods: Vec<ModMount<'a>>,
    /// `requested subdirectory` records (archive file name, folder) that no
    /// device mount has claimed yet.
    pending: Vec<(&'a str, &'a str)>,
    count: Option<usize>,
    /// The latest profile the game selected, and the one it had selected when
    /// it listed the active mods (which is the one those mods belong to).
    selected: Option<Profile>,
    profile: Option<Profile>,
    module: Option<&'a str>,
    loaded: bool,
    session: Option<&'a str>,
    start_ns: Option<u64>,
    ambiguous: bool,
}

fn elapsed_ns(line: &str) -> Option<u64> {
    let time = line.split_once(" : ")?.0;
    let (h, rest) = time.split_once(':')?;
    let (m, rest) = rest.split_once(':')?;
    let (s, ms) = rest.split_once('.')?;
    if ms.len() != 3 {
        return None;
    }
    h.parse::<u64>()
        .ok()?
        .checked_mul(3600)?
        .checked_add(m.parse::<u64>().ok()?.checked_mul(60)?)?
        .checked_add(s.parse::<u64>().ok()?)?
        .checked_mul(1_000_000_000)?
        .checked_add(ms.parse::<u64>().ok()?.checked_mul(1_000_000)?)
}

fn module_name(path: &str) -> Option<&str> {
    let name = path.strip_prefix("/map/")?.strip_suffix(".mbd")?;
    (!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then_some(name)
}

/// `[zipfs] NAME: Created, requested subdirectory: DIR, N entries (M entries in
/// requested subdirectory)` gives the archive's file name and the folder.
fn zipfs_subdirectory(message: &str) -> Option<(&str, &str)> {
    let rest = message.strip_prefix("[zipfs] ")?;
    let (name, rest) = rest.split_once(": Created, requested subdirectory: ")?;
    let (subdir, tail) = rest.split_once(", ")?;
    let (entries, _) = tail.split_once(" entries")?;
    entries.parse::<u64>().ok()?;
    (!name.is_empty() && crate::subdir::valid_subdir(subdir)).then_some((name, subdir))
}

fn parse_evidence(text: &str) -> Evidence<'_> {
    let mut e = Evidence::default();
    for line in text.lines() {
        let message = line.split_once(" : ").map_or(line, |(_, msg)| msg);
        if message.starts_with("log created on :") {
            e = Evidence::default();
        } else if let Some(id) = message.strip_prefix("[CabPilot] session ") {
            // A new publisher invalidates any previously completed map load.
            e.session = Some(id);
            e.start_ns = u64::from_str_radix(id, 16)
                .ok()
                .zip(elapsed_ns(line))
                .and_then(|(ns, elapsed)| ns.checked_sub(elapsed));
            e.loaded = false;
            e.count = None;
            e.mods.clear();
            e.pending.clear();
            e.module = None;
        } else if let Some(count) = message
            .strip_prefix("[mods] Active ")
            .and_then(|s| s.split_once(" mods ("))
            .and_then(|(n, _)| n.parse::<usize>().ok())
        {
            e.count = Some(count);
            e.profile = e.selected.clone();
            e.mods.clear();
            e.pending.clear();
            e.module = None;
            e.loaded = false;
            e.ambiguous = false;
        } else if let Some((path, pool)) = message
            .strip_prefix("[fs] device ")
            .and_then(|s| s.split_once(" mounted to "))
        {
            match pool {
                "core pool." | "scs pool." => {
                    if e.loaded {
                        e.loaded = false;
                    }
                    e.base.push(path);
                }
                "mod pool." => {
                    if e.loaded {
                        e.loaded = false;
                    }
                    let name = path.rsplit('/').next().unwrap_or(path);
                    let claimed = e.pending.iter().position(|(n, _)| *n == name);
                    let known = e.mods.iter().position(|m| m.path == path);
                    match (claimed, known) {
                        // A mount by subdirectory: the folders were announced
                        // by `[zipfs]` lines, in the order of their mounts.
                        (Some(i), found) => {
                            let (_, subdir) = e.pending.remove(i);
                            match found {
                                Some(k) if !e.mods[k].subdirs.is_empty() => {
                                    e.mods[k].subdirs.push(subdir);
                                }
                                // The same archive mounted whole and by folder.
                                Some(_) => e.ambiguous = true,
                                None => e.mods.push(ModMount {
                                    path,
                                    subdirs: vec![subdir],
                                }),
                            }
                        }
                        // A repeated whole mount is not understood.
                        (None, Some(_)) => e.ambiguous = true,
                        (None, None) => e.mods.push(ModMount {
                            path,
                            subdirs: Vec::new(),
                        }),
                    }
                }
                _ => {}
            }
        } else if message.starts_with("New profile selected: ") {
            e.selected = selected_in(message);
        } else if let Some(path) = message
            .strip_prefix("Map '")
            .and_then(|s| s.split_once("' loading started"))
        {
            e.module = module_name(path.0);
            e.loaded = false;
        } else if message == "Map loaded" {
            e.loaded = e.module.is_some();
        } else if message.starts_with("[mods] Active local mod ")
            || message.starts_with("[mods] Active workshop mod ID ")
        {
            if e.loaded {
                e.loaded = false;
            }
        } else if message.starts_with("[zipfs]")
            && message.contains("requested subdirectory:")
            && e.count.is_some()
        {
            match zipfs_subdirectory(message) {
                Some(request) => e.pending.push(request),
                None => e.ambiguous = true,
            }
        } else if message.starts_with("Map unloaded")
            || message.starts_with("[fs] device ") && message.contains("unmounted")
        {
            e.loaded = false;
            e.count = None;
        }
    }
    e
}

/// The game folder and its base archives, as the log's mounts name them.
fn base_archives(
    mounts: &[&str],
    log_path: &Path,
    game_dir: Option<&Path>,
) -> Result<(PathBuf, Vec<MapArchive>), String> {
    let mounts: Vec<PathBuf> = mounts.iter().map(|p| logged_path(p, log_path)).collect();
    // The base/core list must include the three map-bearing base archives.
    for required in REQUIRED_BASE {
        if !mounts
            .iter()
            .any(|p| p.file_name().is_some_and(|n| n == required))
        {
            return Err("incomplete base archive mounts".into());
        }
    }
    let inferred = mounts
        .iter()
        .find(|p| p.file_name().is_some_and(|n| n == "base_map.scs"))
        .and_then(|p| p.parent())
        .ok_or("missing base map archive")?;
    let game_dir =
        fs::canonicalize(game_dir.unwrap_or(inferred)).map_err(|_| "game folder unavailable")?;
    let mut base = Vec::new();
    for path in &mounts {
        let path = archive_path(path)?;
        if path.parent() != Some(game_dir.as_path()) || base.contains(&path) {
            return Err("base archive mount does not match the installation".into());
        }
        base.push(path);
    }
    base.sort();
    let archives = base
        .into_iter()
        .map(|path| MapArchive {
            path,
            subdir: None,
            mod_name: None,
        })
        .collect();
    Ok((game_dir, archives))
}

/// The mod an entry of a profile's `active_mods[]` names: a Workshop package
/// `mod_workshop_package.<16 hex digits>` is the Workshop item with that number,
/// anything else is a file in the user's `mod` folder.
pub(crate) fn profile_mod(name: &str) -> Option<ActiveMod> {
    let (source, id) = match name.strip_prefix("mod_workshop_package.") {
        Some(hex) => (
            ModSource::Workshop,
            u64::from_str_radix(hex, 16).ok()?.to_string(),
        ),
        None => (ModSource::Local, name.to_owned()),
    };
    Some(ActiveMod {
        source,
        id,
        name: name.to_owned(),
        version: String::new(),
        author: String::new(),
    })
}

/// Reconcile the completed load with the active mod list and actual files.
/// `game_dir` is an optional explicit installation; otherwise infer it only
/// from the logged `base_map.scs` mount. An unmounted installed DLC is not used.
pub fn active_map(
    text: &str,
    log_path: &Path,
    game_dir: Option<&Path>,
) -> Result<ActiveMap, String> {
    let e = parse_evidence(text);
    let log = parse_game_log(text);
    if !e.loaded || e.count != Some(log.mods.len()) || e.module.is_none() {
        return Err("no complete map load and active mod list in game log".into());
    }
    const MOUNTS: &str = "mod mounts include repeated, missing or extra archives";
    if e.ambiguous || !e.pending.is_empty() {
        return Err(MOUNTS.into());
    }
    let version = log.game_version.ok_or("missing game version")?;
    let (game_dir, mut archives) = base_archives(&e.base, log_path, game_dir)?;
    let base_count = archives.len();
    let local = log_path
        .parent()
        .ok_or("game log has no parent")?
        .join("mod");
    let workshop =
        workshop_folder(game_dir.as_path()).unwrap_or_else(|| game_dir.join("no-workshop"));
    // A mod with no file for this game has no mount. Every other one has exactly
    // one, so a mod that was deleted after the game mounted it is still refused,
    // and so is an outdated one that the game mounted all the same.
    let (absent, resolved): (Vec<_>, Vec<_>) =
        resolve_mods(&log.mods, Some(&version), &local, &workshop)
            .into_iter()
            .partition(|m| m.resolution.has_no_file());
    if e.mods.len() != resolved.len() {
        return Err(MOUNTS.into());
    }
    let (missing, outdated): (Vec<_>, Vec<_>) = absent
        .iter()
        .partition(|m| matches!(m.resolution, Resolution::Missing(_)));
    let names = |mods: Vec<&crate::ResolvedMod>| -> Vec<String> {
        mods.iter().map(|m| shown_name(&m.active)).collect()
    };
    let mut folder_mods = Vec::new();
    for (m, logged) in resolved.iter().zip(e.mods) {
        let mounted = logged_path(logged.path, log_path);
        let mod_name = Some(shown_name(&m.active));
        let path = match &m.resolution {
            Resolution::File(path) => path,
            // An unpacked mod is mounted only if it can change what the map
            // builder reads; a sound pack, say, is just named.
            Resolution::Folder(dir) => {
                let same = fs::canonicalize(dir).ok() == fs::canonicalize(&mounted).ok();
                if !logged.subdirs.is_empty() || !same {
                    return Err("mod order or resolved folder differs from the game log".into());
                }
                if folder_carries_map_data(dir)? {
                    let path = folder_path(dir)?;
                    if archives.iter().any(|a| a.path == path) {
                        return Err("mod order or resolved folder differs from the game log".into());
                    }
                    archives.push(MapArchive {
                        path,
                        subdir: None,
                        mod_name,
                    });
                } else {
                    folder_mods.push(dir.clone());
                }
                continue;
            }
            Resolution::Missing(_) | Resolution::Outdated(_) | Resolution::Unresolved(_) => {
                return Err("an active mod is not a supported archive".into());
            }
        };
        let path = archive_path(path)?;
        if path != archive_path(&mounted)? || archives.iter().any(|a| a.path == path) {
            return Err("mod order or resolved archive differs from the game log".into());
        }
        if logged.subdirs.is_empty() {
            archives.push(MapArchive {
                path,
                subdir: None,
                mod_name,
            });
        } else {
            for subdir in logged.subdirs {
                archives.push(MapArchive {
                    path: path.clone(),
                    subdir: Some(subdir.to_owned()),
                    mod_name: mod_name.clone(),
                });
            }
        }
    }
    Ok(ActiveMap {
        game_dir,
        version,
        module: e.module.unwrap().to_owned(),
        archives,
        folder_mods,
        missing_mods: names(missing),
        outdated_mods: names(outdated),
        unreadable_mods: Vec::new(),
        profile: e.profile,
        base_count,
        session: e.session.map(str::to_owned),
        start_ns: e.start_ns,
    })
}

/// Whether an unpacked mod has any of what the map is built from: a `map`,
/// `def/world` or `prefab*` folder at its top. A mod without them (sounds,
/// trucks, weather) cannot change the tiles. A folder that cannot be inspected,
/// or is not a plain folder, is refused.
pub(crate) fn folder_carries_map_data(dir: &Path) -> Result<bool, String> {
    const UNREADABLE: &str = "an unpacked mod cannot be inspected";
    if !fs::symlink_metadata(dir).map_err(|_| UNREADABLE)?.is_dir() {
        return Err(UNREADABLE.into());
    }
    for entry in fs::read_dir(dir).map_err(|_| UNREADABLE)? {
        let entry = entry.map_err(|_| UNREADABLE)?;
        let name = entry.file_name();
        let name = name.to_str().ok_or(UNREADABLE)?.to_ascii_lowercase();
        if name == "map" || name.starts_with("prefab") {
            return Ok(true);
        }
        if name == "def" {
            for inner in fs::read_dir(entry.path()).map_err(|_| UNREADABLE)? {
                let inner = inner.map_err(|_| UNREADABLE)?.file_name();
                if inner
                    .to_str()
                    .ok_or(UNREADABLE)?
                    .eq_ignore_ascii_case("world")
                {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

/// Why the live map identity is missing, in terms a person can act on. Found
/// by [`diagnose`] only after the identity has failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityIssue {
    /// The log has no session line of the CabPilot plugin.
    PluginMissing,
    /// The log belongs to another run of the game than the live session.
    OtherSession,
    /// The log shows no finished map load.
    NoMapLoaded,
    /// An active mod is missing, or in a form the identity cannot use.
    UnsupportedMod { name: String, reason: String },
    /// A game or mod file changed after the game started.
    FilesChanged,
    /// Anything else; the text is the technical reason.
    Other(String),
}

/// `None` if the live identity of `session` can be made; otherwise the reason
/// it cannot. Reads the mod folders, so call it from a worker, not a UI thread.
pub fn diagnose(text: &str, log_path: &Path, session: &str) -> Option<IdentityIssue> {
    let e = parse_evidence(text);
    if e.session.is_none() {
        return Some(IdentityIssue::PluginMissing);
    }
    if e.session != Some(session) {
        return Some(IdentityIssue::OtherSession);
    }
    let log = parse_game_log(text);
    if !e.loaded || e.module.is_none() || e.count != Some(log.mods.len()) {
        return Some(IdentityIssue::NoMapLoaded);
    }
    match active_map(text, log_path, None) {
        Err(reason) => Some(mod_issue(&e, &log, log_path).unwrap_or(IdentityIssue::Other(reason))),
        Ok(active) => match active.live_loaded_id(session) {
            Ok(_) => None,
            Err(reason) if reason.contains("changed since") => Some(IdentityIssue::FilesChanged),
            Err(reason) => Some(IdentityIssue::Other(reason)),
        },
    }
}

/// What to call an active mod to a person, cut to 80 characters.
fn shown_name(active: &ActiveMod) -> String {
    let name = if active.name.is_empty() {
        &active.id
    } else {
        &active.name
    };
    name.chars().take(80).collect()
}

/// The first active mod that cannot be identified, if that is the problem.
fn mod_issue(e: &Evidence<'_>, log: &crate::GameLog, log_path: &Path) -> Option<IdentityIssue> {
    let game_dir = e
        .base
        .iter()
        .map(|p| logged_path(p, log_path))
        .find(|p| p.file_name().is_some_and(|n| n == "base_map.scs"))?;
    let game_dir = game_dir.parent()?;
    let local = log_path.parent()?.join("mod");
    let workshop = workshop_folder(game_dir).unwrap_or_else(|| game_dir.join("no-workshop"));
    let resolved = resolve_mods(&log.mods, log.game_version.as_deref(), &local, &workshop);
    let absent = resolved.iter().filter(|m| m.resolution.has_no_file());
    // Mods with no file for this game are no problem, unless the game mounted one of them.
    let absent_mounted = e.mods.len() + absent.count() != resolved.len();
    for m in resolved {
        let name = shown_name(&m.active);
        match &m.resolution {
            Resolution::File(_) => {}
            Resolution::Missing(_) | Resolution::Outdated(_) if !absent_mounted => {}
            Resolution::Missing(reason)
            | Resolution::Outdated(reason)
            | Resolution::Unresolved(reason) => {
                return Some(IdentityIssue::UnsupportedMod {
                    name,
                    reason: reason.clone(),
                });
            }
            Resolution::Folder(dir) => {
                if let Err(reason) = folder_carries_map_data(dir) {
                    return Some(IdentityIssue::UnsupportedMod { name, reason });
                }
            }
        }
    }
    None
}

/// The folder of an unpacked mod that is to be mounted.
pub(crate) fn folder_path(dir: &Path) -> Result<PathBuf, String> {
    let path = fs::canonicalize(dir).map_err(|_| "an unpacked mod cannot be inspected")?;
    if !path.is_dir() {
        return Err("an unpacked mod cannot be inspected".into());
    }
    Ok(path)
}

/// Nanoseconds since the epoch of a change that is no later than `cutoff`.
fn unchanged_time(modified: Option<SystemTime>, cutoff: Option<u128>) -> Result<u128, String> {
    let time = modified
        .ok_or("archive modification time unavailable")?
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "archive timestamp predates epoch")?
        .as_nanos();
    if cutoff.is_some_and(|c| time > c) {
        return Err("archive changed since game startup".into());
    }
    Ok(time)
}

pub(crate) fn archive_path(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("scs") || e.eq_ignore_ascii_case("zip"))
    {
        return Err("not a supported archive path".into());
    }
    let path = fs::canonicalize(path).map_err(|_| "archive unavailable")?;
    if !path.is_file() {
        return Err("archive is not a file".into());
    }
    Ok(path)
}

/// An archive as it was when it was looked into: its path, the part of it that is mounted, size and time.
type Looked = (PathBuf, Option<String>, u64, Option<SystemTime>);

/// Whether a mod's archive, or the part of it that is mounted, carries map data. The answers are
/// kept while the process runs, since profiles share most of their mods.
fn archive_carries_map_data(archive: &MapArchive) -> Result<bool, String> {
    static KNOWN: Mutex<BTreeMap<Looked, bool>> = Mutex::new(BTreeMap::new());
    let meta = fs::metadata(&archive.path).map_err(|_| "archive unavailable")?;
    let looked = (
        archive.path.clone(),
        archive.subdir.clone(),
        meta.len(),
        meta.modified().ok(),
    );
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(carries) = known().get(&looked) {
        return Ok(*carries);
    }
    let carries = look_for_map_data(archive)?;
    known().insert(looked, carries);
    Ok(carries)
}

fn look_for_map_data(archive: &MapArchive) -> Result<bool, String> {
    let opened = scs_archive::open(&archive.path, Limits::default()).and_then(|opened| {
        Ok(match &archive.subdir {
            Some(subdir) => Box::new(SubdirView::new(opened, subdir)?),
            None => opened,
        })
    });
    match opened {
        Ok(mut opened) => Ok(carries_map_data(opened.as_mut())),
        Err(e) if e.is_of_the_file() => Ok(true),
        Err(e) => Err(format!("a mod cannot be opened: {e}")),
    }
}

impl ActiveMap {
    /// The game whose installation these inputs come from.
    #[must_use]
    pub fn game(&self) -> Game {
        Game::of_installation(&self.game_dir)
    }

    /// Mods mounted, counting an archive mounted by several subdirectories once.
    pub fn mod_count(&self) -> usize {
        let mut paths: Vec<&Path> = self.archives[self.base_count..]
            .iter()
            .map(|a| a.path.as_path())
            .collect();
        paths.dedup();
        paths.len() + self.folder_mods.len()
    }

    /// The identity of the map: a fingerprint with length-framed fields of the
    /// game and of the mods that carry map data. Paths are never included; names,
    /// sizes and full mtime resolution are included, and for a mounted folder
    /// those of every file in it. This is a metadata identity, not a content
    /// digest. Build and live use exactly this method.
    ///
    /// It opens every mod, which is untrusted input: for the map-build process only.
    pub fn source_id(&self) -> Result<String, String> {
        let archives = self.map_archives()?;
        self.fingerprint(b"cabpilot-source-map-v2", &archives, None)
    }

    /// The identity of all that is loaded, whether it is part of the map or not.
    /// Two loads with the same one have the same [`source_id`](Self::source_id).
    /// It opens no archive.
    pub fn loaded_id(&self) -> Result<String, String> {
        self.loaded(None)
    }

    /// The [`loaded_id`](Self::loaded_id) of the running game. A live match must be
    /// for this exact IPC generation, and every archive must predate the game start.
    /// No marker for an old or partial log.
    pub fn live_loaded_id(&self, session: &str) -> Result<String, String> {
        if self.session.as_deref() != Some(session) {
            return Err("game log is from another session".into());
        }
        let start = self.start_ns.ok_or("game session timestamp unavailable")?;
        self.loaded(Some(u128::from(start)))
    }

    fn loaded(&self, cutoff: Option<u128>) -> Result<String, String> {
        let archives: Vec<_> = self.archives.iter().collect();
        self.fingerprint(b"cabpilot-loaded-v1", &archives, cutoff)
    }

    /// The archives the map depends on: all of the game's, and the mods that carry map
    /// data. A mod that cannot be opened may carry some.
    fn map_archives(&self) -> Result<Vec<&MapArchive>, String> {
        let (base, mods) = self.archives.split_at(self.base_count);
        let mut kept: Vec<&MapArchive> = base.iter().collect();
        for archive in mods {
            if archive.path.is_dir() || archive_carries_map_data(archive)? {
                kept.push(archive);
            }
        }
        Ok(kept)
    }

    /// The names to show of the mounted mods that are not part of the map, for a person
    /// who asks why. It opens every mod, as [`source_id`](Self::source_id) does.
    pub fn mods_without_map_data(&self) -> Result<Vec<&str>, String> {
        let on_the_map = self.map_archives()?;
        let mut names: Vec<&str> = (self.archives.iter())
            .filter(|archive| !on_the_map.iter().any(|kept| kept.path == archive.path))
            .filter_map(|archive| archive.mod_name.as_deref())
            .collect();
        names.dedup();
        Ok(names)
    }

    fn fingerprint(
        &self,
        kind: &[u8],
        archives: &[&MapArchive],
        cutoff: Option<u128>,
    ) -> Result<String, String> {
        let mut hash = blake3::Hasher::new();
        let mut part = |b: &[u8]| {
            hash.update(&(b.len() as u64).to_le_bytes());
            hash.update(b);
        };
        part(kind);
        part(self.game().code().as_bytes());
        part(self.version.as_bytes());
        part(self.module.as_bytes());
        part(&(self.base_count as u64).to_le_bytes());
        for archive in archives {
            let path = &archive.path;
            let meta = fs::metadata(path).map_err(|_| "archive unavailable")?;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("archive name is not UTF-8")?;
            if meta.is_dir() {
                let files = scan_folder(path, Limits::default())
                    .map_err(|e| format!("the unpacked mod {name} cannot be read: {e}"))?;
                part(name.as_bytes());
                // No file's length is this long, so a folder is never taken for an archive.
                part(b"folder");
                part(&(files.len() as u64).to_le_bytes());
                for file in files {
                    part(file.path.as_bytes());
                    part(&file.len.to_le_bytes());
                    part(&unchanged_time(file.modified, cutoff)?.to_le_bytes());
                }
                continue;
            }
            let time = unchanged_time(meta.modified().ok(), cutoff)?;
            if !meta.is_file() {
                return Err("archive is not a file".into());
            }
            part(name.as_bytes());
            part(&meta.len().to_le_bytes());
            part(&time.to_le_bytes());
            // The folder a mod was mounted by, empty for a whole archive.
            part(archive.subdir.as_deref().unwrap_or("").as_bytes());
        }
        Ok(format!("blake3:{}", hash.finalize().to_hex()))
    }
}
