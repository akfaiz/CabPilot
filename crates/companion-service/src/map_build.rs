//! Building the map package for the player's installed game and mods, as a
//! background job with states the desktop can show.
//!
//! Everything that reads game or mod files runs in the `map-build` tool, a
//! child process: it says what each profile's map would be made from, and it
//! mounts the archives and builds it. The service reads none of them itself.
//!
//! Distribution defaults, fixed here and not user settings:
//!
//! * the whole map at the tool's own zooms, without the parts the player
//!   leaves out ([`MapPart`]);
//! * built from the installed game files and the selected profile;
//! * written to a staging folder, checked, then moved into the folder the
//!   server lists, package first and manifest second, so a half-published map
//!   is never offered;
//! * a package replaces the older ones built from the same source (same game
//!   and module and the same archives), and nothing else is deleted.

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cabpilot_protocol::builder::{BuildPlan, BuilderEvent, MapPart, ProfileReport};
use cabpilot_protocol::messages::ProfileRef;
use companion_server::maps::{FolderMaps, MANIFEST_SUFFIX, MapCatalog, PACKAGE_SUFFIX};
use scs_vfs::Game;

use crate::map_progress::ProgressTracker;
use crate::problem::{CommandError, MapBuildProblem, PackageCheck};
use crate::profiles::{GameSource, ProfileListing, ProfileStatus};

/// How much of the tool's error output is kept for the message.
const MAX_STDERR_BYTES: u64 = 16 * 1024;
/// How often a running job looks at the cancel flag.
const POLL: Duration = Duration::from_millis(100);

/// Where a build is, in order. The tool prints no percentages; the bar comes
/// from the steps it announces (`map_progress`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MapBuildPhase {
    /// Resolving the installation and profile, and starting the tool.
    Starting,
    /// Mounting the game and mod archives and reading the map's sectors.
    Reading,
    /// Cutting the roads into tiles and writing the package.
    Tiling,
    /// Checking the finished package and moving it into place.
    Publishing,
}

/// What a finished build produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapBuildSummary {
    pub tiles: u64,
    pub size_bytes: u64,
    pub mods: usize,
    pub warnings: Vec<String>,
    /// Older packages of the same source that this one replaced.
    pub replaced: usize,
    /// The game the package was built for.
    pub game: Game,
    /// The name of the profile the package was built for.
    pub profile: String,
}

/// The state of the one map build job.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MapBuildState {
    /// No build has run since the service started.
    #[default]
    Idle,
    Running(MapBuildPhase),
    Succeeded(MapBuildSummary),
    Failed(MapBuildProblem),
    /// The player canceled it. Nothing was published.
    Canceled,
}

impl MapBuildState {
    pub fn is_running(&self) -> bool {
        matches!(self, Self::Running(_))
    }
}

/// How a run of the tool ended.
#[derive(Debug, PartialEq, Eq)]
pub enum ProcessEnd {
    /// Exit status 0.
    Finished,
    /// A failure, with the tool's last error line.
    Failed(String),
    /// The cancel flag was set and the tool was stopped.
    Canceled,
    /// The tool could not be started at all.
    NotStarted(String),
}

/// Runs the tool. A trait so tests can stand in for it.
pub trait BuildProcess: Send + Sync + std::fmt::Debug + 'static {
    /// Run with `args`, passing each line of standard output to `line`.
    /// Return when the tool ends, or stop it and return `Canceled` once
    /// `cancel` is set.
    fn run(&self, args: &[OsString], line: &mut dyn FnMut(&str), cancel: &AtomicBool)
    -> ProcessEnd;
}

/// The first argument that makes the desktop program act as `map-build`
/// instead of opening its window.
pub const MAP_BUILD_FLAG: &str = "--map-build";

/// The real tool: the `map-build` executable at `exe`, or this program run
/// with [`MAP_BUILD_FLAG`].
#[derive(Debug)]
pub struct ToolProcess {
    exe: PathBuf,
    /// Put before the arguments of every run.
    prefix: Vec<OsString>,
}

impl ToolProcess {
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        Self {
            exe: exe.into(),
            prefix: Vec::new(),
        }
    }

    /// The running program itself, started with [`MAP_BUILD_FLAG`]: a separate
    /// process (so a crash or a runaway parse can be killed on its own) from the
    /// one file the user installed. The program must call the tool when it sees
    /// the flag first on its command line.
    pub fn this_program() -> Self {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("cabpilot"));
        Self {
            exe,
            prefix: vec![OsString::from(MAP_BUILD_FLAG)],
        }
    }

    /// `map-build` next to the running program, where the installer puts it.
    pub fn beside_current_exe() -> PathBuf {
        let name = if cfg!(windows) {
            "map-build.exe"
        } else {
            "map-build"
        };
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|dir| dir.join(name)))
            .unwrap_or_else(|| PathBuf::from(name))
    }
}

impl BuildProcess for ToolProcess {
    fn run(
        &self,
        args: &[OsString],
        line: &mut dyn FnMut(&str),
        cancel: &AtomicBool,
    ) -> ProcessEnd {
        let mut command = Command::new(&self.exe);
        command
            .args(&self.prefix)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window, and below normal priority so a build during a
            // drive does not make the game stutter.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
            command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => return ProcessEnd::NotStarted(e.to_string()),
        };
        let (tx, rx) = mpsc::channel::<String>();
        let stdout = child.stdout.take().map(|out| {
            std::thread::spawn(move || {
                for text in BufReader::new(out).lines().map_while(Result::ok) {
                    if tx.send(text).is_err() {
                        break;
                    }
                }
            })
        });
        let stderr = child.stderr.take().map(|err| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = err.take(MAX_STDERR_BYTES).read_to_string(&mut text);
                text
            })
        });
        let status = loop {
            if cancel.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                join(stdout);
                join(stderr);
                return ProcessEnd::Canceled;
            }
            // Pass on output as it comes; the timeout is how often the cancel
            // flag and the tool's exit are looked at.
            let closed = match rx.recv_timeout(POLL) {
                Ok(text) => {
                    line(&text);
                    continue;
                }
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => true,
            };
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if closed => std::thread::sleep(POLL),
                Ok(None) => {}
                Err(e) => return ProcessEnd::Failed(e.to_string()),
            }
        };
        // The tool has ended: pass on what it printed last.
        join(stdout);
        while let Ok(text) = rx.try_recv() {
            line(&text);
        }
        let error = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
        if status.success() {
            ProcessEnd::Finished
        } else {
            ProcessEnd::Failed(last_line(&error).unwrap_or_else(|| status.to_string()))
        }
    }
}

fn join<T>(handle: Option<JoinHandle<T>>) {
    if let Some(handle) = handle {
        let _ = handle.join();
    }
}

fn last_line(text: &str) -> Option<String> {
    let line = text.lines().rev().find(|l| !l.trim().is_empty())?.trim();
    let line = line.strip_prefix("map-build: ").unwrap_or(line);
    Some(line.chars().take(300).collect())
}

/// What the builder needs to know, fixed when the service starts.
#[derive(Clone, Debug)]
pub struct MapBuildSettings {
    /// The games maps can be built for, each with where its files are.
    pub games: Vec<GameSource>,
    /// The folder the server lists maps from.
    pub maps_dir: PathBuf,
    /// Where a build is written and checked before it is published. Must not
    /// be inside `maps_dir`.
    pub staging_dir: PathBuf,
}

/// A map package on this PC that devices can download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedMap {
    /// The map's ID, which names it to [`MapBuilder::delete`].
    pub id: String,
    pub game: Option<String>,
    pub module: Option<String>,
    pub size_bytes: u64,
    /// When the package file was written, in Unix milliseconds (0 if unknown).
    pub built_ms: u64,
    /// The game profile it was built for.
    pub profile: ProfileRef,
    /// The identity of the mods and files it was built from.
    pub source_map_id: String,
    /// Its layers and its route graph are there in the version this app makes. Otherwise it has to be built again.
    pub complete: bool,
    /// What the player left out of it.
    pub left_out: Vec<MapPart>,
}

/// How long the tool's reading of the profiles is reused. It opens the installation and every profile's mods.
const PROFILES_TTL: Duration = Duration::from_secs(10);

/// The profiles as the tool last read them.
struct Reports {
    found: Vec<(Game, ProfileReport)>,
    listing: ProfileListing,
    asked_at: Option<Instant>,
    asking: bool,
}

/// The packages in the maps folder, listed by whoever may wait for the disk and read from memory by everyone else.
struct MapListing {
    dir: PathBuf,
    found: Mutex<Vec<PublishedMap>>,
    /// Held across a listing and its storing, so an older listing never replaces a newer one.
    listing: Mutex<()>,
}

impl MapListing {
    fn refresh(&self) {
        let _one_at_a_time = lock(&self.listing);
        let mut maps: Vec<PublishedMap> = FolderMaps::new(&self.dir)
            .list()
            .into_iter()
            .map(|entry| PublishedMap {
                complete: is_complete(&entry),
                left_out: left_out(&entry),
                id: entry.summary.map_id,
                game: entry.summary.game,
                module: entry.summary.module,
                size_bytes: entry.summary.package_size,
                built_ms: fs::metadata(&entry.package)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(0)),
                profile: entry.summary.profile,
                source_map_id: entry.summary.source_map_id,
            })
            .collect();
        maps.sort_by_key(|map| std::cmp::Reverse(map.built_ms));
        *lock(&self.found) = maps;
    }
}

/// The one map build job: start it, watch its state, cancel it.
pub struct MapBuilder {
    /// The maps folder as last listed, so a status poll never reads the disk.
    maps: Arc<MapListing>,
    reports: Arc<Mutex<Reports>>,
    /// Reads the profiles, so a status poll never waits for the tool.
    reader: Mutex<Option<JoinHandle<()>>>,
    /// Set when the builder is dropped, to stop a reading that is running.
    closing: Arc<AtomicBool>,
    settings: MapBuildSettings,
    process: Arc<dyn BuildProcess>,
    state: Arc<Mutex<MapBuildState>>,
    /// How far the running build is, in percent (see [`ProgressTracker`]).
    percent: Arc<AtomicU8>,
    cancel: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for MapBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapBuilder")
            .field("state", &self.state())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl MapBuilder {
    pub fn new(settings: MapBuildSettings, process: Arc<dyn BuildProcess>) -> Self {
        let maps = Arc::new(MapListing {
            dir: settings.maps_dir.clone(),
            found: Mutex::default(),
            listing: Mutex::default(),
        });
        maps.refresh();
        Self {
            reports: Arc::new(Mutex::new(Reports {
                found: Vec::new(),
                listing: ProfileListing::Loading,
                asked_at: None,
                asking: false,
            })),
            reader: Mutex::new(None),
            closing: Arc::new(AtomicBool::new(false)),
            settings,
            process,
            state: Arc::new(Mutex::new(MapBuildState::Idle)),
            percent: Arc::new(AtomicU8::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            worker: Mutex::new(None),
            maps,
        }
    }

    /// The packages on offer, newest first, as the maps folder was last listed. Never reads the disk:
    /// [`MapBuilder::refresh_published`] does, as do a finished build and a deletion.
    pub fn published(&self) -> Vec<PublishedMap> {
        lock(&self.maps.found).clone()
    }

    /// List the maps folder now, on this thread. Maps from an earlier run of the app are included.
    pub fn refresh_published(&self) {
        self.maps.refresh();
    }

    /// The game profiles on this PC with what is known of their mods and maps.
    ///
    /// Never waits: it gives what the tool last said, and asks it again in the background when that is old. Until the
    /// first answer the list is empty and [`MapBuilder::profile_listing`] is [`ProfileListing::Loading`].
    pub fn profiles(&self) -> Vec<ProfileStatus> {
        self.read_profiles_if_old();
        let published = self.published();
        crate::profiles::statuses(&lock(&self.reports).found, &published)
    }

    /// Whether the profiles have been read.
    pub fn profile_listing(&self) -> ProfileListing {
        lock(&self.reports).listing.clone()
    }

    /// Read the profiles and the maps folder now, on this thread. For tools and tests, not for the UI.
    pub fn refresh_profiles(&self) {
        self.refresh_published();
        read_profiles(
            &self.settings.games,
            self.process.as_ref(),
            &self.reports,
            &self.closing,
        );
    }

    fn read_profiles_if_old(&self) {
        {
            let mut reports = lock(&self.reports);
            if reports.asking
                || reports
                    .asked_at
                    .is_some_and(|at| at.elapsed() < PROFILES_TTL)
            {
                return;
            }
            reports.asking = true;
        }
        let mut reader = lock(&self.reader);
        // The previous reading has finished; reap its thread.
        if let Some(old) = reader.take() {
            let _ = old.join();
        }
        let sources = self.settings.games.clone();
        let process = Arc::clone(&self.process);
        let reports = Arc::clone(&self.reports);
        let closing = Arc::clone(&self.closing);
        match std::thread::Builder::new()
            .name("cabpilot-profiles".into())
            .spawn(move || read_profiles(&sources, process.as_ref(), &reports, &closing))
        {
            Ok(thread) => *reader = Some(thread),
            // The next poll tries again.
            Err(_) => lock(&self.reports).asking = false,
        }
    }

    /// The profiles, with the one the game is playing marked and first.
    pub(crate) fn profiles_with_active(
        &self,
        active: Option<(Game, &ProfileRef)>,
    ) -> Vec<ProfileStatus> {
        let mut profiles = self.profiles();
        // Before the first answer, a profile that is not listed says nothing about its file.
        if let Some((game, active)) = active
            && self.profile_listing() != ProfileListing::Loading
        {
            let mut status = if let Some(index) = profiles
                .iter()
                .position(|p| p.game == game && p.id == active.id)
            {
                profiles.remove(index)
            } else {
                ProfileStatus {
                    game,
                    id: active.id.clone(),
                    name: active.name.clone(),
                    active: true,
                    mods: None,
                    blocked: Some(MapBuildProblem::ProfileFileMissing {
                        name: active.name.clone(),
                    }),
                    missing_mods: Vec::new(),
                    outdated_mods: Vec::new(),
                    unreadable_mods: Vec::new(),
                    source_map_id: None,
                    map: crate::profiles::latest_map(&self.published(), game, &active.id, None),
                }
            };
            status.active = true;
            profiles.insert(0, status);
        }
        profiles
    }

    pub fn state(&self) -> MapBuildState {
        lock(&self.state).clone()
    }

    /// How far the running build is, 0 to 100. Meaningful while it runs.
    pub fn percent(&self) -> u8 {
        self.percent.load(Ordering::Acquire)
    }

    /// Where the package of the published map `map_id` is, if it still is.
    pub fn package_path(&self, map_id: &str) -> Option<PathBuf> {
        FolderMaps::new(&self.settings.maps_dir)
            .find(map_id)
            .map(|entry| entry.package)
    }

    /// Remove a published map: its manifest first, so it is never offered
    /// without its package, then the package. Refused while a build runs.
    pub fn delete(&self, map_id: &str) -> Result<(), CommandError> {
        if self.state().is_running() {
            return Err(CommandError::BuildRunning);
        }
        let entry = FolderMaps::new(&self.settings.maps_dir)
            .find(map_id)
            .ok_or(CommandError::MapGone)?;
        let mut manifest = entry.package.clone().into_os_string();
        manifest.push(MANIFEST_SUFFIX);
        let failed = |error: std::io::Error| CommandError::MapNotDeleted {
            detail: error.to_string(),
        };
        let result =
            fs::remove_file(PathBuf::from(manifest)).and_then(|()| fs::remove_file(&entry.package));
        if result.is_ok() {
            let _ = fs::remove_file(sidecar(&entry.package));
        }
        self.refresh_published();
        result.map_err(failed)
    }

    /// Start a build for `game`'s profile `profile` (its id, from [`MapBuilder::profiles`]).
    /// `without` is left out of the map. Fails if one is already running.
    pub fn start(
        &self,
        game: Game,
        profile: String,
        without: Vec<MapPart>,
    ) -> Result<(), CommandError> {
        let source = self
            .settings
            .games
            .iter()
            .find(|source| source.game == game)
            .cloned()
            .ok_or(CommandError::NoUserFolder(game))?;
        let mut worker = lock(&self.worker);
        {
            let mut state = lock(&self.state);
            if state.is_running() {
                return Err(CommandError::BuildAlreadyRunning);
            }
            *state = MapBuildState::Running(MapBuildPhase::Starting);
        }
        self.percent.store(0, Ordering::Release);
        // The previous job has finished; reap its thread.
        if let Some(old) = worker.take() {
            let _ = old.join();
        }
        self.cancel.store(false, Ordering::Release);
        let settings = self.settings.clone();
        let process = Arc::clone(&self.process);
        let state = Arc::clone(&self.state);
        let percent = Arc::clone(&self.percent);
        let cancel = Arc::clone(&self.cancel);
        let maps = Arc::clone(&self.maps);
        *worker = Some(
            std::thread::Builder::new()
                .name("cabpilot-map-build".into())
                .spawn(move || {
                    let end = run_job(
                        &settings,
                        &source,
                        &Wanted { profile, without },
                        process.as_ref(),
                        &state,
                        &percent,
                        &cancel,
                    );
                    // Listed before the build is seen to have ended, so its map is there when it is.
                    maps.refresh();
                    *lock(&state) = end;
                })
                .map_err(|e| {
                    *lock(&self.state) = MapBuildState::Idle;
                    CommandError::BuildNotStarted {
                        detail: e.to_string(),
                    }
                })?,
        );
        Ok(())
    }

    /// Ask the running build to stop. Nothing is published. Idempotent.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl Drop for MapBuilder {
    fn drop(&mut self) {
        self.cancel();
        self.closing.store(true, Ordering::Release);
        for thread in [&self.worker, &self.reader] {
            if let Some(thread) = lock(thread).take() {
                let _ = thread.join();
            }
        }
    }
}

fn set_phase(state: &Mutex<MapBuildState>, phase: MapBuildPhase) {
    let mut state = lock(state);
    if let MapBuildState::Running(current) = &*state
        && *current < phase
    {
        *state = MapBuildState::Running(phase);
    }
}

/// The phase a step of the tool marks, if any.
fn phase_of(event: &BuilderEvent) -> Option<MapBuildPhase> {
    match event {
        BuilderEvent::Mounted
        | BuilderEvent::LibraryLoaded
        | BuilderEvent::SectorsRead
        | BuilderEvent::RoadsCollected
        | BuilderEvent::GraphBuilt
        | BuilderEvent::LandDrawn
        | BuilderEvent::GroundRead => Some(MapBuildPhase::Reading),
        BuilderEvent::LinesCollected
        | BuilderEvent::TilingStarted { .. }
        | BuilderEvent::WaterDrawn
        | BuilderEvent::ShadingDrawn
        | BuilderEvent::ZoomBuilt { .. } => Some(MapBuildPhase::Tiling),
        BuilderEvent::PackageWritten => Some(MapBuildPhase::Publishing),
        BuilderEvent::ModAtFault { .. } | BuilderEvent::Profile(_) => None,
    }
}

/// Ask the tool for every profile of each game and keep its answers. A game
/// whose reading fails keeps what was read of it before.
fn read_profiles(
    sources: &[GameSource],
    process: &dyn BuildProcess,
    reports: &Mutex<Reports>,
    closing: &AtomicBool,
) {
    let mut answers = Vec::new();
    for source in sources.iter().filter(|source| source.present()) {
        match source.ask(process, None, closing) {
            Ok(Some(found)) => answers.push((source.game, Ok(found))),
            // Stopped because the builder is going away.
            Ok(None) => {
                lock(reports).asking = false;
                return;
            }
            Err(problem) => answers.push((source.game, Err(problem))),
        }
    }
    let mut reports = lock(reports);
    reports.asking = false;
    reports.asked_at = Some(Instant::now());
    let mut before = std::mem::take(&mut reports.found);
    let mut failed = Vec::new();
    for (game, answer) in answers {
        match answer {
            Ok(found) => reports
                .found
                .extend(found.into_iter().map(|report| (game, report))),
            Err(problem) => {
                reports
                    .found
                    .extend(before.extract_if(.., |(of, _)| *of == game));
                failed.push((game, problem));
            }
        }
    }
    reports.listing = if failed.is_empty() {
        ProfileListing::Ready
    } else {
        ProfileListing::Failed(failed)
    };
}

/// What the player asked for.
struct Wanted {
    /// The id of the profile the map is for.
    profile: String,
    without: Vec<MapPart>,
}

/// The map to build.
struct Plan {
    game: Game,
    /// The profile the map is for.
    profile: String,
    name: String,
    build: BuildPlan,
}

/// The profile's own file supplies its mods; the installed files supply the game. `Ok(None)` is a cancel.
fn plan(
    source: &GameSource,
    process: &dyn BuildProcess,
    profile: &str,
    cancel: &AtomicBool,
) -> Result<Option<Plan>, MapBuildProblem> {
    let profile = scs_vfs::Profile::from_id(profile).ok_or(MapBuildProblem::UnknownProfile)?;
    let Some(reports) = source.ask(process, Some(&profile.id), cancel)? else {
        return Ok(None);
    };
    let report = reports
        .into_iter()
        .find(|report| report.id == profile.id)
        .ok_or(MapBuildProblem::ProfileNotFound { name: profile.name })?;
    let build = report
        .plan
        .map_err(|problem| crate::profiles::problem_of(source.game, &report.name, problem))?;
    Ok(Some(Plan {
        game: source.game,
        profile: report.id,
        name: report.name,
        build,
    }))
}

fn run_job(
    settings: &MapBuildSettings,
    source: &GameSource,
    wanted: &Wanted,
    process: &dyn BuildProcess,
    state: &Mutex<MapBuildState>,
    percent: &AtomicU8,
    cancel: &AtomicBool,
) -> MapBuildState {
    match job(settings, source, wanted, process, state, percent, cancel) {
        Ok(Some(summary)) => MapBuildState::Succeeded(summary),
        Ok(None) => MapBuildState::Canceled,
        Err(problem) => MapBuildState::Failed(problem),
    }
}

/// `Ok(None)` is a cancel.
fn job(
    settings: &MapBuildSettings,
    source: &GameSource,
    wanted: &Wanted,
    process: &dyn BuildProcess,
    state: &Mutex<MapBuildState>,
    percent: &AtomicU8,
    cancel: &AtomicBool,
) -> Result<Option<MapBuildSummary>, MapBuildProblem> {
    let Some(plan) = plan(source, process, &wanted.profile, cancel)? else {
        return Ok(None);
    };
    if cancel.load(Ordering::Acquire) {
        return Ok(None);
    }
    let staging = &settings.staging_dir;
    // The staging folder belongs to this job alone: start it empty.
    if staging.exists() {
        fs::remove_dir_all(staging).map_err(|e| MapBuildProblem::StagingNotCleared {
            detail: e.to_string(),
        })?;
    }
    fs::create_dir_all(staging).map_err(|e| MapBuildProblem::StagingNotCreated {
        detail: e.to_string(),
    })?;
    let out = staging.join(format!("build{PACKAGE_SUFFIX}"));
    let mut args: Vec<OsString> = vec![
        "build".into(),
        plan.build.game_dir.clone().into(),
        "--user-dir".into(),
        source.user_dir.clone().into(),
        "--out".into(),
        out.into(),
        "--dir".into(),
        format!("map/{}", plan.build.module).into(),
        "--module".into(),
        plan.build.module.clone().into(),
        "--profile".into(),
        plan.profile.clone().into(),
        "--profile-file".into(),
        plan.build.profile_file.clone().into(),
    ];
    if !wanted.without.is_empty() {
        args.extend(["--without".into(), MapPart::join(&wanted.without).into()]);
    }
    set_phase(state, MapBuildPhase::Reading);
    let mut tracker = ProgressTracker::new(&wanted.without);
    let mut mod_at_fault = None;
    let end = process.run(
        &args,
        &mut |line| {
            let Some(event) = BuilderEvent::from_line(line) else {
                return;
            };
            if let Some(phase) = phase_of(&event) {
                set_phase(state, phase);
            }
            if let Some(now) = tracker.event(&event) {
                percent.store(now, Ordering::Release);
            }
            if let BuilderEvent::ModAtFault { name } = event {
                mod_at_fault = Some(name);
            }
        },
        cancel,
    );
    let result = match end {
        ProcessEnd::Canceled => Ok(None),
        ProcessEnd::NotStarted(detail) => Err(MapBuildProblem::BuilderNotStarted { detail }),
        ProcessEnd::Failed(detail) => Err(match mod_at_fault {
            Some(name) => MapBuildProblem::ModUnreadable { name, detail },
            None => MapBuildProblem::BuildFailed { detail },
        }),
        ProcessEnd::Finished if cancel.load(Ordering::Acquire) => Ok(None),
        ProcessEnd::Finished => {
            set_phase(state, MapBuildPhase::Publishing);
            percent.store(99, Ordering::Release);
            publish(settings, &plan).map(Some)
        }
    };
    let _ = fs::remove_dir_all(staging);
    result
}

/// Check the package in staging against the plan and move it into the maps
/// folder, then remove the packages it replaces.
fn publish(settings: &MapBuildSettings, plan: &Plan) -> Result<MapBuildSummary, MapBuildProblem> {
    let bad = MapBuildProblem::PackageRejected;
    let staged = FolderMaps::new(&settings.staging_dir).list();
    let [entry] = staged.as_slice() else {
        return Err(bad(PackageCheck::NoPackage));
    };
    if entry.summary.source_map_id != plan.build.source_map_id {
        return Err(bad(PackageCheck::OtherSource));
    }
    if entry.summary.profile.id != plan.profile {
        return Err(bad(PackageCheck::OtherProfile));
    }
    if entry.summary.game.as_deref() != Some(plan.game.code())
        || entry.summary.module.as_deref() != Some(plan.build.module.as_str())
    {
        return Err(bad(PackageCheck::WrongGameOrModule));
    }
    let hex = entry
        .summary
        .map_id
        .strip_prefix("blake3:")
        .filter(|h| h.len() >= 12 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .ok_or(bad(PackageCheck::MapId))?;
    let json: serde_json::Value =
        serde_json::from_slice(&entry.manifest).map_err(|_| bad(PackageCheck::Manifest))?;
    let tiles = json
        .get("tileCount")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let warnings: Vec<String> = json
        .get("warnings")
        .and_then(serde_json::Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|w| w.as_str().map(|w| w.chars().take(200).collect()))
                .take(20)
                .collect()
        })
        .unwrap_or_default();

    // Only files with the game's prefix are ever replaced or deleted.
    let prefix = format!("{}-", plan.game.code());
    let name = format!(
        "{prefix}{}-{}{PACKAGE_SUFFIX}",
        plan.build.module,
        &hex[..12]
    );
    let io = |e: std::io::Error| MapBuildProblem::PackageNotMoved {
        detail: e.to_string(),
    };
    fs::create_dir_all(&settings.maps_dir).map_err(io)?;
    let package = settings.maps_dir.join(&name);
    let manifest = settings.maps_dir.join(format!("{name}{MANIFEST_SUFFIX}"));
    // The route graph first of all: a map that is listed has its routes.
    let staged_graph = sidecar(&entry.package);
    if staged_graph.is_file() {
        fs::rename(&staged_graph, sidecar(&package)).map_err(io)?;
    }
    // Package next: the server lists a map only when its manifest is there.
    fs::rename(&entry.package, &package).map_err(io)?;
    let staged_manifest = entry
        .package
        .with_file_name(format!("{}{MANIFEST_SUFFIX}", file_name(&entry.package)));
    fs::rename(&staged_manifest, &manifest).map_err(io)?;

    // Replace what this package supersedes: same game, module and source, our
    // own file names only, another package id.
    let mut replaced = 0;
    for old in FolderMaps::new(&settings.maps_dir).list() {
        let old_name = file_name(&old.package);
        if old.summary.map_id != entry.summary.map_id
            && old.summary.source_map_id == entry.summary.source_map_id
            && old.summary.game == entry.summary.game
            && old.summary.module == entry.summary.module
            // Another profile's package of the same mods stays.
            && old.summary.profile == entry.summary.profile
            && old_name.starts_with(&prefix)
        {
            // Manifest first, so the entry disappears before its file does.
            let old_manifest = old
                .package
                .with_file_name(format!("{old_name}{MANIFEST_SUFFIX}"));
            if fs::remove_file(&old_manifest).is_ok() {
                let _ = fs::remove_file(&old.package);
                let _ = fs::remove_file(sidecar(&old.package));
                replaced += 1;
            }
        }
    }
    Ok(MapBuildSummary {
        tiles,
        size_bytes: entry.summary.package_size,
        mods: plan.build.mods,
        warnings,
        replaced,
        profile: plan.name.clone(),
        game: plan.game,
    })
}

/// The parts the package's manifest says were left out. One this app does not know is not named.
fn left_out(entry: &companion_server::maps::MapEntry) -> Vec<MapPart> {
    let json = serde_json::from_slice::<serde_json::Value>(&entry.manifest).ok();
    let named = json
        .as_ref()
        .and_then(|json| json.get("leftOut")?.as_array());
    let is_named = |part: &MapPart| {
        named.is_some_and(|named| named.iter().any(|code| code.as_str() == Some(part.code())))
    };
    MapPart::ALL.into_iter().filter(is_named).collect()
}

/// Whether the package's layers and its route graph are of the version this app makes.
fn is_complete(entry: &companion_server::maps::MapEntry) -> bool {
    let layers = serde_json::from_slice::<serde_json::Value>(&entry.manifest)
        .ok()
        .and_then(|json| json.get("layerSchemaRevision")?.as_u64());
    let graph = companion_server::navigation::graph_source(&sidecar(&entry.package));
    layers == Some(u64::from(map_tiles::LAYER_SCHEMA_REVISION))
        && graph.as_deref() == Some(entry.summary.source_map_id.as_str())
}

/// The route graph that belongs to a package: `<package>.cabroute` beside it.
fn sidecar(package: &Path) -> PathBuf {
    let mut name = package.as_os_str().to_owned();
    name.push(companion_server::navigation::GRAPH_SUFFIX);
    PathBuf::from(name)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}
