//! A virtual file system over several SCS archives.
//!
//! The game mounts its archives in an order and a path found in more than one
//! is served from the **last** mount that has it, which is how DLC and mods
//! replace files. [`Vfs`] does the same: mount base archives first, DLC next,
//! mods last. Paths use `/` and have no leading slash (a leading or trailing
//! slash is ignored).
//!
//! Archives are untrusted input; every read goes through the limits of
//! `scs-archive`. Nothing here writes to disk.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use scs_archive::{Archive, ArchiveError, DirListing, Limits};

pub mod active_map;
mod game;
mod installation;
mod logged_path;
mod map_data;
mod mods;
mod profile;
mod profile_sii;
mod subdir;

pub use game::Game;
pub use installation::InstalledGame;
pub use profile::{FoundProfile, Profile, find_profiles};
pub use profile_sii::{
    ProfileFile, ProfileFileError, ProfileMod, parse_profile_bytes, read_profile_file,
};
pub use subdir::valid_subdir;

pub use mods::{
    ActiveMod, GameLog, ModSource, Resolution, ResolvedMod, parse_game_log, resolve_mods,
    workshop_folder,
};

struct Mount {
    name: String,
    archive: Box<dyn Archive>,
}

/// Archives that could not be mounted by [`Vfs::mount_folder`].
#[derive(Debug, Default)]
pub struct MountReport {
    /// Names of the archives that were mounted, in order.
    pub mounted: Vec<String>,
    /// Archives that were skipped, with the reason.
    pub failed: Vec<(PathBuf, ArchiveError)>,
}

/// Ordered archive mounts.
#[derive(Default)]
pub struct Vfs {
    mounts: Vec<Mount>,
}

impl fmt::Debug for Vfs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Vfs")
            .field(
                "mounts",
                &self.mounts.iter().map(|m| &m.name).collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl Vfs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Another reader of the same archives, for another thread. It costs little: they
    /// are not opened again.
    #[must_use]
    pub fn fork(&self) -> Self {
        let mounts = self.mounts.iter().map(|mount| Mount {
            name: mount.name.clone(),
            archive: mount.archive.fork(),
        });
        Self {
            mounts: mounts.collect(),
        }
    }

    /// Mounts `archive` after (so over) everything mounted so far.
    pub fn mount(&mut self, name: impl Into<String>, archive: Box<dyn Archive>) {
        self.mounts.push(Mount {
            name: name.into(),
            archive,
        });
    }

    /// Opens and mounts the archive file at `path`; the mount is named after
    /// the file.
    pub fn mount_file(&mut self, path: &Path, limits: Limits) -> Result<(), ArchiveError> {
        let archive = scs_archive::open(path, limits)?;
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.mount(name, archive);
        Ok(())
    }

    /// Mounts the folder `subdir` of the archive at `path` as if it were an
    /// archive of its own, the way the game does for a mod mounted with a
    /// requested subdirectory. The mount is named `file#subdir`.
    pub fn mount_subdir(
        &mut self,
        path: &Path,
        subdir: &str,
        limits: Limits,
    ) -> Result<(), ArchiveError> {
        let archive = scs_archive::open(path, limits)?;
        let view = subdir::SubdirView::new(archive, subdir)?;
        let file = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        self.mount(format!("{file}#{subdir}"), Box::new(view));
        Ok(())
    }

    /// Mounts several subdirectory views of one archive, in the given order.
    ///
    /// The game log does not say which of its repeated mounts is which folder,
    /// so the order is inferred. That is only safe when it cannot matter: if two
    /// of the views serve the same file, nothing is mounted and an error says so.
    pub fn mount_subdirs(
        &mut self,
        path: &Path,
        subdirs: &[&str],
        limits: Limits,
    ) -> Result<(), ArchiveError> {
        let mut views = Vec::new();
        let mut seen = BTreeSet::new();
        for subdir in subdirs {
            let archive = scs_archive::open(path, limits)?;
            let mut view = subdir::SubdirView::new(archive, subdir)?;
            for file in view.walk_files("")? {
                if !seen.insert(file.clone()) {
                    return Err(ArchiveError::Unsupported(format!(
                        "subdirectory views of one archive both contain {file:?}; \
                         their mount order is not in the game log"
                    )));
                }
            }
            views.push((*subdir, view));
        }
        let file = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        for (subdir, view) in views {
            self.mount(format!("{file}#{subdir}"), Box::new(view));
        }
        Ok(())
    }

    /// Mounts every `.scs` file directly inside `dir`, in file-name order, and
    /// reports the ones that could not be opened instead of stopping.
    ///
    /// Name order puts `base*` before `core`, `def` and `dlc_*`, which is the
    /// order that matters: base first, DLC over it. Mods go in afterwards with
    /// [`mount_file`](Self::mount_file), in the order the player loads them.
    pub fn mount_folder(
        &mut self,
        dir: &Path,
        limits: Limits,
    ) -> Result<MountReport, ArchiveError> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("scs"))
            })
            .collect();
        files.sort();
        let mut report = MountReport::default();
        for path in files {
            match self.mount_file(&path, limits) {
                Ok(()) => report.mounted.push(
                    self.mounts
                        .last()
                        .map(|m| m.name.clone())
                        .unwrap_or_default(),
                ),
                Err(e) => report.failed.push((path, e)),
            }
        }
        Ok(report)
    }

    /// Names of the mounts, first to last.
    pub fn mount_names(&self) -> Vec<&str> {
        self.mounts.iter().map(|m| m.name.as_str()).collect()
    }

    /// Index of the mount that serves the file at `path`: the last one holding a
    /// **file** there. Mounts count from 0 in the order they were mounted.
    pub fn mount_of(&self, path: &str) -> Option<usize> {
        self.mount_below(path, self.mounts.len())
    }

    /// As [`mount_of`](Self::mount_of) with only the first `mounts` mounted: what
    /// a file was before the archives after them replaced it.
    pub fn mount_below(&self, path: &str, mounts: usize) -> Option<usize> {
        let path = path.trim_matches('/');
        self.mounts
            .iter()
            .take(mounts)
            .rposition(|m| m.archive.exists(path) && !m.archive.is_directory(path))
    }

    /// The bytes of the file at `path` in the mount with this index.
    pub fn read_in(&mut self, mount: usize, path: &str) -> Result<Vec<u8>, ArchiveError> {
        let path = path.trim_matches('/');
        match self.mounts.get_mut(mount) {
            Some(mount) => mount.archive.read(path),
            None => Err(ArchiveError::NotFound(path.to_owned())),
        }
    }

    /// The image of the texture at `path` in the mount with this index.
    pub fn read_texture_in(
        &mut self,
        mount: usize,
        path: &str,
    ) -> Result<scs_archive::Texture, ArchiveError> {
        let path = path.trim_matches('/');
        match self.mounts.get_mut(mount) {
            Some(mount) => mount.archive.read_texture(path),
            None => Err(ArchiveError::NotFound(path.to_owned())),
        }
    }

    /// Is there a file at `path` in any mount?
    pub fn exists(&self, path: &str) -> bool {
        self.mount_of(path).is_some()
    }

    /// Is there a directory at `path` in any mount?
    pub fn is_directory(&self, path: &str) -> bool {
        let path = path.trim_matches('/');
        self.mounts.iter().any(|m| m.archive.is_directory(path))
    }

    /// The name of the mount that serves the file at `path`.
    pub fn source_of(&self, path: &str) -> Option<&str> {
        self.mount_of(path).map(|i| self.mounts[i].name.as_str())
    }

    /// The bytes of the file at `path`, from the last mount that has it.
    pub fn read(&mut self, path: &str) -> Result<Vec<u8>, ArchiveError> {
        match self.mount_of(path) {
            Some(i) => self.mounts[i].archive.read(path.trim_matches('/')),
            None if self.is_directory(path) => Err(ArchiveError::WrongKind(path.to_owned())),
            None => Err(ArchiveError::NotFound(path.to_owned())),
        }
    }

    /// The image of the texture at `path` (a `.tobj` path), from the last mount
    /// that has it.
    pub fn read_texture(&mut self, path: &str) -> Result<scs_archive::Texture, ArchiveError> {
        let path = path.trim_matches('/');
        for mount in self.mounts.iter_mut().rev() {
            if mount.archive.exists(path) {
                return mount.archive.read_texture(path);
            }
        }
        Err(ArchiveError::NotFound(path.to_owned()))
    }

    /// As [`Vfs::read_texture`], for a large one: up to `limit` bytes of pixels.
    pub fn read_large_texture(
        &mut self,
        path: &str,
        limit: usize,
    ) -> Result<scs_archive::Texture, ArchiveError> {
        let path = path.trim_matches('/');
        for mount in self.mounts.iter_mut().rev() {
            if mount.archive.exists(path) {
                return mount.archive.read_large_texture(path, limit);
            }
        }
        Err(ArchiveError::NotFound(path.to_owned()))
    }

    /// The names inside the directory at `path`, merged over all mounts, sorted
    /// and without repeats. A mount that has no such directory, or whose listing
    /// is damaged, contributes nothing.
    pub fn list(&mut self, path: &str) -> Result<DirListing, ArchiveError> {
        let path = path.trim_matches('/');
        let mut dirs = BTreeSet::new();
        let mut files = BTreeSet::new();
        let mut found = false;
        for mount in &mut self.mounts {
            if !mount.archive.is_directory(path) {
                continue;
            }
            if let Ok(listing) = mount.archive.list(path) {
                found = true;
                dirs.extend(listing.dirs);
                files.extend(listing.files);
            }
        }
        if !found {
            return Err(ArchiveError::NotFound(path.to_owned()));
        }
        Ok(DirListing {
            dirs: dirs.into_iter().collect(),
            files: files.into_iter().collect(),
        })
    }
}
