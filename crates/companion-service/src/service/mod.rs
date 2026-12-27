//! The companion service: identity, paired devices, the LAN API server, its
//! mDNS announcement and the telemetry source, run on a Tokio runtime of its
//! own so the UI thread never waits on any of it.
//!
//! A supervisor task keeps the server matching the PC's private network
//! addresses. When the PC joins another network, or Wi-Fi comes back after a
//! sleep, the server is restarted on the new addresses and announced again;
//! when there is none, or the port is taken, the status says so and the
//! supervisor keeps trying.

mod admin;
mod config;
mod supervisor;

use std::collections::HashSet;
use std::fmt;
use std::io;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use companion_server::devices::{DeviceError, DeviceRegistry};
use companion_server::identity::{Identity, IdentityError};
use companion_server::pairing::PairingManager;
use companion_server::telemetry::TelemetryHub;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::watch;

use crate::api::AdminApi;
use crate::approval::ApprovalSlot;
use crate::problem::{CommandError, ServerProblem};
use crate::status::{
    AdminStatus, DiscoveryState, GameConnection, PairingCode, PairingState, ServerState,
};

pub use config::ServiceConfig;

/// The service could not start at all.
#[derive(Debug)]
pub enum StartError {
    Identity(IdentityError),
    Devices(DeviceError),
    Runtime(io::Error),
}

impl StartError {
    /// The same failure as something the UI can show. `data_dir` is the folder the service was given.
    pub fn problem(&self, data_dir: &std::path::Path) -> ServerProblem {
        let data_dir = data_dir.to_path_buf();
        match self {
            Self::Identity(IdentityError::Corrupt(_)) => {
                ServerProblem::IdentityDamaged { data_dir }
            }
            Self::Devices(DeviceError::Corrupt) => ServerProblem::DeviceListDamaged { data_dir },
            Self::Identity(_) | Self::Devices(_) => ServerProblem::DataFolderUnusable { data_dir },
            Self::Runtime(_) => ServerProblem::RuntimeFailed,
        }
    }
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Identity(error) => error.fmt(f),
            Self::Devices(error) => error.fmt(f),
            Self::Runtime(error) => write!(f, "could not start the background runtime: {error}"),
        }
    }
}

impl std::error::Error for StartError {}

struct PairingSession {
    known_devices: HashSet<String>,
    code: PairingCode,
}

struct Live {
    server: ServerState,
    discovery: DiscoveryState,
    pairing: PairingState,
    session: Option<PairingSession>,
}

/// How often the disk is read again for the status.
const DISK_POLL: Duration = Duration::from_secs(3);

/// How often it is asked whether it is time to look for a newer version, the first time soon after the start.
const UPDATE_POLL: Duration = Duration::from_secs(60);
const FIRST_UPDATE_CHECK: Duration = Duration::from_secs(5);

struct Shared {
    config: ServiceConfig,
    identity: Arc<Identity>,
    registry: Arc<DeviceRegistry>,
    pairing: Arc<PairingManager>,
    hub: Arc<TelemetryHub>,
    /// The CabPilot route; it also feeds route progress into `hub`.
    navigator: Arc<companion_server::navigation::Navigator>,
    /// Reads the checkpoints of the in-game map from the game's saves.
    checkpoints: Arc<crate::checkpoints::GameSaves>,
    /// The buttons of the game that devices press.
    controls: Arc<companion_server::controls::Controls>,
    approvals: Arc<ApprovalSlot>,
    streams: AtomicUsize,
    live: Mutex<Live>,
    /// Absent when the user's game folder cannot be located.
    map_builder: Option<crate::map_build::MapBuilder>,
    /// Why the game's map is not identified, left by the identity worker.
    identity_problem: crate::status::IdentityProblemSlot,
    /// One per game, in [`scs_vfs::Game::ALL`] order.
    plugins: [crate::plugin_install::PluginInstaller; 2],
    /// The user folder of each game, in the same order, as of the last look; `None` while it is not there.
    user_dirs: Mutex<[Option<PathBuf>; 2]>,
    /// Absent when this copy of the app cannot update itself.
    updater: Option<Arc<crate::update::Updater>>,
}

impl Shared {
    fn live(&self) -> MutexGuard<'_, Live> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Re-read what the status reports from disk: the games' folders, the plugin in them and the maps folder.
    fn look_at_disk(&self) {
        for plugin in &self.plugins {
            plugin.refresh();
        }
        let user_dirs = self
            .config
            .games
            .each_ref()
            .map(|game| game.user_dir.clone().filter(|dir| dir.is_dir()));
        *self
            .user_dirs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = user_dirs;
        if let Some(builder) = &self.map_builder {
            builder.refresh_published();
        }
    }

    fn set_server(&self, server: ServerState, discovery: DiscoveryState) {
        let mut live = self.live();
        live.server = server;
        live.discovery = discovery;
    }
}

/// The running companion service. Dropping it stops the server, withdraws the
/// announcement and closes every device stream.
pub struct CompanionService {
    shared: Arc<Shared>,
    runtime: Option<Runtime>,
    stop: watch::Sender<bool>,
    supervisor: Mutex<Option<tokio::task::JoinHandle<()>>>,
    #[cfg(any(windows, target_os = "linux"))]
    _source: Option<companion_server::telemetry::SourceHandle>,
}

impl fmt::Debug for CompanionService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompanionService").finish_non_exhaustive()
    }
}

impl CompanionService {
    /// Open the identity and device list, then start serving in the background.
    /// Returns before the server is listening; watch [`AdminApi::status`].
    pub fn start(config: ServiceConfig) -> Result<Self, StartError> {
        let identity = load_identity(&config).map_err(StartError::Identity)?;
        let registry = DeviceRegistry::open(config.data_dir.join("devices.json"))
            .map_err(StartError::Devices)?;
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("cabpilot-service")
            .enable_all()
            .build()
            .map_err(StartError::Runtime)?;

        let hub = TelemetryHub::new();
        let sources: Vec<_> = config
            .games
            .iter()
            .filter_map(|game| {
                Some(crate::profiles::GameSource {
                    game: game.game,
                    user_dir: game.user_dir.clone()?,
                    game_dir: game.game_dir.clone(),
                    profile_roots: crate::profiles::default_cloud_roots(game.game),
                })
            })
            .collect();
        let plugin_source = config
            .plugin_source
            .clone()
            .unwrap_or_else(crate::plugin_install::PluginInstaller::bundled_beside_current_exe);
        let process = config
            .map_build_process
            .clone()
            .unwrap_or_else(|| Arc::new(crate::map_build::ToolProcess::this_program()));
        let shared = Arc::new(Shared {
            checkpoints: Arc::new(crate::checkpoints::GameSaves::new(
                sources.clone(),
                Arc::clone(&process),
                companion_server::switch::KeptSwitch::open(
                    config.data_dir.join("checkpoints.json"),
                ),
            )),
            approvals: ApprovalSlot::new(config.approval_timeout),
            pairing: Arc::new(PairingManager::new(config.pairing_lifetime)),
            identity: Arc::new(identity),
            registry: Arc::new(registry),
            hub: Arc::clone(&hub),
            navigator: companion_server::navigation::Navigator::keeping_mode(
                Arc::new(companion_server::navigation::FolderRoutes::new(
                    config.data_dir.join("maps"),
                )),
                config.data_dir.join("navigation.json"),
            ),
            controls: {
                let switch = config.data_dir.join("controls.json");
                #[cfg(any(windows, target_os = "linux"))]
                let open = if config.game_telemetry {
                    companion_server::controls::open_game_buttons
                } else {
                    || None
                };
                #[cfg(not(any(windows, target_os = "linux")))]
                let open = || None;
                companion_server::controls::Controls::keeping_switch(open, switch)
            },
            streams: AtomicUsize::new(0),
            map_builder: (!sources.is_empty()).then(|| {
                crate::map_build::MapBuilder::new(
                    crate::map_build::MapBuildSettings {
                        games: sources,
                        maps_dir: config.data_dir.join("maps"),
                        staging_dir: config.data_dir.join("maps-build"),
                    },
                    process,
                )
            }),
            identity_problem: Arc::default(),
            plugins: config.games.clone().map(|game| {
                crate::plugin_install::PluginInstaller::new(
                    game.game,
                    game.game_dir,
                    plugin_source.clone(),
                )
            }),
            user_dirs: Mutex::default(),
            updater: config.update_target.clone().and_then(|target| {
                crate::update::Updater::new(
                    target,
                    env!("CARGO_PKG_VERSION"),
                    &config.data_dir,
                    Box::new(crate::update::GitHub::new(runtime.handle().clone())),
                    runtime.handle().clone(),
                )
            }),
            live: Mutex::new(Live {
                server: ServerState::Starting,
                discovery: DiscoveryState::Off,
                pairing: PairingState::Idle,
                session: None,
            }),
            config,
        });

        #[cfg(any(windows, target_os = "linux"))]
        let source = shared.config.game_telemetry.then(|| {
            // The game's frames, then who is playing (the identity), then the
            // route from there to the destination, then the server's hub.
            let routed = TelemetryHub::new();
            companion_server::navigation::spawn_stage(
                runtime.handle(),
                Arc::clone(&routed),
                Arc::clone(&hub),
                Arc::clone(&shared.navigator),
            );
            let logs: Vec<_> = shared
                .config
                .games
                .iter()
                .filter_map(|game| Some((game.game, game.log.clone()?)))
                .collect();
            let source_hub = if logs.is_empty() {
                Arc::clone(&routed)
            } else {
                let input = TelemetryHub::new();
                crate::map_identity::spawn(
                    &runtime,
                    Arc::clone(&input),
                    Arc::clone(&routed),
                    logs,
                    Arc::clone(&shared.identity_problem),
                );
                input
            };
            let navigator = Arc::clone(&shared.navigator);
            companion_server::telemetry::spawn_source_with_details(
                companion_server::telemetry::open_game_mapping,
                source_hub,
                companion_server::telemetry::SourceConfig::default(),
                move |details| {
                    navigator.set_job_names(companion_server::telemetry::JobNames::from_details(
                        details,
                    ));
                },
            )
        });

        // Once before the app can ask, then in the background: a status poll only reads what was seen.
        shared.look_at_disk();
        let watched = Arc::clone(&shared);
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(DISK_POLL).await;
                let shared = Arc::clone(&watched);
                // Ends with the runtime.
                let _ = tokio::task::spawn_blocking(move || shared.look_at_disk()).await;
            }
        });

        if let Some(updater) = shared.updater.clone() {
            runtime.spawn(async move {
                tokio::time::sleep(FIRST_UPDATE_CHECK).await;
                loop {
                    updater.check_if_due();
                    tokio::time::sleep(UPDATE_POLL).await;
                }
            });
        }

        let (stop, stopped) = watch::channel(false);
        let supervisor = runtime.spawn(supervisor::supervise(Arc::clone(&shared), stopped));
        Ok(Self {
            shared,
            runtime: Some(runtime),
            stop,
            supervisor: Mutex::new(Some(supervisor)),
            #[cfg(any(windows, target_os = "linux"))]
            _source: source,
        })
    }

    /// The telemetry hub the server streams from. Tests publish into it directly.
    pub fn hub(&self) -> Arc<TelemetryHub> {
        Arc::clone(&self.shared.hub)
    }

    /// The server id devices pin and announcements carry.
    pub fn server_id(&self) -> String {
        self.shared.identity.server_id().to_owned()
    }
}

impl CompanionService {
    /// Stop the supervisor, which closes the server and withdraws the announcement.
    fn stop_supervisor(&self) {
        let _ = self.stop.send(true);
        let handle = self
            .supervisor
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let (Some(runtime), Some(handle)) = (&self.runtime, handle) {
            let _ = runtime
                .block_on(async { tokio::time::timeout(Duration::from_secs(5), handle).await });
        }
        self.shared
            .set_server(ServerState::Stopped, DiscoveryState::Off);
    }
}

impl Drop for CompanionService {
    fn drop(&mut self) {
        self.stop_supervisor();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(2));
        }
    }
}

/// Stands in when the service could not start, so the UI can still open and
/// say why instead of the app failing to launch.
#[derive(Clone, Debug)]
pub struct UnavailableService {
    problem: ServerProblem,
}

impl UnavailableService {
    pub fn new(problem: ServerProblem) -> Self {
        Self { problem }
    }
}

impl AdminApi for UnavailableService {
    fn status(&self) -> AdminStatus {
        AdminStatus {
            server: ServerState::Failed(self.problem.clone()),
            startup_problem: Some(self.problem.clone()),
            ..AdminStatus::default()
        }
    }

    fn game_connection(&self) -> Option<GameConnection> {
        None
    }

    fn begin_pairing(&self, _: Option<Ipv4Addr>) -> Result<(), CommandError> {
        Err(CommandError::ServiceUnavailable(self.problem.clone()))
    }

    fn cancel_pairing(&self) {}

    fn answer_approval(&self, _: u64, _: bool) -> bool {
        false
    }

    fn revoke_device(&self, _: &str) -> Result<(), CommandError> {
        Err(CommandError::NoPairedDevices)
    }
}

fn load_identity(config: &ServiceConfig) -> Result<Identity, IdentityError> {
    let directory = config.data_dir.join("identity");
    #[cfg(windows)]
    if config.protect_key {
        return Identity::load_or_create(&directory, &companion_server::protect::Dpapi);
    }
    Identity::load_or_create(&directory, &companion_server::protect::Unprotected)
}
