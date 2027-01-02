//! The ZIP reader and the format sniffing in `open`, including hostile names,
//! lying sizes and damaged files.

mod support;

use std::io::{Cursor, Write};
use std::path::PathBuf;

use scs_archive::{Archive, ArchiveError, Format, Limits, Version, ZipFs};
use zip::CompressionMethod;
use zip::unstable::write::FileOptionsExt as _;
use zip::write::{SimpleFileOptions, ZipWriter};

fn zip_with(entries: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data, method) in entries {
        let options = SimpleFileOptions::default().compression_method(*method);
        if name.ends_with('/') {
            writer.add_directory(*name, options).unwrap();
        } else {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

fn sample() -> Vec<u8> {
    zip_with(&[
        ("version.sii", b"SiiNunit {}", CompressionMethod::Stored),
        ("map/", b"", CompressionMethod::Stored),
        ("map/mod.mbd", &[9; 300], CompressionMethod::Deflated),
        (
            "map/mod/sec+0000+0000.base",
            b"base",
            CompressionMethod::Deflated,
        ),
        ("def/city.sii", b"city", CompressionMethod::Stored),
    ])
}

fn open(bytes: Vec<u8>) -> Result<ZipFs<Cursor<Vec<u8>>>, ArchiveError> {
    ZipFs::new(Cursor::new(bytes), Limits::default())
}

#[test]
fn stored_and_deflated_files_read_back() {
    let mut zip = open(sample()).unwrap();
    assert_eq!(zip.format(), Format::Zip);
    assert_eq!(zip.read("version.sii").unwrap(), b"SiiNunit {}");
    assert_eq!(zip.read("map/mod.mbd").unwrap(), vec![9; 300]);
    assert_eq!(zip.read("/def/city.sii/").unwrap(), b"city");
}

#[test]
fn listings_include_directories_with_no_entry_of_their_own() {
    let mut zip = open(sample()).unwrap();
    let root = zip.list("").unwrap();
    assert_eq!(root.dirs, ["def", "map"]);
    assert_eq!(root.files, ["version.sii"]);
    let map = zip.list("map").unwrap();
    assert_eq!(map.dirs, ["mod"]);
    assert_eq!(map.files, ["mod.mbd"]);
    assert_eq!(
        zip.walk_files("").unwrap(),
        [
            "def/city.sii",
            "map/mod.mbd",
            "map/mod/sec+0000+0000.base",
            "version.sii"
        ]
    );
    assert_eq!(zip.walk_files("map/mod").unwrap().len(), 1);
    assert!(zip.is_directory("map/mod"));
    assert!(zip.exists("version.sii") && !zip.is_directory("version.sii"));
}

#[test]
fn wrong_kind_and_missing_names_are_errors() {
    let mut zip = open(sample()).unwrap();
    assert!(matches!(zip.read("map"), Err(ArchiveError::WrongKind(_))));
    assert!(matches!(
        zip.list("version.sii"),
        Err(ArchiveError::WrongKind(_))
    ));
    assert!(matches!(zip.read("nope"), Err(ArchiveError::NotFound(_))));
    assert!(matches!(
        zip.walk_files("nope"),
        Err(ArchiveError::NotFound(_))
    ));
}

#[test]
fn names_that_could_escape_a_folder_are_never_exposed() {
    let bytes = zip_with(&[
        ("good/file.txt", b"ok", CompressionMethod::Stored),
        ("../evil.txt", b"x", CompressionMethod::Stored),
        ("a/../../evil2.txt", b"x", CompressionMethod::Stored),
        ("/etc/passwd", b"x", CompressionMethod::Stored),
        ("C:/windows/evil3.txt", b"x", CompressionMethod::Stored),
        ("a//b.txt", b"x", CompressionMethod::Stored),
        ("./dot.txt", b"x", CompressionMethod::Stored),
        ("back\\slash.txt", b"x", CompressionMethod::Stored),
    ]);
    let mut zip = open(bytes).unwrap();
    let files = zip.walk_files("").unwrap();
    // "/etc/passwd" becomes "etc/passwd" (leading slash dropped, still inside);
    // backslashes become separators. Everything with .. or a drive is gone.
    assert_eq!(files, ["back/slash.txt", "etc/passwd", "good/file.txt"]);
    for bad in [
        "../evil.txt",
        "a/../../evil2.txt",
        "C:/windows/evil3.txt",
        "a//b.txt",
    ] {
        assert!(!zip.exists(bad), "{bad}");
        assert!(zip.read(bad).is_err(), "{bad}");
    }
    for file in &files {
        assert!(
            !file
                .split('/')
                .any(|p| p.is_empty() || p == ".." || p == "." || p.contains(':')),
            "{file}"
        );
    }
    assert_eq!(zip.skipped_entries(), 5);
}

#[test]
fn an_entry_over_the_size_limit_is_refused() {
    let bytes = zip_with(&[("big.bin", &vec![0; 5000], CompressionMethod::Deflated)]);
    let limits = Limits {
        max_entry_bytes: 1000,
        ..Limits::default()
    };
    let mut zip = ZipFs::new(Cursor::new(bytes), limits).unwrap();
    assert!(matches!(
        zip.read("big.bin"),
        Err(ArchiveError::TooLarge {
            what: "entry size",
            ..
        })
    ));
}

#[test]
fn too_many_entries_are_refused() {
    let limits = Limits {
        max_entries: 2,
        ..Limits::default()
    };
    assert!(matches!(
        ZipFs::new(Cursor::new(sample()), limits),
        Err(ArchiveError::TooLarge {
            what: "entry count",
            ..
        })
    ));
}

/// Writes `value` over the little-endian u32 at `at` in every header that
/// starts with `signature`.
fn patch_u32(bytes: &mut [u8], signature: &[u8; 4], at: usize, value: u32) -> usize {
    let mut patched = 0;
    for i in 0..bytes.len().saturating_sub(at + 4) {
        if &bytes[i..i + 4] == signature {
            bytes[i + at..i + at + 4].copy_from_slice(&value.to_le_bytes());
            patched += 1;
        }
    }
    patched
}

#[test]
fn a_header_that_understates_the_size_is_caught_not_trusted() {
    // 1 MiB of zeros deflates to about a kilobyte: the classic bomb shape.
    let mut bytes = zip_with(&[("bomb.bin", &vec![0; 1 << 20], CompressionMethod::Deflated)]);
    // Central directory entry: uncompressed size at +24; local header: +22.
    assert_eq!(patch_u32(&mut bytes, b"PK\x01\x02", 24, 10), 1);
    assert_eq!(patch_u32(&mut bytes, b"PK\x03\x04", 22, 10), 1);
    let mut zip = open(bytes).unwrap();
    let err = zip.read("bomb.bin").unwrap_err();
    assert!(matches!(err, ArchiveError::Corrupt(_)), "{err}");
}

#[test]
fn a_header_that_overstates_the_size_is_caught() {
    let mut bytes = zip_with(&[("short.bin", &[1, 2, 3], CompressionMethod::Deflated)]);
    patch_u32(&mut bytes, b"PK\x01\x02", 24, 500);
    patch_u32(&mut bytes, b"PK\x03\x04", 22, 500);
    let mut zip = open(bytes).unwrap();
    assert!(zip.read("short.bin").is_err());
}

#[test]
fn a_flipped_data_byte_fails_the_checksum() {
    let mut bytes = zip_with(&[("data.bin", &[5; 64], CompressionMethod::Stored)]);
    let at = bytes.windows(4).position(|w| w == [5, 5, 5, 5]).unwrap();
    bytes[at] ^= 0xff;
    let mut zip = open(bytes).unwrap();
    assert!(zip.read("data.bin").is_err());
}

/// Mark every entry as encrypted in the central directory and give it a false checksum and a false method in the local
/// header, over data that stays plain, as some mods are made.
fn lock(bytes: &mut [u8]) {
    for i in 0..bytes.len() - 20 {
        if &bytes[i..i + 4] == b"PK\x01\x02" {
            bytes[i + 8] |= 1;
            bytes[i + 16] ^= 0xff;
        } else if &bytes[i..i + 4] == b"PK\x03\x04" {
            bytes[i + 8] = 1;
            bytes[i + 14] ^= 0x55;
        }
    }
}

#[test]
fn encrypted_entries_are_refused_not_read() {
    for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        let options = SimpleFileOptions::default()
            .compression_method(method)
            .with_deprecated_encryption(b"password")
            .unwrap();
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        writer.start_file("secret.bin", options).unwrap();
        writer.write_all(&[7; 300]).unwrap();
        let mut zip = open(writer.finish().unwrap().into_inner()).unwrap();
        let err = zip.read("secret.bin").unwrap_err();
        assert!(matches!(err, ArchiveError::Encrypted(_)), "{err}");
    }
}

#[test]
fn plain_entries_that_are_only_marked_as_encrypted_are_read() {
    let mut bytes = sample();
    lock(&mut bytes);
    let mut zip = open(bytes).unwrap();
    assert_eq!(zip.read("version.sii").unwrap(), b"SiiNunit {}");
    assert_eq!(zip.read("map/mod.mbd").unwrap(), vec![9; 300]);
    assert_eq!(zip.read("map/mod/sec+0000+0000.base").unwrap(), b"base");
}

#[test]
fn a_marked_entry_must_give_exactly_its_declared_size() {
    for method in [CompressionMethod::Stored, CompressionMethod::Deflated] {
        for claimed in [0_u32, 299, 301] {
            let mut bytes = zip_with(&[("a.bin", &[9; 300], method)]);
            lock(&mut bytes);
            let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
            bytes[central + 24..central + 28].copy_from_slice(&claimed.to_le_bytes());
            let err = open(bytes).unwrap().read("a.bin").unwrap_err();
            assert!(matches!(err, ArchiveError::Encrypted(_)), "{err}");
        }
    }
}

#[test]
fn a_marked_entry_keeps_to_the_size_limit() {
    let mut bytes = zip_with(&[("a.bin", &[9; 300], CompressionMethod::Deflated)]);
    lock(&mut bytes);
    let limits = Limits {
        max_entry_bytes: 299,
        ..Limits::default()
    };
    let err = ZipFs::new(Cursor::new(bytes), limits)
        .unwrap()
        .read("a.bin")
        .unwrap_err();
    assert!(matches!(err, ArchiveError::TooLarge { .. }), "{err}");
}

#[test]
fn a_false_checksum_without_the_mark_is_still_damage() {
    let mut bytes = zip_with(&[("a.bin", b"hello", CompressionMethod::Stored)]);
    let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
    bytes[central + 16] ^= 0xff;
    let err = open(bytes).unwrap().read("a.bin").unwrap_err();
    assert!(matches!(err, ArchiveError::Corrupt(_)), "{err}");
}

#[test]
fn files_that_are_not_zip_are_refused() {
    assert!(open(Vec::new()).is_err());
    assert!(open(vec![0; 200]).is_err());
    assert!(open(b"SCS# not a zip".to_vec()).is_err());
}

fn temp(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("scs-archive-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn open_chooses_the_reader_from_the_first_bytes_not_the_extension() {
    let hash = support::Builder::new()
        .file("a.txt", b"a", support::Store::Plain)
        .build_v2();
    // Deliberately swapped extensions.
    let as_zip_named = temp("really-hashfs.zip", &hash);
    let as_hash_named = temp("really-zip.scs", &sample());
    let garbage = temp("garbage.scs", b"hello world, not an archive");

    let mut a = scs_archive::open(&as_zip_named, Limits::default()).unwrap();
    assert_eq!(a.format(), Format::HashFs(Version::V2));
    assert_eq!(a.read("a.txt").unwrap(), b"a");

    let mut b = scs_archive::open(&as_hash_named, Limits::default()).unwrap();
    assert_eq!(b.format(), Format::Zip);
    assert_eq!(b.read("def/city.sii").unwrap(), b"city");

    assert!(scs_archive::open(&garbage, Limits::default()).is_err());
    assert!(scs_archive::open(&garbage.with_file_name("missing.scs"), Limits::default()).is_err());
    let _ = std::fs::remove_dir_all(as_zip_named.parent().unwrap());
}

#[test]
fn damaged_zips_never_panic() {
    let original = sample();
    let walk = |bytes: Vec<u8>| {
        let limits = Limits {
            max_entries: 1000,
            max_entry_bytes: 1 << 20,
            max_walk_files: 1000,
            ..Limits::default()
        };
        if let Ok(mut zip) = ZipFs::new(Cursor::new(bytes), limits) {
            let _ = zip.walk_files("");
            for path in ["version.sii", "map/mod.mbd", "def/city.sii", "map"] {
                let _ = zip.read(path);
            }
            let _ = zip.list("map");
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
