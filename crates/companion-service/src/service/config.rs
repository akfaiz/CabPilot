//! What the service needs to know before it starts.

use std::fmt;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use companion_server::tls::BindPolicy;
use scs_vfs::Game;

/// Where one game's files are.
#[derive(Clone, Debug)]
pub(super) struct GameConfig {
    pub(super) game: Game,
    pub(super) log: Option<PathBuf>,
    pub(super) user_dir: Option<PathBuf>,
    pub(super) game_dir: Option<PathBuf>,
}

impl GameConfig {
    fn new(game: Game) -> Self {
        let user_dir = crate::paths::default_game_user_dir(game);
        Self {
            game,
            log: user_dir.as_ref().map(|dir| dir.join("game.log.txt")),
            user_dir,
            game_dir: None,
        }
    }
}

/// Where the supervisor reads the PC's addresses from. Replaceable so tests can
/// move the "PC" between networks.
#[derive(Clone)]
pub(super) struct AddressSource(pub(super) Arc<dyn Fn() -> Vec<Ipv4Addr> + Send + Sync>);

impl fmt::Debug for AddressSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AddressSource")
    }
}

/// What the service needs to know before it starts. Build with [`ServiceConfig::new`].
#[derive(Clone, Debug)]
pub struct ServiceConfig {
    pub(super) data_dir: PathBuf,
    pub(super) display_name: String,
    pub(super) bind: BindPolicy,
    pub(super) port: u16,
    pub(super) game_telemetry: bool,
    pub(super) announce: bool,
    pub(super) pairing_lifetime: Duration,
    pub(super) approval_timeout: Duration,
    pub(super) network_poll: Duration,
    pub(super) protect_key: bool,
    pub(super) address_source: Option<AddressSource>,
    /// One entry per game, in [`Game::ALL`] order.
    pub(super) games: [GameConfig; 2],
    pub(super) map_build_process: Option<Arc<dyn crate::map_build::BuildProcess>>,
    pub(super) plugin_source: Option<PathBuf>,
    pub(super) update_target: Option<crate::update::UpdateTarget>,
}

impl ServiceConfig {
    /// Defaults for a real installation, keeping its files in `data_dir`.
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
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
            games: Game::ALL.map(GameConfig::new),
            map_build_process: None,
            plugin_source: None,
            update_target: None,
        }
    }

    /// Where the plugin to install comes from. By default the app's own folder.
    pub fn plugin_source(mut self, path: PathBuf) -> Self {
        self.plugin_source = Some(path);
        self
    }

    /// Look for newer versions of the app on GitHub, and update this copy of it. Without this the service never
    /// goes to the Internet.
    pub fn update_target(mut self, target: crate::update::UpdateTarget) -> Self {
        self.update_target = Some(target);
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
        self.update_target = None;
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

    /// Read the game's shared memory (Windows and Linux). Off for tests that publish by hand.
    pub fn game_telemetry(mut self, on: bool) -> Self {
        self.game_telemetry = on;
        self
    }

    fn game_mut(&mut self, game: Game) -> &mut GameConfig {
        let [ets2, ats] = &mut self.games;
        match game {
            Game::Ets2 => ets2,
            Game::Ats => ats,
        }
    }

    /// Override the log used for live map verification, or disable verification.
    pub fn game_log(mut self, game: Game, path: Option<PathBuf>) -> Self {
        self.game_mut(game).log = path;
        self
    }

    /// Choose a game's user folder for profiles, mods and live map verification.
    pub fn game_user_dir(mut self, game: Game, dir: PathBuf) -> Self {
        let config = self.game_mut(game);
        config.log = Some(dir.join("game.log.txt"));
        config.user_dir = Some(dir);
        self
    }

    /// Choose an explicit installation of a game instead of searching Steam.
    pub fn game_dir(mut self, game: Game, dir: PathBuf) -> Self {
        self.game_mut(game).game_dir = Some(dir);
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
