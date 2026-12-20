//! Mounting one folder of an archive as its root, the way the game mounts a
//! mod "with a requested subdirectory" (ProMods' DLC support package).

use std::fs;
use std::io::{Cursor, Write};
use std::path::PathBuf;

use scs_archive::{ArchiveError, Limits};
use scs_vfs::{Vfs, valid_subdir};
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "cabpilot-subdir-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn zip(&self, name: &str, files: &[(&str, &str)]) -> PathBuf {
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for (path, text) in files {
            writer
                .start_file(
                    *path,
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .unwrap();
            writer.write_all(text.as_bytes()).unwrap();
        }
        let path = self.0.join(name);
        fs::write(&path, writer.finish().unwrap().into_inner()).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const SUPPORT: &[(&str, &str)] = &[
    ("manifest.sii", "root file, never mounted by folder"),
    ("dlc_krone/def/company/krone.sii", "krone"),
    ("dlc_krone/def/shared.sii", "krone shared"),
    ("dlc_oversize/def/route.sii", "oversize route"),
    ("dlc_oversize/map/extra.txt", "oversize map"),
];

#[test]
fn a_folder_is_served_as_the_root_and_the_rest_is_hidden() {
    let dir = Dir::new("root");
    let path = dir.zip("support.zip", SUPPORT);
    let mut vfs = Vfs::new();
    vfs.mount_subdir(&path, "dlc_krone", Limits::default())
        .unwrap();
    assert_eq!(vfs.mount_names(), ["support.zip#dlc_krone"]);
    assert_eq!(vfs.read("def/company/krone.sii").unwrap(), b"krone");
    assert_eq!(vfs.list("def").unwrap().files, ["shared.sii"]);
    assert_eq!(vfs.list("def").unwrap().dirs, ["company"]);
    assert!(vfs.is_directory("def/company"));
    // Neither the archive's root nor the other folders are visible.
    assert!(!vfs.exists("manifest.sii"));
    assert!(!vfs.exists("dlc_krone/def/shared.sii"));
    assert!(!vfs.exists("def/route.sii"));
    assert!(matches!(
        vfs.read("manifest.sii"),
        Err(ArchiveError::NotFound(_))
    ));
}

#[test]
fn several_views_of_one_archive_mount_in_order_and_merge() {
    let dir = Dir::new("several");
    let path = dir.zip("support.zip", SUPPORT);
    let mut vfs = Vfs::new();
    vfs.mount_subdirs(&path, &["dlc_krone", "dlc_oversize"], Limits::default())
        .unwrap();
    assert_eq!(
        vfs.mount_names(),
        ["support.zip#dlc_krone", "support.zip#dlc_oversize"]
    );
    assert_eq!(vfs.read("def/route.sii").unwrap(), b"oversize route");
    assert_eq!(vfs.read("def/shared.sii").unwrap(), b"krone shared");
    assert_eq!(vfs.read("map/extra.txt").unwrap(), b"oversize map");
    assert_eq!(vfs.list("def").unwrap().files, ["route.sii", "shared.sii"]);
}

#[test]
fn views_that_serve_the_same_file_are_refused_because_their_order_is_unknown() {
    let dir = Dir::new("overlap");
    let path = dir.zip(
        "support.zip",
        &[("dlc_a/def/x.sii", "a"), ("dlc_b/def/x.sii", "b")],
    );
    let mut vfs = Vfs::new();
    let err = vfs
        .mount_subdirs(&path, &["dlc_a", "dlc_b"], Limits::default())
        .unwrap_err();
    assert!(matches!(err, ArchiveError::Unsupported(_)), "{err}");
    assert!(
        vfs.mount_names().is_empty(),
        "nothing is mounted on refusal"
    );
}

#[test]
fn a_missing_or_unsafe_folder_is_refused() {
    let dir = Dir::new("bad");
    let path = dir.zip("support.zip", SUPPORT);
    let mut vfs = Vfs::new();
    // A well-formed name that the archive does not have.
    assert!(valid_subdir("dlc_missing"));
    assert!(matches!(
        vfs.mount_subdir(&path, "dlc_missing", Limits::default()),
        Err(ArchiveError::NotFound(_))
    ));
    for name in ["", ".", "..", "../x", "dlc_krone/def", "a b"] {
        assert!(
            vfs.mount_subdir(&path, name, Limits::default()).is_err(),
            "{name:?} accepted"
        );
        assert!(!valid_subdir(name), "{name:?} is a valid folder name");
    }
    assert!(vfs.mount_names().is_empty());
    assert!(valid_subdir("dlc_krone") && valid_subdir("dlc-1.2"));
}

#[test]
fn a_later_mount_still_overrides_a_folder_view() {
    let dir = Dir::new("order");
    let path = dir.zip("support.zip", SUPPORT);
    let over = dir.zip("later.zip", &[("def/shared.sii", "later")]);
    let mut vfs = Vfs::new();
    vfs.mount_subdir(&path, "dlc_krone", Limits::default())
        .unwrap();
    vfs.mount_file(&over, Limits::default()).unwrap();
    assert_eq!(vfs.read("def/shared.sii").unwrap(), b"later");
    assert_eq!(vfs.read("def/company/krone.sii").unwrap(), b"krone");
}
