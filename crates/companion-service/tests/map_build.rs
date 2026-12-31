//! The map build job: states, publishing, replacing and canceling, with a
//! stand-in for the `map-build` tool; and `ToolProcess` against a real child
//! process (this test program itself).

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cabpilot_protocol::builder::BuilderEvent;
use companion_server::maps::{FolderMaps, MapCatalog};
use companion_service::{
    BuildProcess, CommandError, Game, GameSource, MapBuildPhase, MapBuildProblem, MapBuildSettings,
    MapBuildState, MapBuilder, MapPart, PackageCheck, ProcessEnd, ProfileListing, ToolProcess,
};
use map_build::{ProfilesRequest, read_profiles};

struct Fixture {
    root: PathBuf,
    game: PathBuf,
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
        fs::create_dir_all(game.join("bin/win_x64")).unwrap();
        fs::write(game.join("bin/win_x64/eurotrucks2.exe"), b"game fixture").unwrap();
        for name in ["base.scs", "base_map.scs", "def.scs"] {
            fs::write(game.join(name), b"archive fixture").unwrap();
        }
        fs::create_dir_all(root.join("mod")).unwrap();
        let mut version = zip::ZipWriter::new(fs::File::create(game.join("version.scs")).unwrap());
        version
            .start_file("version.sii", zip::write::SimpleFileOptions::default())
            .unwrap();
        version
            .write_all(b"SiiNunit\n{\nfs_pack_set : .pack {\n version: \"1.62.4.2\"\n}\n}")
            .unwrap();
        version.finish().unwrap();
        let this = Self {
            maps: root.join("data/maps"),
            staging: root.join("data/maps-build"),
            game,
            root,
        };
        // Alex's own file, with no mods: the profile every default build is for.
        write_profile_file(&this, ALEX, "Alex", &[]);
        this
    }

    fn settings(&self) -> MapBuildSettings {
        MapBuildSettings {
            games: vec![GameSource {
                game: Game::Ets2,
                user_dir: self.root.clone(),
                game_dir: Some(self.game.clone()),
                profile_roots: vec![],
            }],
            maps_dir: self.maps.clone(),
            staging_dir: self.staging.clone(),
        }
    }

    /// The source of a build with the fixture's default profile.
    fn source_id(&self) -> String {
        profile_source(self, ALEX)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Writes a package and manifest the way the tool does.
fn write_package(package: &Path, map_id: &str, source: &str, module: &str, game: &str) {
    write_package_for(package, map_id, source, module, game, Some((ALEX, "Alex")));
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
        r#"{{"schemaVersion":1,"mapId":"blake3:{map_id}","sourceMapId":"{source}",{profile}"game":"{game}","module":"{module}",
        "layerSchemaRevision":{},"tileCount":42,"packageSize":{},"sha256":"{}","warnings":["3 roads have no traffic lanes"]}}"#,
        map_tiles::LAYER_SCHEMA_REVISION,
        bytes.len(),
        "a".repeat(64)
    );
    let mut name = package.file_name().unwrap().to_os_string();
    name.push(".manifest.json");
    fs::write(package.with_file_name(name), manifest).unwrap();
}

/// The route graph file of a map without roads.
fn route_graph(source: &str) -> Vec<u8> {
    map_route::GraphBuilder::new().finish(source).to_bytes()
}

fn hex(c: char) -> String {
    c.to_string().repeat(64)
}

/// A stand-in tool. Its `profiles` command is the real one; a build says `events`, then `outcome` decides how it ends.
#[derive(Debug)]
struct Fake {
    events: Vec<BuilderEvent>,
    source: String,
    outcome: Outcome,
    calls: AtomicUsize,
    /// The profile the written package is labelled with, as the tool does (Alex unless a test says otherwise).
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
            events: vec![
                BuilderEvent::Mounted,
                BuilderEvent::LibraryLoaded,
                BuilderEvent::SectorsRead,
                BuilderEvent::RoadsCollected,
                BuilderEvent::GraphBuilt,
                BuilderEvent::LandDrawn,
                BuilderEvent::GroundRead,
                BuilderEvent::LinesCollected,
                BuilderEvent::TilingStarted { first: 6, last: 14 },
                BuilderEvent::WaterDrawn,
                BuilderEvent::ShadingDrawn,
                BuilderEvent::ZoomBuilt { zoom: 6 },
                BuilderEvent::PackageWritten,
            ],
            source,
            outcome,
            calls: AtomicUsize::new(0),
            profile: Mutex::new(Some((ALEX.to_owned(), "Alex".to_owned()))),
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
        if args.first().is_some_and(|command| command == "profiles") {
            let args: Vec<String> = args[1..]
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            for profile in read_profiles(&ProfilesRequest::parse(&args).unwrap()) {
                line(&BuilderEvent::Profile(Box::new(profile)).to_line().unwrap());
            }
            return ProcessEnd::Finished;
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        *self.args.lock().unwrap() = args.to_vec();
        let out = args
            .windows(2)
            .find(|w| w[0] == "--out")
            .map(|w| PathBuf::from(&w[1]))
            .unwrap();
        let held = self.hold.lock().unwrap().take();
        for event in &self.events {
            line(&event.to_line().unwrap());
            if matches!(event, BuilderEvent::ZoomBuilt { .. })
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
                // What it was told to leave out goes in the manifest.
                if let Some(w) = args.windows(2).find(|w| w[0] == "--without") {
                    let codes = w[1].to_str().unwrap().replace(',', "\",\"");
                    let mut path = out.clone().into_os_string();
                    path.push(".manifest.json");
                    let manifest = fs::read_to_string(&path).unwrap();
                    let left_out = format!("{{\"leftOut\":[\"{codes}\",\"later\"],");
                    fs::write(&path, manifest.replacen('{', &left_out, 1)).unwrap();
                }
                // The builder writes the route graph beside the package.
                let mut graph = out.clone().into_os_string();
                graph.push(".cabroute");
                fs::write(graph, route_graph(&self.source)).unwrap();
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
    start_with(f, fake, ALEX)
}

fn start_with(f: &Fixture, fake: Fake, profile: &str) -> (MapBuilder, Arc<Fake>) {
    let fake = Arc::new(fake);
    let builder = MapBuilder::new(f.settings(), fake.clone());
    builder
        .start(Game::Ets2, profile.to_owned(), Vec::new())
        .unwrap();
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
        Some((ALEX, "Alex")),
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
        route_graph(&f.source_id()),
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
    for flag in ["--user-dir", "--out", "--dir", "--module"] {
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

const ALEX: &str = "416C6578";
const FINN: &str = "46696E6E";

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
    fs::write(
        f.root.join("mod").join(format!("{name}.scs")),
        b"SCS#\x02\0\0\0CITY",
    )
    .unwrap();
}

const WORKSHOP_MOD: &str = "mod_workshop_package.0000000026A8B6D4";

/// A file in the mod folder that is no archive.
fn write_damaged_mod(f: &Fixture, name: &str) {
    let path = f.root.join("mod").join(format!("{name}.scs"));
    fs::write(path, b"not an archive").unwrap();
}

/// What the tool must report as the source of a build for this profile's file.
fn profile_source(f: &Fixture, id: &str) -> String {
    let profile = scs_vfs::Profile::from_id(id).unwrap();
    let file =
        scs_vfs::read_profile_file(&f.root.join("profiles").join(id).join("profile.sii")).unwrap();
    scs_vfs::InstalledGame::open(&f.game)
        .unwrap()
        .plan(&f.root, &profile, &file)
        .unwrap()
        .source_id()
        .unwrap()
}

#[test]
fn a_build_for_a_profile_uses_its_own_file_and_labels_the_package() {
    let f = Fixture::new("profile-live");
    write_profile_file(&f, ALEX, "Alex", &[]);
    let source = profile_source(&f, ALEX);
    fs::create_dir_all(&f.maps).unwrap();
    // Alex's older package of the same mods is superseded; another profile's
    // package of the same mods stays.
    write_package_for(
        &f.maps.join("ets2-europe-aaaaaaaaaaaa.pmtiles"),
        &"a".repeat(64),
        &source,
        "europe",
        "ets2",
        Some((ALEX, "Alex")),
    );
    write_package_for(
        &f.maps.join("ets2-europe-cccccccccccc.pmtiles"),
        &"c".repeat(64),
        &source,
        "europe",
        "ets2",
        Some((FINN, "Finn")),
    );
    let fake = Fake::new(source, write_ok()).labelled(ALEX, "Alex");
    let (builder, fake) = start_with(&f, fake, ALEX);
    let MapBuildState::Succeeded(summary) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert_eq!(summary.profile, "Alex");
    assert_eq!(summary.replaced, 1);
    let args = args_of(&fake);
    let value = |flag: &str| {
        let at = args.iter().position(|a| a == flag).unwrap();
        PathBuf::from(&args[at + 1])
    };
    assert_eq!(value("--user-dir"), f.root, "the ETS2 user folder");
    assert!(!args.iter().any(|arg| arg == "--log"));
    assert!(!f.root.join("game.log.txt").exists());
    assert_eq!(value("--profile"), PathBuf::from(ALEX));
    assert_eq!(
        value("--profile-file"),
        f.root.join("profiles").join(ALEX).join("profile.sii")
    );

    let published = builder.published();
    assert_eq!(published.len(), 2);
    for name in ["Alex", "Finn"] {
        assert!(published.iter().any(|m| m.profile.name == name), "{name}");
    }
}

#[test]
fn what_the_player_leaves_out_is_told_to_the_tool_and_read_from_the_map() {
    let f = Fixture::new("left-out");
    let (builder, fake) = start(&f, Fake::new(f.source_id(), write_ok()));
    finished(&builder);
    assert!(!args_of(&fake).iter().any(|arg| arg == "--without"));
    assert!(builder.published()[0].left_out.is_empty());

    let parts = vec![MapPart::Shading, MapPart::Buildings];
    builder
        .start(Game::Ets2, ALEX.to_owned(), parts.clone())
        .unwrap();
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
    let args = args_of(&fake);
    let at = args.iter().position(|arg| arg == "--without").unwrap();
    assert_eq!(args[at + 1], "shading,buildings");
    // A part this app does not know is passed over.
    assert_eq!(builder.published()[0].left_out, parts);
}

#[test]
fn a_profile_that_has_never_run_is_built_from_its_own_mods() {
    let f = Fixture::new("profile-other");
    let base_source = f.source_id();
    write_mod(&f, "a");
    write_profile_file(&f, ALEX, "Alex", &["a"]);
    let source = profile_source(&f, ALEX);
    assert_ne!(source, base_source, "the mod makes it another map");
    let fake = Fake::new(source, write_ok()).labelled(ALEX, "Alex");
    let (builder, _) = start_with(&f, fake, ALEX);
    let MapBuildState::Succeeded(summary) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert_eq!(summary.profile, "Alex");
    assert_eq!(summary.mods, 1);
}

#[test]
fn a_profile_that_cannot_be_planned_says_why_and_never_starts_the_tool() {
    let f = Fixture::new("profile-unplanned");
    let fake = Arc::new(Fake::new(f.source_id(), Outcome::Fail("unused")));
    let builder = MapBuilder::new(f.settings(), fake.clone());
    let why = |builder: &MapBuilder, id: &str| {
        builder
            .start(Game::Ets2, id.to_owned(), Vec::new())
            .unwrap();
        let MapBuildState::Failed(problem) = finished(builder) else {
            panic!("{id}: {:?}", builder.state());
        };
        problem
    };
    // A folder without a profile file.
    fs::create_dir_all(f.root.join("profiles").join(FINN)).unwrap();
    assert_eq!(
        why(&builder, FINN),
        MapBuildProblem::ProfileFileMissing {
            name: "Finn".into()
        }
    );
    // A mod that cannot be looked for is named: there is no Workshop folder.
    write_profile_file(&f, ALEX, "Alex", &[WORKSHOP_MOD]);
    let problem = why(&builder, ALEX);
    assert!(
        matches!(
            &problem,
            MapBuildProblem::ProfileUnmappable { detail, mod_fault: true, .. } if detail.contains(WORKSHOP_MOD)
        ),
        "{problem:?}"
    );
    // A profile that is nowhere, and names that are not profiles.
    let problem = why(&builder, "4E6F626F6479");
    assert!(
        matches!(problem, MapBuildProblem::ProfileNotFound { .. }),
        "{problem:?}"
    );
    for bad in ["../../x", "not hex", ""] {
        assert_eq!(why(&builder, bad), MapBuildProblem::UnknownProfile, "{bad}");
    }
    assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn a_package_labelled_with_another_profile_is_not_published() {
    let f = Fixture::new("profile-label");
    write_profile_file(&f, ALEX, "Alex", &[]);
    for label in [None, Some((FINN, "Finn"))] {
        let mut fake = Fake::new(f.source_id(), write_ok()).unlabelled();
        if let Some((id, name)) = label {
            fake = fake.labelled(id, name);
        }
        let (builder, _) = start_with(&f, fake, ALEX);
        let MapBuildState::Failed(problem) = finished(&builder) else {
            panic!("{label:?}: {:?}", builder.state());
        };
        // A package with no profile is not a package at all; one with another's is refused.
        let expected = if label.is_some() {
            PackageCheck::OtherProfile
        } else {
            PackageCheck::NoPackage
        };
        assert_eq!(
            problem,
            MapBuildProblem::PackageRejected(expected),
            "{label:?}"
        );
        assert!(FolderMaps::new(&f.maps).list().is_empty());
    }
}

#[test]
fn the_profile_list_shows_each_profiles_mods_and_whether_its_map_is_current() {
    let f = Fixture::new("profile-list");
    write_mod(&f, "a");
    write_profile_file(&f, ALEX, "Alex", &[]);
    write_profile_file(&f, FINN, "Finn", &["a"]);
    let builder = MapBuilder::new(f.settings(), Arc::new(Fake::new(f.source_id(), write_ok())));
    builder.refresh_profiles();
    let profiles = builder.profiles();
    let names: Vec<_> = profiles.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Alex", "Finn"]);
    assert!(profiles.iter().all(|p| !p.active));
    // Finn was never played, yet the mods are known and a map can be built.
    let finn = profiles[1].mods.as_ref().unwrap();
    assert_eq!(
        (finn.mod_count, finn.module.as_deref()),
        (1, Some("europe"))
    );
    assert_eq!(finn.mods, ["Shown a"]);
    assert!(profiles[1].blocked.is_none() && profiles[1].map.is_none());
    assert_eq!(
        profiles[1].source_map_id.as_deref(),
        Some(profile_source(&f, FINN).as_str())
    );

    // After a build, Alex has a map and it is up to date.
    let fake = Fake::new(profile_source(&f, ALEX), write_ok()).labelled(ALEX, "Alex");
    let (builder, _) = start_with(&f, fake, ALEX);
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
    builder.refresh_profiles();
    let map = builder.profiles().remove(0).map.unwrap();
    assert!(map.up_to_date);
    assert_eq!(map.id, format!("blake3:{}", "b".repeat(64)));

    // So it is not when its layers or its route graph are of another version, or the graph is missing.
    let package = f
        .maps
        .join(format!("ets2-europe-{}.pmtiles", &hex('b')[..12]));
    let sidecar = |suffix: &str| PathBuf::from(format!("{}{suffix}", package.display()));
    let still_current = |suffix: &str, to: &dyn Fn(Vec<u8>) -> Vec<u8>| {
        let was = fs::read(sidecar(suffix)).unwrap();
        fs::write(sidecar(suffix), to(was.clone())).unwrap();
        builder.refresh_profiles();
        let map = builder.profiles().remove(0).map.unwrap();
        fs::write(sidecar(suffix), was).unwrap();
        map.up_to_date
    };
    assert!(still_current(".cabroute", &|same| same));
    assert!(!still_current(".cabroute", &|mut graph| {
        graph[8] += 1;
        graph
    }));
    assert!(!still_current(".cabroute", &|_| Vec::new()));
    assert!(!still_current(".manifest.json", &|manifest| {
        let now = format!("Revision\":{}", map_tiles::LAYER_SCHEMA_REVISION);
        let other = format!("Revision\":{}", map_tiles::LAYER_SCHEMA_REVISION + 1);
        let text = String::from_utf8(manifest).unwrap();
        assert!(text.contains(&now));
        text.replace(&now, &other).into_bytes()
    }));

    // Changing his mods makes that map out of date, before the game is started.
    write_profile_file(&f, ALEX, "Alex", &["a"]);
    builder.refresh_profiles();
    let alex = builder.profiles().remove(0);
    let map = alex.map.unwrap();
    assert!(!map.up_to_date);
}

#[test]
fn a_profile_is_built_without_the_mods_that_are_not_installed_or_cannot_be_read() {
    let f = Fixture::new("profile-missing-mod");
    write_mod(&f, "a");
    write_damaged_mod(&f, "damaged");
    write_profile_file(&f, ALEX, "Alex", &["gone", "damaged", "a"]);
    let fake = Arc::new(Fake::new(f.source_id(), write_ok()));
    let builder = MapBuilder::new(f.settings(), fake);
    builder.refresh_profiles();
    let alex = builder.profiles().remove(0);
    assert!(alex.blocked.is_none());
    assert_eq!(alex.missing_mods, ["Shown gone"]);
    assert_eq!(alex.unreadable_mods, ["Shown damaged"]);
    builder
        .start(Game::Ets2, ALEX.to_owned(), Vec::new())
        .unwrap();
    let MapBuildState::Succeeded(summary) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert_eq!(summary.mods, 1);
}

#[test]
fn a_profile_that_cannot_be_planned_is_listed_with_its_mods_and_the_reason() {
    let f = Fixture::new("profile-blocked");
    let source = f.source_id();
    write_profile_file(&f, ALEX, "Alex", &[WORKSHOP_MOD]);
    fs::create_dir_all(f.root.join("profiles").join(FINN)).unwrap();
    let builder = MapBuilder::new(f.settings(), Arc::new(Fake::new(source, write_ok())));
    builder.refresh_profiles();
    let profiles = builder.profiles();
    let alex = &profiles[0];
    assert_eq!(alex.mods.as_ref().unwrap().mod_count, 1, "still shown");
    assert!(matches!(
        &alex.blocked,
        Some(MapBuildProblem::ProfileUnmappable { detail, .. }) if detail.contains(WORKSHOP_MOD)
    ));
    assert!(alex.source_map_id.is_none());
    let finn = &profiles[1];
    assert!(finn.mods.is_none());
    assert!(matches!(
        finn.blocked,
        Some(MapBuildProblem::ProfileFileMissing { .. })
    ));
}

#[test]
fn the_profile_list_never_waits_for_the_tool() {
    let f = Fixture::new("profile-async");
    let builder = MapBuilder::new(f.settings(), Arc::new(Fake::new(f.source_id(), write_ok())));
    assert_eq!(builder.profile_listing(), ProfileListing::Loading);
    // The first call asks in the background; a later one has the answer.
    wait_until(|| !builder.profiles().is_empty());
    assert_eq!(builder.profile_listing(), ProfileListing::Ready);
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
    builder
        .start(Game::Ets2, ALEX.to_owned(), Vec::new())
        .unwrap();
    // Held after the zoom lines: the job is in the tiling step.
    wait_until(|| builder.state() == MapBuildState::Running(MapBuildPhase::Tiling));
    assert!(
        builder
            .start(Game::Ets2, ALEX.to_owned(), Vec::new())
            .is_err(),
        "a second build must not start"
    );
    release.send(()).unwrap();
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
    // It can run again after finishing.
    builder
        .start(Game::Ets2, ALEX.to_owned(), Vec::new())
        .unwrap();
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
    builder
        .start(Game::Ets2, ALEX.to_owned(), Vec::new())
        .unwrap();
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
    assert_eq!(
        problem,
        MapBuildProblem::BuildFailed {
            detail: "def/world: not found".into()
        }
    );
    assert!(FolderMaps::new(&f.maps).list().is_empty());
}

#[test]
fn a_build_that_fails_on_a_file_of_a_mod_names_the_mod() {
    let f = Fixture::new("fail-mod");
    let mut fake = Fake::new(f.source_id(), Outcome::Fail("map/x.base: encrypted"));
    fake.events = vec![
        BuilderEvent::Mounted,
        BuilderEvent::ModAtFault {
            name: "Locked".into(),
        },
    ];
    let (builder, _) = start(&f, fake);
    let MapBuildState::Failed(problem) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert_eq!(
        problem,
        MapBuildProblem::ModUnreadable {
            name: "Locked".into(),
            detail: "map/x.base: encrypted".into()
        }
    );
}

#[test]
fn a_package_that_does_not_match_the_plan_is_not_published() {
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
            matches!(problem, MapBuildProblem::PackageRejected(_)),
            "{what}: {problem:?}"
        );
        assert!(FolderMaps::new(&f.maps).list().is_empty(), "{what}");
    }
}

#[test]
fn an_incomplete_or_missing_installation_never_starts_the_tool() {
    let f = Fixture::new("incomplete");
    fs::remove_file(f.game.join("base_map.scs")).unwrap();
    let (builder, fake) = start(
        &f,
        Fake::new("blake3:x".to_owned(), Outcome::Fail("unused")),
    );
    let MapBuildState::Failed(problem) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert!(
        matches!(&problem, MapBuildProblem::GameUnreadable { detail, .. } if detail.contains("base_map.scs")),
        "{problem:?}"
    );
    assert_eq!(fake.calls.load(Ordering::SeqCst), 0);

    // An installation that is not there says so differently.
    fs::remove_file(f.game.join("bin/win_x64/eurotrucks2.exe")).unwrap();
    builder
        .start(Game::Ets2, ALEX.to_owned(), Vec::new())
        .unwrap();
    let MapBuildState::Failed(problem) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert_eq!(problem, MapBuildProblem::GameNotFound(Game::Ets2));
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
    assert_eq!(error, CommandError::BuildRunning);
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
    builder
        .start(Game::Ets2, ALEX.to_owned(), Vec::new())
        .unwrap();
    // Held after the first zoom level, with everything up to the tiles read at least.
    wait_until(|| builder.state() == MapBuildState::Running(MapBuildPhase::Tiling));
    let held = builder.percent();
    assert!((40..90).contains(&held), "{held}");
    release.send(()).unwrap();
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
    // Starting again resets it before the tool says anything.
    builder
        .start(Game::Ets2, ALEX.to_owned(), Vec::new())
        .unwrap();
    assert!(builder.percent() < 99);
    assert!(matches!(finished(&builder), MapBuildState::Succeeded(_)));
}

#[test]
fn the_two_games_keep_their_profiles_and_maps_apart() {
    let f = Fixture::new("both-games");
    // An ATS installation and user folder beside ETS2's, with a profile of the same name.
    let game = f.root.join("steam/ATS");
    fs::create_dir_all(game.join("bin/win_x64")).unwrap();
    fs::write(game.join("bin/win_x64/amtrucks.exe"), b"game fixture").unwrap();
    for name in ["base.scs", "base_map.scs", "def.scs", "version.scs"] {
        fs::copy(f.game.join(name), game.join(name)).unwrap();
    }
    let user_dir = f.root.join("ats-user");
    let profile_dir = user_dir.join("profiles").join(ALEX);
    fs::create_dir_all(&profile_dir).unwrap();
    fs::write(
        profile_dir.join("profile.sii"),
        "SiiNunit\n{\nuser_profile : _nameless.1 {\n map_path: \"/map/usa.mbd\"\n profile_name: \"Alex\"\n active_mods: 0\n}\n}\n",
    )
    .unwrap();
    let source = scs_vfs::InstalledGame::open(&game)
        .unwrap()
        .plan(
            &user_dir,
            &scs_vfs::Profile::from_id(ALEX).unwrap(),
            &scs_vfs::read_profile_file(&profile_dir.join("profile.sii")).unwrap(),
        )
        .unwrap()
        .source_id()
        .unwrap();
    // ETS2 has a map for its own Alex already.
    fs::create_dir_all(&f.maps).unwrap();
    let ets2 = f.maps.join("ets2-europe-aaaaaaaaaaaa.pmtiles");
    write_package(&ets2, &"a".repeat(64), &f.source_id(), "europe", "ets2");

    let mut settings = f.settings();
    settings.games.push(GameSource {
        game: Game::Ats,
        user_dir: user_dir.clone(),
        game_dir: Some(game),
        profile_roots: vec![],
    });
    let outcome = Outcome::Write {
        module: "usa",
        game: "ats",
    };
    let fake = Arc::new(Fake::new(source.clone(), outcome));
    let builder = MapBuilder::new(settings, fake.clone());
    builder.refresh_profiles();
    let profiles = builder.profiles();
    let of = |game| profiles.iter().find(|p| p.game == game).unwrap();
    assert!(of(Game::Ets2).map.is_some());
    assert!(of(Game::Ats).map.is_none(), "ETS2's map is not ATS's");

    builder
        .start(Game::Ats, ALEX.to_owned(), Vec::new())
        .unwrap();
    let MapBuildState::Succeeded(summary) = finished(&builder) else {
        panic!("{:?}", builder.state());
    };
    assert_eq!((summary.game, summary.replaced), (Game::Ats, 0));
    let args = args_of(&fake);
    let at = args.iter().position(|a| a == "--user-dir").unwrap();
    assert_eq!(PathBuf::from(&args[at + 1]), user_dir);
    assert!(f.maps.join("ats-usa-bbbbbbbbbbbb.pmtiles").exists());
    assert!(ets2.exists());
}

/// Reads the profiles of every game but the one whose user folder is `broken`.
#[derive(Debug)]
struct OneGameFails {
    inner: Fake,
    broken: PathBuf,
}

impl BuildProcess for OneGameFails {
    fn run(
        &self,
        args: &[OsString],
        line: &mut dyn FnMut(&str),
        cancel: &AtomicBool,
    ) -> ProcessEnd {
        if args.iter().any(|arg| Path::new(arg) == self.broken) {
            return ProcessEnd::Failed("stopped".to_owned());
        }
        self.inner.run(args, line, cancel)
    }
}

#[test]
fn a_game_whose_profiles_cannot_be_read_is_named_beside_the_other() {
    let f = Fixture::new("one-game-fails");
    let broken = f.root.join("ats-user");
    fs::create_dir_all(&broken).unwrap();
    let mut settings = f.settings();
    settings.games.push(GameSource {
        game: Game::Ats,
        user_dir: broken.clone(),
        game_dir: None,
        profile_roots: vec![],
    });
    let inner = Fake::new(f.source_id(), write_ok());
    let builder = MapBuilder::new(settings, Arc::new(OneGameFails { inner, broken }));
    builder.refresh_profiles();
    let profiles = builder.profiles();
    assert!(!profiles.is_empty() && profiles.iter().all(|p| p.game == Game::Ets2));
    let ProfileListing::Failed(failed) = builder.profile_listing() else {
        panic!("{:?}", builder.profile_listing());
    };
    assert!(matches!(
        failed.as_slice(),
        [(Game::Ats, MapBuildProblem::ProfilesUnreadable { .. })]
    ));
}
