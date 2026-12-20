//! The map build job: states, publishing, replacing and canceling, with a
//! stand-in for the `map-build` tool; and `ToolProcess` against a real child
//! process (this test program itself).

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use companion_server::maps::{FolderMaps, MapCatalog};
use companion_service::{
    BuildProcess, MapBuildPhase, MapBuildSettings, MapBuildState, MapBuilder, ProcessEnd,
    ToolProcess,
};

struct Fixture {
    root: PathBuf,
    log: PathBuf,
    maps: PathBuf,
    staging: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "cabpilot-mapbuild-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&root);
        let game = root.join("steam/ETS2");
        fs::create_dir_all(&game).unwrap();
        for name in ["base.scs", "base_map.scs", "def.scs"] {
            fs::write(game.join(name), b"archive fixture").unwrap();
        }
        fs::create_dir_all(root.join("mod")).unwrap();
        let mut log = "************ : log created on : fixture\n00:00:00.300 : [ufs] Loaded pack set version 1.62.4.2\n".to_owned();
        for name in ["base.scs", "base_map.scs", "def.scs"] {
            log += &format!(
                "00:00:01.000 : [fs] device {} mounted to scs pool.\n",
                game.join(name).to_string_lossy().replace('\\', "/")
            );
        }
        log += "00:00:03.000 : [mods] Active 0 mods (local: 0, workshop: 0)\n";
        log += "00:00:05.000 : Map '/map/europe.mbd' loading started ....\n00:00:06.000 : Map loaded\n";
        let log_path = root.join("game.log.txt");
        fs::write(&log_path, log).unwrap();
        let this = Self {
            maps: root.join("data/maps"),
            staging: root.join("data/maps-build"),
            log: log_path,
            root,
        };
        // Ahmad's own file, with no mods: the profile every default build is for.
        write_profile_file(&this, AHMAD, "Ahmad", &[]);
        this
    }

    fn settings(&self) -> MapBuildSettings {
        MapBuildSettings {
            game_log: self.log.clone(),
            maps_dir: self.maps.clone(),
            staging_dir: self.staging.clone(),
            profile_roots: vec![],
        }
    }

    /// Make the log say that `name` was the selected profile (or none).
    fn select_profile(&self, name: Option<&str>) {
        let text = fs::read_to_string(&self.log).unwrap();
        let text: String = text
            .lines()
            .filter(|l| !l.contains("New profile selected"))
            .map(|l| format!("{l}\n"))
            .collect();
        let text = match name {
            Some(name) => text.replace(
                "00:00:03.000 : [mods] Active",
                &format!(
                    "00:00:02.500 : New profile selected: '{name}'\n00:00:03.000 : [mods] Active"
                ),
            ),
            None => text,
        };
        fs::write(&self.log, text).unwrap();
    }

    /// What the tool must report as the source of a build from this log.
    fn source_id(&self) -> String {
        let text = scs_vfs::active_map::read_log(&self.log).unwrap();
        scs_vfs::active_map::active_map(&text, &self.log, None)
            .unwrap()
            .source_id()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Writes a package and manifest the way the tool does.
fn write_package(package: &Path, map_id: &str, source: &str, module: &str, game: &str) {
    write_package_for(
        package,
        map_id,
        source,
        module,
        game,
        Some((AHMAD, "Ahmad")),
    );
}

/// As [`write_package`], labelled with a profile (id, name).
fn write_package_for(
    package: &Path,
    map_id: &str,
    source: &str,
    module: &str,
    game: &str,
    profile: Option<(&str, &str)>,
) {
    let bytes = vec![7_u8; 1234];
    fs::write(package, &bytes).unwrap();
    let profile = profile.map_or(String::new(), |(id, name)| {
        format!(r#""profile":{{"id":"{id}","name":"{name}"}},"#)
    });
    let manifest = format!(
        r#"{{"schemaVersion":3,"mapId":"blake3:{map_id}","sourceMapId":"{source}",{profile}"game":"{game}","module":"{module}",
        "tileCount":42,"packageSize":{},"sha256":"{}","warnings":["3 roads have no traffic lanes"]}}"#,
        bytes.len(),
        "a".repeat(64)
    );
    let mut name = package.file_name().unwrap().to_os_string();
    name.push(".manifest.json");
    fs::write(package.with_file_name(name), manifest).unwrap();
}

fn hex(c: char) -> String {
    c.to_string().repeat(64)
}

/// A stand-in tool. `lines` are printed, then `then` decides how it ends.
#[derive(Debug)]
struct Fake {
    lines: Vec<&'static str>,
    source: String,
    outcome: Outcome,
    calls: AtomicUsize,
    /// The profile the written package is labelled with, as the tool does (Ahmad unless a test says otherwise).
    profile: Mutex<Option<(String, String)>>,
    args: Mutex<Vec<OsString>>,
    /// The job waits here after its lines, so a test can look at the state.
    hold: Mutex<Option<Receiver<()>>>,
}

#[derive(Debug)]
enum Outcome {
    Write {
        module: &'static str,
        game: &'static str,
    },
    Fail(&'static str),
    WaitForCancel,
}

impl Fake {
    fn new(source: String, outcome: Outcome) -> Self {
        Self {
            lines: vec![
                "mounted 3 game archives and 0 mods",
                "1535 sectors read (0 skipped), 3 roads, 1 prefabs",
                "2239824 road lines (2239824 before --bounds)",
                "  zoom  6:      4 tiles  (0.2 s)",
                "wrote 42 tiles, 0.0 MB",
            ],
            source,
            outcome,
            calls: AtomicUsize::new(0),
            profile: Mutex::new(Some((AHMAD.to_owned(), "Ahmad".to_owned()))),
            args: Mutex::new(Vec::new()),
            hold: Mutex::new(None),
        }
    }

    fn unlabelled(self) -> Self {
        *self.profile.lock().unwrap() = None;
        self
    }

    fn labelled(self, id: &str, name: &str) -> Self {
        *self.profile.lock().unwrap() = Some((id.to_owned(), name.to_owned()));
        self
    }

    fn hold(&self) -> Sender<()> {
        let (tx, rx) = mpsc::channel();
        *self.hold.lock().unwrap() = Some(rx);
        tx
    }
}

impl BuildProcess for Fake {
    fn run(
        &self,
        args: &[OsString],
        line: &mut dyn FnMut(&str),
        cancel: &AtomicBool,
    ) -> ProcessEnd {
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.args.lock().unwrap() = args.to_vec();
        let out = args
            .windows(2)
            .find(|w| w[0] == "--out")
            .map(|w| PathBuf::from(&w[1]))
            .unwrap();
        let held = self.hold.lock().unwrap().take();
        for text in &self.lines {
            line(text);
            if text.starts_with("  zoom")
                && let Some(rx) = &held
            {
                // Wait for the test (or for a cancel).
                while rx.recv_timeout(Duration::from_millis(20)).is_err() {
                    if cancel.load(Ordering::SeqCst) {
                        return ProcessEnd::Canceled;
                    }
                }
            }
        }
        match &self.outcome {
            Outcome::Write { module, game } => {
                let profile = self.profile.lock().unwrap().clone();
                write_package_for(
                    &out,
                    &hex('b'),
                    &self.source,
                    module,
                    game,
                    profile
                        .as_ref()
                        .map(|(id, name)| (id.as_str(), name.as_str())),
                );
                // The builder writes the route graph beside the package.
                let mut graph = out.clone().into_os_string();
                graph.push(".cabroute");
                fs::write(graph, b"route graph").unwrap();
                ProcessEnd::Finished
            }
            Outcome::Fail(reason) => ProcessEnd::Failed((*reason).to_owned()),
            Outcome::WaitForCancel => {
                while !cancel.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                ProcessEnd::Canceled
            }
        }
    }
}

fn wait_until(mut done: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn finished(builder: &MapBuilder) -> MapBuildState {
    wait_until(|| !builder.state().is_running());
    builder.state()
}

fn start(f: &Fixture, fake: Fake) -> (MapBuilder, Arc<Fake>) {
    start_with(f, fake, AHMAD)
}

fn start_with(f: &Fixture, fake: Fake, profile: &str) -> (MapBuilder, Arc<Fake>) {
    let fake = Arc::new(fake);
    let builder = MapBuilder::new(f.settings(), fake.clone());
    builder.start(profile.to_owned()).unwrap();
    (builder, fake)
}

#[test]
fn a_build_publishes_the_package_and_replaces_only_its_own_older_ones() {
    let f = Fixture::new("publish");
    let source = f.source_id();
    fs::create_dir_all(&f.maps).unwrap();
    // Older build of the same source (ours), a newer-named user file with the
    // same source (not ours), and a build of other files (ours, other source).
    write_package_for(
        &f.maps.join("ets2-europe-aaaaaaaaaaaa.pmtiles"),
        &"a".repeat(64),
        &source,
        "europe",
        "ets2",
        Some((AHMAD, "Ahmad")),
    );
    fs::write(
        f.maps.join("ets2-europe-aaaaaaaaaaaa.pmtiles.cabroute"),
        b"old graph",
    )
    .unwrap();
    write_package(
        &f.maps.join("my-own.pmtiles"),
        &"c".repeat(64),
        &source,
        "europe",
        "ets2",
    );
    write_package(
        &f.maps.join("ets2-europe-dddddddddddd.pmtiles"),
        &"d".repeat(64),
        "blake3:other",
        "europe",
        "ets2",
    );

    let (builder, fake) = start(
        &f,
        Fake::new(
            source.clone(),
            Outcome::Write {
                module: "europe",
                game: "ets2",
            },
        ),
    );
    let MapBuildState::Succeeded(summary) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert_eq!(
        (
            summary.tiles,
            summary.size_bytes,
            summary.mods,
            summary.replaced
        ),
        (42, 1234, 0, 1)
    );
    assert_eq!(summary.warnings, ["3 roads have no traffic lanes"]);

    let listed = FolderMaps::new(&f.maps).list();
    let ids: Vec<_> = listed.iter().map(|e| e.summary.map_id.clone()).collect();
    assert_eq!(listed.len(), 3, "{ids:?}");
    assert!(
        ids.contains(&format!("blake3:{}", "b".repeat(64))),
        "new package listed"
    );
    assert!(
        !ids.contains(&format!("blake3:{}", "a".repeat(64))),
        "older package of ours replaced"
    );
    assert!(
        ids.contains(&format!("blake3:{}", "c".repeat(64))),
        "a file that is not ours stays"
    );
    assert!(
        ids.contains(&format!("blake3:{}", "d".repeat(64))),
        "another source stays"
    );
    assert!(f.maps.join("ets2-europe-bbbbbbbbbbbb.pmtiles").exists());
    assert!(!f.maps.join("ets2-europe-aaaaaaaaaaaa.pmtiles").exists());
    assert!(
        !f.maps
            .join("ets2-europe-aaaaaaaaaaaa.pmtiles.manifest.json")
            .exists()
    );
    assert_eq!(
        fs::read(f.maps.join("ets2-europe-bbbbbbbbbbbb.pmtiles.cabroute")).unwrap(),
        b"route graph",
        "the route graph moves in with its package"
    );
    assert!(
        !f.maps
            .join("ets2-europe-aaaaaaaaaaaa.pmtiles.cabroute")
            .exists(),
        "and goes with the package it belonged to"
    );
    assert!(!f.staging.exists(), "staging is cleaned up");

    // The defaults the tool is run with: whole map, from the log, no bounds or zooms.
    let args: Vec<String> = fake
        .args
        .lock()
        .unwrap()
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(args[0], "build");
    for flag in ["--log", "--out", "--dir", "--module"] {
        assert!(
            args.contains(&flag.to_owned()),
            "{flag} missing in {args:?}"
        );
    }
    for flag in ["--bounds", "--min-zoom", "--max-zoom"] {
        assert!(
            !args.contains(&flag.to_owned()),
            "{flag} must stay at the tool's defaults"
        );
    }
    assert!(args.contains(&"map/europe".to_owned()));
}

const AHMAD: &str = "41686D6164";
const FAIZ: &str = "4661697A";

fn args_of(fake: &Fake) -> Vec<String> {
    fake.args
        .lock()
        .unwrap()
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

fn write_ok() -> Outcome {
    Outcome::Write {
        module: "europe",
        game: "ets2",
    }
}

/// A profile's own `profile.sii` in the fixture's `profiles` folder.
fn write_profile_file(f: &Fixture, id: &str, name: &str, mods: &[&str]) {
    let dir = f.root.join("profiles").join(id);
    fs::create_dir_all(&dir).unwrap();
    let mut text = format!(
        "SiiNunit\n{{\nuser_profile : _nameless.1 {{\n map_path: \"/map/europe.mbd\"\n profile_name: \"{name}\"\n active_mods: {}\n",
        mods.len()
    );
    for (i, m) in mods.iter().enumerate() {
        text += &format!(" active_mods[{i}]: \"{m}|Shown {m}\"\n");
    }
    text += "}\n}\n";
    fs::write(dir.join("profile.sii"), text).unwrap();
}

/// A local mod the profile can name.
fn write_mod(f: &Fixture, name: &str) {
    fs::write(f.root.join("mod").join(format!("{name}.scs")), b"mod").unwrap();
}

/// What the tool must report as the source of a build for this profile's file.
fn profile_source(f: &Fixture, id: &str) -> String {
    let text = scs_vfs::active_map::read_log(&f.log).unwrap();
    let profile = scs_vfs::Profile::from_id(id).unwrap();
    let file =
        scs_vfs::read_profile_file(&f.root.join("profiles").join(id).join("profile.sii")).unwrap();
    scs_vfs::active_map::active_map_for_profile(&text, &f.log, None, &profile, &file)
        .unwrap()
        .source_id()
        .unwrap()
}

#[test]
fn a_build_for_a_profile_uses_its_own_file_and_labels_the_package() {
    let f = Fixture::new("profile-live");
    f.select_profile(Some("Ahmad"));
    write_profile_file(&f, AHMAD, "Ahmad", &[]);
    let source = profile_source(&f, AHMAD);
    fs::create_dir_all(&f.maps).unwrap();
    // Ahmad's older package of the same mods is superseded; another profile's
    // package of the same mods stays.
    write_package_for(
        &f.maps.join("ets2-europe-aaaaaaaaaaaa.pmtiles"),
        &"a".repeat(64),
        &source,
        "europe",
        "ets2",
        Some((AHMAD, "Ahmad")),
    );
    write_package_for(
        &f.maps.join("ets2-europe-cccccccccccc.pmtiles"),
        &"c".repeat(64),
        &source,
        "europe",
        "ets2",
        Some((FAIZ, "Faiz")),
    );
    let fake = Fake::new(source, write_ok()).labelled(AHMAD, "Ahmad");
    let (builder, fake) = start_with(&f, fake, AHMAD);
    let MapBuildState::Succeeded(summary) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert_eq!(summary.profile, "Ahmad");
    assert_eq!(summary.replaced, 1);
    let args = args_of(&fake);
    let value = |flag: &str| {
        let at = args.iter().position(|a| a == flag).unwrap();
        PathBuf::from(&args[at + 1])
    };
    assert_eq!(value("--log"), f.log, "the game's own log");
    assert_eq!(value("--profile"), PathBuf::from(AHMAD));
    assert_eq!(
        value("--profile-file"),
        f.root.join("profiles").join(AHMAD).join("profile.sii")
    );

    let published = builder.published();
    assert_eq!(published.len(), 2);
    for name in ["Ahmad", "Faiz"] {
        assert!(published.iter().any(|m| m.profile.name == name), "{name}");
    }
}

#[test]
fn a_profile_that_is_not_the_one_in_the_log_is_built_from_its_own_mods() {
    let f = Fixture::new("profile-other");
    // The game last ran with Faiz and no mods; Ahmad has one mod and was never played.
    f.select_profile(Some("Faiz"));
    write_mod(&f, "a");
    write_profile_file(&f, AHMAD, "Ahmad", &["a"]);
    let source = profile_source(&f, AHMAD);
    assert_ne!(source, f.source_id(), "the mod makes it another map");
    let fake = Fake::new(source, write_ok()).labelled(AHMAD, "Ahmad");
    let (builder, _) = start_with(&f, fake, AHMAD);
    let MapBuildState::Succeeded(summary) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert_eq!(summary.profile, "Ahmad");
    assert_eq!(summary.mods, 1);
}

#[test]
fn a_profile_that_cannot_be_planned_says_why_and_never_starts_the_tool() {
    let f = Fixture::new("profile-unplanned");
    f.select_profile(Some("Ahmad"));
    let fake = Arc::new(Fake::new(f.source_id(), Outcome::Fail("unused")));
    let builder = MapBuilder::new(f.settings(), fake.clone());
    let why = |builder: &MapBuilder, id: &str| {
        builder.start(id.to_owned()).unwrap();
        let MapBuildState::Failed(problem) = finished(builder) else {
            panic!("{id}: {:?}", builder.state());
        };
        problem
    };
    // A folder without a profile file.
    fs::create_dir_all(f.root.join("profiles").join(FAIZ)).unwrap();
    let problem = why(&builder, FAIZ);
    assert!(
        problem
            .what
            .contains("cannot find the file of the profile Faiz"),
        "{problem:?}"
    );
    // A mod that is not installed is named.
    write_profile_file(&f, AHMAD, "Ahmad", &["gone"]);
    let problem = why(&builder, AHMAD);
    assert!(
        problem.what.contains("gone") && problem.what.contains("cannot be mapped"),
        "{problem:?}"
    );
    assert!(
        problem.recovery.contains("Turn that mod off"),
        "{problem:?}"
    );
    // A profile that is nowhere, and names that are not profiles.
    let problem = why(&builder, "55736F70");
    assert!(problem.what.contains("was not found"), "{problem:?}");
    for bad in ["../../x", "not hex", ""] {
        let problem = why(&builder, bad);
        assert!(problem.what.contains("not known"), "{bad}: {problem:?}");
    }
    assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_package_labelled_with_another_profile_is_not_published() {
    let f = Fixture::new("profile-label");
    f.select_profile(Some("Ahmad"));
    write_profile_file(&f, AHMAD, "Ahmad", &[]);
    for label in [None, Some((FAIZ, "Faiz"))] {
        let mut fake = Fake::new(f.source_id(), write_ok()).unlabelled();
        if let Some((id, name)) = label {
            fake = fake.labelled(id, name);
        }
        let (builder, _) = start_with(&f, fake, AHMAD);
        let MapBuildState::Failed(problem) = finished(&builder) else {
            panic!("{label:?}: {:?}", builder.state());
        };
        // A package with no profile is not a package at all; one with another's is refused.
        let expected = if label.is_some() {
            "another profile"
        } else {
            "no valid package"
        };
        assert!(problem.what.contains(expected), "{label:?}: {problem:?}");
        assert!(FolderMaps::new(&f.maps).list().is_empty());
    }
}

#[test]
fn the_profile_list_shows_each_profiles_mods_and_whether_its_map_is_current() {
    let f = Fixture::new("profile-list");
    f.select_profile(Some("Ahmad"));
    write_mod(&f, "a");
    write_profile_file(&f, AHMAD, "Ahmad", &[]);
    write_profile_file(&f, FAIZ, "Faiz", &["a"]);
    let builder = MapBuilder::new(f.settings(), Arc::new(Fake::new(f.source_id(), write_ok())));
    let profiles = builder.profiles();
    let names: Vec<_> = profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Ahmad", "Faiz"], "the active one first");
    assert!(profiles[0].active && !profiles[1].active);
    // Faiz was never played, yet his mods are known and a map can be built.
    let faiz = profiles[1].mods.as_ref().unwrap();
    assert_eq!(
        (faiz.mod_count, faiz.module.as_deref()),
        (1, Some("europe"))
    );
    assert_eq!(faiz.mods, ["Shown a"]);
    assert!(profiles[1].blocked.is_none() && profiles[1].map.is_none());
    assert_eq!(
        profiles[1].source_map_id.as_deref(),
        Some(profile_source(&f, FAIZ).as_str())
    );

    // After a build, Ahmad has a map and it is up to date.
    let fake = Fake::new(profile_source(&f, AHMAD), write_ok()).labelled(AHMAD, "Ahmad");
    let (builder, _) = start_with(&f, fake, AHMAD);
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
    std::thread::sleep(Duration::from_millis(3100)); // the listing is reused for 3 s
    let map = builder.profiles().remove(0).map.unwrap();
    assert!(map.up_to_date);
    assert_eq!(map.id, format!("blake3:{}", "b".repeat(64)));

    // Changing his mods makes that map out of date, before the game is started.
    write_profile_file(&f, AHMAD, "Ahmad", &["a"]);
    std::thread::sleep(Duration::from_millis(3100));
    let ahmad = builder.profiles().remove(0);
    assert!(!ahmad.map.unwrap().up_to_date);
}

#[test]
fn a_profile_that_cannot_be_planned_is_listed_with_its_mods_and_the_reason() {
    let f = Fixture::new("profile-blocked");
    f.select_profile(Some("Ahmad"));
    write_profile_file(&f, AHMAD, "Ahmad", &["gone"]);
    fs::create_dir_all(f.root.join("profiles").join(FAIZ)).unwrap();
    let builder = MapBuilder::new(f.settings(), Arc::new(Fake::new(f.source_id(), write_ok())));
    let profiles = builder.profiles();
    let ahmad = &profiles[0];
    assert_eq!(ahmad.mods.as_ref().unwrap().mod_count, 1, "still shown");
    assert!(ahmad.blocked.as_ref().unwrap().what.contains("gone"));
    assert!(ahmad.source_map_id.is_none());
    let faiz = &profiles[1];
    assert!(faiz.mods.is_none());
    assert!(
        faiz.blocked
            .as_ref()
            .unwrap()
            .what
            .contains("cannot find the file")
    );
}

#[test]
fn phases_advance_with_the_tools_output() {
    let f = Fixture::new("phases");
    let source = f.source_id();
    let fake = Fake::new(
        source,
        Outcome::Write {
            module: "europe",
            game: "ets2",
        },
    );
    let release = fake.hold();
    let fake = Arc::new(fake);
    let builder = MapBuilder::new(f.settings(), fake);
    assert_eq!(builder.state(), MapBuildState::Idle);
    builder.start(AHMAD.to_owned()).unwrap();
    // Held after the zoom lines: the job is in the tiling step.
    wait_until(|| builder.state() == MapBuildState::Running(MapBuildPhase::Tiling));
    assert!(
        builder.start(AHMAD.to_owned()).is_err(),
        "a second build must not start"
    );
    release.send(()).unwrap();
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
    // It can run again after finishing.
    builder.start(AHMAD.to_owned()).unwrap();
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
}

#[test]
fn canceling_publishes_nothing_and_clears_staging() {
    let f = Fixture::new("cancel");
    let source = f.source_id();
    let (builder, _) = start(&f, Fake::new(source, Outcome::WaitForCancel));
    wait_until(|| builder.state() == MapBuildState::Running(MapBuildPhase::Publishing));
    builder.cancel();
    assert_eq!(finished(&builder), MapBuildState::Canceled);
    assert!(FolderMaps::new(&f.maps).list().is_empty());
    assert!(!f.staging.exists());
    // A canceled job can be started again.
    builder.start(AHMAD.to_owned()).unwrap();
    builder.cancel();
    assert_eq!(finished(&builder), MapBuildState::Canceled);
}

#[test]
fn a_failing_tool_reports_why_and_publishes_nothing() {
    let f = Fixture::new("fail");
    let source = f.source_id();
    let (builder, _) = start(&f, Fake::new(source, Outcome::Fail("def/world: not found")));
    let MapBuildState::Failed(problem) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert!(problem.what.contains("def/world: not found"), "{problem:?}");
    assert!(!problem.recovery.is_empty());
    assert!(FolderMaps::new(&f.maps).list().is_empty());
}

#[test]
fn a_package_that_does_not_match_the_log_is_not_published() {
    let f = Fixture::new("mismatch");
    for (what, source, module, game) in [
        ("other source", "blake3:other".to_owned(), "europe", "ets2"),
        ("other module", f.source_id(), "usa", "ets2"),
        ("other game", f.source_id(), "europe", "ats"),
    ] {
        let (builder, _) = start(&f, Fake::new(source, Outcome::Write { module, game }));
        let MapBuildState::Failed(problem) = finished(&builder) else {
            panic!("{what}: {:?}", builder.state());
        };
        assert!(
            problem.what.contains("did not pass the checks"),
            "{what}: {problem:?}"
        );
        assert!(FolderMaps::new(&f.maps).list().is_empty(), "{what}");
    }
}

#[test]
fn a_log_that_does_not_show_the_game_never_starts_the_tool() {
    let f = Fixture::new("nolog");
    // A log with no base archive mounts (the game was just starting).
    let text: String = fs::read_to_string(&f.log)
        .unwrap()
        .lines()
        .filter(|l| !l.contains("[fs] device"))
        .map(|l| format!("{l}\n"))
        .collect();
    fs::write(&f.log, text).unwrap();
    let (builder, fake) = start(
        &f,
        Fake::new("blake3:x".to_owned(), Outcome::Fail("unused")),
    );
    let MapBuildState::Failed(problem) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert!(problem.what.contains("game log"), "{problem:?}");
    assert!(
        problem.recovery.contains("Start Euro Truck Simulator 2"),
        "{problem:?}"
    );
    assert_eq!(fake.calls.load(Ordering::SeqCst), 0);

    // A log that is not there says so differently.
    fs::remove_file(&f.log).unwrap();
    builder.start(AHMAD.to_owned()).unwrap();
    let MapBuildState::Failed(problem) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert!(problem.what.contains("not found"), "{problem:?}");
}

// ---- ToolProcess against a real child: this test program ----

fn this_program() -> ToolProcess {
    ToolProcess::new(std::env::current_exe().unwrap())
}

#[test]
fn a_real_tool_streams_its_output_lines() {
    let mut lines = Vec::new();
    let end = this_program().run(
        &["--list".into(), "--format".into(), "terse".into()],
        &mut |l| lines.push(l.to_owned()),
        &AtomicBool::new(false),
    );
    assert_eq!(end, ProcessEnd::Finished);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("a_real_tool_streams_its_output_lines")),
        "{lines:?}"
    );
}

#[test]
fn a_real_tool_that_fails_gives_its_last_error_line() {
    let end = this_program().run(
        &["--no-such-option-for-the-test".into()],
        &mut |_| {},
        &AtomicBool::new(false),
    );
    let ProcessEnd::Failed(reason) = end else {
        panic!("{end:?}");
    };
    assert!(
        !reason.is_empty() && reason.chars().count() <= 300,
        "{reason}"
    );
}

#[test]
fn a_missing_tool_is_reported_as_not_started() {
    let end = ToolProcess::new("definitely-not-a-program-cabpilot").run(
        &[],
        &mut |_| {},
        &AtomicBool::new(false),
    );
    assert!(matches!(end, ProcessEnd::NotStarted(_)), "{end:?}");
}

/// Sleeps for the cancel test below; ignored in normal runs.
#[test]
#[ignore = "child of a_real_tool_is_stopped_on_cancel"]
fn sleeps_until_killed() {
    println!("sleeping");
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
fn a_real_tool_is_stopped_on_cancel() {
    let cancel = Arc::new(AtomicBool::new(false));
    let setter = {
        let cancel = Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            cancel.store(true, Ordering::SeqCst);
        })
    };
    let started = Instant::now();
    let mut seen = Vec::new();
    let end = this_program().run(
        &[
            "--ignored".into(),
            "--exact".into(),
            "sleeps_until_killed".into(),
            "--nocapture".into(),
        ],
        &mut |l| seen.push(l.to_owned()),
        &cancel,
    );
    setter.join().unwrap();
    assert_eq!(end, ProcessEnd::Canceled);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "cancel took {:?}",
        started.elapsed()
    );
    assert!(seen.iter().any(|l| l.contains("sleeping")), "{seen:?}");
}

#[test]
fn maps_from_an_earlier_run_are_on_offer_before_any_build() {
    let f = Fixture::new("earlier");
    fs::create_dir_all(&f.maps).unwrap();
    // A fresh builder (a restarted app) has no job state, but the folder has maps.
    let idle = || {
        MapBuilder::new(
            f.settings(),
            Arc::new(Fake::new(f.source_id(), Outcome::Fail("unused"))),
        )
    };
    let builder = idle();
    assert!(builder.published().is_empty(), "nothing on offer yet");
    write_package(
        &f.maps.join("ets2-europe-aaaaaaaaaaaa.pmtiles"),
        &"a".repeat(64),
        &f.source_id(),
        "europe",
        "ets2",
    );
    // The listing is reused for a moment, so a restart is what shows it.
    let restarted = idle();
    let maps = restarted.published();
    assert_eq!(maps.len(), 1);
    assert_eq!(maps[0].module.as_deref(), Some("europe"));
    assert_eq!(maps[0].game.as_deref(), Some("ets2"));
    assert!(maps[0].size_bytes > 0 && maps[0].built_ms > 0);
    assert!(matches!(restarted.state(), MapBuildState::Idle));
}

#[test]
fn a_map_can_be_deleted_by_id_and_only_that_one() {
    let f = Fixture::new("delete");
    fs::create_dir_all(&f.maps).unwrap();
    let keep = f.maps.join("keep.pmtiles");
    let gone = f.maps.join("gone.pmtiles");
    write_package(&keep, &"a".repeat(64), "source-a", "europe", "ets2");
    write_package(&gone, &"b".repeat(64), "source-b", "europe", "ets2");
    let gone_graph = f.maps.join("gone.pmtiles.cabroute");
    let keep_graph = f.maps.join("keep.pmtiles.cabroute");
    fs::write(&gone_graph, b"graph").unwrap();
    fs::write(&keep_graph, b"graph").unwrap();
    let builder = MapBuilder::new(
        f.settings(),
        Arc::new(Fake::new(f.source_id(), Outcome::Fail("unused"))),
    );
    let ids: Vec<String> = builder.published().into_iter().map(|m| m.id).collect();
    assert_eq!(ids.len(), 2);

    builder
        .delete(&format!("blake3:{}", "b".repeat(64)))
        .unwrap();
    assert!(!gone.exists() && !f.maps.join("gone.pmtiles.manifest.json").exists());
    assert!(keep.exists() && f.maps.join("keep.pmtiles.manifest.json").exists());
    assert!(
        !gone_graph.exists() && keep_graph.exists(),
        "the route graph goes with its map"
    );
    let left = builder.published();
    assert_eq!(left.len(), 1, "the listing is refreshed at once");
    assert_eq!(left[0].id, format!("blake3:{}", "a".repeat(64)));

    // Gone already, or never there: an explanation, nothing else touched.
    assert!(
        builder
            .delete(&format!("blake3:{}", "b".repeat(64)))
            .is_err()
    );
    assert!(builder.delete("../keep").is_err());
    assert!(keep.exists());
}

#[test]
fn a_running_build_blocks_deleting_maps() {
    let f = Fixture::new("delete-running");
    fs::create_dir_all(&f.maps).unwrap();
    let package = f.maps.join("keep.pmtiles");
    write_package(&package, &"a".repeat(64), "source-a", "europe", "ets2");
    let (builder, _) = start(&f, Fake::new(f.source_id(), Outcome::WaitForCancel));
    wait_until(|| builder.state().is_running());
    let error = builder
        .delete(&format!("blake3:{}", "a".repeat(64)))
        .unwrap_err();
    assert!(error.message().contains("build is running"), "{error}");
    assert!(package.exists());
    builder.cancel();
    finished(&builder);
}

#[test]
fn the_percentage_follows_the_tools_steps_and_starts_over_for_each_build() {
    let f = Fixture::new("percent");
    let source = f.source_id();
    let fake = Fake::new(
        source,
        Outcome::Write {
            module: "europe",
            game: "ets2",
        },
    );
    let release = fake.hold();
    let builder = MapBuilder::new(f.settings(), Arc::new(fake));
    assert_eq!(builder.percent(), 0);
    builder.start(AHMAD.to_owned()).unwrap();
    // Held after the zoom line: the lines up to "road lines" have been read.
    wait_until(|| builder.state() == MapBuildState::Running(MapBuildPhase::Tiling));
    let held = builder.percent();
    assert!((50..99).contains(&held), "{held}");
    release.send(()).unwrap();
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
    // Starting again resets it before the tool says anything.
    builder.start(AHMAD.to_owned()).unwrap();
    assert!(builder.percent() < 99);
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
}
