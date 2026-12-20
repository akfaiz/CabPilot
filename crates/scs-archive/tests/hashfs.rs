//! The reader against archives built in memory: valid ones in both versions,
//! and damaged or hostile ones.

mod support;

use std::io::Cursor;

use scs_archive::{ArchiveError, Compression, HashFs, Limits, Version};
use support::{Builder, Store, zlib};

fn sample() -> Builder {
    Builder::new()
        .file("version.sii", b"SiiNunit {}", Store::Plain)
        .file("map/europe.mbd", &[1, 2, 3, 4, 5, 6, 7, 8], Store::Zlib)
        .file(
            "map/europe/sec+0000+0000.base",
            &vec![7_u8; 5000],
            Store::Zlib,
        )
        .file("map/europe/sec+0000+0000.desc", b"desc", Store::Plain)
        .file("def/city.sii", b"city", Store::Zlib)
}

fn open(bytes: Vec<u8>) -> Result<HashFs<Cursor<Vec<u8>>>, ArchiveError> {
    HashFs::new(Cursor::new(bytes), Limits::default())
}

#[test]
fn version_2_files_read_back_plain_and_compressed() {
    let mut fs = open(sample().build_v2()).unwrap();
    assert_eq!(fs.version(), Version::V2);
    assert_eq!(fs.read("version.sii").unwrap(), b"SiiNunit {}");
    assert_eq!(fs.read("map/europe.mbd").unwrap(), [1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(
        fs.read("map/europe/sec+0000+0000.base").unwrap(),
        vec![7_u8; 5000]
    );
    let entry = fs.find("map/europe.mbd").unwrap();
    assert_eq!(entry.compression(), Some(Compression::Zlib));
    assert_eq!(entry.size(), Some(8));
}

#[test]
fn version_1_files_and_listings_read_back() {
    let mut fs = open(sample().build_v1()).unwrap();
    assert_eq!(fs.version(), Version::V1);
    assert_eq!(fs.read("map/europe.mbd").unwrap(), [1, 2, 3, 4, 5, 6, 7, 8]);
    let root = fs.list("").unwrap();
    assert_eq!(root.dirs, ["map", "def"]);
    assert_eq!(root.files, ["version.sii"]);
}

#[test]
fn listings_and_walking_find_every_file() {
    for bytes in [sample().build_v2(), sample().build_v1()] {
        let mut fs = open(bytes).unwrap();
        let root = fs.list("").unwrap();
        assert_eq!(root.files, ["version.sii"]);
        assert!(root.dirs.contains(&"map".to_owned()));
        let map = fs.list("map").unwrap();
        assert_eq!(map.files, ["europe.mbd"]);
        assert_eq!(map.dirs, ["europe"]);
        assert_eq!(
            fs.walk_files("").unwrap(),
            [
                "def/city.sii",
                "map/europe.mbd",
                "map/europe/sec+0000+0000.base",
                "map/europe/sec+0000+0000.desc",
                "version.sii",
            ]
        );
        assert_eq!(fs.walk_files("map/europe").unwrap().len(), 2);
    }
}

#[test]
fn leading_and_trailing_slashes_do_not_change_the_path() {
    let mut fs = open(sample().build_v2()).unwrap();
    assert_eq!(fs.read("/map/europe.mbd/").unwrap().len(), 8);
    assert!(fs.find("/def/").is_some());
}

#[test]
fn a_salt_is_part_of_every_hash() {
    let mut builder = sample();
    builder.salt = 4242;
    let mut fs = open(builder.build_v2()).unwrap();
    assert_eq!(fs.salt(), 4242);
    assert_eq!(fs.read("def/city.sii").unwrap(), b"city");
    assert_eq!(fs.walk_files("").unwrap().len(), 5);
}

#[test]
fn a_missing_listing_is_reported_but_files_are_still_found_by_name() {
    let mut builder = sample();
    builder.hide_listing = vec![String::new()];
    let mut fs = open(builder.build_v2()).unwrap();
    assert!(matches!(fs.list(""), Err(ArchiveError::NotFound(_))));
    assert!(matches!(fs.walk_files(""), Err(ArchiveError::NotFound(_))));
    // Like the game's locale archive: no root listing, subdirectories work.
    assert_eq!(fs.walk_files("map").unwrap().len(), 3);
    assert_eq!(fs.read("version.sii").unwrap(), b"SiiNunit {}");
}

#[test]
fn a_listed_directory_without_an_entry_is_skipped_during_a_walk() {
    let mut builder = sample();
    builder.hide_listing = vec!["map/europe".to_owned()];
    let mut fs = open(builder.build_v2()).unwrap();
    // map/europe is named in map's listing but has no entry of its own.
    assert_eq!(
        fs.walk_files("").unwrap(),
        ["def/city.sii", "map/europe.mbd", "version.sii"]
    );
}

#[test]
fn asking_for_the_wrong_kind_or_a_missing_name_is_an_error() {
    let mut fs = open(sample().build_v2()).unwrap();
    assert!(matches!(fs.read("map"), Err(ArchiveError::WrongKind(_))));
    assert!(matches!(
        fs.list("version.sii"),
        Err(ArchiveError::WrongKind(_))
    ));
    assert!(matches!(fs.read("nope"), Err(ArchiveError::NotFound(_))));
}

#[test]
fn files_that_are_not_hashfs_are_refused() {
    assert!(matches!(open(Vec::new()), Err(ArchiveError::NotHashFs)));
    assert!(matches!(open(vec![0; 100]), Err(ArchiveError::NotHashFs)));
    assert!(matches!(
        open(b"PK\x03\x04 this is a zip".to_vec()),
        Err(ArchiveError::NotHashFs)
    ));
}

#[test]
fn unknown_versions_and_hash_methods_are_refused_not_guessed() {
    let mut bytes = sample().build_v2();
    bytes[4] = 9;
    assert!(matches!(
        open(bytes),
        Err(ArchiveError::UnsupportedVersion(9))
    ));
    let mut bytes = sample().build_v2();
    bytes[8..12].copy_from_slice(b"FNV1");
    assert!(matches!(
        open(bytes),
        Err(ArchiveError::UnsupportedHashMethod(_))
    ));
}

#[test]
fn an_entry_count_over_the_limit_is_refused_before_allocating() {
    let mut bytes = sample().build_v2();
    bytes[0x0c..0x10].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(
        open(bytes),
        Err(ArchiveError::TooLarge {
            what: "entry count",
            ..
        })
    ));
    let small = Limits {
        max_entries: 3,
        ..Limits::default()
    };
    assert!(matches!(
        HashFs::new(Cursor::new(sample().build_v2()), small),
        Err(ArchiveError::TooLarge { .. })
    ));
}

#[test]
fn tables_that_point_past_the_end_of_the_file_are_corrupt() {
    let mut bytes = sample().build_v2();
    let len = bytes.len() as u64;
    bytes[0x1c..0x24].copy_from_slice(&(len + 10).to_le_bytes());
    assert!(matches!(open(bytes), Err(ArchiveError::Corrupt(_))));

    let mut bytes = sample().build_v2();
    bytes[0x24..0x2c].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(matches!(open(bytes), Err(ArchiveError::Corrupt(_))));

    let mut bytes = sample().build_v1();
    bytes[0x10..0x14].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(open(bytes), Err(ArchiveError::Corrupt(_))));
}

#[test]
fn a_huge_table_size_is_refused_by_the_limit() {
    let mut bytes = sample().build_v2();
    bytes[0x14..0x18].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(open(bytes), Err(ArchiveError::TooLarge { .. })));
}

#[test]
fn entry_data_past_the_end_fails_that_entry_only() {
    for bytes in [
        sample()
            .misplaced_file("lost.bin", &[1, 2, 3, 4], 0x00ff_ffff)
            .build_v2(),
        sample()
            .misplaced_file("lost.bin", &[1, 2, 3, 4], 0x00ff_ffff)
            .build_v1(),
    ] {
        let mut fs = open(bytes).unwrap();
        let err = fs.read("lost.bin").unwrap_err();
        assert!(
            matches!(&err, ArchiveError::Corrupt(why) if why.contains("past the end")),
            "{err}"
        );
        assert_eq!(fs.read("version.sii").unwrap(), b"SiiNunit {}");
    }
}

#[test]
fn a_size_that_does_not_match_the_inflated_bytes_is_corrupt() {
    // Claims 10 bytes, inflates to 3.
    let mut fs = open(
        Builder::new()
            .lying_file("short.bin", &[1, 2, 3], Store::Zlib, 10)
            .build_v2(),
    )
    .unwrap();
    assert!(matches!(
        fs.read("short.bin"),
        Err(ArchiveError::Corrupt(_))
    ));

    // Claims 10 bytes, inflates to 1 MiB: stops and refuses.
    let mut fs = open(
        Builder::new()
            .lying_file("bomb.bin", &vec![0_u8; 1 << 20], Store::Zlib, 10)
            .build_v2(),
    )
    .unwrap();
    let err = fs.read("bomb.bin").unwrap_err();
    assert!(matches!(err, ArchiveError::Corrupt(_)), "{err}");

    // Plain data whose size and stored size disagree.
    let mut fs = open(
        Builder::new()
            .lying_file("plain.bin", &[1, 2, 3], Store::Plain, 9)
            .build_v2(),
    )
    .unwrap();
    assert!(matches!(
        fs.read("plain.bin"),
        Err(ArchiveError::Corrupt(_))
    ));
}

#[test]
fn an_entry_larger_than_the_limit_is_refused_without_allocating_it() {
    let limits = Limits {
        max_entry_bytes: 1000,
        ..Limits::default()
    };
    let mut fs = HashFs::new(
        Cursor::new(
            Builder::new()
                .lying_file("huge.bin", &[0; 8], Store::Zlib, 0x0fff_ffff)
                .build_v2(),
        ),
        limits,
    )
    .unwrap();
    assert!(matches!(
        fs.read("huge.bin"),
        Err(ArchiveError::TooLarge {
            what: "entry size",
            ..
        })
    ));
}

#[test]
fn unsupported_compression_is_named_not_skipped() {
    let mut fs = open(
        Builder::new()
            .file("gdeflate.bin", &[1, 2, 3], Store::Flagged(3))
            .file("other.bin", &[1, 2, 3], Store::Flagged(5))
            .build_v2(),
    )
    .unwrap();
    // GDeflate is known, but only a texture is read through it, not a plain file.
    assert_eq!(
        fs.find("gdeflate.bin").unwrap().compression(),
        Some(Compression::GDeflate)
    );
    assert!(matches!(
        fs.read("gdeflate.bin"),
        Err(ArchiveError::UnsupportedCompression(3))
    ));
    assert_eq!(
        fs.find("other.bin").unwrap().compression(),
        Some(Compression::Other(5))
    );
    assert!(matches!(
        fs.read("other.bin"),
        Err(ArchiveError::UnsupportedCompression(5))
    ));
}

#[test]
fn a_walk_stops_at_the_file_limit() {
    let limits = Limits {
        max_walk_files: 2,
        ..Limits::default()
    };
    let mut fs = HashFs::new(Cursor::new(sample().build_v2()), limits).unwrap();
    assert!(matches!(
        fs.walk_files(""),
        Err(ArchiveError::TooLarge {
            what: "listed files",
            ..
        })
    ));
}

#[test]
fn a_directory_listing_that_names_its_own_parent_does_not_loop() {
    // Listing of "a" names "/a" (itself). The walk must finish.
    let mut builder = Builder::new();
    builder = builder.file("a/x.txt", b"x", Store::Plain);
    builder.hide_listing = vec!["a".to_owned()];
    let mut raw_listing = Vec::new();
    raw_listing.extend(2_u32.to_le_bytes());
    raw_listing.extend([2, 5]);
    raw_listing.extend(b"/a");
    raw_listing.extend(b"x.txt");
    builder = builder.file_listing_for("a", &raw_listing);
    let mut fs = open(builder.build_v2()).unwrap();
    assert_eq!(fs.walk_files("").unwrap(), ["a/x.txt"]);
}

#[test]
fn a_listing_with_more_names_than_bytes_is_corrupt() {
    let mut builder = Builder::new().file("a/x.txt", b"x", Store::Plain);
    builder.hide_listing = vec!["a".to_owned()];
    let mut raw_listing = Vec::new();
    raw_listing.extend(1000_u32.to_le_bytes());
    raw_listing.extend([1, 2, 3]);
    builder = builder.file_listing_for("a", &raw_listing);
    let mut fs = open(builder.build_v2()).unwrap();
    assert!(matches!(fs.list("a"), Err(ArchiveError::Corrupt(_))));
    // Names that run past the end:
    let mut builder = Builder::new().file("a/x.txt", b"x", Store::Plain);
    builder.hide_listing = vec!["a".to_owned()];
    let mut raw_listing = Vec::new();
    raw_listing.extend(1_u32.to_le_bytes());
    raw_listing.extend([200]);
    raw_listing.extend(b"short");
    builder = builder.file_listing_for("a", &raw_listing);
    let mut fs = open(builder.build_v2()).unwrap();
    assert!(matches!(fs.list("a"), Err(ArchiveError::Corrupt(_))));
}

#[test]
fn duplicate_hashes_resolve_to_the_last_entry() {
    let mut fs = open(
        Builder::new()
            .file("dup.txt", b"first", Store::Plain)
            .file("dup.txt", b"second", Store::Plain)
            .build_v2(),
    )
    .unwrap();
    assert_eq!(fs.entry_count(), 2); // the file and the root directory
    assert_eq!(fs.read("dup.txt").unwrap(), b"second");
}

/// Whatever is done to a valid archive, the reader returns errors; it never
/// panics, hangs or allocates without bound.
#[test]
fn damaged_archives_never_panic() {
    for original in [sample().build_v2(), sample().build_v1()] {
        let walk = |bytes: Vec<u8>| {
            let limits = Limits {
                max_table_bytes: 1 << 20,
                max_entry_bytes: 1 << 20,
                max_entries: 10_000,
                max_walk_files: 1_000,
            };
            if let Ok(mut fs) = HashFs::new(Cursor::new(bytes), limits) {
                let _ = fs.walk_files("");
                for path in [
                    "version.sii",
                    "map/europe.mbd",
                    "map/europe/sec+0000+0000.base",
                ] {
                    let _ = fs.read(path);
                }
                let _ = fs.list("");
                let _ = fs.list("map");
            }
        };
        for len in 0..original.len() {
            walk(original[..len].to_vec());
        }
        for at in 0..original.len() {
            for flip in [0x01_u8, 0x80, 0xff] {
                let mut bytes = original.clone();
                bytes[at] ^= flip;
                walk(bytes);
            }
        }
    }
}

#[test]
fn zlib_helper_roundtrips() {
    assert!(zlib(b"abc").len() > 3);
}

#[test]
fn walk_all_falls_back_to_the_usual_folders_when_the_root_has_no_listing() {
    let mut builder = Builder::new()
        .file("map/europe.mbd", b"m", Store::Plain)
        .file("def/city.sii", b"c", Store::Zlib)
        .file("odd_folder/hidden.txt", b"h", Store::Plain)
        .file("root_file.txt", b"r", Store::Plain);
    builder.hide_listing = vec![String::new()];
    for bytes in [builder.build_v2(), builder.build_v1()] {
        let mut fs = open(bytes).unwrap();
        let walk = scs_archive::walk_all(&mut fs).unwrap();
        assert!(!walk.root_listed);
        // Found under the known folders; the root file and the unknown
        // folder cannot be discovered without a listing.
        assert_eq!(walk.files, ["def/city.sii", "map/europe.mbd"]);
    }
    let mut listed = open(sample().build_v2()).unwrap();
    let walk = scs_archive::walk_all(&mut listed).unwrap();
    assert!(walk.root_listed);
    assert_eq!(walk.files.len(), 5);
}

#[test]
fn names_that_are_not_utf8_are_counted_and_left_out_not_mangled() {
    // A v2 listing of "a" with a good name and one whose bytes are the
    // Windows-1252 em dash (0x97) seen in real mods.
    let mut builder = Builder::new().file("a/ok.txt", b"x", Store::Plain);
    builder.hide_listing = vec!["a".to_owned()];
    let bad: &[u8] = b"bad \x97 kopia.dds";
    let mut raw = Vec::new();
    raw.extend(2_u32.to_le_bytes());
    raw.extend([6, bad.len() as u8]);
    raw.extend(b"ok.txt");
    raw.extend(bad);
    let mut fs = open(builder.file_listing_for("a", &raw).build_v2()).unwrap();
    assert_eq!(fs.hidden_names(), 0);
    assert_eq!(fs.list("a").unwrap().files, ["ok.txt"]);
    assert_eq!(fs.hidden_names(), 1);
    fs.list("a").unwrap(); // listing again does not count again
    assert_eq!(fs.hidden_names(), 1);

    // The same in a v1 text listing.
    let mut builder = Builder::new().file("a/ok.txt", b"x", Store::Plain);
    builder.hide_listing = vec!["a".to_owned()];
    let raw = b"ok.txt\nbad \x97 kopia.dds\n*sub\n*bad\x97dir\n".to_vec();
    let mut fs = open(builder.file_listing_for("a", &raw).build_v1()).unwrap();
    let listing = fs.list("a").unwrap();
    assert_eq!(listing.files, ["ok.txt"]);
    assert_eq!(listing.dirs, ["sub"]);
    assert_eq!(fs.hidden_names(), 2);
}

#[test]
fn a_texture_entry_has_no_plain_data_and_says_so() {
    let mut fs = open(sample().texture("model/x.dds").build_v2()).unwrap();
    assert!(fs.find("model/x.dds").unwrap().size().is_none());
    assert!(matches!(
        fs.read("model/x.dds"),
        Err(ArchiveError::NoPlainData(_))
    ));
    // It is still listed, and other files are unaffected.
    assert!(
        fs.walk_files("")
            .unwrap()
            .contains(&"model/x.dds".to_owned())
    );
    assert_eq!(fs.read("version.sii").unwrap(), b"SiiNunit {}");
}
