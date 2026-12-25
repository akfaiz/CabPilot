//! The button box: which buttons of the game the paired devices hold down.
//!
//! Each stream has a [`ButtonBox`]; what it holds is let go when it ends. A held
//! button needs a sign of the device every [`HOLD_LIMIT`], and the game needs one
//! of this process ([`Controls::tick`]), so that no button stays down because
//! a phone lost its network or a program died. Only the fixed list of
//! [`Button`] can be pressed, and only while the game takes it.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use cabpilot_protocol::messages::{ButtonAction, ControlsState, GameStatus, TelemetrySnapshot};
use serde::{Deserialize, Serialize};
use telemetry_ipc::input::{Button, InputBacking, InputSender};

/// How long a button stays down without hearing of it from its device. The
/// app repeats a held button every 200 ms.
pub const HOLD_LIMIT: Duration = Duration::from_millis(600);
/// How often a plugin that is not there is looked for.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Messages taken from one stream in each [`MESSAGE_WINDOW`]. Ten fingers that
/// hold, press and release stay far below.
const MESSAGES: u32 = 120;
const MESSAGE_WINDOW: Duration = Duration::from_secs(1);
/// The most that is read of the file that keeps the switch.
const FILE_BYTES: u64 = 1024;

/// The game's end of the buttons.
pub trait ButtonLink: Send {
    /// Whether the game takes presses now; `None` when it has gone.
    fn listening(&self) -> Option<bool>;
    /// Whether the plugin in the game has this button.
    fn knows(&self, button: Button) -> bool;
    fn set(&self, button: Button, down: bool);
    /// A sign of life, without which the game lets go of what is held.
    fn beat(&self);
}

impl<B: InputBacking + Send> ButtonLink for InputSender<B> {
    fn listening(&self) -> Option<bool> {
        self.generation().map(|_| self.is_active())
    }

    fn knows(&self, button: Button) -> bool {
        InputSender::knows(self, button)
    }

    fn set(&self, button: Button, down: bool) {
        InputSender::set(self, button, down);
    }

    fn beat(&self) {
        InputSender::beat(self);
    }
}

type OpenLink = dyn Fn() -> Option<Box<dyn ButtonLink>> + Send + Sync;

/// The running game's buttons, if its plugin has them.
#[cfg(any(windows, target_os = "linux"))]
pub fn open_game_buttons() -> Option<Box<dyn ButtonLink>> {
    let name = telemetry_ipc::DEFAULT_INPUT_MAPPING_NAME;
    let mapping = telemetry_ipc::input::InputMapping::open(name).ok()?;
    Some(Box::new(InputSender::open(mapping).ok()?))
}

#[derive(Default)]
struct Inner {
    enabled: bool,
    link: Option<Box<dyn ButtonLink>>,
    looked_at: Option<Instant>,
    /// The game run the link belongs to.
    session: String,
    /// Which stream holds what, and when it last said so.
    holds: HashMap<(u64, Button), Instant>,
    last_stream: u64,
}

impl Inner {
    fn release(&mut self, gone: impl Fn(u64, Instant) -> bool) {
        let ended: Vec<(u64, Button)> = self
            .holds
            .iter()
            .filter(|((stream, _), heard)| gone(*stream, **heard))
            .map(|(hold, _)| *hold)
            .collect();
        for hold in ended {
            self.let_go(hold);
        }
    }

    fn let_go(&mut self, hold: (u64, Button)) {
        // Another device may hold the same button still.
        if self.holds.remove(&hold).is_some()
            && !self.is_held(hold.1)
            && let Some(link) = &self.link
        {
            link.set(hold.1, false);
        }
    }

    fn is_held(&self, button: Button) -> bool {
        self.holds.keys().any(|(_, held)| *held == button)
    }

    fn drop_link(&mut self) {
        self.release(|_, _| true);
        self.link = None;
    }
}

/// The switch as it is kept on the disk.
#[derive(Serialize, Deserialize)]
struct Kept {
    enabled: bool,
}

/// The button box of all devices. One per game connection.
pub struct Controls {
    open: Box<OpenLink>,
    file: Option<PathBuf>,
    inner: Mutex<Inner>,
}

impl fmt::Debug for Controls {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Controls").finish_non_exhaustive()
    }
}

impl Controls {
    /// Switched on, and reaching the game through what `open` finds.
    pub fn new(
        open: impl Fn() -> Option<Box<dyn ButtonLink>> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Self::with(open, None, true)
    }

    /// As [`Self::new`], with the switch kept in the file at `path`.
    pub fn keeping_switch(
        open: impl Fn() -> Option<Box<dyn ButtonLink>> + Send + Sync + 'static,
        path: impl Into<PathBuf>,
    ) -> Arc<Self> {
        let path = path.into();
        let enabled = read_switch(&path);
        Self::with(open, Some(path), enabled)
    }

    fn with(
        open: impl Fn() -> Option<Box<dyn ButtonLink>> + Send + Sync + 'static,
        file: Option<PathBuf>,
        enabled: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            open: Box::new(open),
            file,
            inner: Mutex::new(Inner {
                enabled,
                ..Inner::default()
            }),
        })
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_enabled(&self) -> bool {
        self.inner().enabled
    }

    /// Let devices press buttons or not. Off lets go of everything at once,
    /// also when it cannot be kept on the disk, which is the error.
    pub fn set_enabled(&self, enabled: bool) -> io::Result<()> {
        {
            let mut inner = self.inner();
            inner.enabled = enabled;
            inner.looked_at = None;
            if !enabled {
                inner.drop_link();
            }
        }
        let Some(path) = &self.file else {
            return Ok(());
        };
        let bytes = serde_json::to_vec(&Kept { enabled })?;
        crate::identity::write_atomic(path, &bytes)
    }

    /// The buttons of one more stream.
    pub fn button_box(self: &Arc<Self>) -> ButtonBox {
        let mut inner = self.inner();
        inner.last_stream += 1;
        ButtonBox {
            stream: inner.last_stream,
            controls: Arc::clone(self),
            window: None,
        }
    }

    /// Look after the link and what is held, and say how things stand. Every
    /// stream calls it several times in each [`telemetry_ipc::input::LEASE`].
    pub fn tick(&self, game: &TelemetrySnapshot, now: Instant) -> ControlsState {
        let mut inner = self.inner();
        if !inner.enabled {
            return ControlsState::Off;
        }
        if game.game_status == GameStatus::Disconnected {
            inner.drop_link();
            inner.looked_at = None;
            return ControlsState::NoGame;
        }
        // Another run of the game has a region of its own.
        if inner.session != game.session_id {
            inner.drop_link();
            inner.looked_at = None;
            inner.session.clone_from(&game.session_id);
        }
        if inner.link.as_ref().is_some_and(|l| l.listening().is_none()) {
            inner.drop_link();
        }
        let due = |at: Instant| now.saturating_duration_since(at) >= LOOK_EVERY;
        if inner.link.is_none() && inner.looked_at.is_none_or(due) {
            inner.looked_at = Some(now);
            inner.link = (self.open)();
        }
        let Some(listening) = inner.link.as_ref().map(|l| l.listening() == Some(true)) else {
            return ControlsState::PluginOutdated;
        };
        if !listening || game.game_status == GameStatus::Stale {
            inner.release(|_, _| true);
            return ControlsState::Inactive;
        }
        inner.release(|_, heard| now.saturating_duration_since(heard) > HOLD_LIMIT);
        if !inner.holds.is_empty()
            && let Some(link) = &inner.link
        {
            link.beat();
        }
        ControlsState::Ready
    }
}

/// What one stream holds down. Dropping it lets go of everything.
#[derive(Debug)]
pub struct ButtonBox {
    controls: Arc<Controls>,
    stream: u64,
    window: Option<(Instant, u32)>,
}

impl ButtonBox {
    /// Whether one more message is taken from this stream now.
    pub fn admits(&mut self, now: Instant) -> bool {
        let (began, taken) = self.window.get_or_insert((now, 0));
        if now.saturating_duration_since(*began) >= MESSAGE_WINDOW {
            (*began, *taken) = (now, 0);
        }
        *taken += 1;
        *taken <= MESSAGES
    }

    /// Do what the device asks with the button called `id`. False if there is
    /// no such button or the game cannot take it now.
    pub fn act(&self, id: &str, action: ButtonAction, now: Instant) -> bool {
        let Some(button) = Button::from_id(id) else {
            return false;
        };
        let hold = (self.stream, button);
        let mut inner = self.controls.inner();
        match action {
            ButtonAction::Press => {
                let held = inner.is_held(button);
                let Some(link) = &inner.link else {
                    return false;
                };
                if !inner.enabled || link.listening() != Some(true) || !link.knows(button) {
                    return false;
                }
                if !held {
                    link.set(button, true);
                }
                inner.holds.insert(hold, now);
                true
            }
            // Never presses: after a gap in the network the button has been let
            // go, and pressing again would switch a light back.
            ButtonAction::Hold => inner
                .holds
                .get_mut(&hold)
                .map(|heard| *heard = now)
                .is_some(),
            ButtonAction::Release => {
                inner.let_go(hold);
                true
            }
        }
    }
}

impl Drop for ButtonBox {
    fn drop(&mut self) {
        let mine = self.stream;
        self.controls.inner().release(|stream, _| stream == mine);
    }
}

/// On, unless the file at `path` says otherwise. A file that is there and
/// cannot be read is off: the player may have switched it off.
fn read_switch(path: &Path) -> bool {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) => return error.kind() == io::ErrorKind::NotFound,
    };
    let mut bytes = Vec::new();
    file.take(FILE_BYTES).read_to_end(&mut bytes).is_ok()
        && serde_json::from_slice::<Kept>(&bytes).is_ok_and(|kept| kept.enabled)
}

#[cfg(test)]
mod tests {
    use telemetry_ipc::input::{HeapInput, InputReceiver};

    use super::*;
    use crate::telemetry::disconnected_snapshot;

    /// The plugin's end of a region that `Controls` finds once it is there.
    struct Game {
        controls: Arc<Controls>,
        receiver: InputReceiver<Arc<HeapInput>>,
        snapshot: TelemetrySnapshot,
        now: Instant,
    }

    impl Game {
        fn start() -> Self {
            let now = Instant::now();
            let region = Arc::new(HeapInput::default());
            let receiver = InputReceiver::initialize(Arc::clone(&region), 1, now);
            receiver.set_active(true);
            let controls = Controls::new(move || {
                let sender = InputSender::open(Arc::clone(&region)).ok()?;
                Some(Box::new(sender) as Box<dyn ButtonLink>)
            });
            let mut snapshot = disconnected_snapshot(0);
            snapshot.session_id = "run-1".into();
            snapshot.game_status = GameStatus::Driving;
            Self {
                controls,
                receiver,
                snapshot,
                now,
            }
        }

        /// One tick of a stream and one frame of the game, `ms` later.
        fn after(&mut self, ms: u64) -> (ControlsState, Vec<(Button, bool)>) {
            self.now += Duration::from_millis(ms);
            let state = self.controls.tick(&self.snapshot, self.now);
            self.receiver.begin_frame(false, self.now);
            let told = std::iter::from_fn(|| self.receiver.next_event(self.now))
                .map(|(at, down)| (Button::ALL[at as usize], down))
                .collect();
            (state, told)
        }
    }

    use ButtonAction::{Hold, Press, Release};
    use ControlsState::{Inactive, NoGame, Off, PluginOutdated, Ready};

    #[test]
    fn a_held_button_stays_down_as_long_as_the_device_says_so() {
        let mut game = Game::start();
        let device = game.controls.button_box();
        assert!(
            !device.act("horn", Press, game.now),
            "before the first tick"
        );
        assert_eq!(game.after(50), (Ready, vec![]));
        assert!(device.act("horn", Press, game.now));
        assert_eq!(game.after(50), (Ready, vec![(Button::Horn, true)]));
        for _ in 0..20 {
            assert!(device.act("horn", Hold, game.now));
            for _ in 0..4 {
                assert_eq!(game.after(50), (Ready, vec![]));
            }
        }
        assert!(device.act("horn", Release, game.now));
        assert_eq!(game.after(50), (Ready, vec![(Button::Horn, false)]));
    }

    #[test]
    fn a_silent_device_lets_go_and_holding_on_does_not_press_again() {
        let mut game = Game::start();
        let device = game.controls.button_box();
        game.after(50);
        device.act("lights", Press, game.now);
        let mut told = Vec::new();
        for _ in 0..16 {
            told.extend(game.after(50).1);
        }
        assert_eq!(told, [(Button::Lights, true), (Button::Lights, false)]);
        assert!(!device.act("lights", Hold, game.now));
        assert_eq!(game.after(50).1, []);
    }

    #[test]
    fn a_button_two_devices_hold_is_let_go_by_the_last() {
        let mut game = Game::start();
        game.after(50);
        let (one, two) = (game.controls.button_box(), game.controls.button_box());
        one.act("horn", Press, game.now);
        two.act("horn", Press, game.now);
        two.act("beacon", Press, game.now);
        assert_eq!(game.after(50).1.len(), 2);
        one.act("horn", Release, game.now);
        assert_eq!(game.after(50).1, []);
        // The stream ends without a word.
        drop(two);
        assert_eq!(
            game.after(50).1,
            [(Button::Beacon, false), (Button::Horn, false)]
        );
    }

    #[test]
    fn only_known_buttons_of_a_listening_game_are_pressed() {
        let mut game = Game::start();
        let device = game.controls.button_box();
        game.after(50);
        assert!(!device.act("quick_load", Press, game.now));
        assert!(!device.act("quickload", Press, game.now));
        device.act("horn", Press, game.now);
        game.after(50);
        game.receiver.set_active(false);
        assert_eq!(game.after(50), (Inactive, vec![(Button::Horn, false)]));
        assert!(!device.act("horn", Press, game.now));
        game.receiver.set_active(true);
        game.snapshot.game_status = GameStatus::Stale;
        assert_eq!(game.after(50).0, Inactive);
        game.snapshot.game_status = GameStatus::Disconnected;
        assert_eq!(game.after(50).0, NoGame);
        assert!(!device.act("horn", Press, game.now));
    }

    #[test]
    fn a_game_without_the_buttons_is_looked_at_again_now_and_then() {
        let looks = Arc::new(Mutex::new(0));
        let count = Arc::clone(&looks);
        let controls = Controls::new(move || {
            *count.lock().unwrap() += 1;
            None
        });
        let mut snapshot = disconnected_snapshot(0);
        snapshot.game_status = GameStatus::Driving;
        let start = Instant::now();
        for step in 0..30 {
            let now = start + Duration::from_millis(100 * step);
            assert_eq!(controls.tick(&snapshot, now), PluginOutdated);
        }
        assert_eq!(*looks.lock().unwrap(), 3);
    }

    #[test]
    fn switching_off_lets_go_and_is_remembered() {
        let mut game = Game::start();
        let device = game.controls.button_box();
        game.after(50);
        device.act("horn", Press, game.now);
        game.after(50);
        game.controls.set_enabled(false).unwrap();
        assert_eq!(game.after(50), (Off, vec![(Button::Horn, false)]));
        assert!(!device.act("horn", Press, game.now));
        game.controls.set_enabled(true).unwrap();
        assert_eq!(game.after(50).0, Ready);

        let dir = std::env::temp_dir().join(format!("cabpilot-controls-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("controls.json");
        let open = || Controls::keeping_switch(|| None, &path);
        assert!(open().is_enabled(), "on until it is switched off");
        open().set_enabled(false).unwrap();
        assert!(!open().is_enabled());
        fs::write(&path, "nonsense").unwrap();
        assert!(!open().is_enabled(), "a broken file does not switch it on");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The same file the Android app checks its own list against.
    #[test]
    fn the_shared_fixture_lists_exactly_the_buttons() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../docs/protocol/fixtures/button-box.json"
        ))
        .unwrap();
        let listed: Vec<_> = fixture["buttons"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| (b["id"].as_str().unwrap(), b["mix"].as_str().unwrap()))
            .collect();
        let known: Vec<_> = Button::ALL.iter().map(|b| (b.id(), b.mix())).collect();
        assert_eq!(listed, known);
    }

    #[test]
    fn a_stream_that_floods_is_cut_for_the_rest_of_the_second() {
        let controls = Controls::new(|| None);
        let mut device = controls.button_box();
        let now = Instant::now();
        let taken = (0..500).filter(|_| device.admits(now)).count();
        assert_eq!(taken, MESSAGES as usize);
        assert!(device.admits(now + MESSAGE_WINDOW));
    }
}
