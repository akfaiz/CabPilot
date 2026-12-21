//! The companion service: identity, paired devices, the LAN API server, its
//! mDNS announcement and the telemetry source, run on a Tokio runtime of its
//! own so the UI thread never waits on any of it.
//!
//! A supervisor task keeps the server matching the PC's private network
//! addresses. When the PC joins another network, or Wi-Fi comes back after a
//! sleep, the server is restarted on the new addresses and announced again;
//! when there is none, or the port is taken, the status says so and the
//! supervisor keeps trying.

use std::collections::HashSet;
use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use companion_server::devices::{DeviceError, DeviceRegistry, MAX_DEVICES};
use companion_server::discovery::Advertiser;
use companion_server::identity::{Identity, IdentityError};
use companion_server::pairing::PairingManager;
use companion_server::telemetry::TelemetryHub;
use companion_server::tls::{
    self, BindPolicy, RunningServer, ServerOptions, Services, private_interface_addresses,
};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::watch;

use crate::api::{AdminApi, CommandError};
use crate::approval::{ApprovalSlot, ServiceApprover};
use crate::status::{
    AdminStatus, DeviceEntry, DiscoveryState, GameConnection, PairingCode, PairingEnd,
    PairingState, ServerProblem, ServerState,
};

/// How often the supervisor refreshes the live stream count.
const TICK: Duration = Duration::from_millis(250);

/// Where the supervisor reads the PC's addresses from. Replaceable so tests can
/// move the "PC" between networks.
#[derive(Clone)]
struct AddressSource(Arc<dyn Fn() -> Vec<Ipv4Addr> + Send + Sync>);

impl fmt::Debug for AddressSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AddressSource")
    }
}

/// What the service needs to know before it starts. Build with [`ServiceConfig::new`].
#[derive(Clone, Debug)]
pub struct ServiceConfig {
    data_dir: PathBuf,
    display_name: String,
    bind: BindPolicy,
    port: u16,
    game_telemetry: bool,
    announce: bool,
    pairing_lifetime: Duration,
    approval_timeout: Duration,
    network_poll: Duration,
    protect_key: bool,
    address_source: Option<AddressSource>,
    game_log: Option<PathBuf>,
    game_user_dir: Option<PathBuf>,
    game_dir: Option<PathBuf>,
    map_build_process: Option<Arc<dyn crate::map_build::BuildProcess>>,
    plugin_source: Option<PathBuf>,
}

impl ServiceConfig {
    /// Defaults for a real installation, keeping its files in `data_dir`.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        let game_user_dir = crate::paths::default_game_user_dir();
        Self {
            data_dir: data_dir.into(),
            display_name: crate::paths::default_display_name(),
            bind: BindPolicy::PrivateInterfaces,
            port: cabpilot_protocol::DEFAULT_PORT,
            game_telemetry: true,
            announce: true,
            pairing_lifetime: companion_server::pairing::OFFER_LIFETIME,
            approval_timeout: Duration::from_secs(60),
            network_poll: Duration::from_secs(5),
            protect_key: true,
            address_source: None,
            game_log: game_user_dir.as_ref().map(|dir| dir.join("game.log.txt")),
            game_user_dir,
            game_dir: None,
            map_build_process: None,
            plugin_source: None,
        }
    }

    /// Where the plugin to install comes from. By default the app's own folder.
    pub fn plugin_source(mut self, path: PathBuf) -> Self {
        self.plugin_source = Some(path);
        self
    }

    /// The name devices show for this PC.
    pub fn display_name(mut self, name: impl Into<String>) -> Self {
        self.display_name = name.into();
        self
    }

    /// Serve on this PC only, announce nothing. For development runs that must not
    /// open the network or trigger a firewall prompt; the app uses it only in
    /// driver builds.
    pub fn loopback_only(mut self) -> Self {
        self.bind = BindPolicy::Loopback;
        self.announce = false;
        self
    }

    /// Which addresses to serve on. `Loopback` is for development and tests.
    pub fn bind(mut self, bind: BindPolicy) -> Self {
        self.bind = bind;
        self
    }

    /// TCP port. 0 lets the system pick, which only makes sense on a single address (tests).
    pub fn port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    /// Read the game's shared memory (Windows only). Off for tests that publish by hand.
    pub fn game_telemetry(mut self, on: bool) -> Self {
        self.game_telemetry = on;
        self
    }

    /// Override the log used for live map verification, or disable verification.
    pub fn game_log(mut self, path: Option<PathBuf>) -> Self {
        self.game_log = path;
        self
    }

    /// Choose the ETS2 user folder for profiles, mods and live map verification.
    pub fn game_user_dir(mut self, dir: PathBuf) -> Self {
        self.game_log = Some(dir.join("game.log.txt"));
        self.game_user_dir = Some(dir);
        self
    }

    /// Choose an explicit ETS2 installation instead of searching Steam.
    pub fn game_dir(mut self, dir: PathBuf) -> Self {
        self.game_dir = Some(dir);
        self
    }

    /// Replace the `map-build` tool with a stand-in. For tests.
    pub fn map_build_process_for_tests(
        mut self,
        process: Arc<dyn crate::map_build::BuildProcess>,
    ) -> Self {
        self.map_build_process = Some(process);
        self
    }

    /// Announce the server with mDNS.
    pub fn announce(mut self, on: bool) -> Self {
        self.announce = on;
        self
    }

    pub fn pairing_lifetime(mut self, lifetime: Duration) -> Self {
        self.pairing_lifetime = lifetime;
        self
    }

    pub fn approval_timeout(mut self, timeout: Duration) -> Self {
        self.approval_timeout = timeout;
        self
    }

    /// How often to look for network address changes.
    pub fn network_poll(mut self, every: Duration) -> Self {
        self.network_poll = every;
        self
    }

    /// Take the PC's addresses from `source` instead of the network interfaces,
    /// so a test can move the PC between networks. Overrides [`ServiceConfig::bind`].
    pub fn address_source_for_tests(
        mut self,
        source: impl Fn() -> Vec<Ipv4Addr> + Send + Sync + 'static,
    ) -> Self {
        self.address_source = Some(AddressSource(Arc::new(source)));
        self
    }

    /// Store the server key unprotected. Tests only; the app keeps this on.
    pub fn unprotected_key_for_tests(mut self) -> Self {
        self.protect_key = false;
        self
    }
}

/// The service could not start at all.
#[derive(Debug)]
pub enum StartError {
    Identity(IdentityError),
    Devices(DeviceError),
    Runtime(io::Error),
}

impl StartError {
    /// The same failure as something the UI can show.
    pub fn problem(&self) -> ServerProblem {
        match self {
            Self::Identity(IdentityError::Corrupt(_)) => ServerProblem {
                what: "The saved server identity is damaged.".to_owned(),
                recovery: "Paired devices can’t be trusted with it. Remove the identity folder in CabPilot’s data folder to start over, then pair devices again.".to_owned(),
            },
            Self::Devices(DeviceError::Corrupt) => ServerProblem {
                what: "The list of paired devices is damaged.".to_owned(),
                recovery: "Remove devices.json from CabPilot’s data folder to start with an empty list, then pair devices again.".to_owned(),
            },
            Self::Identity(_) | Self::Devices(_) => ServerProblem {
                what: "CabPilot couldn’t open its data folder.".to_owned(),
                recovery: "Check that the data folder is accessible and writable, then restart CabPilot.".to_owned(),
            },
            Self::Runtime(_) => ServerProblem {
                what: "CabPilot couldn’t start its companion service.".to_owned(),
                recovery: "Quit CabPilot and reopen it.".to_owned(),
            },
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

struct Shared {
    config: ServiceConfig,
    identity: Arc<Identity>,
    registry: Arc<DeviceRegistry>,
    pairing: Arc<PairingManager>,
    hub: Arc<TelemetryHub>,
    /// The CabPilot route; it also feeds route progress into `hub`.
    navigator: Arc<companion_server::navigation::Navigator>,
    approvals: Arc<ApprovalSlot>,
    streams: AtomicUsize,
    live: Mutex<Live>,
    /// Absent when the user's game folder cannot be located.
    map_builder: Option<crate::map_build::MapBuilder>,
    /// Why the game's map is not identified, left by the identity worker.
    identity_problem: crate::status::IdentityProblemSlot,
    plugin: crate::plugin_install::PluginInstaller,
}

impl Shared {
    fn live(&self) -> MutexGuard<'_, Live> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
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
    #[cfg(windows)]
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
        let shared = Arc::new(Shared {
            approvals: ApprovalSlot::new(config.approval_timeout),
            pairing: Arc::new(PairingManager::new(config.pairing_lifetime)),
            identity: Arc::new(identity),
            registry: Arc::new(registry),
            hub: Arc::clone(&hub),
            navigator: companion_server::navigation::Navigator::new(Arc::new(
                companion_server::navigation::FolderRoutes::new(config.data_dir.join("maps")),
            )),
            streams: AtomicUsize::new(0),
            map_builder: config.game_user_dir.clone().map(|user_dir| {
                crate::map_build::MapBuilder::new(
                    crate::map_build::MapBuildSettings {
                        user_dir,
                        game_dir: config.game_dir.clone(),
                        maps_dir: config.data_dir.join("maps"),
                        staging_dir: config.data_dir.join("maps-build"),
                        profile_roots: crate::profiles::default_cloud_roots(),
                    },
                    config
                        .map_build_process
                        .clone()
                        .unwrap_or_else(|| Arc::new(crate::map_build::ToolProcess::this_program())),
                )
            }),
            identity_problem: Arc::default(),
            plugin: crate::plugin_install::PluginInstaller::new(
                config.game_dir.clone(),
                config.plugin_source.clone().unwrap_or_else(
                    crate::plugin_install::PluginInstaller::bundled_beside_current_exe,
                ),
            ),
            live: Mutex::new(Live {
                server: ServerState::Starting,
                discovery: DiscoveryState::Off,
                pairing: PairingState::Idle,
                session: None,
            }),
            config,
        });

        #[cfg(windows)]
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
            let source_hub = if let Some(log) = &shared.config.game_log {
                let input = TelemetryHub::new();
                crate::map_identity::spawn(
                    &runtime,
                    Arc::clone(&input),
                    Arc::clone(&routed),
                    log.clone(),
                    Arc::clone(&shared.identity_problem),
                );
                input
            } else {
                Arc::clone(&routed)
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

        let (stop, stopped) = watch::channel(false);
        let supervisor = runtime.spawn(supervise(Arc::clone(&shared), stopped));
        Ok(Self {
            shared,
            runtime: Some(runtime),
            stop,
            supervisor: Mutex::new(Some(supervisor)),
            #[cfg(windows)]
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
        Err(CommandError::new(format!(
            "{} {}",
            self.problem.what, self.problem.recovery
        )))
    }

    fn cancel_pairing(&self) {}

    fn answer_approval(&self, _: u64, _: bool) -> bool {
        false
    }

    fn revoke_device(&self, _: &str) -> Result<(), CommandError> {
        Err(CommandError::new("There are no paired devices to change."))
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

// ---------------------------------------------------------------- supervisor

struct Running {
    server: RunningServer,
    advertiser: Option<Advertiser>,
    addresses: Vec<Ipv4Addr>,
}

async fn supervise(shared: Arc<Shared>, mut stopped: watch::Receiver<bool>) {
    let mut running: Option<Running> = None;
    let mut last_check: Option<Instant> = None;
    loop {
        if last_check.is_none_or(|at| at.elapsed() >= shared.config.network_poll) {
            last_check = Some(Instant::now());
            reconcile(&shared, &mut running).await;
        }
        if let Some(running) = &running {
            shared
                .streams
                .store(running.server.active_streams(), Ordering::Relaxed);
        } else {
            shared.streams.store(0, Ordering::Relaxed);
        }
        tokio::select! {
            () = tokio::time::sleep(TICK) => {}
            _ = stopped.changed() => break,
        }
    }
    shared.streams.store(0, Ordering::Relaxed);
    stop_running(running.take()).await;
}

/// Make the server match the PC's addresses right now.
async fn reconcile(shared: &Arc<Shared>, running: &mut Option<Running>) {
    let wanted = match &shared.config.address_source {
        Some(source) => normalized((source.0)()),
        None => wanted_addresses(&shared.config.bind),
    };
    if let Some(current) = running.as_ref()
        && current.addresses == wanted
    {
        return;
    }
    stop_running(running.take()).await;
    if wanted.is_empty() {
        shared.set_server(
            ServerState::Failed(ServerProblem {
                what: "No home or office network was found.".to_owned(),
                recovery: "Connect this PC to Wi-Fi or Ethernet. CabPilot starts again by itself."
                    .to_owned(),
            }),
            DiscoveryState::Off,
        );
        return;
    }
    shared.set_server(ServerState::Starting, DiscoveryState::Off);
    match start_on(shared, &wanted).await {
        Ok(started) => {
            let port = started.server.local_addrs().first().map_or(0, |a| a.port());
            let discovery = if started.advertiser.is_some() {
                DiscoveryState::Announcing
            } else {
                started.discovery_note.clone()
            };
            shared.set_server(
                ServerState::Running {
                    addresses: wanted.clone(),
                    port,
                },
                discovery,
            );
            *running = Some(Running {
                server: started.server,
                advertiser: started.advertiser,
                addresses: wanted,
            });
        }
        Err(problem) => shared.set_server(ServerState::Failed(problem), DiscoveryState::Off),
    }
}

struct Started {
    server: RunningServer,
    advertiser: Option<Advertiser>,
    discovery_note: DiscoveryState,
}

async fn start_on(shared: &Arc<Shared>, addresses: &[Ipv4Addr]) -> Result<Started, ServerProblem> {
    let config = &shared.config;
    let options = ServerOptions {
        display_name: config.display_name.clone(),
        bind: BindPolicy::Explicit(addresses.iter().copied().map(IpAddr::V4).collect()),
        port: config.port,
        approval_timeout: config.approval_timeout,
        ..ServerOptions::default()
    };
    let services = Services {
        identity: Arc::clone(&shared.identity),
        registry: Arc::clone(&shared.registry),
        pairing: Arc::clone(&shared.pairing),
        hub: Arc::clone(&shared.hub),
        approver: Arc::new(ServiceApprover::new(Arc::clone(&shared.approvals))),
        maps: Arc::new(companion_server::maps::FolderMaps::new(
            config.data_dir.join("maps"),
        )),
        navigator: Arc::clone(&shared.navigator),
    };
    let server = tls::start(options, services)
        .await
        .map_err(|error| problem_from_io(&error, config.port))?;

    let port = server
        .local_addrs()
        .first()
        .map_or(config.port, |a| a.port());
    let all_loopback = addresses.iter().all(Ipv4Addr::is_loopback);
    let (advertiser, discovery_note) = if !config.announce || all_loopback {
        (None, DiscoveryState::Off)
    } else {
        let name = config.display_name.clone();
        let id = shared.identity.server_id().to_owned();
        let addresses = addresses.to_vec();
        // Starting the responder opens sockets; keep that off the async workers.
        let started =
            tokio::task::spawn_blocking(move || Advertiser::start(&name, &id, &addresses, port))
                .await;
        match started {
            Ok(Ok(advertiser)) => (Some(advertiser), DiscoveryState::Announcing),
            Ok(Err(error)) => (None, DiscoveryState::Failed(error.to_string())),
            Err(_) => (
                None,
                DiscoveryState::Failed("the announcement task stopped".to_owned()),
            ),
        }
    };
    Ok(Started {
        server,
        advertiser,
        discovery_note,
    })
}

async fn stop_running(running: Option<Running>) {
    let Some(running) = running else { return };
    running.server.shutdown().await;
    if let Some(advertiser) = running.advertiser {
        // Withdrawing the announcement waits for the responder; do it off the workers.
        let _ = tokio::task::spawn_blocking(move || drop(advertiser)).await;
    }
}

fn wanted_addresses(bind: &BindPolicy) -> Vec<Ipv4Addr> {
    let addresses: Vec<Ipv4Addr> = match bind {
        BindPolicy::Loopback => vec![Ipv4Addr::LOCALHOST],
        BindPolicy::PrivateInterfaces => private_interface_addresses().unwrap_or_default(),
        BindPolicy::Explicit(list) => list
            .iter()
            .filter_map(|ip| match ip {
                IpAddr::V4(v4) => Some(*v4),
                IpAddr::V6(_) => None,
            })
            .collect(),
    };
    normalized(addresses)
}

fn normalized(mut addresses: Vec<Ipv4Addr>) -> Vec<Ipv4Addr> {
    addresses.sort_unstable();
    addresses.dedup();
    addresses
}

fn problem_from_io(error: &io::Error, port: u16) -> ServerProblem {
    match error.kind() {
        io::ErrorKind::AddrInUse => ServerProblem {
            what: format!("Port {port} is already in use by another program."),
            recovery: "Close the other program. CabPilot tries again by itself.".to_owned(),
        },
        io::ErrorKind::PermissionDenied => ServerProblem {
            what: format!("Windows didn’t allow CabPilot to listen on port {port}."),
            recovery: "Check your security software, then restart CabPilot.".to_owned(),
        },
        _ => ServerProblem {
            what: format!("The network service couldn’t start: {error}."),
            recovery: "CabPilot tries again by itself. If it keeps failing, restart CabPilot."
                .to_owned(),
        },
    }
}

/// The PC address the operating system would use to reach the local network.
/// A UDP "connect" only selects a route; nothing is sent.
fn default_route_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) => Some(address),
        IpAddr::V6(_) => None,
    }
}

fn choose_address(addresses: &[Ipv4Addr], requested: Option<Ipv4Addr>) -> Option<Ipv4Addr> {
    requested
        .filter(|address| addresses.contains(address))
        .or_else(|| default_route_address().filter(|address| addresses.contains(address)))
        .or_else(|| addresses.first().copied())
}

// ------------------------------------------------------------------ admin API

impl AdminApi for CompanionService {
    fn game_connection(&self) -> Option<GameConnection> {
        Some(match self.shared.hub.current().game_status {
            cabpilot_protocol::messages::GameStatus::Disconnected => GameConnection::Disconnected,
            cabpilot_protocol::messages::GameStatus::Stale => GameConnection::Stale,
            _ => GameConnection::Connected,
        })
    }

    fn status(&self) -> AdminStatus {
        let shared = &self.shared;
        let devices = shared.registry.list();
        let approval = shared.approvals.prompt();

        let mut live = shared.live();
        // A code that is no longer open has ended; say how, once.
        if let Some(session) = &live.session
            && !shared.pairing.has_open_offer()
            && approval.is_none()
        {
            let new_device = devices
                .iter()
                .find(|device| !session.known_devices.contains(&device.id));
            let end = if let Some(device) = new_device {
                Some(PairingEnd::Paired {
                    device_name: device.name.clone(),
                })
            } else if shared.approvals.storing_allowed_device() {
                // Allowed a moment ago; the server is still saving the device.
                // Ending now would report a failure for a pairing that worked.
                None
            } else if Instant::now() >= session.code.expires_at() {
                Some(PairingEnd::Expired)
            } else {
                Some(PairingEnd::NotCompleted)
            };
            if let Some(end) = end {
                live.session = None;
                live.pairing = PairingState::Ended(end);
            }
        }

        let telemetry = shared.hub.current();
        AdminStatus {
            game: self.game_connection().unwrap_or_default(),
            server: live.server.clone(),
            startup_problem: None,
            discovery: live.discovery.clone(),
            devices: devices
                .into_iter()
                .map(|device| DeviceEntry {
                    id: device.id,
                    name: device.name,
                    paired_at_ms: device.created_ms,
                    last_seen_ms: device.last_seen_ms,
                })
                .collect(),
            connected_devices: u32::try_from(shared.streams.load(Ordering::Relaxed))
                .unwrap_or(u32::MAX),
            pairing: live.pairing.clone(),
            approval,
            map_build: shared
                .map_builder
                .as_ref()
                .map(crate::map_build::MapBuilder::state)
                .unwrap_or_default(),
            map_build_percent: shared
                .map_builder
                .as_ref()
                .map_or(0, crate::map_build::MapBuilder::percent),
            plugin: shared.plugin.state(),
            map_packages: shared
                .map_builder
                .as_ref()
                .map(crate::map_build::MapBuilder::published)
                .unwrap_or_default(),
            map_profiles: shared
                .map_builder
                .as_ref()
                .map(|builder| builder.profiles_with_active(telemetry.profile.as_ref()))
                .unwrap_or_default(),
            map_identity: if telemetry.source_map_id.is_some() {
                crate::status::MapIdentityState::Identified
            } else {
                shared
                    .identity_problem
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone()
                    .map_or(
                        crate::status::MapIdentityState::Unknown,
                        crate::status::MapIdentityState::Problem,
                    )
            },
        }
    }

    fn delete_map(&self, id: &str) -> Result<(), CommandError> {
        match &self.shared.map_builder {
            Some(builder) => builder.delete(id),
            None => Err(CommandError::new("There are no maps to delete.")),
        }
    }

    fn map_package_path(&self, id: &str) -> Option<std::path::PathBuf> {
        self.shared.map_builder.as_ref()?.package_path(id)
    }

    fn install_plugin(&self) -> Result<(), CommandError> {
        use cabpilot_protocol::messages::GameStatus;
        let running = !matches!(
            self.shared.hub.current().game_status,
            GameStatus::Disconnected
        );
        self.shared.plugin.install(running)
    }

    fn start_map_build(&self, profile: String) -> Result<(), CommandError> {
        match &self.shared.map_builder {
            Some(builder) => builder.start(profile),
            None => Err(CommandError::new(
                "The ETS2 user folder is unknown. Choose it in Settings before building a map.",
            )),
        }
    }

    fn cancel_map_build(&self) {
        if let Some(builder) = &self.shared.map_builder {
            builder.cancel();
        }
    }

    fn begin_pairing(&self, address: Option<Ipv4Addr>) -> Result<(), CommandError> {
        let shared = &self.shared;
        let (addresses, port) = match &shared.live().server {
            ServerState::Running { addresses, port } => (addresses.clone(), *port),
            _ => {
                return Err(CommandError::new(
                    "The network service isn’t running, so a device can’t pair yet. Check the server status.",
                ));
            }
        };
        let devices = shared.registry.list();
        if devices.len() >= MAX_DEVICES {
            return Err(CommandError::new(format!(
                "{MAX_DEVICES} devices are already paired. Revoke one to add another."
            )));
        }
        let address = choose_address(&addresses, address)
            .ok_or_else(|| CommandError::new("No PC address is available to pair with."))?;

        let offer = shared.pairing.create_offer();
        let link = match companion_server::pairing_uri(
            &shared.identity,
            &address.to_string(),
            port,
            &offer,
        ) {
            Ok(link) => link,
            Err(_) => {
                shared.pairing.cancel();
                return Err(CommandError::new(
                    "CabPilot couldn’t create a pairing code. Restart CabPilot and try again.",
                ));
            }
        };
        let code = PairingCode::new(link, address, port, Instant::now() + offer.expires_in);
        let mut live = shared.live();
        live.session = Some(PairingSession {
            known_devices: devices.into_iter().map(|device| device.id).collect(),
            code: code.clone(),
        });
        live.pairing = PairingState::Showing(code);
        Ok(())
    }

    fn cancel_pairing(&self) {
        self.shared.pairing.cancel();
        let mut live = self.shared.live();
        live.session = None;
        live.pairing = PairingState::Idle;
    }

    fn answer_approval(&self, id: u64, allow: bool) -> bool {
        self.shared.approvals.answer(id, allow)
    }

    fn pending_approval_id(&self) -> Option<u64> {
        self.shared.approvals.prompt().map(|prompt| prompt.id)
    }

    fn shutdown(&self) {
        self.stop_supervisor();
    }

    fn revoke_device(&self, id: &str) -> Result<(), CommandError> {
        self.shared.registry.revoke(id).map_err(|error| match error {
            DeviceError::UnknownDevice => CommandError::new("That device was already removed."),
            _ => CommandError::new(
                "CabPilot couldn’t save the change to the device list. Check that the data folder is writable, then try again.",
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_choice_prefers_the_request_then_the_route_then_the_first() {
        let a = Ipv4Addr::new(10, 0, 0, 5);
        let b = Ipv4Addr::new(192, 168, 1, 9);
        assert_eq!(choose_address(&[a, b], Some(b)), Some(b));
        // A request that is not one of ours is ignored rather than trusted.
        let stranger = Some(Ipv4Addr::new(8, 8, 8, 8));
        let chosen = choose_address(&[a, b], stranger).unwrap();
        assert!(chosen == a || chosen == b);
        assert_eq!(choose_address(&[], None), None);
    }

    #[test]
    fn explicit_addresses_are_sorted_ipv4_only() {
        let wanted = wanted_addresses(&BindPolicy::Explicit(vec![
            "192.168.1.9".parse().unwrap(),
            "::1".parse().unwrap(),
            "10.0.0.5".parse().unwrap(),
            "10.0.0.5".parse().unwrap(),
        ]));
        assert_eq!(
            wanted,
            vec![Ipv4Addr::new(10, 0, 0, 5), Ipv4Addr::new(192, 168, 1, 9)]
        );
    }

    #[test]
    fn port_errors_say_what_to_do() {
        let problem = problem_from_io(&io::Error::from(io::ErrorKind::AddrInUse), 47890);
        assert!(problem.what.contains("47890"));
        assert!(problem.recovery.contains("Close"));
    }
}
