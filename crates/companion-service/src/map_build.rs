//! Building the map package for the player's installed game and mods, as a
//! background job with states the desktop can show.
//!
//! The service plans from installation and mod metadata. It runs the
//! `map-build` tool as a child process to mount the archives and read map data.
//!
//! Distribution defaults, fixed here and not user settings:
//!
//! * the whole map, zoom 6 to 14 (the tool's own defaults: 14 to
//!   19 MB for the base game or ProMods, so a full download is cheap);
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
use std::time::Duration;

use cabpilot_protocol::messages::ProfileRef;
use companion_server::maps::{FolderMaps, MANIFEST_SUFFIX, MapCatalog, PACKAGE_SUFFIX};

use crate::map_progress::ProgressTracker;
use crate::profiles::{ProfileBook, ProfileStatus};

use crate::api::CommandError;

/// Prefix of the package files this module publishes. Only files with it are
/// ever replaced or deleted.
const PUBLISHED_PREFIX: &str = "ets2-";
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
    /// The name of the profile the package was built for.
    pub profile: String,
}

/// Why a build did not finish, and what the player can do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapBuildProblem {
    pub what: String,
    pub recovery: String,
}

impl MapBuildProblem {
    pub(crate) fn new(what: impl Into<String>, recovery: impl Into<String>) -> Self {
        Self {
            what: what.into(),
            recovery: recovery.into(),
        }
    }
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
    /// The ETS2 user folder containing profiles and local mods.
    pub user_dir: PathBuf,
    /// An explicit game installation. `None` searches the Steam libraries.
    pub game_dir: Option<PathBuf>,
    /// The folder the server lists maps from.
    pub maps_dir: PathBuf,
    /// Where a build is written and checked before it is published. Must not
    /// be inside `maps_dir`.
    pub staging_dir: PathBuf,
    /// More folders that hold one folder per profile (the Steam Cloud copy is
    /// found by itself).
    pub profile_roots: Vec<PathBuf>,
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
}

/// How long a listing of the maps folder is reused.
const LISTING_TTL: std::time::Duration = std::time::Duration::from_secs(3);

/// The one map build job: start it, watch its state, cancel it.
pub struct MapBuilder {
    /// The maps folder as last listed, so a status poll does not read the disk each time.
    listing: Mutex<Option<(std::time::Instant, Vec<PublishedMap>)>>,
    /// The profiles as last listed, for the same reason.
    profile_listing: Mutex<Option<(std::time::Instant, Vec<ProfileStatus>)>>,
    profiles: ProfileBook,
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
        Self {
            profiles: ProfileBook::new(
                settings.user_dir.clone(),
                settings.game_dir.clone(),
                settings.profile_roots.clone(),
            ),
            profile_listing: Mutex::new(None),
            settings,
            process,
            state: Arc::new(Mutex::new(MapBuildState::Idle)),
            percent: Arc::new(AtomicU8::new(0)),
            cancel: Arc::new(AtomicBool::new(false)),
            worker: Mutex::new(None),
            listing: Mutex::new(None),
        }
    }

    /// The packages on offer, newest first. Read from the maps folder, so maps
    /// from an earlier run of the app are included.
    pub fn published(&self) -> Vec<PublishedMap> {
        let mut listing = lock(&self.listing);
        if let Some((at, maps)) = listing.as_ref()
            && at.elapsed() < LISTING_TTL
        {
            return maps.clone();
        }
        let mut maps: Vec<PublishedMap> = FolderMaps::new(&self.settings.maps_dir)
            .list()
            .into_iter()
            .map(|entry| PublishedMap {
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
        *listing = Some((std::time::Instant::now(), maps.clone()));
        maps
    }

    /// The game profiles on this PC with what is known of their mods and maps.
    /// Reads folders and small files, so the answer is reused for a few seconds.
    pub fn profiles(&self) -> Vec<ProfileStatus> {
        let mut listing = lock(&self.profile_listing);
        if let Some((at, profiles)) = listing.as_ref()
            && at.elapsed() < LISTING_TTL
        {
            return profiles.clone();
        }
        let profiles = self.profiles.list(&self.published());
        *listing = Some((std::time::Instant::now(), profiles.clone()));
        profiles
    }

    pub(crate) fn profiles_with_active(&self, active: Option<&ProfileRef>) -> Vec<ProfileStatus> {
        let mut profiles = self.profiles();
        if let Some(active) = active {
            let mut status = if let Some(index) = profiles.iter().position(|p| p.id == active.id) {
                profiles.remove(index)
            } else {
                ProfileStatus {
                    id: active.id.clone(),
                    name: active.name.clone(),
                    active: true,
                    mods: None,
                    blocked: Some(crate::profiles::missing_file(&active.name)),
                    source_map_id: None,
                    map: crate::profiles::latest_map(&self.published(), &active.id, None),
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
            return Err(CommandError::new(
                "A map build is running. Wait until it finishes, then delete the map.",
            ));
        }
        let entry = FolderMaps::new(&self.settings.maps_dir)
            .find(map_id)
            .ok_or_else(|| CommandError::new("That map is no longer on this PC."))?;
        let mut manifest = entry.package.clone().into_os_string();
        manifest.push(MANIFEST_SUFFIX);
        let failed = |error: std::io::Error| {
            CommandError::new(format!(
                "The map could not be deleted ({error}). A tablet may be downloading it; try again in a moment."
            ))
        };
        let result =
            fs::remove_file(PathBuf::from(manifest)).and_then(|()| fs::remove_file(&entry.package));
        if result.is_ok() {
            let _ = fs::remove_file(sidecar(&entry.package));
        }
        *lock(&self.listing) = None;
        *lock(&self.profile_listing) = None;
        result.map_err(failed)
    }

    /// Start a build for the profile `profile` (its id, from [`MapBuilder::profiles`]).
    /// Fails if one is already running.
    pub fn start(&self, profile: String) -> Result<(), CommandError> {
        let mut worker = lock(&self.worker);
        {
            let mut state = lock(&self.state);
            if state.is_running() {
                return Err(CommandError::new("A map build is already running."));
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
        let book = self.profiles.clone();
        let process = Arc::clone(&self.process);
        let state = Arc::clone(&self.state);
        let percent = Arc::clone(&self.percent);
        let cancel = Arc::clone(&self.cancel);
        *worker = Some(
            std::thread::Builder::new()
                .name("cabpilot-map-build".into())
                .spawn(move || {
                    let end = run_job(
                        &settings,
                        &book,
                        profile,
                        process.as_ref(),
                        &state,
                        &percent,
                        &cancel,
                    );
                    *lock(&state) = end;
                })
                .map_err(|e| {
                    *lock(&self.state) = MapBuildState::Idle;
                    CommandError::new(format!("The map build could not be started: {e}"))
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
        if let Some(worker) = lock(&self.worker).take() {
            let _ = worker.join();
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

/// The phase a line of the tool's output marks, if any.
fn phase_of(line: &str) -> Option<MapBuildPhase> {
    if line.starts_with("wrote ") {
        Some(MapBuildPhase::Publishing)
    } else if line.contains("road lines")
        || line.contains("polylines")
        || line.starts_with("  zoom")
    {
        Some(MapBuildPhase::Tiling)
    } else if line.starts_with("mounted ") || line.contains(" sectors read") {
        Some(MapBuildPhase::Reading)
    } else {
        None
    }
}

/// The map to build.
struct Plan {
    game_dir: PathBuf,
    module: String,
    source_map_id: String,
    mods: usize,
    /// The profile the map is for.
    profile: scs_vfs::Profile,
    /// That profile's own `profile.sii`, whose mods the map is built from.
    profile_file: PathBuf,
}

/// The profile's own file supplies its mods; the installed files supply the game.
fn plan(book: &ProfileBook, profile: &str) -> Result<Plan, MapBuildProblem> {
    let planned = book.plan(profile)?;
    let source_map_id = planned.active.source_id().map_err(|reason| {
        MapBuildProblem::new(
            format!("The game files changed ({reason})."),
            "Build again; if it repeats, verify the game files in Steam.",
        )
    })?;
    Ok(Plan {
        mods: planned.active.mod_count(),
        game_dir: planned.active.game_dir.clone(),
        module: planned.active.module.clone(),
        source_map_id,
        profile: planned.profile,
        profile_file: planned.file,
    })
}

fn run_job(
    settings: &MapBuildSettings,
    book: &ProfileBook,
    profile: String,
    process: &dyn BuildProcess,
    state: &Mutex<MapBuildState>,
    percent: &AtomicU8,
    cancel: &AtomicBool,
) -> MapBuildState {
    match job(settings, book, &profile, process, state, percent, cancel) {
        Ok(Some(summary)) => MapBuildState::Succeeded(summary),
        Ok(None) => MapBuildState::Canceled,
        Err(problem) => MapBuildState::Failed(problem),
    }
}

/// `Ok(None)` is a cancel.
fn job(
    settings: &MapBuildSettings,
    book: &ProfileBook,
    profile: &str,
    process: &dyn BuildProcess,
    state: &Mutex<MapBuildState>,
    percent: &AtomicU8,
    cancel: &AtomicBool,
) -> Result<Option<MapBuildSummary>, MapBuildProblem> {
    let plan = plan(book, profile)?;
    let staging = &settings.staging_dir;
    let io = |what: &str, e: std::io::Error| {
        MapBuildProblem::new(
            format!("{what} ({e})."),
            "Check that there is free disk space and that the CabPilot data folder is writable, then build again.",
        )
    };
    // The staging folder belongs to this job alone: start it empty.
    if staging.exists() {
        fs::remove_dir_all(staging)
            .map_err(|e| io("The staging folder could not be cleared", e))?;
    }
    fs::create_dir_all(staging).map_err(|e| io("The staging folder could not be created", e))?;
    let out = staging.join(format!("build{PACKAGE_SUFFIX}"));
    let mut args: Vec<OsString> = [
        OsString::from("build"),
        plan.game_dir.clone().into(),
        "--user-dir".into(),
        settings.user_dir.clone().into(),
        "--out".into(),
        out.clone().into(),
        "--dir".into(),
        format!("map/{}", plan.module).into(),
        "--module".into(),
        plan.module.clone().into(),
    ]
    .into();
    args.push("--profile".into());
    args.push(plan.profile.id.clone().into());
    args.push("--profile-file".into());
    args.push(plan.profile_file.clone().into());
    set_phase(state, MapBuildPhase::Reading);
    let mut tracker = ProgressTracker::new();
    let end = process.run(
        &args,
        &mut |line| {
            if let Some(phase) = phase_of(line) {
                set_phase(state, phase);
            }
            if let Some(now) = tracker.line(line) {
                percent.store(now, Ordering::Release);
            }
        },
        cancel,
    );
    let result = match end {
        ProcessEnd::Canceled => Ok(None),
        ProcessEnd::NotStarted(e) => Err(MapBuildProblem::new(
            format!("The map builder could not be started ({e})."),
            "Reinstall CabPilot Companion: its program file could not be started.",
        )),
        ProcessEnd::Failed(reason) => Err(MapBuildProblem::new(
            format!("The map build failed: {reason}"),
            "Check the ETS2 installation and user folders in Settings and make sure the profile's mods are installed.",
        )),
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
    let bad = |what: &str| {
        MapBuildProblem::new(
            format!("The finished package did not pass the checks ({what})."),
            "Build again; if it repeats, the game files may have changed during the build.",
        )
    };
    let staged = FolderMaps::new(&settings.staging_dir).list();
    let [entry] = staged.as_slice() else {
        return Err(bad("the builder wrote no valid package"));
    };
    if entry.summary.source_map_id != plan.source_map_id {
        return Err(bad(
            "it was built from different files than the profile and installation plan",
        ));
    }
    if entry.summary.profile.id != plan.profile.id {
        return Err(bad(
            "it is labelled with another profile than the one asked for",
        ));
    }
    if entry.summary.game.as_deref() != Some("ets2")
        || entry.summary.module.as_deref() != Some(plan.module.as_str())
    {
        return Err(bad("wrong game or module"));
    }
    let hex = entry
        .summary
        .map_id
        .strip_prefix("blake3:")
        .filter(|h| h.len() >= 12 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .ok_or_else(|| bad("unexpected map id"))?;
    let json: serde_json::Value =
        serde_json::from_slice(&entry.manifest).map_err(|_| bad("unreadable manifest"))?;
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

    let name = format!(
        "{PUBLISHED_PREFIX}{}-{}{PACKAGE_SUFFIX}",
        plan.module,
        &hex[..12]
    );
    let io = |e: std::io::Error| {
        MapBuildProblem::new(
            format!("The package could not be moved into place ({e})."),
            "Check that the CabPilot data folder is writable, then build again.",
        )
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
            && old_name.starts_with(PUBLISHED_PREFIX)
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
        mods: plan.mods,
        warnings,
        replaced,
        profile: plan.profile.name.clone(),
    })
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
