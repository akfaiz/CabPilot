//! Conservative identity of the map inputs described by a completed game log.
//! Unlike a package ID, this does not include the renderer, bounds or zoom.
//! No archive payload is read here. The builder and live resolver use the same
//! ordered inputs, and neither may identify an incomplete or ambiguous mount.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::profile::selected_in;
use crate::{
    ActiveMod, ModSource, Profile, ProfileFile, Resolution, parse_game_log, resolve_mods,
    workshop_folder,
};

const MAX_LOG_BYTES: u64 = 32 * 1024 * 1024;

/// A complete map load described by the log. Paths stay on the PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveMap {
    pub game_dir: PathBuf,
    pub version: String,
    pub module: String,
    /// Base archives in our VFS's deterministic order, followed by mods in
    /// the observed mount order. Only archives mounted by the game are used.
    /// A mod the game mounted by subdirectory appears once per subdirectory.
    pub archives: Vec<MapArchive>,
    /// Active mods that are unpacked folders. None of them carries map data
    /// (see [`folder_has_no_map_data`]), so none is mounted; they only count
    /// toward the identity, so that adding or removing one is a different map.
    pub folder_mods: Vec<PathBuf>,
    /// The profile that was selected when the game listed these mods, if the
    /// log says. Not part of the source identity: two profiles with the same
    /// mods load the same map.
    pub profile: Option<Profile>,
    pub base_count: usize,
    /// IPC generation marker emitted by the plugin. Older logs lack it;
    /// they can describe an offline build, never prove a live match.
    pub session: Option<String>,
    /// Approximate game start from the publisher's timestamp and log elapsed
    /// time. Refuse archive modifications since startup on the live path.
    start_ns: Option<u64>,
}

/// One archive mount of the map. `subdir` is set when the game mounted only
/// that folder of the archive, which then serves as the root of the mount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapArchive {
    pub path: PathBuf,
    pub subdir: Option<String>,
}

/// A mod's mount in the log: the archive and, for a mount by subdirectory, the
/// folders in the order the game mounted them.
struct ModMount<'a> {
    path: &'a str,
    subdirs: Vec<&'a str>,
}

/// The game folder the log's base mounts name, if the log shows them.
#[must_use]
pub fn game_dir_in(text: &str) -> Option<PathBuf> {
    parse_evidence(text)
        .base
        .iter()
        .map(Path::new)
        .find(|p| p.file_name().is_some_and(|n| n == "base_map.scs"))
        .and_then(Path::parent)
        .map(Path::to_path_buf)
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
    game_dir: Option<&Path>,
) -> Result<(PathBuf, Vec<MapArchive>), String> {
    // The base/core list must include the three map-bearing base archives.
    for required in ["base.scs", "base_map.scs", "def.scs"] {
        if !mounts
            .iter()
            .any(|p| Path::new(p).file_name().is_some_and(|n| n == required))
        {
            return Err("incomplete base archive mounts".into());
        }
    }
    let inferred = mounts
        .iter()
        .map(Path::new)
        .find(|p| p.file_name().is_some_and(|n| n == "base_map.scs"))
        .and_then(Path::parent)
        .ok_or("missing base map archive")?;
    let game_dir =
        fs::canonicalize(game_dir.unwrap_or(inferred)).map_err(|_| "game folder unavailable")?;
    let mut base = Vec::new();
    for path in mounts {
        let path = archive_path(Path::new(path))?;
        if path.parent() != Some(game_dir.as_path()) || base.contains(&path) {
            return Err("base archive mount does not match the installation".into());
        }
        base.push(path);
    }
    base.sort();
    let archives = base
        .into_iter()
        .map(|path| MapArchive { path, subdir: None })
        .collect();
    Ok((game_dir, archives))
}

/// The mod an entry of a profile's `active_mods[]` names: a Workshop package
/// `mod_workshop_package.<16 hex digits>` is the Workshop item with that number,
/// anything else is a file in the user's `mod` folder.
fn profile_mod(name: &str) -> Option<ActiveMod> {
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

/// The map a profile plays, for a build: the **mods and the map
/// module come from the profile's own file** (`profile`), in its order; what
/// does not depend on the profile (the game folder, its base archives, the game
/// version) comes from the game's log, which any session of this installation
/// shows. How the game mounted a mod, whole or by subfolders, is taken from the
/// log if it mounted that archive; otherwise the archive is mounted whole.
///
/// It never proves a live match: it has no session, and the profile file can
/// have changed since the game started.
pub fn active_map_for_profile(
    text: &str,
    log_path: &Path,
    game_dir: Option<&Path>,
    profile: &Profile,
    file: &ProfileFile,
) -> Result<ActiveMap, String> {
    let e = parse_evidence(text);
    let version = parse_game_log(text)
        .game_version
        .ok_or("the game log shows no game version")?;
    let module = file
        .map_module
        .clone()
        .ok_or("the profile does not say which map it plays")?;
    let (game_dir, mut archives) = base_archives(&e.base, game_dir)?;
    let base_count = archives.len();
    let local = log_path
        .parent()
        .ok_or("game log has no parent")?
        .join("mod");
    let workshop =
        workshop_folder(game_dir.as_path()).unwrap_or_else(|| game_dir.join("no-workshop"));
    let mods: Vec<ActiveMod> = file
        .active_mods
        .iter()
        .map(|m| profile_mod(&m.name).ok_or_else(|| format!("the mod {} has a bad name", m.name)))
        .collect::<Result<_, _>>()?;
    let mut folder_mods = Vec::new();
    for m in resolve_mods(&mods, Some(&version), &local, &workshop) {
        let shown: String = m.active.name.chars().take(80).collect();
        let path = match m.resolution {
            Resolution::File(path) => path,
            Resolution::Folder(dir) => {
                folder_has_no_map_data(&dir)
                    .map_err(|reason| format!("the mod {shown}: {reason}"))?;
                folder_mods.push(dir);
                continue;
            }
            Resolution::Unresolved(reason) => {
                return Err(format!("the mod {shown} cannot be used: {reason}"));
            }
        };
        let path = archive_path(&path)?;
        if archives.iter().any(|a| a.path == path) {
            return Err(format!("the mod {shown} is listed twice"));
        }
        let subdirs = e
            .mods
            .iter()
            .find(|logged| archive_path(Path::new(logged.path)).ok().as_ref() == Some(&path))
            .map(|logged| logged.subdirs.clone())
            .unwrap_or_default();
        if subdirs.is_empty() {
            archives.push(MapArchive { path, subdir: None });
        } else {
            archives.extend(subdirs.into_iter().map(|subdir| MapArchive {
                path: path.clone(),
                subdir: Some(subdir.to_owned()),
            }));
        }
    }
    Ok(ActiveMap {
        game_dir,
        version,
        module,
        archives,
        folder_mods,
        profile: Some(profile.clone()),
        base_count,
        session: None,
        start_ns: None,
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
    if e.ambiguous || !e.pending.is_empty() || e.mods.len() != log.mods.len() {
        return Err("mod mounts include repeated, missing or extra archives".into());
    }
    let version = log.game_version.ok_or("missing game version")?;
    let (game_dir, mut archives) = base_archives(&e.base, game_dir)?;
    let base_count = archives.len();
    let local = log_path
        .parent()
        .ok_or("game log has no parent")?
        .join("mod");
    let workshop =
        workshop_folder(game_dir.as_path()).unwrap_or_else(|| game_dir.join("no-workshop"));
    let resolved = resolve_mods(&log.mods, Some(&version), &local, &workshop);
    let mut folder_mods = Vec::new();
    for (m, logged) in resolved.iter().zip(e.mods) {
        let path = match &m.resolution {
            Resolution::File(path) => path,
            // An unpacked mod (a Workshop sound pack, say) is accepted only
            // if it cannot change what the map builder reads.
            Resolution::Folder(dir) => {
                let same = fs::canonicalize(dir).ok() == fs::canonicalize(logged.path).ok();
                if !logged.subdirs.is_empty() || !same {
                    return Err("mod order or resolved folder differs from the game log".into());
                }
                folder_has_no_map_data(dir)?;
                folder_mods.push(dir.clone());
                continue;
            }
            Resolution::Unresolved(_) => {
                return Err("an active mod is not a supported archive".into());
            }
        };
        let path = archive_path(path)?;
        if path != archive_path(Path::new(logged.path))? || archives.iter().any(|a| a.path == path)
        {
            return Err("mod order or resolved archive differs from the game log".into());
        }
        if logged.subdirs.is_empty() {
            archives.push(MapArchive { path, subdir: None });
        } else {
            for subdir in logged.subdirs {
                archives.push(MapArchive {
                    path: path.clone(),
                    subdir: Some(subdir.to_owned()),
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
        profile: e.profile,
        base_count,
        session: e.session.map(str::to_owned),
        start_ns: e.start_ns,
    })
}

const MOD_HAS_MAP_DATA: &str = "an unpacked mod carries map data, which is not supported";

/// An unpacked mod is only ever accepted if it has none of what the map is
/// built from: no `map`, `def/world` or `prefab*` folder at its top. Such a
/// mod (sounds, trucks, weather) cannot change the tiles, so it is neither
/// mounted nor hashed beyond its name. Anything else, or anything that cannot
/// be read, refuses the identity.
fn folder_has_no_map_data(dir: &Path) -> Result<(), String> {
    const UNREADABLE: &str = "an unpacked mod cannot be inspected";
    const HAS_MAP: &str = MOD_HAS_MAP_DATA;
    if !fs::symlink_metadata(dir).map_err(|_| UNREADABLE)?.is_dir() {
        return Err(UNREADABLE.into());
    }
    for entry in fs::read_dir(dir).map_err(|_| UNREADABLE)? {
        let name = entry.map_err(|_| UNREADABLE)?.file_name();
        let name = name.to_str().ok_or(UNREADABLE)?.to_ascii_lowercase();
        if name == "map" || name.starts_with("prefab") {
            return Err(HAS_MAP.into());
        }
        if name == "def" {
            for inner in fs::read_dir(dir.join(&name)).map_err(|_| UNREADABLE)? {
                let inner = inner.map_err(|_| UNREADABLE)?.file_name();
                if inner
                    .to_str()
                    .ok_or(UNREADABLE)?
                    .eq_ignore_ascii_case("world")
                {
                    return Err(HAS_MAP.into());
                }
            }
        }
    }
    Ok(())
}

/// Why the live map identity is missing, in terms a person can act on. Found
/// by [`diagnose`] only after the identity has failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityIssue {
    /// The log does not mention the CabPilot plugin at all.
    PluginMissing,
    /// The plugin loaded but wrote no session line: a build from before the
    /// map identity existed.
    PluginOutdated,
    /// The log belongs to another run of the game than the live session.
    OtherSession,
    /// The log shows no finished map load.
    NoMapLoaded,
    /// An active mod is missing, or in a form the identity cannot use.
    UnsupportedMod { name: String, reason: String },
    /// An active mod is an unpacked folder that carries map data.
    ModHasMapData { name: String },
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
        return Some(if text.contains("loading 'cabpilot_telemetry'") {
            IdentityIssue::PluginOutdated
        } else {
            IdentityIssue::PluginMissing
        });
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
        Ok(active) => match active.live_source_id(session) {
            Ok(_) => None,
            Err(reason) if reason.contains("changed since") => Some(IdentityIssue::FilesChanged),
            Err(reason) => Some(IdentityIssue::Other(reason)),
        },
    }
}

/// The first active mod that cannot be identified, if that is the problem.
fn mod_issue(e: &Evidence<'_>, log: &crate::GameLog, log_path: &Path) -> Option<IdentityIssue> {
    let game_dir = e
        .base
        .iter()
        .map(Path::new)
        .find(|p| p.file_name().is_some_and(|n| n == "base_map.scs"))?
        .parent()?;
    let local = log_path.parent()?.join("mod");
    let workshop = workshop_folder(game_dir).unwrap_or_else(|| game_dir.join("no-workshop"));
    for m in resolve_mods(&log.mods, log.game_version.as_deref(), &local, &workshop) {
        let name: String = if m.active.name.is_empty() {
            m.active.id.clone()
        } else {
            m.active.name.clone()
        }
        .chars()
        .take(80)
        .collect();
        match &m.resolution {
            Resolution::File(_) => {}
            Resolution::Unresolved(reason) => {
                return Some(IdentityIssue::UnsupportedMod {
                    name,
                    reason: reason.clone(),
                });
            }
            Resolution::Folder(dir) => match folder_has_no_map_data(dir) {
                Ok(()) => {}
                Err(reason) if reason == MOD_HAS_MAP_DATA => {
                    return Some(IdentityIssue::ModHasMapData { name });
                }
                Err(reason) => return Some(IdentityIssue::UnsupportedMod { name, reason }),
            },
        }
    }
    None
}

fn archive_path(path: &Path) -> Result<PathBuf, String> {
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

impl ActiveMap {
    /// Mods mounted, counting an archive mounted by several subdirectories once.
    pub fn mod_count(&self) -> usize {
        let mut paths: Vec<&Path> = self.archives[self.base_count..]
            .iter()
            .map(|a| a.path.as_path())
            .collect();
        paths.dedup();
        paths.len() + self.folder_mods.len()
    }

    /// Fingerprint with length-framed fields. Paths are never included; names,
    /// sizes and full mtime resolution are included. This is a metadata
    /// identity, not a content digest. Build and live use exactly this method.
    pub fn source_id(&self) -> Result<String, String> {
        self.fingerprint(None)
    }

    /// A live match must be for this exact IPC generation, and every archive
    /// must predate the game start. No marker for an old or partial log.
    pub fn live_source_id(&self, session: &str) -> Result<String, String> {
        if self.session.as_deref() != Some(session) {
            return Err("game log is from another session".into());
        }
        let start = self.start_ns.ok_or("game session timestamp unavailable")?;
        self.fingerprint(Some(u128::from(start)))
    }

    fn fingerprint(&self, cutoff: Option<u128>) -> Result<String, String> {
        let mut hash = blake3::Hasher::new();
        let mut part = |b: &[u8]| {
            hash.update(&(b.len() as u64).to_le_bytes());
            hash.update(b);
        };
        part(b"cabpilot-source-map-v2");
        part(b"ets2");
        part(self.version.as_bytes());
        part(self.module.as_bytes());
        part(&(self.base_count as u64).to_le_bytes());
        for archive in &self.archives {
            let path = &archive.path;
            let meta = fs::metadata(path).map_err(|_| "archive unavailable")?;
            let time = meta
                .modified()
                .map_err(|_| "archive modification time unavailable")?
                .duration_since(UNIX_EPOCH)
                .map_err(|_| "archive timestamp predates epoch")?
                .as_nanos();
            if !meta.is_file() || cutoff.is_some_and(|c| time > c) {
                return Err("archive changed since game startup".into());
            }
            part(
                path.file_name()
                    .and_then(|n| n.to_str())
                    .ok_or("archive name is not UTF-8")?
                    .as_bytes(),
            );
            part(&meta.len().to_le_bytes());
            part(&time.to_le_bytes());
            // The folder a mod was mounted by, empty for a whole archive.
            part(archive.subdir.as_deref().unwrap_or("").as_bytes());
        }
        // Folder mods are named, not mounted: the parent folder (a Workshop
        // item number) and the folder itself.
        part(&(self.folder_mods.len() as u64).to_le_bytes());
        for dir in &self.folder_mods {
            for name in [dir.parent().and_then(Path::file_name), dir.file_name()] {
                part(
                    name.and_then(|n| n.to_str())
                        .ok_or("mod folder name is not UTF-8")?
                        .as_bytes(),
                );
            }
        }
        Ok(format!("blake3:{}", hash.finalize().to_hex()))
    }
}
