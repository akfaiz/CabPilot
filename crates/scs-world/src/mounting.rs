//! Mounts the game's archives and then mods. Later mounts win.
//!
//! Two ways, never mixed:
//! - **A profile** (`--profile`, `--profile-file`, `--user-dir`): the installed
//!   game archives and the profile's own mods, planned by `InstalledGame`.
//! - **By hand** (diagnostics): every archive in the game folder, then the
//!   `--mod` files in order. Such a mount proves no map identity.

use std::path::{Path, PathBuf};

use scs_archive::{ArchiveError, Limits};
use scs_vfs::Vfs;

/// Where the archives come from.
#[derive(Debug, Default)]
pub struct Sources {
    /// `--user-dir DIR`: the game's user folder containing the local `mod` folder.
    pub user_dir: Option<String>,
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
        let (Some(file), Some(user_dir)) = (&self.profile_file, &self.user_dir) else {
            return Some(Err("--profile needs --profile-file and --user-dir".into()));
        };
        if !self.mods.is_empty() {
            return Some(Err("--mod cannot be combined with --profile".into()));
        }
        Some(
            scs_vfs::Profile::from_id(id)
                .ok_or_else(|| format!("{id} is not a profile id"))
                .and_then(|profile| {
                    let read = scs_vfs::read_profile_file(Path::new(file))
                        .map_err(|e| format!("{file}: {e}"))?;
                    scs_vfs::InstalledGame::open(Path::new(game))?.plan(
                        Path::new(user_dir),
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
    /// Mods of the profile whose archive cannot be opened, by the name to show, with the reason. They are not mounted.
    pub unreadable: Vec<(String, ArchiveError)>,
    /// For each mount, the name to show of the mod it is of; `None` for an archive of the game.
    mount_mods: Vec<Option<String>>,
    /// The complete archive plan of the profile, captured before mounting. `None`
    /// for a mount by hand.
    pub active: Option<scs_vfs::active_map::ActiveMap>,
    /// Source fingerprint captured before reading any archive.
    pub source_map_id: Option<String>,
}

impl Mounted {
    /// The mod whose file `error` is about, if it is about one: such an error begins with the path of the file.
    #[must_use]
    pub fn mod_at_fault(&self, error: &str) -> Option<&str> {
        let (path, _) = error.split_once(": ")?;
        self.mount_mods.get(self.vfs.mount_of(path)?)?.as_deref()
    }
}

pub fn mount(game: &str, sources: &Sources) -> Result<Mounted, String> {
    let mut vfs = Vfs::new();
    if let Some(plan) = sources.plan(game) {
        let active = plan?;
        let source_map_id = active.source_id().ok();
        // A mod mounted by subdirectory is one mount per folder.
        let mut next = 0;
        let mut unreadable = Vec::new();
        let mut mount_mods = Vec::new();
        while let Some(archive) = active.archives.get(next) {
            let path = &archive.path;
            let fail = |e: ArchiveError| format!("{}: {e}", path.display());
            let group: Vec<&str> = active.archives[next..]
                .iter()
                .take_while(|a| a.path == *path && a.subdir.is_some())
                .filter_map(|a| a.subdir.as_deref())
                .collect();
            let opened = match (
                scs_archive::open(path, Limits::default()),
                &archive.mod_name,
            ) {
                (Ok(opened), _) => opened,
                // The rest of the map can still be built.
                (Err(e), Some(name)) if path.is_file() && e.is_of_the_file() => {
                    unreadable.push((name.clone(), e));
                    next += group.len().max(1);
                    continue;
                }
                (Err(e), _) => return Err(fail(e)),
            };
            mount_mods.extend(vec![archive.mod_name.clone(); group.len().max(1)]);
            if group.is_empty() {
                let file = path.file_name().unwrap_or(path.as_os_str());
                vfs.mount(file.to_string_lossy(), opened);
                next += 1;
                continue;
            }
            vfs.mount_subdirs(path, &group, Limits::default())
                .map_err(fail)?;
            next += group.len();
        }
        return Ok(Mounted {
            vfs,
            game_archives: active.base_count,
            game_failed: Vec::new(),
            mods: active.mod_count() - unreadable.len(),
            unreadable,
            mount_mods,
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
        unreadable: Vec::new(),
        mount_mods: Vec::new(),
        active: None,
        source_map_id: None,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write as _;

    use zip::write::SimpleFileOptions;

    use super::*;

    fn write_zip(path: &Path, name: &str, text: &str) {
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        zip.start_file(name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    /// Set the flag that says an entry is encrypted, in the local header and in the central directory.
    fn mark_encrypted(path: &Path) {
        let mut bytes = fs::read(path).unwrap();
        for (magic, flags) in [(b"PK\x03\x04", 6), (b"PK\x01\x02", 8)] {
            let at = bytes.windows(4).position(|w| w == magic).unwrap();
            bytes[at + flags] |= 1;
        }
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn a_mod_that_cannot_be_opened_is_left_out_and_one_with_an_unreadable_map_file_is_named() {
        let root = std::env::temp_dir().join(format!("cabpilot-mounting-{}", std::process::id()));
        let game = root.join("game");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(root.join("mod")).unwrap();
        for name in ["base.scs", "base_map.scs"] {
            write_zip(&game.join(name), "readme.txt", "");
        }
        write_zip(&game.join("def.scs"), "def/world/prefab.sii", "");
        write_zip(
            &game.join("version.scs"),
            "version.sii",
            "SiiNunit\n{\nfs_pack_set : .pack {\n version: \"1.62.4.2\"\n}\n}",
        );
        // No archive at all, and one whose header is right and whose tables are not.
        fs::write(root.join("mod/junk.scs"), b"not an archive").unwrap();
        let mut torn = b"SCS#\x02\0\0\0CITY\x05\0\0\0".to_vec();
        torn.resize(64, 0xff);
        fs::write(root.join("mod/torn.scs"), torn).unwrap();
        let locked = root.join("mod/locked.scs");
        write_zip(&locked, "def/world/road_look.locked.sii", "secret");
        let profile = root.join("profile.sii");
        fs::write(
            &profile,
            "SiiNunit\n{\nuser_profile : _nameless.1 {\n map_path: \"/map/europe.mbd\"\n profile_name: \"Alex\"\n active_mods: 3\n active_mods[0]: \"junk|Junk\"\n active_mods[1]: \"torn|Torn\"\n active_mods[2]: \"locked|Locked map\"\n}\n}\n",
        )
        .unwrap();
        let text = |path: &Path| Some(path.to_str().unwrap().to_owned());
        let sources = Sources {
            user_dir: text(&root),
            profile: Some("416C6578".into()),
            profile_file: text(&profile),
            ..Sources::default()
        };
        let game = game.to_str().unwrap();

        let mut mounted = mount(game, &sources).unwrap();
        let names: Vec<_> = mounted.unreadable.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Junk", "Torn"]);
        assert_eq!(mounted.mods, 1);
        assert!(crate::Library::load(&mut mounted.vfs).is_ok());
        assert!(mounted.source_map_id.is_some());

        mark_encrypted(&locked);
        let mut mounted = mount(game, &sources).unwrap();
        assert_eq!(mounted.unreadable.len(), 2, "its list of files can be read");
        let error = crate::Library::load(&mut mounted.vfs).err().unwrap();
        assert!(error.contains("is encrypted"), "{error}");
        assert_eq!(mounted.mod_at_fault(&error), Some("Locked map"));
        assert_eq!(mounted.mod_at_fault("def/world/prefab.sii: bad"), None);
        assert_eq!(mounted.mod_at_fault("no road lines to draw"), None);

        // An archive of the game is not left out.
        fs::write(root.join("game/base_map.scs"), b"not an archive").unwrap();
        assert!(mount(game, &sources).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
