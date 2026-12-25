//! An unpacked mod folder served as an archive.

use std::fs;
use std::path::{Path, PathBuf};

use scs_archive::{ArchiveError, Format, Limits, scan_folder};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cabpilot-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make(dir: &Path, path: &str, data: &[u8]) {
    let path = dir.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

/// A link to the folder `to`, which on Windows is a junction: it needs no
/// right that an ordinary user lacks.
fn link_folder(to: &Path, at: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, at).unwrap();
    #[cfg(windows)]
    assert!(
        std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(at)
            .arg(to)
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn a_folder_reads_like_an_archive_with_lower_case_names() {
    let dir = TempDir::new("folder");
    make(dir.path(), "Def/City.sii", b"city");
    make(dir.path(), "map/mod.mbd", b"map");
    make(dir.path(), "manifest.sii", b"m");
    let mut folder = scs_archive::open(dir.path(), Limits::default()).unwrap();
    assert_eq!(folder.format(), Format::Folder);
    assert_eq!(folder.read("def/city.sii").unwrap(), b"city");
    assert_eq!(folder.read("/DEF/City.sii").unwrap(), b"city");
    assert!(folder.is_directory("def") && folder.exists("map/mod.mbd"));
    let root = folder.list("").unwrap();
    assert_eq!(root.dirs, ["def", "map"]);
    assert_eq!(root.files, ["manifest.sii"]);
    assert_eq!(folder.walk_files("def").unwrap(), ["def/city.sii"]);
    assert!(matches!(
        folder.read("def"),
        Err(ArchiveError::WrongKind(_))
    ));
    for outside in ["../manifest.sii", "def/../manifest.sii", "gone"] {
        assert!(
            matches!(folder.read(outside), Err(ArchiveError::NotFound(_))),
            "{outside}"
        );
    }
}

#[test]
fn a_link_refuses_the_whole_folder() {
    let outside = TempDir::new("folder-outside");
    make(outside.path(), "secret.sii", b"secret");
    let dir = TempDir::new("folder-link");
    make(dir.path(), "def/a.sii", b"a");
    link_folder(outside.path(), &dir.path().join("def").join("out"));
    let error = scan_folder(dir.path(), Limits::default()).unwrap_err();
    assert!(error.to_string().contains("is a link"), "{error}");
}

#[test]
fn the_limits_bound_the_listing_and_a_read() {
    let dir = TempDir::new("folder-limits");
    make(dir.path(), "def/a.sii", b"abcdef");
    make(dir.path(), "def/b.sii", b"b");
    let few = Limits {
        max_entries: 2,
        ..Limits::default()
    };
    assert!(matches!(
        scan_folder(dir.path(), few),
        Err(ArchiveError::TooLarge { .. })
    ));
    let small = Limits {
        max_entry_bytes: 3,
        ..Limits::default()
    };
    let mut folder = scs_archive::open(dir.path(), small).unwrap();
    assert_eq!(folder.read("def/b.sii").unwrap(), b"b");
    assert!(matches!(
        folder.read("def/a.sii"),
        Err(ArchiveError::TooLarge { .. })
    ));

    let deep = TempDir::new("folder-deep");
    make(deep.path(), &format!("{}a.sii", "d/".repeat(40)), b"a");
    assert!(matches!(
        scan_folder(deep.path(), Limits::default()),
        Err(ArchiveError::TooLarge { .. })
    ));
}
