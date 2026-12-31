//! The game log's list of active mods, resolved to files.
//! The log lines below have the shape of a real `game.log.txt` (the mod names
//! are public mods); the folders are built in a temporary directory.

use std::path::{Path, PathBuf};

use scs_vfs::{ModSource, Resolution, parse_game_log, resolve_mods, workshop_folder};

const LOG: &str = "\
00:00:00.365 : [ufs] Loaded pack set version 1.62.4.2 created at 1797248002
00:00:22.847 : [sdk] Initializing device 'TruckSim GPS' as 'tsgps_sync'
00:00:26.172 : [mods] Active 4 mods (local: 2, workshop: 2)
00:00:26.172 : [mods] Active local mod PNG_PE_BASE_1 (name: PNG: PE-BASE1, version: 1.5, author: DamianSVW)
00:00:26.172 : [mods] Active local mod zPNG_PE_RAIN (name: PNG: PE-RAIN, version: 1.5, author: DamianSVW)
00:00:26.172 : [mods] Active workshop mod ID 648591060 (name: Sound Fixes Pack v26.86 - ETS2, version: 26.86, author: Drive Safely)
00:00:26.172 : [mods] Active workshop mod ID 3783044663 (name: DAF Paccar MX-13 Stock sound (v3), version: 3.0, author: SCS Software & Slav Jerry)
00:00:26.173 : [hashfs] PNG_PE_BASE_1.scs: Created, 2758 entries
";

/// A temporary directory removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cabpilot-vfs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_log_gives_the_game_version_and_the_mods_in_mount_order() {
    let log = parse_game_log(LOG);
    assert_eq!(log.game_version.as_deref(), Some("1.62.4.2"));
    let seen: Vec<_> = log
        .mods
        .iter()
        .map(|m| (m.source, m.id.as_str(), m.name.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (ModSource::Local, "PNG_PE_BASE_1", "PNG: PE-BASE1"),
            (ModSource::Local, "zPNG_PE_RAIN", "PNG: PE-RAIN"),
            (
                ModSource::Workshop,
                "648591060",
                "Sound Fixes Pack v26.86 - ETS2"
            ),
            (
                ModSource::Workshop,
                "3783044663",
                "DAF Paccar MX-13 Stock sound (v3)"
            ),
        ]
    );
    assert_eq!(log.mods[0].version, "1.5");
    assert_eq!(log.mods[0].author, "DamianSVW");
    assert_eq!(log.mods[3].author, "SCS Software & Slav Jerry");
}

#[test]
fn a_later_session_replaces_the_earlier_list_and_odd_lines_are_ignored() {
    let text = format!(
        "{LOG}\
         garbage line\n\
         [mods] Active local mod broken (name: no closing\n\
         [mods] Active 1 mods (local: 1, workshop: 0)\n\
         [mods] Active local mod only_one (name: One, version: 2, author: A)\n"
    );
    let log = parse_game_log(&text);
    assert_eq!(log.mods.len(), 1);
    assert_eq!(log.mods[0].id, "only_one");
    assert_eq!(parse_game_log("").mods.len(), 0);
    assert_eq!(parse_game_log("").game_version, None);
}

#[test]
fn local_mods_resolve_to_scs_zip_folder_or_nothing() {
    let dir = Dir::new("local");
    dir.file("a.scs", b"x");
    dir.file("b.zip", b"x");
    dir.file("c/inside.txt", b"x");
    let mods = parse_game_log(
        "[mods] Active local mod a (name: A, version: 1, author: x)\n\
         [mods] Active local mod b (name: B, version: 1, author: x)\n\
         [mods] Active local mod c (name: C, version: 1, author: x)\n\
         [mods] Active local mod d (name: D, version: 1, author: x)\n",
    )
    .mods;
    let resolved = resolve_mods(&mods, None, dir.path(), &dir.path().join("none"));
    assert_eq!(
        resolved[0].resolution,
        Resolution::File(dir.path().join("a.scs"))
    );
    assert_eq!(
        resolved[1].resolution,
        Resolution::File(dir.path().join("b.zip"))
    );
    assert_eq!(
        resolved[2].resolution,
        Resolution::Folder(dir.path().join("c"))
    );
    assert!(matches!(resolved[3].resolution, Resolution::Missing(_)));
    // Without the folder there is no telling whether the mod is installed.
    let nowhere = resolve_mods(&mods, None, &dir.path().join("none"), dir.path());
    assert!(matches!(nowhere[3].resolution, Resolution::Unresolved(_)));
}

#[test]
fn a_workshop_item_is_missing_only_if_the_workshop_folder_is_there() {
    let work = Dir::new("workshop-missing");
    work.file("100/versions.sii", b"");
    let mods = parse_game_log(
        "[mods] Active workshop mod ID 200 (name: A, version: 1, author: x)\n\
         [mods] Active workshop mod ID 100 (name: B, version: 1, author: x)\n",
    )
    .mods;
    let r = resolve_mods(&mods, None, work.path(), work.path());
    assert!(matches!(r[0].resolution, Resolution::Missing(_)));
    assert!(
        matches!(r[1].resolution, Resolution::Unresolved(_)),
        "an item that is there without a usable package is not missing"
    );
    let r = resolve_mods(&mods, None, work.path(), &work.path().join("none"));
    assert!(matches!(r[0].resolution, Resolution::Unresolved(_)));
}

#[test]
fn names_that_could_leave_the_folder_are_refused() {
    let dir = Dir::new("traversal");
    dir.file("secret.scs", b"x");
    let work = Dir::new("traversal-work");
    let bad = [
        "../secret",
        "..",
        ".",
        "",
        "a/b",
        "a\\b",
        "C:evil",
        "x\0y",
        "ads:stream",
    ];
    let mods: Vec<_> = bad
        .iter()
        .flat_map(|id| {
            let line = format!("[mods] Active local mod {id} (name: N, version: 1, author: a)");
            parse_game_log(&line).mods
        })
        .collect();
    // An empty id has no mod line at all; the rest must each be refused.
    for m in resolve_mods(&mods, None, &dir.path().join("mod"), work.path()) {
        assert!(
            matches!(m.resolution, Resolution::Unresolved(_)),
            "{:?} was accepted",
            m.active.id
        );
    }
    for id in ["", "12a", "../1", "1/2", " 12", "-1"] {
        let mod_ = scs_vfs::ActiveMod {
            source: ModSource::Workshop,
            id: id.to_owned(),
            name: String::new(),
            version: String::new(),
            author: String::new(),
        };
        let r = resolve_mods(&[mod_], None, dir.path(), work.path());
        assert!(
            matches!(r[0].resolution, Resolution::Unresolved(_)),
            "workshop id {id:?} was accepted"
        );
    }
}

fn workshop_mod(id: &str, versions: &str) -> scs_vfs::ActiveMod {
    let _ = versions;
    scs_vfs::ActiveMod {
        source: ModSource::Workshop,
        id: id.to_owned(),
        name: "W".to_owned(),
        version: "1".to_owned(),
        author: "a".to_owned(),
    }
}

#[test]
fn a_workshop_item_uses_the_package_that_fits_the_game_version() {
    let work = Dir::new("workshop");
    work.file(
        "100/versions.sii",
        b"SiiNunit\n{\n\
package_version_info : .sound\n{\n\tpackage_name: \"sound\"\n\tcompatible_versions[]: \"1.62.*\"\n}\n\
package_version_info : .old\n{\n\tpackage_name: \"old_content\"\n\tcompatible_versions[]: \"1.61.*\"\n}\n\
package_version_info : .info.downgrade\n{\n\tpackage_name: \"downgrade_info_package\"\n\tinformational: false\n}\n}",
    );
    work.file("100/sound.scs", b"x");
    work.file("100/old_content.scs", b"x");
    work.file("100/downgrade_info_package.scs", b"x");
    let m = [workshop_mod("100", "")];
    let local = work.path().join("nomod");

    let r = resolve_mods(&m, Some("1.62.4.2"), &local, work.path());
    assert_eq!(
        r[0].resolution,
        Resolution::File(work.path().join("100/sound.scs"))
    );
    let r = resolve_mods(&m, Some("1.61.0.1"), &local, work.path());
    assert_eq!(
        r[0].resolution,
        Resolution::File(work.path().join("100/old_content.scs"))
    );
    // A package that lists no versions fits any game version, so an item
    // that has one (the real one does) never ends up unresolved.
    let r = resolve_mods(&m, Some("1.6"), &local, work.path());
    assert_eq!(
        r[0].resolution,
        Resolution::File(work.path().join("100/downgrade_info_package.scs"))
    );
}

#[test]
fn a_version_pattern_matches_whole_parts_and_an_unknown_version_matches_no_pattern() {
    let work = Dir::new("workshop-patterns");
    work.file(
        "101/versions.sii",
        b"package_version_info : .s\n{\n package_name: \"sound\"\n compatible_versions[]: \"1.62.*\"\n compatible_versions[]: \"1.50.3\"\n}\n",
    );
    work.file("101/sound.scs", b"x");
    let m = [workshop_mod("101", "")];
    let local = work.path().join("nomod");
    let fits = |version: Option<&str>| {
        matches!(
            resolve_mods(&m, version, &local, work.path())[0].resolution,
            Resolution::File(_)
        )
    };
    assert!(fits(Some("1.62.4.2")));
    assert!(fits(Some("1.62.0")));
    assert!(fits(Some("1.50.3")));
    // "1.6" is not "1.62.*"; "1.50.3.1" is longer than the pattern "1.50.3";
    // "1.620.1" shares a prefix of characters but not a part.
    assert!(!fits(Some("1.6")));
    assert!(!fits(Some("1.50.3.1")));
    assert!(!fits(Some("1.620.1")));
    assert!(!fits(None));
}

#[test]
fn a_workshop_item_without_version_list_or_with_a_folder_package() {
    let work = Dir::new("workshop2");
    work.file(
        "200/versions.sii",
        b"SiiNunit\n{\npackage_version_info : .universal\n{\n    package_name: \"universal\"\n}\n}",
    );
    work.file("200/universal/manifest.sii", b"x");
    work.file("300/universal.zip", b"x");
    work.file(
        "300/versions.sii",
        b"package_version_info : .u\n{\n package_name: \"universal\"\n}\n",
    );
    // No versions.sii at all: nothing is known about the item.
    work.file("400/some.scs", b"x");
    let local = work.path().join("nomod");
    let r = resolve_mods(
        &[
            workshop_mod("200", ""),
            workshop_mod("300", ""),
            workshop_mod("400", ""),
        ],
        Some("1.62.4.2"),
        &local,
        work.path(),
    );
    assert_eq!(
        r[0].resolution,
        Resolution::Folder(work.path().join("200/universal"))
    );
    assert_eq!(
        r[1].resolution,
        Resolution::File(work.path().join("300/universal.zip"))
    );
    assert!(matches!(r[2].resolution, Resolution::Unresolved(_)));
}

#[test]
fn a_package_name_in_versions_sii_cannot_leave_the_item_folder() {
    let work = Dir::new("workshop3");
    work.file(
        "500/versions.sii",
        b"package_version_info : .u\n{\n package_name: \"../other\"\n}\n",
    );
    work.file("other.scs", b"x");
    let r = resolve_mods(
        &[workshop_mod("500", "")],
        None,
        &work.path().join("nomod"),
        work.path(),
    );
    assert!(matches!(r[0].resolution, Resolution::Unresolved(_)));
}

#[test]
fn the_workshop_folder_follows_from_the_game_folder() {
    let game = Path::new("E:/SteamLibrary/steamapps/common/Euro Truck Simulator 2");
    assert_eq!(
        workshop_folder(game),
        Some(PathBuf::from(
            "E:/SteamLibrary/steamapps/workshop/content/227300"
        ))
    );
    // A folder that is not inside steamapps/common has no workshop folder.
    assert_eq!(workshop_folder(Path::new("D:/Games/ETS2")), None);
    assert_eq!(workshop_folder(Path::new("ETS2")), None);

    // An installation with ATS's program has ATS's Workshop items.
    let library = std::env::temp_dir().join(format!("cabpilot-workshop-{}", std::process::id()));
    let ats = library.join("steamapps/common/American Truck Simulator");
    std::fs::create_dir_all(ats.join("bin/win_x64")).unwrap();
    std::fs::write(ats.join("bin/win_x64/amtrucks.exe"), b"x").unwrap();
    let found = workshop_folder(&ats);
    std::fs::remove_dir_all(&library).unwrap();
    assert_eq!(
        found,
        Some(library.join("steamapps/workshop/content/270880"))
    );
}
