//! Mount order, merged listings and folder mounting, on small ZIP archives
//! built in memory (ZIP is one of the two formats `scs-archive` reads).

use std::io::{Cursor, Write};

use scs_archive::{Archive, ArchiveError, Limits, ZipFs};
use scs_vfs::Vfs;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

fn zip_bytes(files: &[(&str, &str)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, text) in files {
        writer
            .start_file(
                *name,
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(text.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn archive(files: &[(&str, &str)]) -> Box<dyn Archive> {
    Box::new(ZipFs::new(Cursor::new(zip_bytes(files)), Limits::default()).unwrap())
}

#[test]
fn the_last_mount_that_has_a_file_wins() {
    let mut vfs = Vfs::new();
    vfs.mount(
        "base",
        archive(&[("a.txt", "base a"), ("only_base.txt", "b")]),
    );
    vfs.mount("dlc", archive(&[("a.txt", "dlc a"), ("only_dlc.txt", "d")]));
    vfs.mount("mod", archive(&[("only_mod.txt", "m")]));
    assert_eq!(vfs.read("a.txt").unwrap(), b"dlc a");
    assert_eq!(vfs.source_of("a.txt"), Some("dlc"));
    assert_eq!(vfs.read("only_base.txt").unwrap(), b"b");
    assert_eq!(vfs.source_of("only_base.txt"), Some("base"));
    assert_eq!(vfs.read("only_mod.txt").unwrap(), b"m");
    assert_eq!(vfs.mount_names(), ["base", "dlc", "mod"]);
}

#[test]
fn mounting_in_the_other_order_changes_the_winner() {
    let mut vfs = Vfs::new();
    vfs.mount("dlc", archive(&[("a.txt", "dlc a")]));
    vfs.mount("base", archive(&[("a.txt", "base a")]));
    assert_eq!(vfs.read("a.txt").unwrap(), b"base a");
}

#[test]
fn directories_are_merged_across_mounts_without_repeats() {
    let mut vfs = Vfs::new();
    vfs.mount(
        "base",
        archive(&[("def/world/prefab.base.sii", "1"), ("def/x.sii", "x")]),
    );
    vfs.mount(
        "dlc",
        archive(&[
            ("def/world/prefab.dlc.sii", "2"),
            ("def/world/prefab.base.sii", "over"),
            ("def/y.sii", "y"),
        ]),
    );
    let world = vfs.list("def/world").unwrap();
    assert_eq!(world.files, ["prefab.base.sii", "prefab.dlc.sii"]);
    let def = vfs.list("/def/").unwrap();
    assert_eq!(def.dirs, ["world"]);
    assert_eq!(def.files, ["x.sii", "y.sii"]);
    assert_eq!(vfs.read("def/world/prefab.base.sii").unwrap(), b"over");
}

#[test]
fn missing_names_and_wrong_kinds_are_reported() {
    let mut vfs = Vfs::new();
    vfs.mount("base", archive(&[("dir/file.txt", "f")]));
    assert!(matches!(vfs.read("nope"), Err(ArchiveError::NotFound(_))));
    assert!(matches!(vfs.read("dir"), Err(ArchiveError::WrongKind(_))));
    assert!(matches!(vfs.list("nope"), Err(ArchiveError::NotFound(_))));
    assert!(vfs.exists("dir/file.txt") && !vfs.exists("dir"));
    assert!(vfs.is_directory("dir") && !vfs.is_directory("dir/file.txt"));
    assert_eq!(vfs.source_of("nope"), None);
}

#[test]
fn an_empty_vfs_has_nothing() {
    let mut vfs = Vfs::new();
    assert!(!vfs.exists("a") && !vfs.is_directory(""));
    assert!(vfs.read("a").is_err());
    assert!(vfs.list("").is_err());
}

#[test]
fn folders_are_mounted_in_name_order_and_bad_archives_are_reported() {
    let dir = std::env::temp_dir().join(format!("scs-vfs-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("dlc_b.scs"), zip_bytes(&[("a.txt", "from dlc_b")])).unwrap();
    std::fs::write(
        dir.join("base.scs"),
        zip_bytes(&[("a.txt", "from base"), ("b.txt", "b")]),
    )
    .unwrap();
    std::fs::write(dir.join("broken.scs"), b"this is not an archive").unwrap();
    std::fs::write(dir.join("readme.txt"), b"ignored: not .scs").unwrap();

    let mut vfs = Vfs::new();
    let report = vfs.mount_folder(&dir, Limits::default()).unwrap();
    assert_eq!(report.mounted, ["base.scs", "dlc_b.scs"]);
    assert_eq!(report.failed.len(), 1);
    assert!(report.failed[0].0.ends_with("broken.scs"));
    // "base" sorts before "dlc_b": the DLC wins.
    assert_eq!(vfs.read("a.txt").unwrap(), b"from dlc_b");
    assert_eq!(vfs.read("b.txt").unwrap(), b"b");

    // A mod mounted afterwards wins over both.
    std::fs::write(dir.join("zz_mod.zip"), zip_bytes(&[("a.txt", "from mod")])).unwrap();
    vfs.mount_file(&dir.join("zz_mod.zip"), Limits::default())
        .unwrap();
    assert_eq!(vfs.read("a.txt").unwrap(), b"from mod");

    assert!(
        Vfs::new()
            .mount_folder(&dir.join("missing"), Limits::default())
            .is_err()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_fork_reads_the_same_files_on_another_thread() {
    let mut vfs = Vfs::new();
    vfs.mount("base", archive(&[("a.txt", "one"), ("b.txt", "two")]));
    vfs.mount("mod", archive(&[("b.txt", "three")]));
    let read = |vfs: &Vfs, path: &str| vfs.fork().read(path).unwrap();
    std::thread::scope(|scope| {
        let vfs = &vfs;
        let other = scope.spawn(move || (read(vfs, "a.txt"), read(vfs, "b.txt")));
        assert_eq!(read(vfs, "b.txt"), b"three");
        assert_eq!(other.join().unwrap(), (b"one".to_vec(), b"three".to_vec()));
    });
}
