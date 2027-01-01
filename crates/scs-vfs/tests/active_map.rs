use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use scs_vfs::active_map::{active_map, read_log};
use scs_vfs::{InstalledGame, Profile, parse_profile_bytes};
use zip::write::{SimpleFileOptions, ZipWriter};

struct Fixture {
    root: PathBuf,
    game: PathBuf,
    log: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "cabpilot-active-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir_all(&root).unwrap();
        let game = root.join("steamapps/common/ETS2");
        fs::create_dir_all(&game).unwrap();
        for name in [
            "base.scs",
            "base_map.scs",
            "def.scs",
            "dlc_mounted.scs",
            "dlc_unmounted.scs",
        ] {
            fs::write(game.join(name), b"archive fixture").unwrap();
        }
        fs::create_dir_all(root.join("mod")).unwrap();
        fs::write(root.join("mod/a.scs"), b"SCS#\x02\0\0\0CITY").unwrap();
        write_zip(
            &root.join("mod/b.zip"),
            &[("def/city.b.sii", "mod fixture")],
        );
        write_zip(
            &game.join("version.scs"),
            &[(
                "version.sii",
                "SiiNunit\n{\nfs_pack_set : .pack {\n version: \"1.62.4.2\"\n}\n}",
            )],
        );
        let log = root.join("game.log.txt");
        Self { root, game, log }
    }

    fn text(&self, order: &[&str], session: Option<&str>) -> String {
        let path = |p: &Path| p.to_string_lossy().replace('\\', "/");
        let mut log = "************ : log created on : fixture\n00:00:00.300 : [ufs] Loaded pack set version 1.62.4.2\n".to_owned();
        for name in ["base.scs", "base_map.scs", "def.scs", "dlc_mounted.scs"] {
            log += &format!(
                "00:00:01.000 : [fs] device {} mounted to scs pool.\n",
                path(&self.game.join(name))
            );
        }
        if let Some(session) = session {
            log += &format!("00:00:02.000 : [CabPilot] session {session}\n");
        }
        log += &format!(
            "00:00:03.000 : [mods] Active {} mods (local: {}, workshop: 0)\n",
            order.len(),
            order.len()
        );
        for id in order {
            log += &format!(
                "00:00:03.000 : [mods] Active local mod {id} (name: Test, version: 1, author: Test)\n"
            );
        }
        for id in order {
            let file = if *id == "b" { "b.zip" } else { "a.scs" };
            log += &format!(
                "00:00:04.000 : [fs] device {} mounted to mod pool.\n",
                path(&self.root.join("mod").join(file))
            );
        }
        log += "00:00:05.000 : Map '/map/europe.mbd' loading started ....\n00:00:06.000 : Map loaded\n";
        log
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write_zip(path: &Path, files: &[(&str, &str)]) {
    let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
    for &(name, text) in files {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn recent_session() -> String {
    // Simulate the log's publisher timestamp after all fixture files exist.
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    format!("{:016x}", ns + 3_000_000_000)
}

#[test]
fn source_identity_is_independent_of_session_and_excludes_unmounted_dlc() {
    let f = Fixture::new();
    let session = recent_session();
    let a = active_map(&f.text(&["a", "b"], Some(&session)), &f.log, None).unwrap();
    assert_eq!(a.base_count, 4);
    assert_eq!(a.archives.len(), 6);
    assert!(
        !a.archives
            .iter()
            .any(|a| a.path.ends_with("dlc_unmounted.scs"))
    );
    assert_eq!(a.loaded_id().unwrap(), a.live_loaded_id(&session).unwrap());
    assert!(a.live_loaded_id("other").is_err());
    let b = active_map(&f.text(&["a", "b"], None), &f.log, Some(&f.game)).unwrap();
    assert_eq!(a.source_id().unwrap(), b.source_id().unwrap());
    assert!(b.live_loaded_id(&session).is_err());
    let before = a.source_id().unwrap();
    fs::write(f.game.join("dlc_unmounted.scs"), b"not mounted").unwrap();
    assert_eq!(before, a.source_id().unwrap());
    let c = active_map(&f.text(&["b", "a"], None), &f.log, None).unwrap();
    assert_ne!(before, c.source_id().unwrap());
    fs::write(f.root.join("mod/a.scs"), b"changed size").unwrap();
    assert_ne!(before, a.source_id().unwrap());
}

#[test]
fn incomplete_or_ambiguous_load_never_has_an_identity() {
    let f = Fixture::new();
    let text = f.text(&["a", "b"], None);
    for broken in [
        text.replace("Map loaded\n", ""),
        text.replace("Active 2 mods", "Active 3 mods"),
        text.replace("'/map/europe.mbd'", "'/map/../europe.mbd'"),
        text.replace("[mods] Active local mod b", "[mods] Active local mod a"),
        format!("{text}00:00:08.000 : [mods] Active 0 mods (local: 0, workshop: 0)\n"),
        format!("{text}00:00:08.000 : Map '/map/europe.mbd' loading started ....\n"),
        format!("{text}00:00:08.000 : [CabPilot] session 1234567890abcdef\n"),
        format!("{text}************ : log created on : later\n"),
        text.replace(
            "Map loaded",
            "[zipfs] mod.zip: Created, requested subdirectory: dlc_x\n00:00:06.000 : Map loaded",
        ),
    ] {
        assert!(
            active_map(&broken, &f.log, None).is_err(),
            "incomplete log accepted"
        );
    }
    fs::remove_file(f.root.join("mod/b.zip")).unwrap();
    assert!(active_map(&text, &f.log, None).is_err());
}

#[test]
fn live_check_refuses_archive_modified_after_session_start() {
    let f = Fixture::new();
    let session = format!("{:016x}", 10_000_000_000u64);
    let a = active_map(&f.text(&[], Some(&session)), &f.log, None).unwrap();
    assert!(a.live_loaded_id(&session).is_err());
    assert!(a.source_id().is_ok());
}

#[test]
fn bounded_log_reader_requires_complete_line() {
    let f = Fixture::new();
    fs::write(&f.log, "partial").unwrap();
    assert!(read_log(&f.log).is_err());
    fs::write(&f.log, "complete\n").unwrap();
    assert_eq!(read_log(&f.log).unwrap(), "complete\n");
}

/// `text` with the device mount of `b.zip` replaced by the game's records of a
/// mount by subdirectory: one `[zipfs]` line per folder, then one device line
/// per folder (the log repeats the same path and does not name the folder).
fn with_views(f: &Fixture, text: &str, folders: &[&str], devices: usize) -> String {
    let device = format!(
        "00:00:04.000 : [fs] device {} mounted to mod pool.\n",
        f.root
            .join("mod/b.zip")
            .to_string_lossy()
            .replace('\\', "/")
    );
    assert!(text.contains(&device));
    let mut replacement = String::new();
    for folder in folders {
        replacement += &format!(
            "00:00:03.900 : [zipfs] b.zip: Created, requested subdirectory: {folder}, 21 entries (7 entries in requested subdirectory)\n"
        );
    }
    for _ in 0..devices {
        replacement += &device;
    }
    text.replace(&device, &replacement)
}

#[test]
fn a_mod_mounted_by_subdirectory_has_an_identity_that_includes_the_folders() {
    let f = Fixture::new();
    let plain = active_map(&f.text(&["a", "b"], None), &f.log, None).unwrap();
    let views = |folders: &[&str]| {
        let text = with_views(&f, &f.text(&["a", "b"], None), folders, folders.len());
        active_map(&text, &f.log, None)
    };
    let two = views(&["dlc_x", "dlc_y"]).unwrap();
    // 4 base archives, a, and b once per folder; the mod is still one mod.
    assert_eq!(two.archives.len(), 7);
    assert_eq!(two.mod_count(), 2);
    assert_eq!(plain.mod_count(), 2);
    let subdirs: Vec<_> = two.archives[4..]
        .iter()
        .map(|a| {
            (
                a.path.file_name().unwrap().to_str().unwrap(),
                a.subdir.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        subdirs,
        [
            ("a.scs", None),
            ("b.zip", Some("dlc_x")),
            ("b.zip", Some("dlc_y"))
        ]
    );
    // The folders are part of the identity: another set, or another order, is
    // another map; the same log is the same map.
    let id = two.source_id().unwrap();
    assert_ne!(id, plain.source_id().unwrap());
    assert_eq!(id, views(&["dlc_x", "dlc_y"]).unwrap().source_id().unwrap());
    assert_ne!(id, views(&["dlc_y", "dlc_x"]).unwrap().source_id().unwrap());
    assert_ne!(id, views(&["dlc_x"]).unwrap().source_id().unwrap());
    // Only the folders with map data are part of the map.
    write_zip(
        &f.root.join("mod/b.zip"),
        &[
            ("dlc_x/def/city.b.sii", "city"),
            ("dlc_y/sound/b.bank", "sound"),
        ],
    );
    let id = views(&["dlc_x", "dlc_y"]).unwrap().source_id().unwrap();
    assert_eq!(id, views(&["dlc_x"]).unwrap().source_id().unwrap());
    assert_ne!(id, views(&["dlc_y"]).unwrap().source_id().unwrap());
}

#[test]
fn the_identity_has_a_pinned_format() {
    // Pinned so that the format cannot drift unnoticed: a change is a new version.
    let f = Fixture::new();
    let a = active_map(&f.text(&["a", "b"], None), &f.log, None).unwrap();
    assert!(a.archives.iter().all(|m| m.subdir.is_none()));
    let mut expected = blake3::Hasher::new();
    let mut part = |b: &[u8]| {
        expected.update(&(b.len() as u64).to_le_bytes());
        expected.update(b);
    };
    part(b"cabpilot-source-map-v2");
    part(b"ets2");
    part(b"1.62.4.2");
    part(b"europe");
    part(&4_u64.to_le_bytes());
    for m in &a.archives {
        let meta = fs::metadata(&m.path).unwrap();
        let ns = meta
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        part(m.path.file_name().unwrap().to_str().unwrap().as_bytes());
        part(&meta.len().to_le_bytes());
        part(&ns.to_le_bytes());
        part(b"");
    }
    assert_eq!(
        a.source_id().unwrap(),
        format!("blake3:{}", expected.finalize().to_hex())
    );
}

#[test]
fn unclear_subdirectory_mounts_are_still_refused() {
    let f = Fixture::new();
    let text = f.text(&["a", "b"], None);
    let b_device = format!(
        "00:00:04.000 : [fs] device {} mounted to mod pool.\n",
        f.root
            .join("mod/b.zip")
            .to_string_lossy()
            .replace('\\', "/")
    );
    let announce = |folder: &str| {
        format!(
            "00:00:03.900 : [zipfs] b.zip: Created, requested subdirectory: {folder}, 21 entries (7 entries in requested subdirectory)\n"
        )
    };
    for (what, broken) in [
        // Two folders announced, one mounted: a view is unaccounted for.
        ("announced but not mounted", with_views(&f, &text, &["dlc_x", "dlc_y"], 1)),
        // Three device mounts for two announced folders.
        ("more mounts than folders", with_views(&f, &text, &["dlc_x", "dlc_y"], 3)),
        // The same archive twice with nothing to explain it.
        ("repeated without folders", text.replace(&b_device, &format!("{b_device}{b_device}"))),
        // A folder announced for an archive that is not mounted that way.
        ("folder for another archive", text.replace(&b_device, &format!("{}{b_device}", announce("dlc_x").replace("b.zip", "a.scs")))),
        // Folder names that could leave the folder, or are not plain names.
        ("dot dot", with_views(&f, &text, &[".."], 1)),
        ("path separator", with_views(&f, &text, &["a/b"], 1)),
        ("space", with_views(&f, &text, &["a b"], 1)),
        // The archive mounted whole and again by folder.
        ("whole and by folder", text.replace(&b_device, &format!("{b_device}{}{b_device}", announce("dlc_x")))),
        // A line the parser cannot read.
        ("unreadable zipfs line", text.replace(&b_device, &format!("00:00:03.900 : [zipfs] b.zip: Created, requested subdirectory: dlc_x\n{b_device}"))),
    ] {
        assert!(
            active_map(&broken, &f.log, None).is_err(),
            "{what}: accepted"
        );
    }
}

/// Add an unpacked mod `dir` (a folder in the mod folder) after `a` and `b`,
/// as the game logs a Workshop sound pack.
fn with_folder_mod(f: &Fixture, text: &str, dir: &str) -> String {
    let device = f
        .root
        .join("mod")
        .join(dir)
        .to_string_lossy()
        .replace('\\', "/");
    text.replace("Active 2 mods", "Active 3 mods")
        .replacen(
            "00:00:04.000 : [fs] device",
            &format!(
                "00:00:03.500 : [mods] Active local mod {dir} (name: Sound, version: 1, author: Test)\n00:00:04.000 : [fs] device"
            ),
            1,
        )
        .replace(
            "00:00:05.000 : Map '",
            &format!("00:00:04.500 : [fs] device {device} mounted to mod pool.\n00:00:05.000 : Map '"),
        )
}

#[test]
fn an_unpacked_mod_without_map_data_is_neither_mounted_nor_part_of_the_map() {
    let f = Fixture::new();
    let session = recent_session();
    let plain = active_map(&f.text(&["a", "b"], Some(&session)), &f.log, None).unwrap();
    fs::create_dir_all(f.root.join("mod/sounds/sound")).unwrap();
    fs::create_dir_all(f.root.join("mod/sounds/def/vehicle")).unwrap();
    fs::write(f.root.join("mod/sounds/manifest.sii"), b"x").unwrap();
    let text = with_folder_mod(&f, &f.text(&["a", "b"], Some(&session)), "sounds");
    let with = active_map(&text, &f.log, None).unwrap();
    assert_eq!(with.archives, plain.archives, "nothing new is mounted");
    assert_eq!(with.folder_mods.len(), 1);
    assert_eq!(with.mod_count(), 3);
    assert_eq!(with.source_id().unwrap(), plain.source_id().unwrap());
    assert_eq!(
        with.live_loaded_id(&session).unwrap(),
        plain.live_loaded_id(&session).unwrap()
    );
}

#[test]
fn an_archive_without_map_data_is_loaded_but_not_part_of_the_map() {
    let f = Fixture::new();
    fs::remove_file(f.game.join("dlc_unmounted.scs")).unwrap();
    let alex = Profile::from_name("Alex").unwrap();
    let game = InstalledGame::open(&f.game).unwrap();
    let plan = |mods: &[&str]| game.plan(&f.root, &alex, &profile_file(mods)).unwrap();
    let sounds = f.root.join("mod/a.scs");
    let sound = ("sound/world.bank", "sound");
    write_zip(&sounds, &[sound, ("def/world/mover.sii", "movers")]);
    let map = plan(&["b"]).source_id().unwrap();
    let built = plan(&["a", "b"]);
    assert_eq!(built.source_id().unwrap(), map);
    assert_eq!(built.mods_without_map_data().unwrap(), ["x"]);
    let loaded = built.loaded_id().unwrap();

    // The mod is updated, and the game started after that.
    write_zip(&sounds, &[sound, ("def/world/mover.sii", "more movers")]);
    let session = recent_session();
    let live = active_map(&f.text(&["a", "b"], Some(&session)), &f.log, None).unwrap();
    assert_ne!(live.live_loaded_id(&session).unwrap(), loaded);
    assert_eq!(live.source_id().unwrap(), map);

    // An update that brings map data is another map.
    write_zip(&sounds, &[sound, ("def/world/prefab.a.sii", "prefabs")]);
    assert_ne!(live.source_id().unwrap(), map);
}

#[test]
fn an_unpacked_mod_that_carries_map_data_is_mounted_and_every_file_counts() {
    let f = Fixture::new();
    let alex = Profile::from_name("Alex").unwrap();
    let game = InstalledGame::open(&f.game).unwrap();
    fs::remove_file(f.game.join("dlc_unmounted.scs")).unwrap();
    let game_without = InstalledGame::open(&f.game).unwrap();
    drop(game);
    let folder = f.root.join("mod/mapmod");
    fs::create_dir_all(folder.join("Def/World")).unwrap();
    fs::write(folder.join("Def/World/Road.sii"), b"road").unwrap();

    let session = recent_session();
    let text = with_folder_mod(&f, &f.text(&["a", "b"], Some(&session)), "mapmod");
    let live = active_map(&text, &f.log, None).unwrap();
    assert!(live.folder_mods.is_empty());
    assert_eq!(live.mod_count(), 3);
    let mounted = &live.archives.last().unwrap().path;
    assert_eq!(*mounted, fs::canonicalize(&folder).unwrap());
    let plan = game_without
        .plan(&f.root, &alex, &profile_file(&["a", "b", "mapmod"]))
        .unwrap();
    let id = plan.source_id().unwrap();
    assert_eq!(id, live.source_id().unwrap());
    assert!(live.live_loaded_id(&session).is_ok());

    // The game's paths are lower case, whatever the mod wrote.
    let mut vfs = scs_vfs::Vfs::new();
    vfs.mount_file(mounted, scs_archive::Limits::default())
        .unwrap();
    assert_eq!(vfs.read("def/world/road.sii").unwrap(), b"road");

    // A file changed, added or removed is another map.
    fs::write(folder.join("Def/World/Road.sii"), b"another road").unwrap();
    let edited = plan.source_id().unwrap();
    assert_ne!(edited, id);
    fs::write(folder.join("Def/World/Sign.sii"), b"sign").unwrap();
    assert_ne!(plan.source_id().unwrap(), edited);
    fs::remove_file(folder.join("Def/World/Sign.sii")).unwrap();
    assert_eq!(plan.source_id().unwrap(), edited);

    // A file newer than the game's start is not what the game loaded.
    let early = format!("{:016x}", 100_000_000_000u64);
    let old = with_folder_mod(&f, &f.text(&["a", "b"], Some(&early)), "mapmod");
    let error = active_map(&old, &f.log, None)
        .unwrap()
        .live_loaded_id(&early)
        .unwrap_err();
    assert!(error.contains("changed since"), "{error}");
}

#[test]
fn an_unpacked_mod_that_cannot_be_used_is_refused() {
    let f = Fixture::new();
    // A folder the log does not name, or one that is really a file, is no mod.
    fs::write(f.root.join("mod/notadir"), b"x").unwrap();
    let text = with_folder_mod(&f, &f.text(&["a", "b"], None), "notadir");
    assert!(active_map(&text, &f.log, None).is_err());

    // Parts that mount only with their DLC are read from a ZIP, not a folder.
    let alex = Profile::from_name("Alex").unwrap();
    let game = InstalledGame::open(&f.game).unwrap();
    fs::create_dir_all(f.root.join("mod/parts/dlc_mounted/map")).unwrap();
    let reason = game
        .plan(&f.root, &alex, &profile_file(&["parts"]))
        .unwrap_err();
    assert!(reason.contains("DLC parts"), "{reason}");
}

#[test]
fn every_way_the_live_identity_can_fail_has_its_own_reason() {
    use scs_vfs::active_map::{IdentityIssue, diagnose};
    let f = Fixture::new();
    let session = recent_session();
    let good = f.text(&["a", "b"], Some(&session));
    assert_eq!(diagnose(&good, &f.log, &session), None);

    // No session line: the plugin was not loaded.
    let no_session = f.text(&["a", "b"], None);
    assert_eq!(
        diagnose(&no_session, &f.log, &session),
        Some(IdentityIssue::PluginMissing)
    );

    assert_eq!(
        diagnose(&good, &f.log, "0123456789abcdef"),
        Some(IdentityIssue::OtherSession)
    );
    assert_eq!(
        diagnose(&good.replace("Map loaded\n", ""), &f.log, &session),
        Some(IdentityIssue::NoMapLoaded)
    );

    // A mod the log names that is not on disk.
    fs::remove_file(f.root.join("mod/a.scs")).unwrap();
    let issue = diagnose(&good, &f.log, &session);
    assert!(
        matches!(&issue, Some(IdentityIssue::UnsupportedMod { name, .. }) if name == "Test"),
        "{issue:?}"
    );
    fs::write(f.root.join("mod/a.scs"), b"mod fixture").unwrap();

    // A file changed after the game started.
    let early = format!("{:016x}", 100_000_000_000u64);
    let started_long_ago = f.text(&["a", "b"], Some(&early));
    assert_eq!(
        diagnose(&started_long_ago, &f.log, &early),
        Some(IdentityIssue::FilesChanged)
    );
}

fn with_profile(text: &str, name: &str) -> String {
    text.replace(
        "00:00:03.000 : [mods] Active ",
        &format!("00:00:02.500 : New profile selected: '{name}'\n00:00:03.000 : [mods] Active "),
    )
}

#[test]
fn the_profile_that_was_selected_when_the_mods_were_listed_owns_them() {
    let f = Fixture::new();
    let plain = f.text(&["a", "b"], None);
    assert_eq!(active_map(&plain, &f.log, None).unwrap().profile, None);

    let alex = with_profile(&plain, "Alex");
    let map = active_map(&alex, &f.log, None).unwrap();
    let profile = map.profile.clone().unwrap();
    assert_eq!(
        (profile.name.as_str(), profile.id.as_str()),
        ("Alex", "416C6578")
    );
    // The profile is a label: it does not change which map is meant.
    assert_eq!(
        map.source_id().unwrap(),
        active_map(&plain, &f.log, None)
            .unwrap()
            .source_id()
            .unwrap()
    );

    // A profile picked after the list was made belongs to a later list.
    let later = alex.replace(
        "00:00:05.000 : Map '/map",
        "00:00:04.500 : New profile selected: 'Finn'\n00:00:05.000 : Map '/map",
    );
    assert_eq!(
        active_map(&later, &f.log, None)
            .unwrap()
            .profile
            .unwrap()
            .name,
        "Alex"
    );
    // The latest list wins, with the profile selected before it.
    let second = format!("{alex}{}", with_profile(&f.text(&["a"], None), "Finn"));
    assert_eq!(
        active_map(&second, &f.log, None)
            .unwrap()
            .profile
            .unwrap()
            .name,
        "Finn"
    );
    // A name that cannot be one leaves the mods without a profile.
    let bad = with_profile(&plain, "");
    assert_eq!(active_map(&bad, &f.log, None).unwrap().profile, None);
}

fn profile_file(mods: &[&str]) -> scs_vfs::ProfileFile {
    let mut text = String::from(
        "SiiNunit\n{\nuser_profile : _nameless.1 {\n map_path: \"/map/europe.mbd\"\n profile_name: Alex\n",
    );
    text += &format!(" active_mods: {}\n", mods.len());
    for (i, m) in mods.iter().enumerate() {
        text += &format!(" active_mods[{i}]: \"{m}|x\"\n");
    }
    text += "}\n}\n";
    parse_profile_bytes(text.as_bytes()).unwrap()
}

#[test]
fn a_profile_is_planned_from_disk_and_matches_the_same_live_inputs() {
    let f = Fixture::new();
    let alex = Profile::from_name("Alex").unwrap();
    let game = InstalledGame::open(&f.game).unwrap();
    let plan = game
        .plan(&f.root, &alex, &profile_file(&["a", "b"]))
        .unwrap();
    assert_eq!(plan.module, "europe");
    assert_eq!(
        plan.profile.as_ref().map(|p| p.id.as_str()),
        Some("416C6578")
    );
    assert_eq!((plan.base_count, plan.archives.len()), (5, 7));
    assert!(plan.session.is_none());
    assert!(
        plan.live_loaded_id("any").is_err(),
        "a profile plan never proves a live match"
    );

    // The installed DLC has to match the live load too.
    let same_mods = active_map(&f.text(&["a", "b"], None), &f.log, None).unwrap();
    assert_ne!(plan.source_id().unwrap(), same_mods.source_id().unwrap());
    fs::remove_file(f.game.join("dlc_unmounted.scs")).unwrap();
    let game = InstalledGame::open(&f.game).unwrap();
    let plan = game
        .plan(&f.root, &alex, &profile_file(&["a", "b"]))
        .unwrap();
    let same = active_map(&f.text(&["a", "b"], None), &f.log, None).unwrap();
    assert_eq!(plan.source_id().unwrap(), same.source_id().unwrap());
    // Another order, or other mods, is another map.
    let swapped = game
        .plan(&f.root, &alex, &profile_file(&["b", "a"]))
        .unwrap();
    assert_ne!(plan.source_id().unwrap(), swapped.source_id().unwrap());
    let none = game.plan(&f.root, &alex, &profile_file(&[])).unwrap();
    assert_eq!(none.archives.len(), 4);
}

#[test]
fn a_mod_that_is_not_installed_is_left_out_of_the_plan_and_named() {
    let f = Fixture::new();
    let alex = Profile::from_name("Alex").unwrap();
    let game = InstalledGame::open(&f.game).unwrap();
    let plan = |mods: &[&str]| game.plan(&f.root, &alex, &profile_file(mods));
    let without = plan(&["a", "b"]).unwrap();
    let with = plan(&["a", "gone", "b"]).unwrap();
    assert!(without.missing_mods.is_empty());
    assert_eq!(with.missing_mods.len(), 1);
    assert_eq!(with.archives, without.archives);
    assert_eq!(
        with.source_id().unwrap(),
        without.source_id().unwrap(),
        "the game loads the same map"
    );
    // Installed again, it is part of the map.
    fs::write(f.root.join("mod/gone.scs"), b"SCS#\x02\0\0\0CITY").unwrap();
    let back = plan(&["a", "gone", "b"]).unwrap();
    assert!(back.missing_mods.is_empty());
    assert_ne!(back.source_id().unwrap(), without.source_id().unwrap());
    // Without the mod folder, nothing says what is installed.
    fs::rename(f.root.join("mod"), f.root.join("moved")).unwrap();
    assert!(plan(&["a"]).unwrap_err().contains("cannot be used"));
}

#[test]
fn a_workshop_mod_without_a_package_for_this_game_is_left_out_and_named() {
    use scs_vfs::active_map::{IdentityIssue, diagnose};
    let f = Fixture::new();
    fs::remove_file(f.game.join("dlc_unmounted.scs")).unwrap();
    let item = f.root.join("steamapps/workshop/content/227300/648591060");
    fs::create_dir_all(&item).unwrap();
    let versions = |fits: &str| {
        let text = format!(
            "package_version_info : .p\n{{\n package_name: \"skin\"\n compatible_versions[]: \"{fits}\"\n}}\n"
        );
        fs::write(item.join("versions.sii"), text).unwrap();
    };
    versions("1.61.*");
    fs::write(item.join("skin.scs"), b"SCS#\x02\0\0\0CITY").unwrap();
    let alex = Profile::from_name("Alex").unwrap();
    let game = InstalledGame::open(&f.game).unwrap();
    let plan = |mods: &[&str]| game.plan(&f.root, &alex, &profile_file(mods)).unwrap();
    let skin = "mod_workshop_package.0000000026A8B6D4";
    let without = plan(&["a", "b"]);
    let with = plan(&["a", skin, "b"]);
    assert_eq!(with.outdated_mods.len(), 1);
    assert!(with.missing_mods.is_empty() && with.unreadable_mods.is_empty());
    assert_eq!(with.archives, without.archives);

    // The log lists it and has no mount for it: the same map.
    let session = recent_session();
    let listed = f
        .text(&["a", "b"], Some(&session))
        .replace("Active 2 mods", "Active 3 mods")
        .replace(
            "00:00:03.000 : [mods] Active local mod b",
            "00:00:03.000 : [mods] Active workshop mod ID 648591060 (name: Skin, version: 1, author: Test)\n00:00:03.000 : [mods] Active local mod b",
        );
    let live = active_map(&listed, &f.log, None).unwrap();
    assert_eq!(live.outdated_mods, ["Skin"]);
    assert_eq!(live.source_id().unwrap(), with.source_id().unwrap());
    assert_eq!(diagnose(&listed, &f.log, &session), None);

    // The game mounted it all the same: the map without it is not the one it plays.
    let path = item.join("skin.scs").to_string_lossy().replace('\\', "/");
    let mounted = listed.replace(
        "00:00:05.000 : Map '",
        &format!("00:00:04.000 : [fs] device {path} mounted to mod pool.\n00:00:05.000 : Map '"),
    );
    assert!(active_map(&mounted, &f.log, None).is_err());
    assert!(matches!(
        diagnose(&mounted, &f.log, &session),
        Some(IdentityIssue::UnsupportedMod { name, .. }) if name == "Skin"
    ));

    // Updated for this version, it is part of the map.
    versions("1.62.*");
    let updated = plan(&["a", skin, "b"]);
    assert!(updated.outdated_mods.is_empty());
    assert_eq!(updated.archives.len(), without.archives.len() + 1);
}

#[test]
fn a_mod_whose_archive_cannot_be_read_is_planned_named_and_part_of_the_identity() {
    let f = Fixture::new();
    fs::remove_file(f.game.join("dlc_unmounted.scs")).unwrap();
    let alex = Profile::from_name("Alex").unwrap();
    let game = InstalledGame::open(&f.game).unwrap();
    let plan = |mods: &[&str]| game.plan(&f.root, &alex, &profile_file(mods)).unwrap();
    let without = plan(&["b"]);
    for damaged in [
        &b"not an archive"[..],
        b"PK",
        b"",
        b"PK\x03\x04 and no directory",
        b"SCS#\x02\0\0\0NONE",
        b"SCS#\x09\0\0\0CITY",
    ] {
        fs::write(f.root.join("mod/a.scs"), damaged).unwrap();
        let with = plan(&["a", "b"]);
        assert_eq!(with.unreadable_mods.len(), 1, "{damaged:?}");
        assert_eq!(with.archives.len(), without.archives.len() + 1);
        assert_ne!(with.source_id().unwrap(), without.source_id().unwrap());
        // The game may be able to load it: then it is the same map.
        let live = active_map(&f.text(&["a", "b"], None), &f.log, None).unwrap();
        assert_eq!(with.source_id().unwrap(), live.source_id().unwrap());
    }
}

#[test]
fn a_live_load_that_lists_a_mod_that_is_not_installed_is_the_same_map() {
    use scs_vfs::active_map::{IdentityIssue, diagnose};
    let f = Fixture::new();
    let session = recent_session();
    let text = f.text(&["a", "b"], Some(&session));
    let expected = active_map(&text, &f.log, None).unwrap();
    // The log names it between the others and has no mount for it.
    let listed = text.replace("Active 2 mods", "Active 3 mods").replace(
        "00:00:03.000 : [mods] Active local mod b",
        "00:00:03.000 : [mods] Active local mod gone (name: Gone, version: 1, author: Test)\n00:00:03.000 : [mods] Active local mod b",
    );
    let live = active_map(&listed, &f.log, None).unwrap();
    assert_eq!(live.missing_mods, ["Gone"]);
    assert_eq!(
        live.live_loaded_id(&session).unwrap(),
        expected.loaded_id().unwrap()
    );
    assert_eq!(diagnose(&listed, &f.log, &session), None);

    // A mod that is installed but was not mounted is still refused.
    fs::write(f.root.join("mod/gone.scs"), b"SCS#\x02\0\0\0CITY").unwrap();
    assert!(active_map(&listed, &f.log, None).is_err());
    fs::remove_file(f.root.join("mod/gone.scs")).unwrap();

    // So is one the game mounted that is gone since, and it is the one named.
    fs::remove_file(f.root.join("mod/b.zip")).unwrap();
    assert!(active_map(&text, &f.log, None).is_err());
    assert!(matches!(
        diagnose(&text, &f.log, &session),
        Some(IdentityIssue::UnsupportedMod { .. })
    ));
}

#[test]
fn a_profile_plan_says_which_mod_cannot_be_used() {
    let f = Fixture::new();
    let alex = Profile::from_name("Alex").unwrap();
    let game = InstalledGame::open(&f.game).unwrap();
    // A part of the mod for an installed DLC, in a form that is not supported.
    write_zip(&f.root.join("mod/nested.zip"), &[("dlc_mounted.zip", "")]);
    let nested = game.plan(&f.root, &alex, &profile_file(&["a", "nested"]));
    let reason = nested.unwrap_err();
    assert!(
        reason.contains("nested") && reason.contains("cannot be used"),
        "{reason}"
    );
    let twice = game.plan(&f.root, &alex, &profile_file(&["a", "a"]));
    assert!(twice.unwrap_err().contains("listed twice"));
    let workshop = game.plan(
        &f.root,
        &alex,
        &profile_file(&["mod_workshop_package.0000000026A8B6D4"]),
    );
    assert!(
        workshop.unwrap_err().contains("648591060"),
        "the Workshop item is named by number"
    );
    let mut no_map = profile_file(&["a"]);
    no_map.map_module = None;
    assert!(game.plan(&f.root, &alex, &no_map).is_err());
}

#[test]
fn a_dlc_aware_mod_only_mounts_parts_present_in_the_installation() {
    let f = Fixture::new();
    fs::remove_file(f.game.join("dlc_unmounted.scs")).unwrap();
    write_zip(
        &f.root.join("mod/a.scs"),
        &[
            ("manifest.sii", "metadata"),
            ("base/def/base.sii", "base"),
            ("dlc_mounted/def/owned.sii", "owned"),
            ("dlc_unmounted/def/absent.sii", "absent"),
        ],
    );
    let game = InstalledGame::open(&f.game).unwrap();
    let alex = Profile::from_name("Alex").unwrap();
    let plan = game.plan(&f.root, &alex, &profile_file(&["a"])).unwrap();
    let parts: Vec<_> = plan.archives[plan.base_count..]
        .iter()
        .map(|mount| mount.subdir.as_deref().unwrap())
        .collect();
    assert_eq!(parts, ["base", "dlc_mounted"]);
    assert_eq!(plan.mod_count(), 1);

    let text = f.text(&["a"], None);
    let mount = text
        .lines()
        .find(|line| line.ends_with("mounted to mod pool."))
        .unwrap();
    let live = text.replace(mount, &format!(
        "00:00:04.000 : [zipfs] a.scs: Created, requested subdirectory: base, 4 entries (1 entries in requested subdirectory)\n{mount}\n\
         00:00:04.000 : [zipfs] a.scs: Created, requested subdirectory: dlc_mounted, 4 entries (1 entries in requested subdirectory)\n{mount}"
    ));
    let observed = active_map(&live, &f.log, None).unwrap();
    assert_eq!(plan.source_id().unwrap(), observed.source_id().unwrap());
}

/// Under Proton the game logs Windows paths. They are the same files, seen
/// through the drive links of the prefix the log is in.
#[cfg(target_os = "linux")]
#[test]
fn a_log_written_under_proton_names_the_same_map() {
    use std::os::unix::fs::symlink;

    let f = Fixture::new();
    let prefix = f.root.join("steamapps/compatdata/227300/pfx");
    let user = prefix.join("drive_c/users/steamuser/Documents/Euro Truck Simulator 2");
    fs::create_dir_all(&user).unwrap();
    fs::rename(f.root.join("mod"), user.join("mod")).unwrap();
    fs::create_dir_all(prefix.join("dosdevices")).unwrap();
    symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
    symlink("/", prefix.join("dosdevices/z:")).unwrap();
    let log = user.join("game.log.txt");

    let session = recent_session();
    let root = f.root.to_str().unwrap();
    let native = f
        .text(&["a", "b"], Some(&session))
        .replace(&format!("{root}/mod/"), &format!("{}/mod/", user.display()));
    let wine = f
        .text(&["a", "b"], Some(&session))
        .replace(
            &format!("{root}/mod/"),
            "C:/users/steamuser/Documents/Euro Truck Simulator 2/mod/",
        )
        .replace(&format!("device {root}"), &format!("device Z:{root}"));
    assert!(wine.contains("device Z:/") && wine.contains("device C:/"));

    let map = active_map(&wine, &log, None).unwrap();
    assert_eq!(
        map.archives,
        active_map(&native, &log, None).unwrap().archives
    );
    assert_eq!(map.game_dir, fs::canonicalize(&f.game).unwrap());
    assert!(map.live_loaded_id(&session).is_ok());

    // A drive the prefix does not have names no file.
    assert!(active_map(&wine.replace("device Z:", "device Q:"), &log, None).is_err());
}
