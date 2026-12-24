//! The CabPilot route: from the truck to the destination of the
//! player's job, or to a point a device chose, by way of any stops, over the road graph of the map
//! the game runs.
//!
//! The game's SDK does not say where the in-game GPS leads or draw its line, so
//! this is the app's own route: it follows the same roads and junction lanes
//! but may differ from the game's. The job's destination is known by the
//! names of its company and city, which the graph file can place; that of a coach
//! job is the stop being driven to, a city's coach station or a viewpoint.
//!
//! [`Navigator::observe`] is called for every snapshot. It is cheap: the one
//! slow thing, finding a route, runs on its own thread and is picked up on a
//! later call. The route line goes to devices as a [`RouteUpdate`] when it
//! changes; progress along it rides in every snapshot.

use std::fmt;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;
use std::time::{Duration, Instant};

use cabpilot_protocol::messages::{
    CoachStop, Destination, DestinationSource, ForkSide, FoundPlace, FoundStop, GameStatus,
    JobPlaces, LaneWay, MAX_VIAS, NavigationMode, RouteFork, RouteLane, RouteLanes, RouteProgress,
    RouteStatus, RouteStretch, RouteUpdate, RouteVia, SetNavigationMode, StopKind, StretchKind,
    TelemetrySnapshot, Way, Whereabouts,
};
use map_route::{
    EdgeKind, Guide, LaneArrow, LineKind, Reach, Route, RouteGraph, RouteMode, Router, Side, Snap,
    SnapOptions, simplify_keeping,
};
use telemetry_ipc::frame::job;
use tokio::sync::watch;

use crate::telemetry::{CITY_STOP, JobNames};

/// Where the router for a map comes from.
pub trait RouteSource: Send + Sync + fmt::Debug {
    /// The router for the map identified by `source_map_id` (a snapshot's
    /// `sourceMapId`), if this PC has route data built from exactly those
    /// files. Loading may take a while: it may start in the background and
    /// answer `None` until it is done.
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>>;
}

/// A route as it is sent: its thinned line, and what lies on it by the indices
/// of the points of that line.
struct Sent {
    line: Vec<[f32; 2]>,
    stretches: Vec<RouteStretch>,
    forks: Vec<RouteFork>,
    lights: Vec<u32>,
    lanes: Vec<RouteLanes>,
}

fn sent_lane(lane: &LaneArrow) -> RouteLane {
    let way = |way| match way {
        map_route::Way::SharpLeft => LaneWay::SharpLeft,
        map_route::Way::Left => LaneWay::Left,
        map_route::Way::SlightLeft => LaneWay::SlightLeft,
        map_route::Way::Through => LaneWay::Through,
        map_route::Way::SlightRight => LaneWay::SlightRight,
        map_route::Way::Right => LaneWay::Right,
        map_route::Way::SharpRight => LaneWay::SharpRight,
        map_route::Way::UTurn => LaneWay::UTurn,
    };
    RouteLane {
        ways: map_route::Way::all_in(lane.ways).map(way).collect(),
        used: lane.used,
    }
}

/// No route data anywhere.
#[derive(Debug, Default)]
pub struct NoRoutes;

impl RouteSource for NoRoutes {
    fn router(&self, _source_map_id: &str) -> Option<Arc<Router>> {
        None
    }
}

/// Suffix of a route graph file: `<package>.pmtiles.cabroute`, beside its package.
pub const GRAPH_SUFFIX: &str = ".cabroute";

/// Route data in a folder: the graph file built for the map the game runs.
///
/// A graph is large and takes a moment to read, so it is loaded on a thread of
/// its own; until it is done [`RouteSource::router`] answers `None` and the
/// route says there is no data yet. One graph is kept: the one for the map
/// that was asked for last.
#[derive(Debug)]
pub struct FolderRoutes {
    dir: PathBuf,
    recheck: Duration,
    state: Arc<Mutex<Loaded>>,
}

#[derive(Debug, Default)]
struct Loaded {
    id: Option<String>,
    router: Option<Arc<Router>>,
    /// The file `router` was read from, and what it looked like then.
    file: Option<FileStamp>,
    loading: bool,
    /// When the folder was last searched without finding the map's graph, or
    /// the loaded file was last looked at.
    checked: Option<(String, Instant)>,
}

/// The identity of the map the graph file at `path` was built for, from its first
/// bytes. `None` when there is no such file, or it is not one this version reads.
pub fn graph_source(path: &Path) -> Option<String> {
    let mut head = Vec::with_capacity(map_route::HEAD_BYTES);
    fs::File::open(path)
        .ok()?
        .take(map_route::HEAD_BYTES as u64)
        .read_to_end(&mut head)
        .ok()?;
    map_route::peek_source_map_id(&head)
}

/// A graph file and what it looked like: its path, modification time and size.
type FileStamp = (PathBuf, SystemTime, u64);

/// A graph read from its file.
struct Read {
    router: Router,
    file: FileStamp,
}

impl FolderRoutes {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self::with_recheck(dir, LOOK_AGAIN_AFTER)
    }

    /// As [`FolderRoutes::new`], looking at the folder again after `recheck` instead of the usual 5 s.
    pub fn with_recheck(dir: impl Into<PathBuf>, recheck: Duration) -> Self {
        Self {
            dir: dir.into(),
            recheck,
            state: Arc::default(),
        }
    }

    /// The graph files in `dir` built for `source_map_id`, the newest first.
    /// Several can exist for one map (one for each profile that plays with the
    /// same mods), and the newest is the one to trust.
    fn candidates(dir: &Path, source_map_id: &str) -> Vec<FileStamp> {
        let mut found = Vec::new();
        for entry in fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
        {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !name.ends_with(GRAPH_SUFFIX) {
                continue;
            }
            if graph_source(&entry.path()).as_deref() != Some(source_map_id) {
                continue;
            }
            if let Some((modified, len)) = fs::metadata(entry.path())
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len())))
            {
                found.push((entry.path(), modified, len));
            }
        }
        // Newest first; the name settles a tie, so the choice never depends on
        // the order the folder lists its files in.
        found.sort_by(|a, b| (b.1, &b.0).cmp(&(a.1, &a.0)));
        found
    }

    /// The newest readable graph file in `dir` built for `source_map_id`, read
    /// in full. `None` when there is none, or when the newest readable one is
    /// `known`, the file already in use.
    fn load(dir: &Path, source_map_id: &str, known: Option<&FileStamp>) -> Option<Read> {
        for file in Self::candidates(dir, source_map_id) {
            if known == Some(&file) {
                return None;
            }
            let Some(graph) = fs::read(&file.0)
                .ok()
                .and_then(|bytes| RouteGraph::from_bytes(&bytes).ok())
            else {
                continue;
            };
            return Some(Read {
                router: Router::new(graph),
                file,
            });
        }
        None
    }

    /// Look for the graph for `id` on a thread of its own, and read it if it
    /// is not the one in use. A graph that cannot be read leaves the one in
    /// use where it is.
    fn start_loading(&self, state: &mut Loaded, id: &str) {
        state.loading = true;
        let known = state
            .file
            .clone()
            .filter(|_| state.id.as_deref() == Some(id));
        let (dir, id, shared) = (self.dir.clone(), id.to_owned(), Arc::clone(&self.state));
        let spawned = std::thread::Builder::new()
            .name("cabpilot-route-data".into())
            .spawn(move || {
                let read = Self::load(&dir, &id, known.as_ref());
                let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
                state.loading = false;
                state.checked = Some((id.clone(), Instant::now()));
                if let Some(read) = read {
                    state.id = Some(id);
                    state.router = Some(Arc::new(read.router));
                    state.file = Some(read.file);
                }
            });
        if spawned.is_err() {
            state.loading = false;
        }
    }
}

/// How long to wait before looking again for a graph that was not there, and
/// before checking whether the file in use was built again.
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(5);

impl RouteSource for FolderRoutes {
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let due = !state.loading
            && state
                .checked
                .as_ref()
                .is_none_or(|(id, at)| id != source_map_id || at.elapsed() >= self.recheck);
        let in_use = state
            .router
            .clone()
            .filter(|_| state.id.as_deref() == Some(source_map_id));
        if let Some(router) = in_use {
            // The map was built again: the newest file is another one. Serve
            // the old graph until the new one is read.
            if due {
                self.start_loading(&mut state, source_map_id);
            }
            return Some(router);
        }
        if due {
            self.start_loading(&mut state, source_map_id);
        }
        None
    }
}

/// How far from the route line the truck may be before the route is called lost.
const OFF_ROUTE_M: f32 = 45.0;
/// How long it must stay lost before a new route is looked for.
const LOST_FOR: Duration = Duration::from_secs(2);
/// The forward speed (m/s) from which driving against the route counts; slower
/// is manoeuvring, and reversing never counts.
const WRONG_WAY_MPS: f32 = 3.0;
/// How long it must drive against the route before a new one is looked for.
const WRONG_WAY_FOR: Duration = Duration::from_secs(3);
/// Shortest wait between two searches, so a truck that cannot be placed on a
/// road does not start a search on every snapshot.
const SEARCH_EVERY: Duration = Duration::from_secs(3);
/// How long an answer "no route data" is believed before the source is asked again.
const ASK_SOURCE_EVERY: Duration = Duration::from_secs(2);
/// How often it is asked when it has answered: a graph built again replaces the one in use.
const REFRESH_SOURCE_EVERY: Duration = Duration::from_secs(5);
/// Roads this far from the truck, with its heading (meters), then without it.
const ORIGIN_RADIUS_M: f32 = 40.0;
const ORIGIN_RADIUS_ANY_M: f32 = 150.0;
/// How far from a destination a road that can be driven to is looked for.
const DESTINATION_REACH_M: f32 = 1500.0;
/// The same for a stop: farther off, the route would not arrive at it.
const STOP_REACH_M: f32 = 300.0;
/// Roads this much farther from a destination than the nearest one are as good to end on.
const DESTINATION_SLACK_M: f32 = 3.0;
/// Stops of one kind closer together than this are one place: the game lists a
/// parking area slot by slot.
const SAME_STOP_M: f32 = 150.0;
/// How many stops, the nearest in a straight line, the quickest are looked for among.
const STOPS_TRIED: usize = 40;
/// How many places a search answers with.
const PLACES_FOUND: usize = 30;
/// How many stops a device is offered to choose among.
const STOPS_OFFERED: usize = 5;
/// The longest name a device may give its destination, in characters.
const LABEL_CHARS: usize = 100;
/// The speed (m/s) from which the direction of travel says which road the truck is on.
const HEADING_TRUSTED_MPS: f32 = 2.0;
/// Roads this much farther than the nearest (meters) are still the road a truck
/// that is standing is on: both ways of it, and its lanes.
const SAME_ROAD_M: f32 = 5.0;
/// While the truck has yet to reach its route, a road this much nearer (meters) than
/// the route is the one it should begin on.
const NEARER_START_M: f32 = 10.0;
/// The line sent to devices stays within this many meters of the route, and has
/// at most this many points.
const LINE_TOLERANCE_M: f32 = 2.0;
const LINE_MAX_POINTS: usize = 6000;
/// Two points of a line this close are one: the end of a leg and the start of the next.
const SAME_POINT_M: f32 = 0.02;

/// The most that is read of the file that keeps the mode; it holds one word.
const MODE_FILE_BYTES: u64 = 1024;

fn route_mode(mode: NavigationMode) -> RouteMode {
    match mode {
        NavigationMode::Best => RouteMode::Best,
        NavigationMode::Shortest => RouteMode::Shortest,
        NavigationMode::SmallRoads => RouteMode::SmallRoads,
    }
}

/// The mode kept in the file at `path`; the default when there is none that can be read.
fn read_mode(path: &Path) -> NavigationMode {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MODE_FILE_BYTES).read_to_end(&mut bytes))
        .ok()
        .and_then(|_| serde_json::from_slice::<SetNavigationMode>(&bytes).ok())
        .map_or_else(NavigationMode::default, |kept| kept.mode)
}

/// A stop to make on the way.
#[derive(Clone, Debug, PartialEq)]
struct Via {
    id: u32,
    point: [f32; 2],
    label: Option<String>,
    kind: Option<StopKind>,
}

/// The destination a route is for, the stops to make on the way, in order, and what the route should be.
#[derive(Clone, Debug, PartialEq)]
struct Want {
    mode: NavigationMode,
    vias: Vec<Via>,
    source: DestinationSource,
    point: [f32; 2],
    label: Option<String>,
}

/// Whether a stop on the way was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViaOutcome {
    Added,
    /// The point is not a position.
    NotAPosition,
    /// There are [`MAX_VIAS`] already.
    Full,
}

struct Pending {
    for_want: Want,
    /// Where the truck was when the search began.
    from: [f32; 2],
    /// One leg to each stop, and one to the destination.
    result: Receiver<Option<Vec<Route>>>,
}

struct Active {
    /// Along the leg being driven: to the first stop, or to the destination.
    guide: Guide,
    /// The legs after it. They are not followed yet: a leg may come back along
    /// the road of the last one, and the truck would seem to be on it already.
    later: Vec<Route>,
    revision: u64,
    wrong_way_since: Option<Instant>,
    /// How far off the line the truck may be. More than [`OFF_ROUTE_M`] while
    /// it has yet to reach a route that begins away from it.
    allowed_off_m: f32,
    /// When the road it begins on was last compared with where the truck is now.
    start_checked_at: Option<Instant>,
}

struct State {
    mode: NavigationMode,
    /// A point a device chose; wins over the job.
    user: Option<([f64; 2], Option<String>)>,
    /// The stops to make before the destination; with none, the last of them is it.
    vias: Vec<Via>,
    /// The id the last stop got.
    last_via: u32,
    /// What the game calls the places of the job.
    names: JobNames,
    revision: u64,
    current: Arc<RouteUpdate>,
    want: Option<Want>,
    pending: Option<Pending>,
    active: Option<Active>,
    last_search: Option<Instant>,
    lost_since: Option<Instant>,
    map_id: Option<String>,
    router: Option<Arc<Router>>,
    asked_at: Option<Instant>,
    /// Where the truck last was, and the way it pointed.
    truck: Option<([f32; 2], Option<Course>)>,
}

/// Turns telemetry snapshots and destinations into a route.
pub struct Navigator {
    source: Arc<dyn RouteSource>,
    state: Mutex<State>,
    updates: watch::Sender<Arc<RouteUpdate>>,
    /// The file that keeps the mode, if it is kept. Held while it is written.
    mode_file: Option<Mutex<PathBuf>>,
}

impl fmt::Debug for Navigator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Navigator").finish_non_exhaustive()
    }
}

/// Without a name from the game, the id made readable: `ger_cargo` is not a
/// name, but it is better than nothing.
fn pretty(id: &str) -> String {
    let mut out = String::new();
    for (i, word) in id.split('_').filter(|w| !w.is_empty()).enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

fn label_of(names: &JobNames, city: Option<&str>, company: Option<&str>) -> Option<String> {
    let company = company.map(|id| names.company(id).map_or_else(|| pretty(id), str::to_owned));
    let city = city.map(|id| names.city(id).map_or_else(|| pretty(id), str::to_owned));
    match (company, city) {
        (Some(c), Some(t)) => Some(format!("{c}, {t}")),
        (company, city) => company.or(city),
    }
}

impl Navigator {
    /// Starts in the default mode, and does not keep another one.
    pub fn new(source: Arc<dyn RouteSource>) -> Arc<Self> {
        Self::with(source, None)
    }

    /// As [`Navigator::new`], with the mode kept in the file at `path` from one start to the next.
    pub fn keeping_mode(source: Arc<dyn RouteSource>, path: impl Into<PathBuf>) -> Arc<Self> {
        Self::with(source, Some(path.into()))
    }

    fn with(source: Arc<dyn RouteSource>, mode_file: Option<PathBuf>) -> Arc<Self> {
        let mode = mode_file.as_deref().map(read_mode).unwrap_or_default();
        let current = Arc::new(RouteUpdate {
            mode,
            ..RouteUpdate::idle(0)
        });
        let (updates, _) = watch::channel(Arc::clone(&current));
        Arc::new(Self {
            source,
            state: Mutex::new(State {
                mode,
                user: None,
                vias: Vec::new(),
                last_via: 0,
                names: JobNames::default(),
                revision: 0,
                current,
                want: None,
                pending: None,
                active: None,
                last_search: None,
                lost_since: None,
                map_id: None,
                router: None,
                asked_at: None,
                truck: None,
            }),
            updates,
            mode_file: mode_file.map(Mutex::new),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The route as devices last heard it.
    pub fn current(&self) -> Arc<RouteUpdate> {
        Arc::clone(&self.state().current)
    }

    pub fn subscribe(&self) -> watch::Receiver<Arc<RouteUpdate>> {
        self.updates.subscribe()
    }

    /// What routes should be from now on, for every device. The devices hear of it at once, and a route
    /// there is is looked for anew at the next snapshot. This writes a file, so call it off the async threads.
    pub fn set_mode(&self, mode: NavigationMode) {
        {
            let mut state = self.state();
            if state.mode == mode {
                return;
            }
            state.mode = mode;
            // Progress counts for the route of its revision, and this one is on its way out.
            state.active = None;
            let current = (*state.current).clone();
            self.publish(&mut state, current);
        }
        let Some(path) = &self.mode_file else {
            return;
        };
        let path = path.lock().unwrap_or_else(PoisonError::into_inner);
        // Read again: of two devices that choose at once the last one written is the one that counts.
        let mode = self.state().mode;
        let kept = serde_json::to_vec(&SetNavigationMode { mode })
            .map_err(std::io::Error::from)
            .and_then(|bytes| crate::identity::write_atomic(&path, &bytes));
        if let Err(error) = kept {
            tracing::warn!(%error, "the navigation mode could not be kept");
        }
    }

    /// Lead to a point a device chose, instead of the job, called `label` if
    /// it has a name. It is led to at once: the stops on the way go. Takes
    /// effect at the next snapshot.
    pub fn set_destination(&self, x: f64, z: f64, label: Option<&str>) -> bool {
        if !is_position(x, z) {
            return false;
        }
        let mut state = self.state();
        state.user = Some(([x, z], clean_label(label)));
        state.vias.clear();
        true
    }

    /// Stop at a point before the destination, after the stops already there.
    /// Takes effect at the next snapshot.
    pub fn add_via(
        &self,
        x: f64,
        z: f64,
        label: Option<&str>,
        kind: Option<StopKind>,
    ) -> ViaOutcome {
        if !is_position(x, z) {
            return ViaOutcome::NotAPosition;
        }
        let point = [x as f32, z as f32];
        let mut state = self.state();
        // A request sent twice is one stop.
        if state.vias.last().is_some_and(|last| last.point == point) {
            return ViaOutcome::Added;
        }
        if state.vias.len() >= MAX_VIAS {
            return ViaOutcome::Full;
        }
        state.last_via += 1;
        let id = state.last_via;
        state.vias.push(Via {
            id,
            point,
            label: clean_label(label),
            kind,
        });
        ViaOutcome::Added
    }

    /// Leave out the stop `id`; nothing happens when it is already gone.
    pub fn remove_via(&self, id: u32) {
        self.state().vias.retain(|via| via.id != id);
    }

    /// The cities and company depots called `query`, the best first and those
    /// that match as well by how far the way there is. `None` when the map has no
    /// route data with names. This walks every place and searches for the ways,
    /// so call it off the async threads.
    pub fn search_places(&self, query: &str) -> Option<Vec<FoundPlace>> {
        let (router, truck, mode) = {
            let state = self.state();
            let router = Arc::clone(state.router.as_ref()?);
            (router, state.truck, route_mode(state.mode))
        };
        let graph = router.graph();
        if !graph.has_names() {
            return None;
        }
        let found = graph.search(query, truck.map(|(here, _)| here), PLACES_FOUND);
        let points: Vec<[f32; 2]> = found.iter().map(|p| p.position).collect();
        let ways = truck
            .and_then(|(here, course)| {
                ways_to(&router, here, course, &points, DESTINATION_REACH_M, mode)
            })
            .unwrap_or_else(|| vec![None; found.len()]);
        let mut found: Vec<_> = found.into_iter().zip(ways).collect();
        // Those with no way there last, in the order they came.
        let far = |way: &Option<Reach>| way.map_or(f32::INFINITY, |way| way.length_m());
        found.sort_by(|(a, to_a), (b, to_b)| {
            (a.rank.cmp(&b.rank)).then_with(|| far(to_a).total_cmp(&far(to_b)))
        });
        Some(
            found
                .into_iter()
                .map(|(p, way)| FoundPlace {
                    name: p.name.to_owned(),
                    city: p.city.map(str::to_owned),
                    x: f64::from(p.position[0]),
                    z: f64::from(p.position[1]),
                    way: way.map(way_of),
                })
                .collect(),
        )
    }

    /// How far a point is from the truck by the route that would lead there.
    /// `None` when the truck's place is not known, the map has no route data, or
    /// no road leads there. This searches for the way, so call it off the async
    /// threads.
    pub fn way_to(&self, x: f64, z: f64) -> Option<Way> {
        let (router, (here, course), mode) = {
            let state = self.state();
            let router = Arc::clone(state.router.as_ref()?);
            (router, state.truck?, route_mode(state.mode))
        };
        if !is_position(x, z) {
            return None;
        }
        let point = [x as f32, z as f32];
        ways_to(&router, here, course, &[point], DESTINATION_REACH_M, mode)?
            .pop()?
            .map(way_of)
    }

    /// The city nearest to a point and the country it is in. `None` when the
    /// map has no route data with city names, or the point is no place.
    pub fn locate(&self, x: f64, z: f64) -> Option<Whereabouts> {
        let router = Arc::clone(self.state().router.as_ref()?);
        let point = [x as f32, z as f32];
        if !point.iter().all(|v| v.is_finite()) {
            return None;
        }
        let near = router.graph().locate(point)?;
        Some(Whereabouts {
            city: near.city.to_owned(),
            country: near.country.map(str::to_owned),
            distance_m: near.distance_m,
        })
    }

    /// The stops of `kind` that are quickest to reach from the truck, the
    /// quickest first, to choose among. `None` when the truck's place is not
    /// known or the map has no route data; empty when none can be reached.
    /// This searches for routes, so call it off the async threads.
    pub fn nearby_stops(&self, kind: StopKind) -> Option<Vec<FoundStop>> {
        let (router, (here, course), mode) = {
            let state = self.state();
            let router = Arc::clone(state.router.as_ref()?);
            (router, state.truck?, route_mode(state.mode))
        };
        let ranked = ranked_stops(&router, here, course, kind, mode)?;
        Some(
            ranked
                .into_iter()
                .take(STOPS_OFFERED)
                .map(|stop| FoundStop {
                    x: f64::from(stop.position[0]),
                    z: f64::from(stop.position[1]),
                    time_s: stop.way.time_s,
                    way: way_of(stop.way),
                })
                .collect(),
        )
    }

    /// The game's own names for the places of the job, for the destination's
    /// label. Takes effect at the next snapshot.
    pub fn set_job_names(&self, names: JobNames) {
        self.state().names = names;
    }

    /// Forget the chosen point and the stops on the way; the route goes back to
    /// the job's destination, if any.
    pub fn clear_destination(&self) {
        let mut state = self.state();
        state.user = None;
        state.vias.clear();
    }

    fn publish(&self, state: &mut State, mut update: RouteUpdate) {
        state.revision += 1;
        update.revision = state.revision;
        update.mode = state.mode;
        let update = Arc::new(update);
        state.current = Arc::clone(&update);
        self.updates.send_replace(update);
    }

    /// Fill in the route progress of `snapshot` and move the route along.
    pub fn observe(&self, snapshot: &mut TelemetrySnapshot, now: Instant) {
        let mut state = self.state();
        let state = &mut *state;
        snapshot.route = None;
        let driving = matches!(
            snapshot.game_status,
            GameStatus::Driving | GameStatus::Paused
        );
        let truck = snapshot.position.filter(|_| driving);
        let speed = snapshot.vehicle.speed_mps.unwrap_or(0.0);
        state.truck = truck.map(|p| ([p.x as f32, p.z as f32], course_of(p.heading_rad, speed)));

        // The router of the map the game runs.
        if state.map_id != snapshot.source_map_id {
            state.map_id.clone_from(&snapshot.source_map_id);
            state.router = None;
            state.asked_at = None;
        }
        // Ask the source now and then: a map built again has a new graph, and the
        // route is worked out again on it.
        let ask_every = if state.router.is_none() {
            ASK_SOURCE_EVERY
        } else {
            REFRESH_SOURCE_EVERY
        };
        if state.map_id.is_some()
            && state
                .asked_at
                .is_none_or(|at| now.duration_since(at) >= ask_every)
        {
            state.asked_at = Some(now);
            let fresh = state
                .map_id
                .as_deref()
                .and_then(|id| self.source.router(id));
            if let Some(fresh) = fresh
                && state
                    .router
                    .as_ref()
                    .is_none_or(|old| !Arc::ptr_eq(old, &fresh))
            {
                state.router = Some(fresh);
                state.active = None;
                state.pending = None;
                state.lost_since = None;
                state.last_search = None;
            }
        }

        let want = Self::want(state, snapshot.job.as_ref());
        if state.want != want {
            state.want = want.clone();
            state.active = None;
            state.pending = None;
            state.lost_since = None;
            state.last_search = None;
            if want.is_none() && state.current.status != RouteStatus::Idle {
                self.publish(state, RouteUpdate::idle(0));
            }
        }
        let Some(mut want) = want else {
            return;
        };
        let Some(truck) = truck else {
            return;
        };
        let here = [truck.x as f32, truck.z as f32];

        let Some(router) = state.router.clone() else {
            // A destination and no route data (or still loading it).
            let update = Self::update(RouteStatus::NoRouteData, &want);
            if state.current.status != update.status
                || state.current.destination != update.destination
                || state.current.vias != update.vias
            {
                self.publish(state, update);
            }
            return;
        };

        // A finished search.
        if let Some(pending) = &state.pending {
            match pending.result.try_recv() {
                Ok(found) if pending.for_want == want => {
                    let from = pending.from;
                    state.pending = None;
                    match found {
                        Some(legs) => self.lead(state, &want, legs, from),
                        None => {
                            self.publish(state, Self::update(RouteStatus::NoRoute, &want));
                        }
                    }
                }
                Ok(_) | Err(TryRecvError::Disconnected) => state.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }

        // A stop is made once reached: the legs after it are the route now. Where
        // the truck left the road for it, a new one is looked for as ever.
        if !want.vias.is_empty()
            && let Some(active) = &mut state.active
            && active.guide.locate(here).arrived
        {
            let later = std::mem::take(&mut active.later);
            let made = want.vias.remove(0);
            state.vias.retain(|via| via.id != made.id);
            state.want = Some(want.clone());
            self.lead(state, &want, later, here);
        }

        // Follow the route.
        if let Some(active) = &mut state.active {
            let fix = active.guide.locate(here);
            let revision = active.revision;
            let mut lost = false;
            if fix.off_route_m <= OFF_ROUTE_M {
                active.allowed_off_m = OFF_ROUTE_M;
            }
            if fix.off_route_m > active.allowed_off_m {
                let since = *state.lost_since.get_or_insert(now);
                lost = now.duration_since(since) >= LOST_FOR;
            } else {
                state.lost_since = None;
            }
            // On the line but heading the other way: the route is as good as
            // lost. The new one starts in the truck's direction.
            let speed = snapshot.vehicle.speed_mps.unwrap_or(0.0);
            let wrong_way = snapshot.game_status == GameStatus::Driving
                && speed >= WRONG_WAY_MPS
                && active.allowed_off_m <= OFF_ROUTE_M
                && truck.heading_rad.is_finite()
                && active
                    .guide
                    .against(here, travel_of(truck.heading_rad, speed));
            if !wrong_way {
                active.wrong_way_since = None;
            } else {
                let since = *active.wrong_way_since.get_or_insert(now);
                lost |= now.duration_since(since) >= WRONG_WAY_FOR;
            }
            // Not on it yet, and by now nearer another road to begin on.
            if active.allowed_off_m > OFF_ROUTE_M {
                let checked = *active.start_checked_at.get_or_insert(now);
                if now.duration_since(checked) >= SEARCH_EVERY {
                    active.start_checked_at = Some(now);
                    let start = start_at(&router, here, course_of(truck.heading_rad, speed));
                    lost |= start.is_some_and(|s| s.distance_m + NEARER_START_M < fix.off_route_m);
                }
            }
            if lost {
                state.active = None;
                state.lost_since = None;
            }
            if let Some(active) = &state.active {
                let last = active.later.is_empty();
                let later_ferry_m: f32 = active.later.iter().map(Route::ferry_m).sum();
                let train_m = fix.train_m.and_then(|first| {
                    (active.later.iter()).try_fold(first, |sum, leg| Some(sum + leg.train_m()?))
                });
                let crossing = fix.crossing.and_then(|first| {
                    active
                        .later
                        .iter()
                        .try_fold(first, |sum, leg| leg.crossing().map(|c| sum.and(c)))
                });
                snapshot.route = Some(RouteProgress {
                    revision,
                    remaining_distance_m: fix.remaining_m
                        + active.later.iter().map(|leg| leg.length_m).sum::<f32>(),
                    ferry_distance_m: fix.ferry_m + later_ferry_m,
                    train_distance_m: train_m,
                    remaining_time_s: fix.remaining_s
                        + active.later.iter().map(|leg| leg.time_s).sum::<f32>(),
                    off_route_m: fix.off_route_m,
                    crossing_distance_m: crossing.map(|c| c.distance_m),
                    crossing_time_s: crossing.map(|c| c.time_s),
                    via_distance_m: (!last).then_some(fix.remaining_m),
                    via_ferry_distance_m: (!last).then_some(fix.ferry_m),
                    via_train_distance_m: fix.train_m.filter(|_| !last),
                    via_time_s: (!last).then_some(fix.remaining_s),
                    arrived: fix.arrived && last,
                });
                if fix.arrived && last && want.source == DestinationSource::User {
                    // A point a device chose is done once reached.
                    state.user = None;
                    state.vias.clear();
                }
                return;
            }
        }

        // No route, and none being searched for: start a search.
        if state.pending.is_none()
            && state
                .last_search
                .is_none_or(|at| now.duration_since(at) >= SEARCH_EVERY)
        {
            state.last_search = Some(now);
            let speed = snapshot.vehicle.speed_mps.unwrap_or(0.0);
            let course = course_of(truck.heading_rad, speed);
            let (tx, rx) = mpsc::channel();
            let mode = route_mode(want.mode);
            let targets: Vec<[f32; 2]> = want
                .vias
                .iter()
                .map(|via| via.point)
                .chain([want.point])
                .collect();
            state.pending = Some(Pending {
                for_want: want,
                from: here,
                result: rx,
            });
            let spawned = std::thread::Builder::new()
                .name("cabpilot-route".into())
                .spawn(move || {
                    let _ = tx.send(search(&router, here, course, &targets, mode));
                });
            if spawned.is_err() {
                state.pending = None;
            }
        }
    }

    /// The destination wanted now: a chosen point, else the job's, else the
    /// last of the stops; and the stops before it.
    fn want(state: &State, job: Option<&JobPlaces>) -> Option<Want> {
        let mode = state.mode;
        let mut vias = state.vias.clone();
        if let Some(([x, z], label)) = &state.user {
            return Some(Want {
                mode,
                vias,
                source: DestinationSource::User,
                point: [*x as f32, *z as f32],
                label: label.clone(),
            });
        }
        if let Some((point, label)) = Self::job_destination(state, job) {
            return Some(Want {
                mode,
                vias,
                source: DestinationSource::Job,
                point,
                label,
            });
        }
        let last = vias.pop()?;
        Some(Want {
            mode,
            vias,
            source: DestinationSource::User,
            point: last.point,
            label: last.label,
        })
    }

    fn job_destination(
        state: &State,
        job: Option<&JobPlaces>,
    ) -> Option<([f32; 2], Option<String>)> {
        if let Some(coach) = job.and_then(|j| j.coach.as_ref()) {
            return Self::coach_destination(state, coach.stops.get(coach.next as usize)?);
        }
        let places = job.filter(|j| j.has_destination())?;
        let token = |name: &Option<String>| name.as_deref().map_or(0, job::token);
        let (city, company) = (
            token(&places.destination_city),
            token(&places.destination_company),
        );
        let point = state.router.as_ref()?.graph().find_place(city, company)?;
        let label = label_of(
            &state.names,
            places.destination_city.as_deref(),
            places.destination_company.as_deref(),
        );
        Some((point, label))
    }

    /// Where a coach stops. The game names a stop by its city, or a tourist stop
    /// by its viewpoint.
    fn coach_destination(state: &State, stop: &CoachStop) -> Option<([f32; 2], Option<String>)> {
        let id = stop.id.as_deref()?.rsplit('.').next()?;
        let viewpoint = stop.kind.as_deref() != Some(CITY_STOP);
        let graph = state.router.as_ref()?.graph();
        let point = graph.find_coach_stop(viewpoint, job::token(id))?;
        let label = clean_label(stop.name.as_deref()).unwrap_or_else(|| pretty(id));
        Some((point, Some(label)))
    }

    /// What to tell of `want` before anything is known of the way there.
    fn update(status: RouteStatus, want: &Want) -> RouteUpdate {
        let vias = want.vias.iter().map(|via| RouteVia {
            id: via.id,
            x: f64::from(via.point[0]),
            z: f64::from(via.point[1]),
            label: via.label.clone(),
            kind: via.kind,
            point: None,
        });
        RouteUpdate {
            status,
            destination: Some(Self::destination(want)),
            vias: vias.collect(),
            ..RouteUpdate::idle(0)
        }
    }

    /// Tell the devices of the route and follow it: `legs` to each stop and to
    /// the destination, for a truck at `here`.
    fn lead(&self, state: &mut State, want: &Want, mut legs: Vec<Route>, here: [f32; 2]) {
        if legs.is_empty() {
            state.active = None;
            return;
        }
        let mut update = Self::update(RouteStatus::Ready, want);
        let (mut line, mut stretches): (Vec<[f32; 2]>, _) = (Vec::new(), Vec::new());
        for (i, leg) in legs.iter().enumerate() {
            let sent = Self::sent_line(leg, LINE_MAX_POINTS / legs.len());
            // A leg begins at the point the last one ended on: it is sent once.
            let shared = match (line.last(), sent.line.first()) {
                (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]) < SAME_POINT_M,
                _ => false,
            };
            let before = line.len() - usize::from(shared);
            line.extend(sent.line.into_iter().skip(usize::from(shared)));
            let at = |point: u32| point + before as u32;
            stretches.extend(sent.stretches.into_iter().map(|s| RouteStretch {
                first_point: at(s.first_point),
                last_point: at(s.last_point),
                ..s
            }));
            update
                .forks
                .extend(sent.forks.into_iter().map(|f| RouteFork {
                    point: at(f.point),
                    ..f
                }));
            update.lights.extend(sent.lights.into_iter().map(at));
            update
                .lanes
                .extend(sent.lanes.into_iter().map(|l| RouteLanes {
                    point: at(l.point),
                    ..l
                }));
            if let Some(via) = update.vias.get_mut(i) {
                via.point = Some(line.len().saturating_sub(1) as u32);
            }
        }
        update.line = line.iter().flatten().copied().collect();
        update.length_m = Some(legs.iter().map(|leg| leg.length_m).sum());
        update.ferry_length_m = Some(legs.iter().map(Route::ferry_m).sum());
        update.train_length_m = (legs.iter()).try_fold(0.0, |sum, leg| Some(sum + leg.train_m()?));
        update.time_s = Some(legs.iter().map(|leg| leg.time_s).sum());
        update.stretches = stretches;
        self.publish(state, update);

        let first = legs.remove(0);
        let gap_m = first
            .points
            .first()
            .map_or(0.0, |p| (p[0] - here[0]).hypot(p[1] - here[1]));
        state.active = Some(Active {
            guide: Guide::new(&first),
            later: legs,
            revision: state.revision,
            wrong_way_since: None,
            allowed_off_m: if gap_m > OFF_ROUTE_M {
                gap_m + OFF_ROUTE_M
            } else {
                OFF_ROUTE_M
            },
            start_checked_at: None,
        });
        state.lost_since = None;
    }

    fn destination(want: &Want) -> Destination {
        Destination {
            x: f64::from(want.point[0]),
            z: f64::from(want.point[1]),
            source: want.source,
            label: want.label.clone(),
        }
    }

    /// The line to send: the route's points thinned to within
    /// [`LINE_TOLERANCE_M`] (further while it has more than `max_points`), with the ends
    /// of every junction, roundabout, line and turn round kept and every split,
    /// traffic light and junction whose lanes are named, and those by the indices
    /// of their points in the thinned line.
    fn sent_line(route: &Route, max_points: usize) -> Sent {
        // Meters along the route at each point; a stretch end is the point nearest to it.
        let mut along = Vec::with_capacity(route.points.len());
        let mut at = 0.0_f32;
        for (i, p) in route.points.iter().enumerate() {
            if i > 0 {
                let q = route.points[i - 1];
                at += (p[0] - q[0]).hypot(p[1] - q[1]);
            }
            along.push(at);
        }
        let nearest = |m: f32| {
            let after = along
                .partition_point(|&a| a < m)
                .min(along.len().saturating_sub(1));
            match after.checked_sub(1) {
                Some(before) if (m - along[before]).abs() < (along[after] - m).abs() => before,
                _ => after,
            }
        };
        let keep: Vec<usize> = route
            .stretches
            .iter()
            .flat_map(|s| [nearest(s.from_m), nearest(s.to_m)])
            .chain(route.forks.iter().map(|f| nearest(f.at_m)))
            .chain(route.lights_m.iter().map(|&m| nearest(m)))
            .chain(route.lanes.iter().map(|hint| nearest(hint.at_m)))
            .collect();
        let mut tolerance = LINE_TOLERANCE_M;
        let (mut line, mut mapped) = simplify_keeping(&route.points, tolerance, &keep);
        while line.len() > max_points && tolerance < 500.0 {
            tolerance *= 2.0;
            (line, mapped) = simplify_keeping(&route.points, tolerance, &keep);
        }
        let stretches = route
            .stretches
            .iter()
            .enumerate()
            .filter_map(|(k, s)| {
                let kind = match s.kind {
                    EdgeKind::Road => return None,
                    EdgeKind::Junction => StretchKind::Junction,
                    EdgeKind::Roundabout | EdgeKind::Ring => StretchKind::Roundabout,
                    EdgeKind::Line => StretchKind::Line,
                    EdgeKind::UTurn => StretchKind::UTurn,
                };
                Some(RouteStretch {
                    kind,
                    first_point: mapped[2 * k] as u32,
                    last_point: mapped[2 * k + 1] as u32,
                    exit: s.exit,
                    train: s.line.map(|line| line == LineKind::Train),
                })
            })
            .collect();
        let forks = route
            .forks
            .iter()
            .zip(&mapped[2 * route.stretches.len()..])
            .map(|(fork, &point)| RouteFork {
                point: point as u32,
                side: match fork.side {
                    Side::Left => ForkSide::Left,
                    Side::Right => ForkSide::Right,
                    Side::Straight => ForkSide::Straight,
                },
            })
            .collect();
        let before = 2 * route.stretches.len() + route.forks.len();
        let (lights, lanes) = mapped[before..].split_at(route.lights_m.len());
        Sent {
            lights: lights.iter().map(|&p| p as u32).collect(),
            lanes: (route.lanes.iter().zip(lanes))
                .map(|(hint, &point)| RouteLanes {
                    point: point as u32,
                    lanes: hint.lanes.iter().map(sent_lane).collect(),
                })
                .collect(),
            line,
            stretches,
            forks,
        }
    }
}

/// Publish into `output` what comes into `input`, with the route progress added.
pub fn spawn_stage(
    runtime: &tokio::runtime::Handle,
    input: Arc<crate::telemetry::TelemetryHub>,
    output: Arc<crate::telemetry::TelemetryHub>,
    navigator: Arc<Navigator>,
) {
    runtime.spawn(async move {
        let mut frames = input.subscribe();
        let mut published: Option<RouteProgress> = None;
        let mut fresh = true;
        loop {
            let mut snapshot = (**frames.borrow_and_update()).clone();
            navigator.observe(&mut snapshot, Instant::now());
            // A wake-up with no new frame only republishes when the route moved.
            if fresh || snapshot.route != published {
                published = snapshot.route;
                output.publish(snapshot);
            }
            // A search that finishes while no frame arrives (the game is
            // paused or gone) must still be picked up.
            let wake = tokio::time::sleep(Duration::from_millis(250));
            tokio::select! {
                result = frames.changed() => {
                    if result.is_err() { break; }
                    fresh = true;
                }
                () = wake => fresh = false,
            }
        }
    });
}

/// The direction of travel in world axes (east, south) of a truck heading
/// `heading_rad` at `speed_mps`, negative in reverse.
fn travel_of(heading_rad: f64, speed_mps: f32) -> [f32; 2] {
    let h = heading_rad as f32;
    let forward = if speed_mps >= 0.0 { 1.0 } else { -1.0 };
    [-h.sin() * forward, -h.cos() * forward]
}

/// The way a truck points, for choosing the road it starts on.
#[derive(Clone, Copy, Debug)]
struct Course {
    /// The direction of travel, or of the cab while slower than that tells.
    ahead: [f32; 2],
    moving: bool,
}

fn course_of(heading_rad: f64, speed_mps: f32) -> Option<Course> {
    let moving = speed_mps.abs() >= HEADING_TRUSTED_MPS;
    heading_rad.is_finite().then(|| Course {
        ahead: travel_of(heading_rad, if moving { speed_mps } else { 0.0 }),
        moving,
    })
}

/// The road the truck is on. In a yard without lanes, the one its gate leads to. Moving, the one its direction fits. Standing, the
/// nearest, and of the two ways of that road the one it faces: parked across it,
/// neither, and the nearest stands. A road that leads nowhere (a yard nothing
/// connects to) gives way to the nearest one that leads out.
fn start_at(router: &Router, here: [f32; 2], course: Option<Course>) -> Option<Snap> {
    if let Some(gate) = router.snap_yard_gate(here) {
        return Some(gate);
    }
    let road = road_at(router, here, course)?;
    if router.leads_out(road) {
        return Some(road);
    }
    router
        .snap_leading_out(here, ORIGIN_RADIUS_ANY_M)
        .or(Some(road))
}

/// The road of [`start_at`], whether it leads out or not.
fn road_at(router: &Router, here: [f32; 2], course: Option<Course>) -> Option<Snap> {
    let nearest = || router.snap(here, SnapOptions::anywhere(ORIGIN_RADIUS_ANY_M));
    let along = |radius_m, ahead| {
        router.snap(
            here,
            SnapOptions {
                radius_m,
                heading: Some(ahead),
            },
        )
    };
    match course {
        Some(course) if course.moving => along(ORIGIN_RADIUS_M, course.ahead).or_else(nearest),
        Some(course) => {
            let close = nearest()?;
            along(close.distance_m + SAME_ROAD_M, course.ahead).or(Some(close))
        }
        None => nearest(),
    }
}

/// A stop the route can reach, with what it costs to get there.
struct RankedStop {
    position: [f32; 2],
    way: Reach,
}

/// How far each of `points` is for a truck at `here` by the route that would
/// lead there, which ends on a road within `reach_m` of it. `None` when the truck
/// is not on a road.
fn ways_to(
    router: &Router,
    here: [f32; 2],
    course: Option<Course>,
    points: &[[f32; 2]],
    reach_m: f32,
    mode: RouteMode,
) -> Option<Vec<Option<Reach>>> {
    let from = start_at(router, here, course)?;
    Some(router.reach_near(from, points, reach_m, DESTINATION_SLACK_M, mode))
}

fn way_of(reach: Reach) -> Way {
    Way {
        road_m: reach.road_m,
        ferry_m: reach.ferry_m,
        train_m: reach.train_m,
        time_s: reach.time_s,
    }
}

/// The stops of `kind` among the nearest in a straight line that a route
/// reaches, the quickest first. `None` when the truck is not on a road;
/// empty when no stop can be reached.
fn ranked_stops(
    router: &Router,
    here: [f32; 2],
    course: Option<Course>,
    kind: StopKind,
    mode: RouteMode,
) -> Option<Vec<RankedStop>> {
    let wanted = match kind {
        StopKind::Fuel => map_route::StopKind::Fuel,
        StopKind::Rest => map_route::StopKind::Rest,
        StopKind::Repair => map_route::StopKind::Repair,
        StopKind::Garage => map_route::StopKind::Garage,
    };
    let distance = |p: [f32; 2]| (p[0] - here[0]).hypot(p[1] - here[1]);
    let mut stops: Vec<[f32; 2]> = router
        .graph()
        .stops()
        .iter()
        .filter(|s| s.kind == wanted)
        .map(|s| s.position)
        .collect();
    stops.sort_by(|a, b| distance(*a).total_cmp(&distance(*b)));
    let places = distinct_places(&stops, STOPS_TRIED);
    let ways = ways_to(router, here, course, &places, STOP_REACH_M, mode)?;
    let mut ranked: Vec<RankedStop> = places
        .into_iter()
        .zip(ways)
        .filter_map(|(stop, way)| {
            way.map(|way| RankedStop {
                position: stop,
                way,
            })
        })
        .collect();
    ranked.sort_by(|a, b| a.way.time_s.total_cmp(&b.way.time_s));
    Some(ranked)
}

/// The first `count` of `stops` that are places of their own, keeping their order.
fn distinct_places(stops: &[[f32; 2]], count: usize) -> Vec<[f32; 2]> {
    let mut places: Vec<[f32; 2]> = Vec::with_capacity(count);
    for &stop in stops {
        if places.len() == count {
            break;
        }
        let taken = places
            .iter()
            .any(|p| (p[0] - stop[0]).hypot(p[1] - stop[1]) < SAME_STOP_M);
        if !taken {
            places.push(stop);
        }
    }
    places
}

fn is_position(x: f64, z: f64) -> bool {
    x.is_finite() && z.is_finite() && x.abs() < 1e7 && z.abs() < 1e7
}

/// Every device shows the label: keep it short and printable.
fn clean_label(label: Option<&str>) -> Option<String> {
    let label: String = label?
        .chars()
        .filter(|c| !c.is_control())
        .take(LABEL_CHARS)
        .collect();
    let label = label.trim();
    (!label.is_empty()).then(|| label.to_owned())
}

/// Where the truck is on the map, and the cheapest way to each of the
/// `targets` in turn: the stops and the destination.
fn search(
    router: &Router,
    here: [f32; 2],
    course: Option<Course>,
    targets: &[[f32; 2]],
    mode: RouteMode,
) -> Option<Vec<Route>> {
    let from = start_at(router, here, course)?;
    router.route_through(
        from,
        targets,
        DESTINATION_REACH_M,
        DESTINATION_SLACK_M,
        mode,
    )
}

#[cfg(test)]
mod tests {
    use super::distinct_places;

    #[test]
    fn the_slots_of_one_parking_area_are_one_place() {
        let slots = [
            [0.0, 0.0],
            [20.0, 0.0],
            [40.0, 0.0],
            [900.0, 0.0],
            [910.0, 0.0],
            [2000.0, 0.0],
        ];
        assert_eq!(
            distinct_places(&slots, 5),
            [[0.0, 0.0], [900.0, 0.0], [2000.0, 0.0]]
        );
        assert_eq!(distinct_places(&slots, 2), [[0.0, 0.0], [900.0, 0.0]]);
    }
}
