//! Mounts the game's archives and then mods. Later mounts win.
//!
//! Two ways, never mixed:
//! - **A profile** (`--profile`, `--profile-file`, `--log`): exactly the archives
//!   of that profile's map, as `scs_vfs::active_map::active_map_for_profile`
//!   plans them from the profile's own mods.
//! - **By hand** (diagnostics): every archive in the game folder, then the
//!   `--mod` files in order. Such a mount proves no map identity.

use std::path::{Path, PathBuf};

use scs_archive::{ArchiveError, Limits};
use scs_vfs::Vfs;

/// Where the archives come from.
#[derive(Debug, Default)]
pub struct Sources {
    /// `--log FILE`: the game's `game.log.txt`. With a profile it supplies the
    /// game folder, its base archives and the game version, and the folder next
    /// to it that holds the `mod` folder.
    pub log: Option<String>,
    /// `--profile ID` with `--profile-file profile.sii`: the mods are the ones
    /// the profile's own file lists.
    pub profile: Option<String>,
    pub profile_file: Option<String>,
    /// `--mod FILE`, repeatable; mounted after the game's archives, in order.
    pub mods: Vec<String>,
}

impl Sources {
    /// The map of the profile the sources name. `None` if no profile is named
    /// (a mount by hand); `Some(Err)` says why the profile cannot be planned.
    pub fn plan(&self, game: &str) -> Option<Result<scs_vfs::active_map::ActiveMap, String>> {
        let id = self.profile.as_ref()?;
        let (Some(file), Some(log)) = (&self.profile_file, &self.log) else {
            return Some(Err("--profile needs --profile-file and --log".into()));
        };
        if !self.mods.is_empty() {
            return Some(Err("--mod cannot be combined with --profile".into()));
        }
        Some(
            scs_vfs::Profile::from_id(id)
                .ok_or_else(|| format!("{id} is not a profile id"))
                .and_then(|profile| {
                    let text = scs_vfs::active_map::read_log(Path::new(log))
                        .map_err(|e| format!("{log}: {e}"))?;
                    let read = scs_vfs::read_profile_file(Path::new(file))
                        .map_err(|e| format!("{file}: {e}"))?;
                    scs_vfs::active_map::active_map_for_profile(
                        &text,
                        Path::new(log),
                        Some(Path::new(game)),
                        &profile,
                        &read,
                    )
                }),
        )
    }
}

#[derive(Debug)]
pub struct Mounted {
    pub vfs: Vfs,
    pub game_archives: usize,
    pub game_failed: Vec<(PathBuf, ArchiveError)>,
    /// Mods mounted.
    pub mods: usize,
    /// The complete archive plan of the profile, captured before mounting. `None`
    /// for a mount by hand.
    pub active: Option<scs_vfs::active_map::ActiveMap>,
    /// Source fingerprint captured before reading any archive.
    pub source_map_id: Option<String>,
}

pub fn mount(game: &str, sources: &Sources) -> Result<Mounted, String> {
    let mut vfs = Vfs::new();
    if let Some(plan) = sources.plan(game) {
        let active = plan?;
        let source_map_id = active.source_id().ok();
        // A mod mounted by subdirectory is one mount per folder.
        let mut next = 0;
        while let Some(archive) = active.archives.get(next) {
            let path = &archive.path;
            let fail = |e: ArchiveError| format!("{}: {e}", path.display());
            if archive.subdir.is_none() {
                vfs.mount_file(path, Limits::default()).map_err(fail)?;
                next += 1;
                continue;
            }
            let group: Vec<&str> = active.archives[next..]
                .iter()
                .take_while(|a| a.path == *path && a.subdir.is_some())
                .filter_map(|a| a.subdir.as_deref())
                .collect();
            vfs.mount_subdirs(path, &group, Limits::default())
                .map_err(fail)?;
            next += group.len();
        }
        return Ok(Mounted {
            vfs,
            game_archives: active.base_count,
            game_failed: Vec::new(),
            mods: active.mod_count(),
            active: Some(active),
            source_map_id,
        });
    }
    let report = vfs
        .mount_folder(Path::new(game), Limits::default())
        .map_err(|e| format!("{game}: {e}"))?;
    for path in &sources.mods {
        vfs.mount_file(Path::new(path), Limits::default())
            .map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(Mounted {
        vfs,
        game_archives: report.mounted.len(),
        game_failed: report.failed,
        mods: sources.mods.len(),
        active: None,
        source_map_id: None,
    })
}
