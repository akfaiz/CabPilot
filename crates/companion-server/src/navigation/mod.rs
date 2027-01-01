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

mod follow;
mod guidance;
mod mode;
mod places;
mod sent;
mod source;
mod trip;
mod truck;
mod want;
mod warnings;

use std::fmt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use cabpilot_protocol::messages::{
    DestinationSource, GameStatus, Guidance, JobPlaces, MAX_VIAS, NavigationMode, RouteProgress,
    RouteStatus, RouteUpdate, StopKind, TelemetrySnapshot,
};
use map_route::{Drive, Route, Router, Vehicle};
use tokio::sync::watch;

use crate::telemetry::JobNames;
use follow::Active;
use guidance::GuidanceSession;
use mode::{read_mode, write_mode};
use trip::Trips;
use truck::{Truck, start_for};
use want::{Via, Want, clean_label, is_position};
use warnings::trip_warnings;

pub use source::{FolderRoutes, GRAPH_SUFFIX, NoRoutes, RouteSource, graph_source};

/// Shortest wait between two searches, so a truck that cannot be placed on a
/// road does not start a search on every snapshot.
const SEARCH_EVERY: Duration = Duration::from_secs(3);
/// How long an answer "no route data" is believed before the source is asked again.
const ASK_SOURCE_EVERY: Duration = Duration::from_secs(2);
/// How often it is asked when it has answered: a graph built again replaces the one in use.
const REFRESH_SOURCE_EVERY: Duration = Duration::from_secs(5);
/// How far from a destination a road that can be driven to is looked for.
const DESTINATION_REACH_M: f32 = 1500.0;
/// Roads this much farther from a destination than the nearest one are as good to end on.
const DESTINATION_SLACK_M: f32 = 3.0;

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

struct State {
    mode: NavigationMode,
    /// What the player drives.
    vehicle: Vehicle,
    /// A point a device chose; wins over the job.
    user: Option<([f64; 2], Option<String>)>,
    /// The stops to make before the destination; with none, the last of them is it.
    vias: Vec<Via>,
    /// The id the last stop got.
    last_via: u32,
    /// What the game calls the places of the job.
    names: JobNames,
    /// The job of the last snapshot.
    job: Option<JobPlaces>,
    revision: u64,
    current: Arc<RouteUpdate>,
    want: Option<Want>,
    pending: Option<Pending>,
    active: Option<Active>,
    last_search: Option<Instant>,
    map_id: Option<String>,
    router: Option<Arc<Router>>,
    asked_at: Option<Instant>,
    /// Where the truck last was.
    truck: Option<Truck>,
    trips: Trips,
    /// Turn by turn along `current`.
    guidance: GuidanceSession,
    /// The destination or the job changed since the trip was last looked at.
    trip_due: bool,
}

impl State {
    /// Drops the route and the search for one, so that the next snapshot starts a new one.
    fn start_over(&mut self) {
        self.active = None;
        self.pending = None;
        self.last_search = None;
    }

    /// What to do next along the route the devices have, also while a new one is looked for.
    fn guide(&mut self, snapshot: &TelemetrySnapshot) -> Option<Guidance> {
        self.guidance.set_route(&self.current);
        let Some(position) = snapshot.position.filter(|_| self.truck.is_some()) else {
            self.guidance.be_quiet();
            return None;
        };
        let here = [position.x, position.z];
        self.guidance.observe(here, snapshot.vehicle.speed_mps)
    }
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
                vehicle: Vehicle::default(),
                user: None,
                vias: Vec::new(),
                last_via: 0,
                names: JobNames::default(),
                job: None,
                revision: 0,
                current,
                want: None,
                pending: None,
                active: None,
                last_search: None,
                map_id: None,
                router: None,
                asked_at: None,
                truck: None,
                trips: Trips::default(),
                guidance: GuidanceSession::default(),
                trip_due: true,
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
        if let Err(error) = write_mode(&path, mode) {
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

    /// The game's own names for the places of the job, for the destination's
    /// label. Takes effect at the next snapshot.
    pub fn set_job_names(&self, names: JobNames) {
        self.state().names = names;
    }

    /// What the player drives, for the roads some vehicles are kept off. When it changed, the next snapshot
    /// starts a new search.
    pub fn set_vehicle(&self, vehicle: Vehicle) {
        self.state().vehicle = vehicle;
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

    /// Fill in the route progress, the guidance and the trip warnings of `snapshot` and move the
    /// route along.
    pub fn observe(&self, snapshot: &mut TelemetrySnapshot, now: Instant) {
        let mut state = self.state();
        self.follow(&mut state, snapshot, now);
        snapshot.guidance = state.guide(snapshot);
        snapshot.trip_warnings = trip_warnings(snapshot, &state.current);
    }

    fn follow(&self, state: &mut State, snapshot: &mut TelemetrySnapshot, now: Instant) {
        snapshot.route = None;
        let on_the_road = matches!(
            snapshot.game_status,
            GameStatus::Driving | GameStatus::Paused
        );
        let speed = snapshot.vehicle.speed_mps.unwrap_or(0.0);
        state.truck = snapshot
            .position
            .filter(|_| on_the_road)
            .map(|p| Truck::new([p.x as f32, p.z as f32], p.heading_rad, speed));

        self.refresh_router(state, snapshot.source_map_id.as_deref(), now);
        if state.job != snapshot.job {
            state.job.clone_from(&snapshot.job);
            state.trip_due = true;
        }
        state.trip_due |= state.trips.see(snapshot);
        let want = state.want(snapshot.job.as_ref());
        if state.want != want {
            state.want = want.clone();
            state.trip_due = true;
            state.start_over();
            if want.is_none() && state.current.status != RouteStatus::Idle {
                self.publish(state, RouteUpdate::idle(0));
            }
        }
        if want.is_none() {
            state.trips.stand_still();
        }
        let (Some(mut want), Some(truck)) = (want, state.truck) else {
            return;
        };
        if std::mem::take(&mut state.trip_due) && state.trips.set_out(&want, snapshot.job.as_ref())
        {
            // The devices hear of a trip with its route, also where the last one led to the same place.
            state.start_over();
        }
        let Some(router) = state.router.clone() else {
            // A destination and no route data (or still loading it).
            let update = sent::update(RouteStatus::NoRouteData, &want);
            if state.current.status != update.status
                || state.current.destination != update.destination
                || state.current.vias != update.vias
            {
                self.publish(state, update);
            }
            return;
        };

        self.take_found(state, &want);
        self.pass_stop(state, &mut want, truck.here);
        if let Some(active) = &mut state.active {
            let fix = active.guide.locate(truck.here);
            let driving = snapshot.game_status == GameStatus::Driving;
            if active.is_lost(&fix, &router, truck, want.next_point(), driving, now) {
                state.active = None;
            } else {
                let mut progress = active.progress(&fix);
                if let Some(trip) = state.trips.drive(want.source, &progress) {
                    active.revision = state.revision + 1;
                    progress.revision = active.revision;
                    let update = RouteUpdate {
                        trip: Some(trip),
                        ..(*state.current).clone()
                    };
                    self.publish(state, update);
                }
                snapshot.route = Some(progress);
                if progress.arrived && want.source == DestinationSource::User {
                    // A point a device chose is done once reached.
                    state.user = None;
                    state.vias.clear();
                }
                return;
            }
        }
        // No route, and none being searched for.
        if state.pending.is_none()
            && state
                .last_search
                .is_none_or(|at| now.duration_since(at) >= SEARCH_EVERY)
        {
            state.last_search = Some(now);
            state.pending = start_search(router, truck, want);
        }
    }

    /// The router of the map the game runs. The source is asked now and then: a map built again
    /// has a new graph, and the route is worked out again on it.
    fn refresh_router(&self, state: &mut State, map_id: Option<&str>, now: Instant) {
        if state.map_id.as_deref() != map_id {
            state.map_id = map_id.map(str::to_owned);
            state.router = None;
            state.asked_at = None;
        }
        let Some(map_id) = map_id else {
            return;
        };
        let ask_every = if state.router.is_none() {
            ASK_SOURCE_EVERY
        } else {
            REFRESH_SOURCE_EVERY
        };
        if (state.asked_at).is_some_and(|at| now.duration_since(at) < ask_every) {
            return;
        }
        state.asked_at = Some(now);
        if let Some(fresh) = self.source.router(map_id)
            && (state.router.as_ref()).is_none_or(|old| !Arc::ptr_eq(old, &fresh))
        {
            state.router = Some(fresh);
            state.start_over();
        }
    }

    /// Leads along the route of a search that has finished.
    fn take_found(&self, state: &mut State, want: &Want) {
        let Some(pending) = &state.pending else {
            return;
        };
        match pending.result.try_recv() {
            Ok(found) if pending.for_want == *want => {
                let from = pending.from;
                state.pending = None;
                match found {
                    Some(legs) => self.lead(state, want, legs, from),
                    None => self.publish(state, sent::update(RouteStatus::NoRoute, want)),
                }
            }
            Ok(_) | Err(TryRecvError::Disconnected) => state.pending = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    /// A stop is made once reached: the legs after it are the route now. Where
    /// the truck left the road for it, a new one is looked for as ever.
    fn pass_stop(&self, state: &mut State, want: &mut Want, here: [f32; 2]) {
        if !want.vias.is_empty()
            && let Some(active) = &mut state.active
            && active.guide.locate(here).arrived
        {
            let later = std::mem::take(&mut active.later);
            let made = want.vias.remove(0);
            state.vias.retain(|via| via.id != made.id);
            state.want = Some(want.clone());
            self.lead(state, want, later, here);
        }
    }

    /// Tell the devices of the route and follow it: `legs` to each stop and to
    /// the destination, for a truck at `here`.
    fn lead(&self, state: &mut State, want: &Want, legs: Vec<Route>, here: [f32; 2]) {
        if !legs.is_empty() {
            let mut update = sent::ready(want, &legs);
            let length_m = update.length_m.unwrap_or_default();
            update.trip = state.trips.on_route(want.source, length_m);
            self.publish(state, update);
        }
        state.active = Active::new(legs, state.revision, here);
    }
}

/// Looks for a route on a thread of its own. `None` when there is no thread to be had.
fn start_search(router: Arc<Router>, truck: Truck, want: Want) -> Option<Pending> {
    let drive = want.drive;
    let vias = want.vias.iter().map(|via| via.point);
    let targets: Vec<[f32; 2]> = vias.chain([want.point]).collect();
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("cabpilot-route".into())
        .spawn(move || {
            let _ = tx.send(search(&router, truck, &targets, drive));
        })
        .ok()?;
    Some(Pending {
        for_want: want,
        from: truck.here,
        result: rx,
    })
}

/// Where the truck is on the map, and the cheapest way to each of the
/// `targets` in turn: the stops and the destination.
fn search(router: &Router, truck: Truck, targets: &[[f32; 2]], drive: Drive) -> Option<Vec<Route>> {
    let from = start_for(router, truck, *targets.first()?)?;
    router.route_through(
        from,
        targets,
        DESTINATION_REACH_M,
        DESTINATION_SLACK_M,
        drive,
    )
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
