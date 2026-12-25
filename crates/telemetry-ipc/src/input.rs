//! The way back into the game: which buttons the companion holds down.
//!
//! A region of its own, so the telemetry stays read-only to the companion. The
//! plugin creates it and the companion writes one counter per [`Button`]: odd
//! while the button is down, even while it is up. The plugin follows each
//! counter by at most one step a frame, so the game sees every press however
//! short, and nothing can overflow.
//!
//! No button stays down by itself. While one is held the companion keeps
//! changing a heartbeat ([`InputSender::beat`]); when that stops for
//! [`LEASE`], the plugin lets go of everything. What was pressed while the game
//! did not listen is dropped, not played later.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::region::RegionError;

macro_rules! buttons {
    ($($variant:ident, $id:literal, $mix:literal, $name:literal;)+) => {
        /// A button of the game that can be pressed.
        ///
        /// New ones go at the end: a button's place is its index in the shared region.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Button { $($variant),+ }

        impl Button {
            pub const ALL: &[Button] = &[$(Button::$variant),+];

            /// What the LAN API calls it.
            pub const fn id(self) -> &'static str {
                match self { $(Button::$variant => $id),+ }
            }

            /// The game's own name of it: the mix of `controls.sii` it works.
            pub const fn mix(self) -> &'static str {
                match self { $(Button::$variant => $mix),+ }
            }

            /// Its name in the game's list of inputs: letters, digits and spaces.
            pub const fn display_name(self) -> &'static str {
                match self { $(Button::$variant => $name),+ }
            }
        }
    };
}

buttons! {
    Engine, "engine", "engine", "Engine";
    GearUp, "gear_up", "gearup", "Gear up";
    GearDown, "gear_down", "geardown", "Gear down";
    GearNeutral, "gear_neutral", "gear0", "Neutral";
    GearDrive, "gear_drive", "geardrive", "Drive";
    GearReverse, "gear_reverse", "gearreverse", "Reverse";
    TransmissionMode, "transmission_mode", "tranpwrmode", "Transmission mode";
    Lights, "lights", "light", "Lights";
    HighBeam, "high_beam", "hblight", "High beam";
    FlashLights, "flash_lights", "lighthorn", "Light horn";
    LeftBlinker, "left_blinker", "lblinker", "Left blinker";
    RightBlinker, "right_blinker", "rblinker", "Right blinker";
    HazardLights, "hazard_lights", "flasher4way", "Hazard lights";
    Beacon, "beacon", "beacon", "Beacon";
    CabinLight, "cabin_light", "cabinlight", "Cabin light";
    ParkingBrake, "parking_brake", "parkingbrake", "Parking brake";
    EngineBrake, "engine_brake", "motorbrake", "Engine brake";
    EngineBrakeToggle, "engine_brake_toggle", "engbraketog", "Engine brake toggle";
    EngineBrakeUp, "engine_brake_up", "engbrakeup", "Engine brake increase";
    EngineBrakeDown, "engine_brake_down", "engbrakedwn", "Engine brake decrease";
    RetarderUp, "retarder_up", "retarderup", "Retarder increase";
    RetarderDown, "retarder_down", "retarderdown", "Retarder decrease";
    TrailerBrake, "trailer_brake", "trailerbrake", "Trailer brake";
    Cruise, "cruise", "cruiectrl", "Cruise control";
    CruiseUp, "cruise_up", "cruiectrlinc", "Cruise control increase";
    CruiseDown, "cruise_down", "cruiectrldec", "Cruise control decrease";
    CruiseResume, "cruise_resume", "cruiectrlres", "Cruise control resume";
    CruiseMode, "cruise_mode", "accmode", "Adaptive cruise mode";
    LaneAssist, "lane_assist", "laneassmode", "Lane assist mode";
    EmergencyBrake, "emergency_brake", "embrake", "Emergency brake system";
    DifferentialLock, "differential_lock", "diflock", "Differential lock";
    LiftAxle, "lift_axle", "liftaxle", "Lift axle";
    TrailerLiftAxle, "trailer_lift_axle", "liftaxlet", "Trailer lift axle";
    Trailer, "trailer", "attach", "Attach trailer";
    FrontSuspensionUp, "front_suspension_up", "frontsuspup", "Front suspension up";
    FrontSuspensionDown, "front_suspension_down", "frontsuspdwn", "Front suspension down";
    RearSuspensionUp, "rear_suspension_up", "rearsuspup", "Rear suspension up";
    RearSuspensionDown, "rear_suspension_down", "rearsuspdwn", "Rear suspension down";
    TrailerSuspensionUp, "trailer_suspension_up", "trlrsuspup", "Trailer suspension up";
    TrailerSuspensionDown, "trailer_suspension_down", "trlrsuspdwn", "Trailer suspension down";
    SuspensionReset, "suspension_reset", "suspreset", "Suspension reset";
    Horn, "horn", "horn", "Horn";
    AirHorn, "air_horn", "airhorn", "Air horn";
    Wipers, "wipers", "wipers", "Wipers";
    LeftWindowOpen, "left_window_open", "lwinopen", "Left window open";
    LeftWindowClose, "left_window_close", "lwinclose", "Left window close";
    RightWindowOpen, "right_window_open", "rwinopen", "Right window open";
    RightWindowClose, "right_window_close", "rwinclose", "Right window close";
    LeftShadeUp, "left_shade_up", "winlshadeup", "Left shade up";
    LeftShadeDown, "left_shade_down", "winlshadedwn", "Left shade down";
    RightShadeUp, "right_shade_up", "winrshadeup", "Right shade up";
    RightShadeDown, "right_shade_down", "winrshadedwn", "Right shade down";
    Doors, "doors", "entrdoors", "Entrance doors";
    DashboardDisplay, "dashboard_display", "display", "Dashboard display";
    DashboardMapZoom, "dashboard_map_zoom", "dashmapzoom", "Dashboard map zoom";
    TripReset, "trip_reset", "tripreset", "Trip reset";
    Activate, "activate", "activate", "Activate";
    RadioToggle, "radio_toggle", "radiotoggle", "Radio";
    RadioNext, "radio_next", "radionext", "Next radio station";
    RadioPrevious, "radio_previous", "radioprev", "Previous radio station";
    RadioVolumeUp, "radio_volume_up", "radioup", "Radio volume up";
    RadioVolumeDown, "radio_volume_down", "radiodown", "Radio volume down";
    Camera1, "camera_1", "cam1", "Camera 1";
    Camera2, "camera_2", "cam2", "Camera 2";
    Camera3, "camera_3", "cam3", "Camera 3";
    Camera4, "camera_4", "cam4", "Camera 4";
    Camera5, "camera_5", "cam5", "Camera 5";
    Camera6, "camera_6", "cam6", "Camera 6";
    Camera7, "camera_7", "cam7", "Camera 7";
    Camera8, "camera_8", "cam8", "Camera 8";
    CameraNext, "camera_next", "camcycle", "Next camera";
    QuickSave, "quick_save", "quicksave", "Quick save";
    Screenshot, "screenshot", "screenshot", "Screenshot";
    Pause, "pause", "pause", "Pause";
    GameMap, "game_map", "navmap", "Map";
    PhotoMode, "photo_mode", "photo_mode", "Photo mode";
    Services, "services", "services", "Services";
    Mirrors, "mirrors", "showmirrors", "Mirrors";
}

impl Button {
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|button| button.id() == id)
    }
}

/// First word: the ASCII string `CABINPUT`, written last on initialization.
const MAGIC: u64 = u64::from_le_bytes(*b"CABINPUT");
/// `major << 48 | minor << 32 | byte size`. The major changes when the
/// place of a [`Button`] does, so that no other one is pressed.
const LAYOUT: u64 = 3 << 48 | INPUT_REGION_SIZE as u64;

const AT_MAGIC: usize = 0;
const AT_LAYOUT: usize = 1;
/// Changes whenever the plugin (re)initializes the region.
const AT_GENERATION: usize = 2;
/// How many of the buttons this plugin knows.
const AT_BUTTONS: usize = 3;
/// Written by the plugin: 1 while the game takes the device's events.
const AT_ACTIVE: usize = 4;
/// Written by the companion: changes while a button is held.
const AT_HEARTBEAT: usize = 5;
const AT_COUNTERS: usize = 8;
const MOST_BUTTONS: usize = 128;
const WORDS: usize = AT_COUNTERS + MOST_BUTTONS;
/// Total bytes of the region.
pub const INPUT_REGION_SIZE: usize = WORDS * 8;

const _: () = assert!(Button::ALL.len() <= MOST_BUTTONS);

/// How long buttons stay down without a sign of life of the companion.
pub const LEASE: Duration = Duration::from_millis(500);
/// Steps of a counter the plugin plays at most; of a longer row the oldest are skipped.
const MOST_STEPS: u64 = 4;

/// Something that owns memory laid out as an input region.
pub trait InputBacking {
    /// At least [`INPUT_REGION_SIZE`] bytes of them.
    fn words(&self) -> &[AtomicU64];
}

impl<B: InputBacking + ?Sized> InputBacking for Arc<B> {
    fn words(&self) -> &[AtomicU64] {
        (**self).words()
    }
}

/// Heap-backed region for tests and in-process use.
#[derive(Debug)]
pub struct HeapInput(Box<[AtomicU64]>);

impl Default for HeapInput {
    fn default() -> Self {
        Self((0..WORDS).map(|_| AtomicU64::new(0)).collect())
    }
}

impl InputBacking for HeapInput {
    fn words(&self) -> &[AtomicU64] {
        &self.0
    }
}

/// The region across processes; see [`crate::mapping`].
#[cfg(any(windows, target_os = "linux"))]
#[derive(Debug)]
pub struct InputMapping(crate::mapping::NamedMapping);

#[cfg(any(windows, target_os = "linux"))]
impl InputMapping {
    /// The plugin's end.
    #[cfg(windows)]
    pub fn create(name: &str) -> std::io::Result<Self> {
        crate::mapping::NamedMapping::create_sized(name, INPUT_REGION_SIZE).map(Self)
    }

    /// The companion's end. Fails while the game has not created it.
    pub fn open(name: &str) -> std::io::Result<Self> {
        crate::mapping::NamedMapping::open_read_write(name, INPUT_REGION_SIZE).map(Self)
    }

    /// Why a program on the Linux side cannot see this mapping, if it cannot.
    #[cfg(windows)]
    pub fn host_error(&self) -> Option<&std::io::Error> {
        self.0.host_error()
    }
}

#[cfg(any(windows, target_os = "linux"))]
impl InputBacking for InputMapping {
    fn words(&self) -> &[AtomicU64] {
        self.0.words()
    }
}

/// The companion's end: presses and releases buttons. One may exist per region.
#[derive(Debug)]
pub struct InputSender<B: InputBacking> {
    backing: B,
}

impl<B: InputBacking> InputSender<B> {
    /// Attach to a region the plugin has initialized, with every button up.
    pub fn open(backing: B) -> Result<Self, RegionError> {
        let words = backing.words();
        if words.len() < WORDS {
            return Err(RegionError::BadMemory);
        }
        if words[AT_MAGIC].load(Ordering::Acquire) != MAGIC {
            return Err(RegionError::BadMagic);
        }
        if words[AT_LAYOUT].load(Ordering::Relaxed) != LAYOUT {
            return Err(RegionError::UnsupportedPayload);
        }
        let sender = Self { backing };
        sender.release_all();
        Ok(sender)
    }

    /// Changes when the plugin starts again; `None` while it is not there.
    pub fn generation(&self) -> Option<u64> {
        let words = self.backing.words();
        (words[AT_MAGIC].load(Ordering::Acquire) == MAGIC)
            .then(|| words[AT_GENERATION].load(Ordering::Relaxed))
    }

    /// Whether the game takes what is pressed now.
    pub fn is_active(&self) -> bool {
        self.generation().is_some() && self.backing.words()[AT_ACTIVE].load(Ordering::Relaxed) != 0
    }

    /// Whether the plugin in the game knows `button`; an older one may not.
    pub fn knows(&self, button: Button) -> bool {
        (button as u64) < self.backing.words()[AT_BUTTONS].load(Ordering::Relaxed)
    }

    /// Press or release a button. It stays down only while [`Self::beat`] is
    /// called more often than every [`LEASE`].
    pub fn set(&self, button: Button, down: bool) {
        let counter = &self.backing.words()[AT_COUNTERS + button as usize];
        let count = counter.load(Ordering::Relaxed);
        if (count & 1 == 1) != down {
            // Before the counter: the plugin that sees the press sees the beat.
            self.beat();
            counter.store(count.wrapping_add(1), Ordering::Release);
        }
    }

    pub fn beat(&self) {
        self.backing.words()[AT_HEARTBEAT].fetch_add(1, Ordering::Relaxed);
    }

    pub fn release_all(&self) {
        for &button in Button::ALL {
            self.set(button, false);
        }
    }
}

impl<B: InputBacking> Drop for InputSender<B> {
    fn drop(&mut self) {
        self.release_all();
    }
}

/// The plugin's end: what to tell the game, one event at a time.
#[derive(Debug)]
pub struct InputReceiver<B: InputBacking> {
    backing: B,
    /// The step of each counter the game was told of.
    seen: [u64; Button::ALL.len()],
    /// What the game believes.
    down: [bool; Button::ALL.len()],
    /// To be let go of whatever the counter says.
    let_go: [bool; Button::ALL.len()],
    /// The next button to look at in this frame.
    next: usize,
    heartbeat: u64,
    beat_at: Instant,
    frame_at: Instant,
}

impl<B: InputBacking> InputReceiver<B> {
    pub fn initialize(backing: B, generation: u64, now: Instant) -> Self {
        let words = backing.words();
        words[AT_MAGIC].store(0, Ordering::Release);
        for word in &words[AT_LAYOUT..WORDS] {
            word.store(0, Ordering::Relaxed);
        }
        words[AT_LAYOUT].store(LAYOUT, Ordering::Relaxed);
        words[AT_GENERATION].store(generation, Ordering::Relaxed);
        words[AT_BUTTONS].store(Button::ALL.len() as u64, Ordering::Relaxed);
        words[AT_MAGIC].store(MAGIC, Ordering::Release);
        Self {
            backing,
            seen: [0; Button::ALL.len()],
            down: [false; Button::ALL.len()],
            let_go: [false; Button::ALL.len()],
            next: 0,
            heartbeat: 0,
            beat_at: now,
            frame_at: now,
        }
    }

    pub fn set_active(&self, active: bool) {
        self.backing.words()[AT_ACTIVE].store(u64::from(active), Ordering::Relaxed);
    }

    /// Start a frame. After a time the game did not ask ([`LEASE`]), or when it
    /// `resumes`, what was pressed meanwhile is dropped and what was down let go.
    pub fn begin_frame(&mut self, resumes: bool, now: Instant) {
        self.next = 0;
        if resumes || now.saturating_duration_since(self.frame_at) > LEASE {
            for (at, seen) in self.seen.iter_mut().enumerate() {
                *seen = self.backing.words()[AT_COUNTERS + at].load(Ordering::Acquire);
                self.let_go[at] = self.down[at];
            }
        }
        self.frame_at = now;
    }

    /// The next change to tell the game in this frame: a button's index in
    /// [`Button::ALL`] and whether it is down. At most one per button.
    pub fn next_event(&mut self, now: Instant) -> Option<(u32, bool)> {
        while self.next < self.down.len() {
            let at = self.next;
            self.next += 1;
            if let Some(down) = self.step(at, now)
                && down != self.down[at]
            {
                self.down[at] = down;
                return Some((at as u32, down));
            }
        }
        None
    }

    /// What button `at` should be now, if that may have changed.
    fn step(&mut self, at: usize, now: Instant) -> Option<bool> {
        if std::mem::take(&mut self.let_go[at]) {
            return Some(false);
        }
        let count = self.backing.words()[AT_COUNTERS + at].load(Ordering::Acquire);
        if count == self.seen[at] {
            return (self.down[at] && !self.alive(now)).then_some(false);
        }
        if !self.alive(now) {
            self.seen[at] = count;
            return Some(false);
        }
        let behind = count.wrapping_sub(self.seen[at]);
        if behind > MOST_STEPS {
            // By whole presses, so the counter keeps meaning up and down.
            let skipped = (behind - MOST_STEPS).next_multiple_of(2);
            self.seen[at] = self.seen[at].wrapping_add(skipped);
        }
        self.seen[at] = self.seen[at].wrapping_add(1);
        Some(self.seen[at] & 1 == 1)
    }

    fn alive(&mut self, now: Instant) -> bool {
        let heartbeat = self.backing.words()[AT_HEARTBEAT].load(Ordering::Relaxed);
        if heartbeat != self.heartbeat {
            self.heartbeat = heartbeat;
            self.beat_at = now;
        }
        now.saturating_duration_since(self.beat_at) <= LEASE
    }
}

impl<B: InputBacking> Drop for InputReceiver<B> {
    fn drop(&mut self) {
        // The companion may hold the memory for longer: nobody listens any more.
        self.backing.words()[AT_ACTIVE].store(0, Ordering::Relaxed);
        self.backing.words()[AT_MAGIC].store(0, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const FRAME: Duration = Duration::from_millis(16);

    struct Game {
        receiver: InputReceiver<Arc<HeapInput>>,
        now: Instant,
    }

    impl Game {
        fn start() -> (Self, InputSender<Arc<HeapInput>>) {
            let region = Arc::new(HeapInput::default());
            let now = Instant::now();
            assert_eq!(
                InputSender::open(Arc::clone(&region)).unwrap_err(),
                RegionError::BadMagic
            );
            let receiver = InputReceiver::initialize(Arc::clone(&region), 7, now);
            receiver.set_active(true);
            (Self { receiver, now }, InputSender::open(region).unwrap())
        }

        fn frame_after(&mut self, wait: Duration, resumes: bool) -> Vec<(Button, bool)> {
            self.now += wait;
            self.receiver.begin_frame(resumes, self.now);
            std::iter::from_fn(|| self.receiver.next_event(self.now))
                .map(|(at, down)| (Button::ALL[at as usize], down))
                .collect()
        }

        fn frame(&mut self) -> Vec<(Button, bool)> {
            self.frame_after(FRAME, false)
        }
    }

    #[test]
    fn the_names_keep_the_sdks_rules_and_are_each_used_once() {
        let (mut ids, mut mixes) = (HashSet::new(), HashSet::new());
        for &button in Button::ALL {
            assert!(ids.insert(button.id()), "{button:?}");
            assert!(mixes.insert(button.mix()), "{button:?}");
            assert_eq!(Button::from_id(button.id()), Some(button));
            let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_';
            assert!(button.id().bytes().all(plain) && button.mix().bytes().all(plain));
            let shown = |b: u8| b.is_ascii_alphanumeric() || b == b' ';
            assert!(button.display_name().bytes().all(shown), "{button:?}");
        }
        assert_eq!(Button::from_id("quick_load"), None);
    }

    #[test]
    fn a_tap_shorter_than_a_frame_is_a_press_and_a_release_in_two_frames() {
        let (mut game, sender) = Game::start();
        assert_eq!(game.frame(), []);
        sender.set(Button::Horn, true);
        sender.set(Button::Horn, false);
        sender.set(Button::Beacon, true);
        assert_eq!(game.frame(), [(Button::Beacon, true), (Button::Horn, true)]);
        assert_eq!(game.frame(), [(Button::Horn, false)]);
        assert_eq!(game.frame(), []);
    }

    #[test]
    fn many_taps_at_once_are_cut_and_end_as_they_were_left() {
        let (mut game, sender) = Game::start();
        for _ in 0..50 {
            sender.set(Button::Horn, true);
            sender.set(Button::Horn, false);
        }
        sender.set(Button::Horn, true);
        let mut told = Vec::new();
        for _ in 0..10 {
            told.extend(game.frame());
        }
        assert!(told.len() <= MOST_STEPS as usize, "{told:?}");
        assert_eq!(told.last(), Some(&(Button::Horn, true)));
    }

    #[test]
    fn a_button_is_held_only_while_the_companion_lives() {
        let (mut game, sender) = Game::start();
        // Long quiet before: the press itself is a sign of life.
        for _ in 0..60 {
            game.frame();
        }
        sender.set(Button::Horn, true);
        assert_eq!(game.frame(), [(Button::Horn, true)]);
        for _ in 0..60 {
            sender.beat();
            assert_eq!(game.frame(), []);
        }
        let mut released = Vec::new();
        for _ in 0..40 {
            released.extend(game.frame());
        }
        assert_eq!(released, [(Button::Horn, false)]);
        // The release that comes after all changes nothing, and the next press works.
        sender.set(Button::Horn, false);
        assert_eq!(game.frame(), []);
        sender.set(Button::Horn, true);
        assert_eq!(game.frame(), [(Button::Horn, true)]);
    }

    /// Only having such an input changes the game, as its help on these controls says: the engine then waits for the
    /// electrics, the wipers no longer go off after the fastest speed, and trailer axles no longer slide by themselves.
    #[test]
    fn no_input_that_changes_the_players_own_keys_is_in_the_list() {
        for mix in ["engineelect", "wipersback", "slideaxleman"] {
            assert!(
                Button::ALL.iter().all(|button| button.mix() != mix),
                "{mix}"
            );
        }
    }

    #[test]
    fn what_was_pressed_while_the_game_did_not_listen_is_dropped() {
        let (mut game, sender) = Game::start();
        sender.set(Button::Horn, true);
        assert_eq!(game.frame(), [(Button::Horn, true)]);
        sender.set(Button::Beacon, true);
        // The device was off for a moment: the horn is let go, the beacon never comes.
        assert_eq!(game.frame_after(FRAME, true), [(Button::Horn, false)]);
        assert_eq!(game.frame(), []);
        sender.set(Button::Wipers, true);
        sender.set(Button::Wipers, false);
        // The game stood still, as while loading.
        assert_eq!(game.frame_after(LEASE * 4, false), []);
        assert_eq!(game.frame(), []);
    }

    #[test]
    fn a_new_companion_starts_with_every_button_up() {
        let (mut game, sender) = Game::start();
        sender.set(Button::Horn, true);
        assert_eq!(game.frame(), [(Button::Horn, true)]);
        std::mem::forget(sender);
        let sender = InputSender::open(Arc::clone(&game.receiver.backing)).unwrap();
        assert_eq!(game.frame(), [(Button::Horn, false)]);
        assert!(sender.is_active() && sender.knows(Button::Mirrors));
        assert_eq!(sender.generation(), Some(7));
    }

    #[test]
    fn a_plugin_that_is_gone_is_not_active() {
        let (game, sender) = Game::start();
        assert!(sender.is_active());
        drop(game);
        assert!(!sender.is_active());
        assert_eq!(sender.generation(), None);
    }

    #[cfg(windows)]
    #[test]
    fn presses_flow_through_a_named_mapping() {
        let name = format!("Local\\CabPilot.Test.input.{}", std::process::id());
        assert!(InputMapping::open(&name).is_err());
        let now = Instant::now();
        let mut receiver = InputReceiver::initialize(InputMapping::create(&name).unwrap(), 1, now);
        let sender = InputSender::open(InputMapping::open(&name).unwrap()).unwrap();
        sender.set(Button::Engine, true);
        receiver.begin_frame(false, now);
        assert_eq!(receiver.next_event(now), Some((0, true)));
        assert_eq!(receiver.next_event(now), None);
    }
}
