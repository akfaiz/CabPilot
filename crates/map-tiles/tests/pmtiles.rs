//! Writing, publishing, verifying and reading a package (PMTiles).

use std::path::{Path, PathBuf};

use map_tiles::{
    Archive, Fingerprint, HomeBox, LayerInfo, MercatorProjection, PackageError, PmtilesPackage,
    PmtilesWriter, ProfileInfo, TileId, VECTOR_SCHEMA_VERSION, VectorInfo, VectorManifest,
    VectorTile, manifest_path,
};
use sha2::{Digest, Sha256};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("cabpilot-pmtiles-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn info() -> VectorInfo {
    VectorInfo {
        map_id: Fingerprint::new().part("a").part("b").finish(),
        source_map_id: Fingerprint::new().part("source").finish(),
        profile: ProfileInfo {
            id: "416C6578".into(),
            name: "Alex".into(),
        },
        game: "ets2".into(),
        module: "europe".into(),
        build_mode: "test".into(),
        game_version: Some("1.62.4.2".into()),
        parser_version: "0.1.0".into(),
        projection: MercatorProjection::new(-1024.0, -1024.0, 2048.0).unwrap(),
        home: None,
        extent: 4096,
        min_zoom: 6,
        max_zoom: 14,
        layers: vec![LayerInfo::roads()],
        capabilities: vec!["roads".into()],
        left_out: vec![],
        warnings: vec![],
    }
}

fn tile(zoom: u8, x: u32, y: u32, byte: u8) -> VectorTile {
    VectorTile {
        id: TileId { zoom, x, y },
        data: vec![byte; 100 + usize::from(byte)],
    }
}

fn build(path: &Path) -> VectorManifest {
    let mut writer = PmtilesWriter::create(path).unwrap();
    writer.add_tile(&tile(6, 32, 31, 1)).unwrap();
    writer.add_tile(&tile(14, 8192, 8191, 2)).unwrap();
    writer.add_tile(&tile(14, 8191, 8192, 3)).unwrap();
    writer.finish(&info()).unwrap()
}

fn sha256_hex(path: &Path) -> String {
    Sha256::digest(std::fs::read(path).unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn a_finished_package_has_a_manifest_that_matches_the_file() {
    let dir = Dir::new("ok");
    let path = dir.path("europe.pmtiles");
    let manifest = build(&path);

    assert_eq!(manifest.sha256, sha256_hex(&path));
    assert_eq!(
        manifest.package_size,
        std::fs::metadata(&path).unwrap().len()
    );
    assert_eq!(manifest.tile_count, 3);
    assert_eq!(manifest.schema_version, VECTOR_SCHEMA_VERSION);
    assert_eq!(manifest.tiles.format, "mvt");
    assert_eq!(manifest.tiles.compression, "gzip");
    assert_eq!(manifest.tiles.scheme, "xyz");
    assert_eq!(manifest.tiles.extent, 4096);
    assert_eq!(manifest.projection.kind, "cabpilot-mercator-v1");
    assert_eq!(manifest.layers, vec!["roads"]);

    // The manifest on disk is the same one, and nothing partial is left behind.
    let on_disk =
        VectorManifest::from_json(&std::fs::read_to_string(manifest_path(&path)).unwrap()).unwrap();
    assert_eq!(on_disk, manifest);
    let names: Vec<String> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.iter().all(|n| !n.ends_with(".partial")), "{names:?}");

    let package = PmtilesPackage::open_verified(&path, &manifest).unwrap();
    assert_eq!(package.tile_count().unwrap(), 3);
}

#[test]
fn it_is_a_standard_pmtiles_v3_archive_of_gzip_vector_tiles() {
    let dir = Dir::new("standard");
    let path = dir.path("m.pmtiles");
    let manifest = build(&path);
    let bytes = std::fs::read(&path).unwrap();

    // The header of the format: magic, version 3, gzip directories and tiles, MVT.
    assert_eq!(&bytes[..7], b"PMTiles");
    assert_eq!(bytes[7], 3);
    let u64_at = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    assert_eq!(u64_at(8), 127, "the root directory follows the header");
    assert_eq!(u64_at(72), 3, "addressed tiles");
    assert_eq!(u64_at(88), 3, "distinct tiles");
    assert_eq!(
        (bytes[96], bytes[97], bytes[98], bytes[99]),
        (1, 2, 2, 1),
        "clustered, gzip, gzip, MVT"
    );
    assert_eq!((bytes[100], bytes[101]), (6, 14));
    // The tile data lies where the header says and holds the tiles, in id order.
    let (data, length) = (u64_at(56) as usize, u64_at(64) as usize);
    assert_eq!(length, 101 + 102 + 103);
    assert_eq!(&bytes[data..data + 101], tile(6, 32, 31, 1).data.as_slice());

    // The reader finds a tile by XYZ.
    let package = PmtilesPackage::open_verified(&path, &manifest).unwrap();
    let found = package
        .tile(TileId {
            zoom: 14,
            x: 8192,
            y: 8191,
        })
        .unwrap()
        .unwrap();
    assert_eq!(found, tile(14, 8192, 8191, 2).data);
    assert_eq!(
        package
            .tile(TileId {
                zoom: 14,
                x: 8192,
                y: 8192
            })
            .unwrap(),
        None
    );

    // Standard metadata for a vector tileset.
    let meta = |name: &str| package.metadata(name).unwrap().unwrap();
    assert_eq!(meta("format"), "pbf");
    assert_eq!(
        (meta("minzoom").as_str(), meta("maxzoom").as_str()),
        ("6", "14")
    );
    assert_eq!(meta("type"), "baselayer");
    let bounds: Vec<f64> = meta("bounds")
        .split(',')
        .map(|v| v.parse().unwrap())
        .collect();
    assert_eq!(bounds.len(), 4);
    assert!(bounds[0] < 0.0 && bounds[1] < 0.0 && bounds[2] > 0.0 && bounds[3] > 0.0);
    let layers: serde_json::Value = serde_json::from_str(&meta("vector_layers")).unwrap();
    assert_eq!(layers[0]["id"], "roads");
    assert_eq!(layers[0]["fields"]["class"], "String");
    // CabPilot's own keys.
    assert_eq!(meta("schema_version"), "1");
    assert_eq!(meta("map_id"), manifest.map_id);
    assert_eq!(meta("source_map_id"), manifest.source_map_id);
    assert_eq!(meta("profile_id"), "416C6578");
    assert_eq!(meta("profile_name"), "Alex");
    let projection: serde_json::Value = serde_json::from_str(&meta("projection")).unwrap();
    assert_eq!(projection["type"], "cabpilot-mercator-v1");
}

#[test]
fn identical_tiles_are_stored_once_and_runs_share_an_entry() {
    let dir = Dir::new("dedupe");
    let path = dir.path("m.pmtiles");
    let mut writer = PmtilesWriter::create(&path).unwrap();
    // Four neighbors with the same bytes, and one apart with other bytes.
    for x in 0..4 {
        writer.add_tile(&tile(10, 500 + x, 500, 7)).unwrap();
    }
    writer.add_tile(&tile(6, 32, 31, 1)).unwrap();
    let manifest = writer.finish(&info()).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let u64_at = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
    assert_eq!(u64_at(72), 5, "addressed tiles");
    assert_eq!(u64_at(88), 2, "distinct tiles");
    assert_eq!(u64_at(64), 107 + 101, "tile data holds each once");
    let package = PmtilesPackage::open_verified(&path, &manifest).unwrap();
    for x in 0..4 {
        let id = TileId {
            zoom: 10,
            x: 500 + x,
            y: 500,
        };
        assert_eq!(package.tile(id).unwrap().unwrap(), tile(10, 0, 0, 7).data);
    }
}

#[test]
fn a_tile_added_twice_is_an_error() {
    let dir = Dir::new("twice");
    let mut writer = PmtilesWriter::create(&dir.path("m.pmtiles")).unwrap();
    writer.add_tile(&tile(6, 32, 31, 1)).unwrap();
    assert!(writer.add_tile(&tile(6, 32, 31, 2)).is_err());
}

#[test]
fn a_package_of_many_tiles_is_read_back_whole() {
    let dir = Dir::new("many");
    let path = dir.path("m.pmtiles");
    let mut writer = PmtilesWriter::create(&path).unwrap();
    let mut want = Vec::new();
    // 64 x 64 tiles with bytes that differ, so the directory has to be split.
    for y in 0..64_u32 {
        for x in 0..64_u32 {
            let data: Vec<u8> = (0..20)
                .map(|k| (x * 31 + y * 17 + k * 7) as u8 ^ (k as u8).wrapping_mul(y as u8))
                .collect();
            let t = VectorTile {
                id: TileId { zoom: 6, x, y },
                data,
            };
            writer.add_tile(&t).unwrap();
            want.push(t);
        }
    }
    let manifest = writer.finish(&info()).unwrap();
    assert_eq!(manifest.tile_count, 4096);
    let package = PmtilesPackage::open_verified(&path, &manifest).unwrap();
    for t in &want {
        assert_eq!(
            package.tile(t.id).unwrap().as_deref(),
            Some(t.data.as_slice())
        );
    }
}

#[test]
fn a_package_that_is_not_what_its_manifest_says_is_refused() {
    let dir = Dir::new("tamper");
    let path = dir.path("m.pmtiles");
    let manifest = build(&path);
    let good = std::fs::read(&path).unwrap();

    // One flipped byte: same size, different digest.
    let mut flipped = good.clone();
    let middle = flipped.len() / 2;
    flipped[middle] ^= 0xff;
    std::fs::write(&path, &flipped).unwrap();
    assert!(matches!(
        PmtilesPackage::open_verified(&path, &manifest),
        Err(PackageError::Mismatch(m)) if m.contains("sha256")
    ));

    // Cut short.
    std::fs::write(&path, &good[..good.len() - 100]).unwrap();
    assert!(matches!(
        PmtilesPackage::open_verified(&path, &manifest),
        Err(PackageError::Mismatch(m)) if m.contains("bytes")
    ));

    // Another map's manifest.
    std::fs::write(&path, &good).unwrap();
    let mut other = manifest.clone();
    other.map_id = Fingerprint::new().part("other").finish();
    assert!(matches!(
        PmtilesPackage::open_verified(&path, &other),
        Err(PackageError::Mismatch(m)) if m.contains("map_id")
    ));
    let mut other = manifest.clone();
    other.source_map_id = "blake3:other".into();
    assert!(matches!(
        PmtilesPackage::open_verified(&path, &other),
        Err(PackageError::Mismatch(m)) if m.contains("source")
    ));
    // A package for another profile is not this one.
    let mut other = manifest.clone();
    other.profile = ProfileInfo {
        id: "46696E6E".into(),
        name: "Finn".into(),
    };
    assert!(matches!(
        PmtilesPackage::open_verified(&path, &other),
        Err(PackageError::Mismatch(m)) if m.contains("profile")
    ));
    // The untouched file still opens.
    PmtilesPackage::open_verified(&path, &manifest).unwrap();
}

#[test]
fn a_file_that_is_not_a_pmtiles_v3_archive_is_refused() {
    let dir = Dir::new("schema");
    let path = dir.path("m.pmtiles");
    let manifest = build(&path);
    let good = std::fs::read(&path).unwrap();

    for (what, at, value) in [
        ("magic", 0, b'X'),
        ("version", 7, 2),
        ("tile compression", 98, 1),
        ("tile type", 99, 2),
    ] {
        let mut bytes = good.clone();
        bytes[at] = value;
        std::fs::write(&path, &bytes).unwrap();
        // Re-seal the manifest to the altered file so only the format check can refuse it.
        let mut sealed = manifest.clone();
        sealed.sha256 = sha256_hex(&path);
        sealed.package_size = bytes.len() as u64;
        assert!(
            matches!(
                PmtilesPackage::open_verified(&path, &sealed),
                Err(PackageError::Format(_))
            ),
            "a changed {what} was accepted"
        );
    }
    // A file shorter than a header.
    std::fs::write(&path, b"PMTiles").unwrap();
    let mut sealed = manifest.clone();
    sealed.sha256 = sha256_hex(&path);
    sealed.package_size = 7;
    assert!(matches!(
        PmtilesPackage::open_verified(&path, &sealed),
        Err(PackageError::Format(_))
    ));
}

#[test]
fn nothing_appears_at_the_name_until_the_build_is_finished() {
    let dir = Dir::new("partial");
    let path = dir.path("m.pmtiles");
    {
        let mut writer = PmtilesWriter::create(&path).unwrap();
        writer.add_tile(&tile(6, 32, 31, 1)).unwrap();
        // Dropped without `finish`: a cut-off build.
    }
    assert!(!path.exists());
    assert!(!manifest_path(&path).exists());

    // A known-good package stays until a new one is complete.
    let manifest = build(&path);
    {
        let mut writer = PmtilesWriter::create(&path).unwrap();
        writer.add_tile(&tile(6, 1, 1, 9)).unwrap();
    }
    PmtilesPackage::open_verified(&path, &manifest).unwrap();
}

#[test]
fn the_files_hold_no_path_of_the_users_machine() {
    let dir = Dir::new("paths");
    let path = dir.path("m.pmtiles");
    let manifest = build(&path);
    let bytes = std::fs::read(&path).unwrap();
    let manifest_text = std::fs::read_to_string(manifest_path(&path)).unwrap();
    let temp = std::env::temp_dir().to_string_lossy().into_owned();
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default();
    for needle in [temp.as_str(), "cabpilot-pmtiles-", user.as_str()] {
        if needle.is_empty() {
            continue;
        }
        assert!(!manifest_text.contains(needle), "manifest holds {needle}");
        assert!(
            !bytes.windows(needle.len()).any(|w| w == needle.as_bytes()),
            "package holds {needle}"
        );
    }
    assert!(manifest.warnings.is_empty());
}

#[test]
fn the_same_input_gives_the_same_bytes() {
    let dir = Dir::new("same");
    let (a, b) = (dir.path("a.pmtiles"), dir.path("b.pmtiles"));
    let (ma, mb) = (build(&a), build(&b));
    assert_eq!(ma.sha256, mb.sha256);
    assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
}

#[test]
fn pictures_are_stored_by_name_and_read_back() {
    let dir = Dir::new("images");
    let path = dir.path("pictures.pmtiles");
    let mut writer = PmtilesWriter::create(&path).unwrap();
    writer.add_tile(&tile(6, 32, 31, 1)).unwrap();
    writer.add_image("itcc", &[1, 2, 3]).unwrap();
    writer.add_image("other", &[9]).unwrap();
    writer.add_image("itcc", &[4, 5]).unwrap(); // the later one stays
    let manifest = writer.finish(&info()).unwrap();
    let package = PmtilesPackage::open_verified(&path, &manifest).unwrap();
    assert_eq!(package.image("itcc").unwrap(), Some(vec![4, 5]));
    assert_eq!(package.image("other").unwrap(), Some(vec![9]));
    assert_eq!(package.image("missing").unwrap(), None);
}

#[test]
fn the_heights_follow_the_pictures_and_are_read_back() {
    let dir = Dir::new("heights");
    let path = dir.path("m.pmtiles");
    let mut writer = PmtilesWriter::create(&path).unwrap();
    writer.add_tile(&tile(6, 32, 31, 1)).unwrap();
    writer.add_image("itcc", &[1, 2, 3]).unwrap();
    writer.set_heights(vec![7, 8, 9, 10]);
    let manifest = writer.finish(&info()).unwrap();
    let package = PmtilesPackage::open_verified(&path, &manifest).unwrap();
    assert_eq!(package.heights().unwrap(), Some(vec![7, 8, 9, 10]));
    assert_eq!(package.image("itcc").unwrap(), Some(vec![1, 2, 3]));
    assert_eq!(package.image_names().collect::<Vec<_>>(), ["itcc"]);

    // By range, as a PMTiles client reads: cut at the end of the archive, never past it.
    let range = |first, last| package.archive_range(Archive::Heights, first, last);
    assert_eq!(range(1, 2).unwrap(), Some(vec![8, 9]));
    assert_eq!(range(2, 16_383).unwrap(), Some(vec![9, 10]));
    assert!(range(4, 5).is_err());
    assert!(range(2, 1).is_err());
    let file = std::fs::read(&path).unwrap();
    let head = package.archive_range(Archive::Map, 0, 126).unwrap();
    assert_eq!(head.as_deref(), Some(&file[..127]));

    let without = dir.path("n.pmtiles");
    let manifest = build(&without);
    let package = PmtilesPackage::open_verified(&without, &manifest).unwrap();
    assert_eq!(package.heights().unwrap(), None);
    let range = package.archive_range(Archive::Heights, 0, 1).unwrap();
    assert_eq!(range, None);
    assert_eq!(package.image_names().count(), 0);
}

#[test]
fn the_games_part_of_the_map_is_told_when_there_is_more_than_that() {
    let dir = Dir::new("home");
    let home = HomeBox {
        min_x: -500.0,
        min_z: -400.0,
        max_x: 300.0,
        max_z: 200.0,
    };
    let written = |name: &str, home: Option<HomeBox>| {
        let path = dir.path(name);
        let mut writer = PmtilesWriter::create(&path).unwrap();
        writer.add_tile(&tile(6, 32, 31, 1)).unwrap();
        let manifest = writer.finish(&VectorInfo { home, ..info() }).unwrap();
        let package = PmtilesPackage::open_verified(&path, &manifest).unwrap();
        (manifest, package.view().unwrap().home)
    };
    let (manifest, seen) = written("with.pmtiles", Some(home));
    assert_eq!((manifest.home, seen), (Some(home), Some(home)));
    let json = serde_json::to_value(&manifest).unwrap();
    assert_eq!(json["home"]["minX"], -500.0);
    assert_eq!(json["home"]["maxZ"], 200.0);

    // Without one the manifest does not name it, and reads as before.
    let (manifest, seen) = written("without.pmtiles", None);
    assert_eq!((manifest.home, seen), (None, None));
    let json = serde_json::to_string(&manifest).unwrap();
    assert!(!json.contains("home"), "{json}");
    assert_eq!(VectorManifest::from_json(&json).unwrap(), manifest);

    // One that leaves the map is not used.
    let outside = HomeBox {
        max_x: 5000.0,
        ..home
    };
    assert_eq!(written("outside.pmtiles", Some(outside)).1, None);
}

/// The small archive the Kotlin tests open (`docs/protocol/fixtures/package.pmtiles`): the
/// writer's output for a fixed input. The compressed bytes depend on the compressor the
/// build links, so the fixture is read, not compared byte for byte: it must hold what the
/// writer puts in. `CABPILOT_UPDATE_FIXTURES=1 cargo test -p map-tiles --test pmtiles`
/// rewrites it.
#[test]
fn the_shared_fixture_holds_what_the_writer_writes() {
    let dir = Dir::new("fixture");
    let path = dir.path("package.pmtiles");
    let mut writer = PmtilesWriter::create(&path).unwrap();
    writer.add_tile(&tile(6, 32, 31, 1)).unwrap();
    writer.add_tile(&tile(14, 8192, 8191, 2)).unwrap();
    writer
        .add_image("itcc", &[0x89, b'P', b'N', b'G', 1, 2, 3])
        .unwrap();
    writer.add_image("facility-gas", &[9, 8, 7, 6]).unwrap();
    writer.finish(&info()).unwrap();
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/protocol/fixtures/package.pmtiles");
    if std::env::var_os("CABPILOT_UPDATE_FIXTURES").is_some() {
        std::fs::copy(&path, &fixture).unwrap();
    }
    let package = PmtilesPackage::open(&fixture).unwrap();
    let meta = |name: &str| package.metadata(name).unwrap().unwrap();
    assert_eq!(meta("schema_version"), "1");
    assert_eq!(meta("format"), "pbf");
    assert_eq!(meta("profile_id"), "416C6578");
    assert_eq!(meta("profile_name"), "Alex");
    assert_eq!(meta("minzoom"), "6");
    assert_eq!(package.tile_count().unwrap(), 2);
    let view = package.view().unwrap();
    assert_eq!((view.min_zoom, view.max_zoom), (6, 14));
    assert_eq!(view.projection, info().projection);
    let id = TileId {
        zoom: 14,
        x: 8192,
        y: 8191,
    };
    assert_eq!(
        package.tile(id).unwrap().unwrap(),
        tile(14, 8192, 8191, 2).data
    );
    assert_eq!(
        package.image("facility-gas").unwrap(),
        Some(vec![9, 8, 7, 6])
    );
    assert_eq!(
        package.image("itcc").unwrap(),
        Some(vec![0x89, b'P', b'N', b'G', 1, 2, 3])
    );
}

/// The archive with heights the Kotlin tests open (`package-heights.pmtiles`), rewritten as
/// the one above. The heights are bytes 0 to 199 and not a real archive: both sides hand
/// them on without a look inside.
#[test]
fn the_shared_fixture_with_heights_holds_what_the_writer_writes() {
    let dir = Dir::new("fixture-heights");
    let path = dir.path("package-heights.pmtiles");
    let heights: Vec<u8> = (0..200).collect();
    let mut writer = PmtilesWriter::create(&path).unwrap();
    writer.add_tile(&tile(6, 32, 31, 1)).unwrap();
    writer.add_image("itcc", &[1, 2, 3]).unwrap();
    writer.set_heights(heights.clone());
    writer.finish(&info()).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/protocol/fixtures/package-heights.pmtiles");
    if std::env::var_os("CABPILOT_UPDATE_FIXTURES").is_some() {
        std::fs::copy(&path, &fixture).unwrap();
    }
    let package = PmtilesPackage::open(&fixture).unwrap();
    assert_eq!(package.heights().unwrap(), Some(heights));
    assert_eq!(package.image("itcc").unwrap(), Some(vec![1, 2, 3]));
}
