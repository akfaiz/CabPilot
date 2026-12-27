//! JSON messages of the LAN API v1. Field names are camelCase on the wire.
//!
//! Absent values are JSON `null`, never zero: a channel the game did not
//! provide (for example navigation without an active route) must not look like
//! a measurement. The Android client implements the same shapes; the shared
//! fixtures live in `docs/protocol/fixtures`.

use serde::{Deserialize, Serialize};

/// `GET /api/v1/server/info`: the only unauthenticated endpoint. It carries
/// no truck data, no credentials and no local paths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    /// Stable random identifier of this installation (lowercase hex).
    pub server_id: String,
    pub api_major: u16,
    pub schema_version: u32,
    /// Name the administrator gave this PC, shown in the app's server list.
    pub display_name: String,
}

/// `POST /api/v1/pair` request.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PairRequest {
    /// The one-use secret from the QR code.
    pub secret: String,
    /// Name shown to the administrator when approving, for example "Pixel Tablet".
    pub device_name: String,
}

// A pairing secret must never reach a log, even through `{:?}`.
impl core::fmt::Debug for PairRequest {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PairRequest")
            .field("secret", &"<redacted>")
            .field("device_name", &self.device_name)
            .finish()
    }
}

/// `POST /api/v1/pair` and `POST /api/v1/session/refresh` response.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credential {
    pub device_id: String,
    /// Bearer token for the `Authorization` header. Shown exactly once.
    pub token: String,
}

impl core::fmt::Debug for Credential {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Credential")
            .field("device_id", &self.device_id)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// Structured error body for every non-2xx response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiError {
    /// Stable machine-readable code, see [`error_code`].
    pub code: String,
    /// Human-readable text for logs; clients must not parse it.
    pub message: String,
}

/// Values of [`ApiError::code`]. Clients must treat unknown codes as generic failures.
pub mod error_code {
    pub const UNAUTHORIZED: &str = "unauthorized";
    pub const PAIRING_REJECTED: &str = "pairing_rejected";
    pub const PAIRING_DENIED: &str = "pairing_denied";
    pub const PAIRING_UNAVAILABLE: &str = "pairing_unavailable";
    pub const TOO_MANY_DEVICES: &str = "too_many_devices";
    pub const BAD_REQUEST: &str = "bad_request";
    pub const TOO_MANY_CONNECTIONS: &str = "too_many_connections";
    pub const NOT_FOUND: &str = "not_found";
    pub const RANGE_NOT_SATISFIABLE: &str = "range_not_satisfiable";
    pub const TOO_MANY_DOWNLOADS: &str = "too_many_downloads";
    pub const MAP_CHANGED: &str = "map_changed";
    /// The administrator switched leading by the checkpoints of the game off.
    pub const CHECKPOINTS_OFF: &str = "checkpoints_off";
    pub const TOO_MANY_VIAS: &str = "too_many_vias";
    pub const TOO_MANY_REQUESTS: &str = "too_many_requests";
    pub const INTERNAL: &str = "internal_error";
}

/// How the game connection looks to a client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameStatus {
    /// No game or plugin detected.
    Disconnected,
    /// The plugin exists but no new frame arrived recently.
    Stale,
    /// Frames are arriving and the game is paused or in a menu.
    Paused,
    /// Frames are arriving and the player is driving.
    Driving,
    /// Frames are arriving but the game has not said whether it is driving.
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameKind {
    Ets2,
    Ats,
    Unknown,
}

/// `GET /api/v1/game/status`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStatusReport {
    pub status: GameStatus,
    pub game: GameKind,
    /// Changes whenever the game or plugin restarts; frames of an old
    /// session must be dropped.
    pub session_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Vehicle {
    /// The truck is one of the game's electric ones: the `fuel` figures are then
    /// of its battery, in kWh where they say liters. `None` when the game does
    /// not name the truck.
    #[serde(default)]
    pub electric: Option<bool>,
    pub speed_mps: Option<f32>,
    pub engine_rpm: Option<f32>,
    /// Negative is reverse, 0 is neutral.
    pub gear: Option<i32>,
    pub fuel_liters: Option<f32>,
    /// What the tank holds; with `fuel_liters` it gives the level as a share.
    pub fuel_capacity_liters: Option<f32>,
    /// The game's estimate of how far the fuel in the tank goes.
    pub fuel_range_km: Option<f32>,
    /// The game's low fuel warning.
    pub fuel_warning: Option<bool>,
    /// The game's average consumption.
    pub fuel_consumption_liters_per_km: Option<f32>,
    /// The share of the tank, between 0 and 1, below which the game warns.
    pub fuel_warning_factor: Option<f32>,
    pub adblue_liters: Option<f32>,
    pub adblue_capacity_liters: Option<f32>,
    /// The game's low AdBlue warning.
    pub adblue_warning: Option<bool>,
    /// The game's average AdBlue consumption.
    pub adblue_consumption_liters_per_km: Option<f32>,
    /// The dashboard's lamps, lit or not.
    pub parking_brake: Option<bool>,
    pub air_pressure_warning: Option<bool>,
    /// The brakes are on because the air ran out.
    pub air_pressure_emergency: Option<bool>,
    pub oil_pressure_warning: Option<bool>,
    pub water_temperature_warning: Option<bool>,
    pub battery_voltage_warning: Option<bool>,
    /// The coolant's temperature, in degrees Celsius.
    pub water_temperature_c: Option<f32>,
    /// Above this the game warns of the coolant's temperature.
    #[serde(default)]
    pub water_temperature_warning_c: Option<f32>,
    /// The air in the brakes' tank.
    #[serde(default)]
    pub air_pressure_kpa: Option<f32>,
    /// Below this the game warns of the air.
    #[serde(default)]
    pub air_pressure_warning_kpa: Option<f32>,
    #[serde(default)]
    pub oil_pressure_kpa: Option<f32>,
    /// Below this the game warns of the oil.
    #[serde(default)]
    pub oil_pressure_warning_kpa: Option<f32>,
    #[serde(default)]
    pub battery_volts: Option<f32>,
    /// Below this the game warns of the battery.
    #[serde(default)]
    pub battery_warning_volts: Option<f32>,
    /// The driver has this blinker on. It stays true between the flashes, and
    /// says nothing of the hazard lights.
    pub left_blinker: Option<bool>,
    pub right_blinker: Option<bool>,
    /// The hazard lights are on.
    pub hazard_lights: Option<bool>,
    /// The lamp of this blinker is lit now: it flashes, for the hazard lights too.
    pub left_blinker_lit: Option<bool>,
    pub right_blinker_lit: Option<bool>,
    pub high_beam: Option<bool>,
    #[serde(default)]
    pub parking_lights: Option<bool>,
    #[serde(default)]
    pub low_beam: Option<bool>,
    #[serde(default)]
    pub beacon: Option<bool>,
    #[serde(default)]
    pub differential_lock: Option<bool>,
    /// The lamp of the truck's lift axle is lit.
    #[serde(default)]
    pub lift_axle_indicator: Option<bool>,
    /// The truck's lift axle is switched up; the lamp may lag behind.
    #[serde(default)]
    pub lift_axle: Option<bool>,
    #[serde(default)]
    pub trailer_lift_axle: Option<bool>,
    /// A trailer is coupled.
    #[serde(default)]
    pub trailer_connected: Option<bool>,
    #[serde(default)]
    pub engine_on: Option<bool>,
    #[serde(default)]
    pub wipers: Option<bool>,
    /// The engine brake is on.
    pub engine_brake: Option<bool>,
    /// The step the retarder is at; 0 is off.
    pub retarder_level: Option<u32>,
    /// In-game minutes until the driver has to rest. With fatigue turned off
    /// in the game it may be absent, or a figure that has no effect.
    pub rest_stop_minutes: Option<i32>,
    /// In-game minutes until the next mandatory break. As unreliable as
    /// `rest_stop_minutes` when the game has the rule turned off.
    pub mandatory_break_minutes: Option<i32>,
    /// The game's own odometer figure; it does not equal distance from positions.
    pub odometer_km: Option<f32>,
    pub cruise_control_mps: Option<f32>,
}

/// World position in metres (X east, Y up, Z south) and orientation in radians.
///
/// `headingRad` is measured **counterclockwise from north** (0 north, pi/2
/// west, pi south, 3pi/2 east), in `[0, 2pi)`. The direction of travel in world
/// axes is `(east, south) = (-sin(h), -cos(h))`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub heading_rad: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Navigation {
    pub remaining_distance_m: Option<f32>,
    pub remaining_time_s: Option<f32>,
    pub speed_limit_mps: Option<f32>,
}

/// The places of the job the player has, as the game's names for them (ids such
/// as `lyon` or `tradeaux`). A place the game does not name is absent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobPlaces {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_city: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_company: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_city: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_company: Option<String>,
    /// When the delivery is due, on the game's clock (the snapshot's
    /// `game_time_minutes`). Absent for no job or a job with no deadline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_time_minutes: Option<u32>,
    /// False while the load is still to be picked up, when the game's GPS leads
    /// to where it waits and not to the destination.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo_loaded: Option<bool>,
    /// The load's name, in the game's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cargo_mass_kg: Option<u32>,
    /// What the job pays, in the game's own currency: euros in ETS2, US
    /// dollars in ATS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub income: Option<u64>,
    /// The distance the game plans for the job, without ferries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_distance_km: Option<u32>,
    /// The places' names in the game's language, for showing; the ids above
    /// are what a route is looked for by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_city_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_company_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_city_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_company_name: Option<String>,
    /// Only for a coach job. The fields above are then about the stage being
    /// driven: from a stop to the next one, where it is due, and whether the
    /// passengers of the first stop are on board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coach: Option<CoachJob>,
}

/// The line or tour of a coach job.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoachJob {
    /// All of them in order, from where the job begins to where it ends.
    pub stops: Vec<CoachStop>,
    /// The index in `stops` of the one being driven to.
    pub next: u32,
}

/// A stop of a coach job. Times are on the game's clock, as `deliveryTimeMinutes`;
/// what is not known, or has not happened yet, is absent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoachStop {
    /// What `id` names, in the game's word: `city`, or another for a tourist stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// In the game's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrived_minutes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub departure_planned_minutes: Option<u32>,
    /// How many passengers plan to get on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boarding: Option<u32>,
    /// How many plan to get off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leaving: Option<u32>,
}

impl JobPlaces {
    /// Whether the job names a destination at all.
    pub fn has_destination(&self) -> bool {
        self.destination_city.is_some() || self.destination_company.is_some()
    }
}

/// How far the vehicle is along the CabPilot route (not the game's own GPS).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteProgress {
    /// The `revision` of the [`RouteUpdate`] this is measured on.
    pub revision: u64,
    /// Along the route, in game meters.
    pub remaining_distance_m: f32,
    /// How much of `remaining_distance_m` is on ferry and train lines, in game
    /// meters on the map as that is (`crossing_distance_m` is by the game's own
    /// count).
    pub ferry_distance_m: f32,
    /// How much of `ferry_distance_m` is on trains, not ferries. Absent when the
    /// route data does not say which of the two a line is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub train_distance_m: Option<f32>,
    /// An estimate from the route's speeds.
    pub remaining_time_s: f32,
    /// How far the vehicle is from the route line; large when it has left it.
    pub off_route_m: f32,
    /// The ferry and train lines still ahead, together, in meters as the game's
    /// GPS counts them (as in [`Navigation`], not in meters on the map): 0 when
    /// there is none, `None` when the route data does not say.
    #[serde(default)]
    pub crossing_distance_m: Option<f32>,
    /// How long they take, on the game's clock; as `crossing_distance_m`.
    #[serde(default)]
    pub crossing_time_s: Option<f32>,
    /// Along the route to the first of its `vias`, in game meters; left out
    /// when there is none ahead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_distance_m: Option<f32>,
    /// How much of `via_distance_m` is on ferry and train lines; left out with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_ferry_distance_m: Option<f32>,
    /// How much of `via_ferry_distance_m` is on trains; as `train_distance_m`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_train_distance_m: Option<f32>,
    /// An estimate from the route's speeds; as `via_distance_m`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_time_s: Option<f32>,
    /// The vehicle is at the destination.
    pub arrived: bool,
}

/// Where a destination came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DestinationSource {
    /// The destination of the player's job in the game.
    Job,
    /// A point chosen on a device.
    User,
}

/// A place a route leads to, in world meters (X east, Z south).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub x: f64,
    pub z: f64,
    pub source: DestinationSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// What the route is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteStatus {
    /// No destination: nothing to draw.
    Idle,
    /// A route is there; `line` holds it.
    Ready,
    /// A destination is set and the map has no way to it from here, yet.
    NoRoute,
    /// The map the game runs has no route data on this PC (build it again).
    NoRouteData,
}

/// What a route should be, as the "Navigation mode" of the game's own options. One for all devices:
/// there is one route.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavigationMode {
    /// Quick without being much longer for it, and with few traffic lights.
    #[default]
    Best,
    /// The fewest meters.
    Shortest,
    /// Off the highways, wherever there is another way.
    SmallRoads,
}

/// `PUT /api/v1/navigation/mode`: what routes should be from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetNavigationMode {
    pub mode: NavigationMode,
}

/// What a stretch of the route is, when it is not plain road.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StretchKind {
    /// A lane path through a junction.
    Junction,
    /// A lane path through a roundabout; `exit` says which exit.
    Roundabout,
    /// A ferry or train line.
    Line,
    /// The turn round where a road ends in nothing.
    UTurn,
}

/// A stretch of the route's `line` that is not plain road (the junctions of one
/// crossing are one), by the indices of
/// its first and last point in `line` (not by coordinates or meters, so that it
/// still fits after the line is thinned).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteStretch {
    pub kind: StretchKind,
    pub first_point: u32,
    pub last_point: u32,
    /// For a roundabout, the exit taken (1 is the first after the entry); 0
    /// (left out) when not known.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exit: u8,
    /// How far the road bends over it, in radians, positive to the right. A junction
    /// has it only where the route turns there, a roundabout always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bend_rad: Option<f32>,
    /// For a roundabout, the point of the line where the route turns off it, between
    /// the other two; left out when not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_point: Option<u32>,
    /// For a line, whether it is a train and not a ferry; left out when the
    /// route data does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub train: Option<bool>,
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// The CabPilot route, sent when it changes (and after `hello`), not at 20 Hz:
/// its line is long. Progress along it rides in every snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteUpdate {
    /// Grows with every change; progress carries the revision it belongs to.
    pub revision: u64,
    pub status: RouteStatus,
    /// The mode routes are looked for in, also while there is none.
    pub mode: NavigationMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<Destination>,
    /// The route as `x0, z0, x1, z1, ...` in world meters; empty unless `ready`.
    pub line: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_m: Option<f32>,
    /// How much of `length_m` is on ferry and train lines, in game meters;
    /// absent with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ferry_length_m: Option<f32>,
    /// How much of `ferry_length_m` is on trains. Absent when the route data does
    /// not say which of the two a line is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub train_length_m: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_s: Option<f32>,
    /// Where the line passes through junctions, roundabouts, lines and turns
    /// round, in order. None when the route is plain road all the way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stretches: Vec<RouteStretch>,
    /// Where the route takes one side of a split (a motorway exit, a road
    /// parting in two) or goes straight on over a crossing, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forks: Vec<RouteFork>,
    /// Where the route comes to a traffic light, by the indices of the points of
    /// `line`, in order. Only that there is one: the game does not say what it shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<u32>,
    /// The lanes to use where the route comes to a junction that not every lane
    /// leads on from, in order. None in roundabouts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<RouteLanes>,
    /// The stops still to make before the destination, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vias: Vec<RouteVia>,
    /// The trip this route is a part of; absent unless `ready`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trip: Option<Trip>,
}

/// The way to a destination from where it began, over all the routes there.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trip {
    /// What had been driven of it when this route began, in game meters as `length_m`.
    pub done_m: f32,
}

/// How many stops a route may make before its destination.
pub const MAX_VIAS: usize = 3;

/// A stop on the way to the destination, in world meters (x east, z south).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteVia {
    /// What to remove it by; never used again for another stop.
    pub id: u32,
    pub x: f64,
    pub z: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What the driver does there, when the device said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<StopKind>,
    /// The index of the point of `line` where the route reaches it; absent
    /// while there is no line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<u32>,
}

/// The way to take where the road parts or crosses another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForkSide {
    Left,
    Right,
    /// Straight on over a crossing.
    Straight,
}

/// A split of the road or a crossing gone straight over, by the index of the
/// point of `line` where it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteFork {
    pub point: u32,
    pub side: ForkSide,
    /// The route leaves a motorway or another large road there, which goes on
    /// without it. Left out when not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exit: bool,
}

/// A direction a lane leads in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaneWay {
    SharpLeft,
    Left,
    SlightLeft,
    Through,
    SlightRight,
    Right,
    SharpRight,
    UTurn,
}

/// One lane into a junction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteLane {
    /// Where it leads, from left to right; empty when nowhere.
    pub ways: Vec<LaneWay>,
    /// Whether the route goes on from it; left out when it does not.
    #[serde(default, rename = "use", skip_serializing_if = "is_false")]
    pub used: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// The lanes into a junction, by the index of the point of `line` where it begins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteLanes {
    pub point: u32,
    /// From left to right as the driver sees them, 2 to 8.
    pub lanes: Vec<RouteLane>,
}

impl RouteUpdate {
    /// No route, at `revision`.
    pub fn idle(revision: u64) -> Self {
        Self {
            revision,
            status: RouteStatus::Idle,
            mode: NavigationMode::default(),
            destination: None,
            line: Vec::new(),
            length_m: None,
            ferry_length_m: None,
            train_length_m: None,
            time_s: None,
            stretches: Vec::new(),
            forks: Vec::new(),
            lights: Vec::new(),
            lanes: Vec::new(),
            vias: Vec::new(),
            trip: None,
        }
    }
}

/// What the driver is to do next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnKind {
    Left,
    Right,
    SlightLeft,
    SlightRight,
    SharpLeft,
    SharpRight,
    UTurn,
    /// Which exit to take is said beside it.
    Roundabout,
    /// Board a ferry.
    Ferry,
    Train,
    /// Board one of the two, where the route data does not say which.
    Crossing,
    /// Take the left side where the road parts.
    KeepLeft,
    KeepRight,
    /// Leave a motorway or another large road by an exit on the left.
    ExitLeft,
    ExitRight,
    /// Go straight on over a crossing.
    Straight,
    /// The end of the route, or the next stop on the way.
    Arrive,
}

/// The turn that follows another one closely.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextTurn {
    pub turn: TurnKind,
    /// For a roundabout, the exit to take; 0 (left out) when not known.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exit: u8,
}

/// The part of the road some lanes are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LaneSide {
    Left,
    Middle,
    Right,
}

/// Which lanes to use, as far as it can be said in a few words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaneChoice {
    pub side: LaneSide,
    pub count: u8,
}

/// One announcement, as what it says and not as words: those are the device's,
/// in its own language and units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cue {
    /// A later announcement has a greater number. It starts over with the server.
    pub sequence: u64,
    pub turn: TurnKind,
    /// For a roundabout, the exit to take; 0 (left out) when not known.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exit: u8,
    /// "In this many meters"; left out when the turn is said plainly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_meters: Option<u32>,
    /// The lanes to use, named in one announcement of each turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lanes: Option<LaneChoice>,
    /// What to do right after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<NextTurn>,
    /// On a roundabout, right before its exit: leave it now. Worth nothing
    /// late, so it waits for no other announcement. Left out when not.
    #[serde(default, skip_serializing_if = "is_false")]
    pub leave_now: bool,
}

/// Turn by turn: what to show and say of the CabPilot route now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Guidance {
    /// The `revision` of the [`RouteUpdate`] this is measured on.
    pub revision: u64,
    /// What comes next.
    pub turn: TurnKind,
    /// For a roundabout, the exit to take (1 is the first after the entry); 0
    /// (left out) when not known.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub exit: u8,
    /// Along the route to it, in game meters. On a roundabout to its exit; 0 from
    /// a ferry's or train's terminal until the truck is over.
    pub distance_m: f32,
    /// Along the route to the next traffic light; left out while none is near.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light_distance_m: Option<f32>,
    /// The lanes to choose from there, from left to right, once it is near.
    /// None when any will do or it is not known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<RouteLane>,
    /// Those of `lanes` to use in a few words; left out when they do not lie
    /// together at a side or in the middle, or all will do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane_choice: Option<LaneChoice>,
    /// Which of their arrows shows the way through a roundabout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow: Option<LaneWay>,
    /// What to do right after it, once it is near.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<NextTurn>,
    /// The announcements made that still hold, oldest first. They stay for more
    /// than one snapshot, as a slow device skips some, so a receiver tells a new
    /// one by its `sequence`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cues: Vec<Cue>,
}

/// Why the truck will not get to the destination of its job as it is going.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TripWarning {
    /// The time to deliver is up before it is there.
    Deadline,
    /// The driver has to sleep before it is there.
    Sleep,
    /// The fuel does not last.
    Fuel,
}

/// `PUT /api/v1/navigation/destination`: where the route should lead.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetDestination {
    pub x: f64,
    pub z: f64,
    /// What to call the place, for one picked from a search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// `POST /api/v1/navigation/via`: a stop to make before the destination, after
/// the stops already there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddVia {
    pub x: f64,
    pub z: f64,
    /// What to call the place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What the driver does there, for one picked from the nearest stops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<StopKind>,
}

/// `POST /api/v1/navigation/search`: the cities, companies, truck dealers and landmarks called `query`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlaceSearch {
    pub query: String,
}

/// How far a place is from the truck by the route CabPilot would take there, in
/// game meters on the map. What is driven and what is on ferry and train lines
/// are never added up.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Way {
    pub road_m: f32,
    /// 0 when the way takes no ferry or train.
    pub ferry_m: f32,
    /// How much of `ferry_m` is on trains. Absent when the route data does not
    /// say which of the two a line is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub train_m: Option<f32>,
    /// Seconds the whole of it takes.
    pub time_s: f32,
}

/// What a found place is, when it is not a city or a company's depot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    /// A truck dealer.
    Dealer,
    /// A sight of the game's photo album.
    Landmark,
}

/// A place a search found, in world meters (x east, z south).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundPlace {
    /// Absent for a city or a company's depot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<PlaceKind>,
    /// The company's name, the city's for a city, a dealer's brand or a landmark's name.
    pub name: String,
    /// The city a company's depot is in, or the one nearest to a dealer or landmark; absent for a city itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    pub x: f64,
    pub z: f64,
    /// Absent when the truck's place is unknown or no road leads there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way: Option<Way>,
}

/// The answer to a [`PlaceSearch`], best first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceList {
    pub places: Vec<FoundPlace>,
}

/// What a driver can ask to be led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopKind {
    /// A gas station.
    Fuel,
    /// A place to park and sleep.
    Rest,
    /// A service that repairs the truck.
    Repair,
    /// A garage the player can own. The map does not say whether they do.
    Garage,
}

/// `POST /api/v1/navigation/stops`: the stops of this kind the truck reaches
/// soonest, to choose among.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NearbyStops {
    pub kind: StopKind,
}

/// A stop of one kind, in world meters (x east, z south).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundStop {
    pub x: f64,
    pub z: f64,
    /// Seconds CabPilot's route takes to get there.
    pub time_s: f32,
    pub way: Way,
}

/// The answer to [`NearbyStops`], the quickest to reach first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StopList {
    pub stops: Vec<FoundStop>,
}

/// The answer to `POST /api/v1/navigation/checkpoints`: what was taken of the checkpoints ahead in the game's
/// newest save. With none taken the route stays as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameCheckpoints {
    /// Seconds since the game was saved: what was changed on its map after that is not known.
    pub saved_ago_s: u64,
    /// How many are led to now, the destination among them.
    pub taken: u32,
    /// How many have no road of the map near them.
    pub off_map: u32,
    /// How many were too many for one route.
    pub left_out: u32,
}

/// `POST /api/v1/navigation/locate`: where a point of the map is, in world meters (x east, z south);
/// `POST /api/v1/navigation/distance`: the [`Way`] there.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WhereIs {
    pub x: f64,
    pub z: f64,
}

/// The answer to [`WhereIs`]: the city nearest to the point and the country it is in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Whereabouts {
    pub city: String,
    /// Absent when the map does not say which country the city is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    /// Straight-line meters from the point to the city's nearest center item.
    pub distance_m: f32,
}

/// A game profile: its folder name (the name as upper-case hex) and the name the
/// player gave it. Tells a tablet which player profile is running, so it can
/// open the map that was built for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileRef {
    pub id: String,
    pub name: String,
}

/// How worn or damaged each part is, from 0 (whole) to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Damage {
    pub engine: Option<f32>,
    pub transmission: Option<f32>,
    pub cabin: Option<f32>,
    pub chassis: Option<f32>,
    pub wheels: Option<f32>,
    /// The worst part of any trailer that is coupled.
    pub trailer: Option<f32>,
    /// Of the job's load.
    pub cargo: Option<f32>,
}

/// What a [`GameEvent`] tells of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameEventKind {
    Fined,
    TollgatePaid,
    Ferry,
    Train,
    /// A cargo or car job delivered, or a bus job completed.
    JobDelivered,
}

/// Something that happened in the game. The snapshot keeps carrying the last of
/// each, so a receiver tells a new one by its `sequence`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameEvent {
    /// Counts the events of a session; a later one has a greater number.
    pub sequence: u64,
    pub kind: GameEventKind,
    /// The fine, the toll, the fare or the pay, in the game's own currency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amount: Option<i64>,
    /// What a fine is for, as the game's id (such as `speeding_camera`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offence: Option<String>,
    /// Where a ferry or train goes from, by name in the game's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Where it goes to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earned_xp: Option<u32>,
}

/// One complete telemetry state. Used by `GET /api/v1/telemetry/snapshot` and
/// by the stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySnapshot {
    pub schema_version: u32,
    pub session_id: String,
    /// Increases by one per published game frame within a session; gaps mean
    /// frames were coalesced, not lost state.
    pub sequence: u64,
    /// Server wall-clock time in milliseconds since the Unix epoch. Clients
    /// must not use it for staleness; use their own arrival time.
    pub timestamp_ms: u64,
    pub game_status: GameStatus,
    pub game: GameKind,
    /// Identity of the actual loaded map inputs, independent of package bounds or zoom.
    /// Absent when the active inputs cannot be established.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_map_id: Option<String>,
    /// The game profile that is running, when the active map is identified.
    /// Absent otherwise; never a reason to hide the gauges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileRef>,
    pub vehicle: Vehicle,
    /// `null` when the game provides no pose (menus).
    pub position: Option<Position>,
    pub navigation: Navigation,
    /// The game's clock in game minutes, for reading a job's deadline against.
    /// Absent when the game does not give it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_time_minutes: Option<u32>,
    /// The places of the player's job. Absent while the game has not said
    /// (no configuration arrived yet); present and
    /// empty when there is no job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobPlaces>,
    /// How satisfied the passengers are, from 0 to 1. Only during a coach job.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passenger_satisfaction: Option<f32>,
    /// Progress along the CabPilot route, absent without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<RouteProgress>,
    /// What to do next along it; absent without one, and while the truck is off it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidance: Option<Guidance>,
    /// What does not last to the destination of the job; left out when nothing
    /// is known to fall short.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trip_warnings: Vec<TripWarning>,
    /// Absent when the game tells of no part's wear.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damage: Option<Damage>,
    /// The last event of each kind, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<GameEvent>,
}

/// Messages the server sends over `WS /api/v1/stream`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum StreamMessage {
    /// First message after the upgrade.
    #[serde(rename = "hello", rename_all = "camelCase")]
    Hello {
        schema_version: u32,
        server_id: String,
        device_id: String,
        /// The snapshots of this server carry [`Guidance`] on a route. A
        /// server from before it does not say so, which lets a client tell
        /// "too old" from "nothing to show now".
        #[serde(default)]
        guidance: bool,
    },
    /// Latest state, at most 20 per second. Slow clients receive the newest
    /// state, never a backlog.
    #[serde(rename = "telemetry.snapshot")]
    Snapshot(Box<TelemetrySnapshot>),
    /// The CabPilot route changed (also sent right after `hello`).
    #[serde(rename = "navigation.route")]
    Route(Box<RouteUpdate>),
    /// The game connection changed (also sent right after `hello`).
    #[serde(rename = "game.status")]
    GameStatus(GameStatusReport),
    /// Whether buttons can be pressed changed (also sent right after `hello`).
    #[serde(rename = "controls.status")]
    Controls { state: ControlsState },
    /// The server is closing this stream, for example because the device was
    /// revoked. The connection closes right after.
    #[serde(rename = "bye")]
    Bye { reason: String },
}

/// Why the button box works or does not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlsState {
    /// The game takes presses.
    Ready,
    /// Switched off on the PC.
    Off,
    NoGame,
    /// The game runs with a plugin that has no buttons.
    PluginOutdated,
    /// The game does not listen now, as while it loads.
    Inactive,
}

/// What a finger does with a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonAction {
    Press,
    /// Still down. Repeated while it is; it never presses.
    Hold,
    Release,
}

/// Messages a client sends over `WS /api/v1/stream`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ClientMessage {
    /// Press, hold or release a button of the game. `button` is one of the
    /// ids in `button-box.json`.
    #[serde(rename = "controls.input")]
    Input {
        button: String,
        action: ButtonAction,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> TelemetrySnapshot {
        TelemetrySnapshot {
            schema_version: 1,
            session_id: "s1".into(),
            sequence: 4210,
            timestamp_ms: 1_797_670_000_000,
            game_status: GameStatus::Driving,
            game: GameKind::Ets2,
            source_map_id: None,
            profile: None,
            vehicle: Vehicle {
                speed_mps: Some(22.5),
                gear: Some(10),
                ..Vehicle::default()
            },
            position: Some(Position {
                x: 12480.5,
                y: 32.0,
                z: -8210.2,
                heading_rad: 0.72,
            }),
            navigation: Navigation::default(),
            game_time_minutes: None,
            job: None,
            passenger_satisfaction: None,
            route: None,
            guidance: None,
            trip_warnings: Vec::new(),
            damage: None,
            events: Vec::new(),
        }
    }

    #[test]
    fn snapshot_uses_camel_case_and_null_for_absent() {
        let json = serde_json::to_value(StreamMessage::Snapshot(Box::new(snapshot()))).unwrap();
        assert_eq!(json["type"], "telemetry.snapshot");
        assert_eq!(json["schemaVersion"], 1);
        assert_eq!(json["gameStatus"], "driving");
        assert_eq!(json["vehicle"]["speedMps"], 22.5);
        assert!(
            json["vehicle"]["engineRpm"].is_null(),
            "absent is null, not 0"
        );
        assert!(json["navigation"]["remainingDistanceM"].is_null());
        assert_eq!(json["position"]["headingRad"], 0.72);
        assert!(json.get("mapId").is_none());
    }

    #[test]
    fn stream_messages_round_trip() {
        let messages = [
            StreamMessage::Hello {
                schema_version: 1,
                server_id: "ab".into(),
                device_id: "cd".into(),
                guidance: true,
            },
            StreamMessage::Snapshot(Box::new(snapshot())),
            StreamMessage::Route(Box::new(RouteUpdate {
                revision: 3,
                status: RouteStatus::Ready,
                mode: NavigationMode::Shortest,
                destination: Some(Destination {
                    x: 10.5,
                    z: -20.0,
                    source: DestinationSource::Job,
                    label: Some("Tradeaux, Lyon".into()),
                }),
                line: vec![0.0, 0.0, 5.0, 5.0],
                length_m: Some(7.07),
                ferry_length_m: Some(0.0),
                train_length_m: None,
                time_s: Some(1.0),
                forks: Vec::new(),
                lights: Vec::new(),
                lanes: Vec::new(),
                vias: Vec::new(),
                trip: Some(Trip { done_m: 12.5 }),
                stretches: vec![
                    RouteStretch {
                        kind: StretchKind::Junction,
                        first_point: 0,
                        last_point: 1,
                        exit: 0,
                        bend_rad: Some(-1.5),
                        off_point: None,
                        train: None,
                    },
                    RouteStretch {
                        kind: StretchKind::Roundabout,
                        first_point: 1,
                        last_point: 1,
                        exit: 2,
                        bend_rad: None,
                        off_point: Some(1),
                        train: None,
                    },
                ],
            })),
            StreamMessage::GameStatus(GameStatusReport {
                status: GameStatus::Stale,
                game: GameKind::Ats,
                session_id: "s".into(),
            }),
            StreamMessage::Controls {
                state: ControlsState::PluginOutdated,
            },
            StreamMessage::Bye {
                reason: "revoked".into(),
            },
        ];
        for message in messages {
            let text = serde_json::to_string(&message).unwrap();
            assert_eq!(
                serde_json::from_str::<StreamMessage>(&text).unwrap(),
                message,
                "{text}"
            );
        }
    }

    #[test]
    fn route_and_job_stay_off_the_wire_until_there_is_one() {
        let json = serde_json::to_value(snapshot()).unwrap();
        assert!(json.get("job").is_none());
        assert!(json.get("route").is_none());
        assert!(json.get("guidance").is_none());
        assert!(json.get("tripWarnings").is_none());
        let mut with = snapshot();
        with.job = Some(JobPlaces {
            destination_city: Some("lyon".into()),
            destination_company: Some("tradeaux".into()),
            ..JobPlaces::default()
        });
        with.route = Some(RouteProgress {
            revision: 2,
            remaining_distance_m: 1200.0,
            ferry_distance_m: 300.0,
            train_distance_m: Some(100.0),
            remaining_time_s: 90.0,
            off_route_m: 1.5,
            crossing_distance_m: Some(0.0),
            crossing_time_s: Some(0.0),
            via_distance_m: Some(400.0),
            via_ferry_distance_m: Some(0.0),
            via_train_distance_m: None,
            via_time_s: Some(30.0),
            arrived: false,
        });
        let json = serde_json::to_value(&with).unwrap();
        assert_eq!(json["job"]["destinationCity"], "lyon");
        assert!(json["job"].get("sourceCity").is_none());
        assert_eq!(json["route"]["remainingDistanceM"], 1200.0);
        assert_eq!(json["route"]["ferryDistanceM"], 300.0);
        assert_eq!(json["route"]["viaDistanceM"], 400.0);
        assert_eq!(
            serde_json::from_value::<TelemetrySnapshot>(json).unwrap(),
            with
        );
    }

    #[test]
    fn a_destination_request_rejects_unknown_fields() {
        assert!(serde_json::from_str::<SetDestination>(r#"{"x":1.5,"z":-2}"#).is_ok());
        assert!(serde_json::from_str::<SetDestination>(r#"{"x":1,"z":2,"y":3}"#).is_err());
        assert!(serde_json::from_str::<SetDestination>(r#"{"x":1}"#).is_err());
    }

    #[test]
    fn a_stop_on_the_way_may_have_a_name_and_a_kind() {
        let bare: AddVia = serde_json::from_str(r#"{"x":1.5,"z":-2}"#).unwrap();
        assert_eq!((bare.label, bare.kind), (None, None));
        let full: AddVia =
            serde_json::from_str(r#"{"x":1,"z":2,"label":"Gas station","kind":"fuel"}"#).unwrap();
        assert_eq!(full.kind, Some(StopKind::Fuel));
        assert!(serde_json::from_str::<AddVia>(r#"{"x":1,"z":2,"id":3}"#).is_err());
    }

    #[test]
    fn unknown_fields_in_snapshots_are_ignored_for_forward_compatibility() {
        let mut json = serde_json::to_value(snapshot()).unwrap();
        json["somethingNew"] = serde_json::json!(true);
        json["vehicle"]["alsoNew"] = serde_json::json!(1);
        assert!(serde_json::from_value::<TelemetrySnapshot>(json).is_ok());
    }

    #[test]
    fn a_nearby_stops_answer_lists_stops_with_their_times() {
        let ask: NearbyStops = serde_json::from_str(r#"{"kind":"repair"}"#).unwrap();
        assert_eq!(ask.kind, StopKind::Repair);
        let ask: NearbyStops = serde_json::from_str(r#"{"kind":"garage"}"#).unwrap();
        assert_eq!(ask.kind, StopKind::Garage);
        assert!(serde_json::from_str::<NearbyStops>(r#"{"kind":"fuel","n":1}"#).is_err());
        let json = serde_json::json!({"stops":[{"x":1700.0,"z":5.0,"timeS":48.5,
            "way":{"roadM":3260.0,"ferryM":2650.0,"timeS":48.5}}]});
        let list: StopList = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(
            list.stops,
            vec![FoundStop {
                x: 1700.0,
                z: 5.0,
                time_s: 48.5,
                way: Way {
                    road_m: 3260.0,
                    ferry_m: 2650.0,
                    train_m: None,
                    time_s: 48.5,
                },
            }]
        );
        assert_eq!(serde_json::to_value(&list).unwrap(), json);
    }

    #[test]
    fn an_answer_about_checkpoints_counts_them() {
        let answer = GameCheckpoints {
            saved_ago_s: 75,
            taken: 4,
            off_map: 1,
            left_out: 2,
        };
        assert_eq!(
            serde_json::to_value(answer).unwrap(),
            serde_json::json!({"savedAgoS":75,"taken":4,"offMap":1,"leftOut":2})
        );
    }

    #[test]
    fn a_whereabouts_names_the_city_and_leaves_out_an_unknown_country() {
        let ask: WhereIs = serde_json::from_str(r#"{"x":10.5,"z":-3.0}"#).unwrap();
        assert_eq!((ask.x, ask.z), (10.5, -3.0));
        assert!(serde_json::from_str::<WhereIs>(r#"{"x":1,"z":2,"y":3}"#).is_err());
        let known = Whereabouts {
            city: "Lyon".into(),
            country: Some("France".into()),
            distance_m: 1200.0,
        };
        assert_eq!(
            serde_json::to_value(&known).unwrap(),
            serde_json::json!({"city":"Lyon","country":"France","distanceM":1200.0})
        );
        let bare: Whereabouts = serde_json::from_str(r#"{"city":"Lyon","distanceM":5.0}"#).unwrap();
        assert_eq!(bare.country, None);
        assert!(
            serde_json::to_value(&bare)
                .unwrap()
                .get("country")
                .is_none()
        );
    }

    #[test]
    fn secrets_and_tokens_never_print() {
        let request = PairRequest {
            secret: "super-secret-value".into(),
            device_name: "Tablet".into(),
        };
        let credential = Credential {
            device_id: "d".into(),
            token: "token-value".into(),
        };
        let printed = format!("{request:?} {credential:?}");
        assert!(!printed.contains("super-secret-value"));
        assert!(!printed.contains("token-value"));
    }

    /// The same file the Kotlin client decodes: every case must survive a read and write unchanged.
    #[test]
    fn shared_fixture_cases_round_trip_unchanged() {
        fn check<T: Serialize + for<'de> Deserialize<'de>>(name: &str, json: &serde_json::Value) {
            let value: T =
                serde_json::from_value(json.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(&serde_json::to_value(&value).unwrap(), json, "{name}");
        }
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../docs/protocol/fixtures/api-messages.json"
        ))
        .unwrap();
        let cases = fixture["cases"].as_array().unwrap();
        assert!(cases.len() >= 10);
        for case in cases {
            let (name, json) = (case["name"].as_str().unwrap(), &case["json"]);
            match case["kind"].as_str().unwrap() {
                "serverInfo" => check::<ServerInfo>(name, json),
                "credential" => check::<Credential>(name, json),
                "apiError" => check::<ApiError>(name, json),
                "gameStatus" => check::<GameStatusReport>(name, json),
                "snapshot" => check::<TelemetrySnapshot>(name, json),
                "stream" => check::<StreamMessage>(name, json),
                "setNavigationMode" => check::<SetNavigationMode>(name, json),
                "client" => check::<ClientMessage>(name, json),
                "placeList" => check::<PlaceList>(name, json),
                other => panic!("unknown fixture kind {other}"),
            }
        }
    }

    #[test]
    fn a_hello_without_guidance_is_from_a_server_that_sends_none() {
        let old = r#"{"type":"hello","schemaVersion":1,"serverId":"ab","deviceId":"cd"}"#;
        let message = serde_json::from_str::<StreamMessage>(old).unwrap();
        assert!(matches!(
            message,
            StreamMessage::Hello {
                guidance: false,
                ..
            }
        ));
    }

    #[test]
    fn pair_request_rejects_unknown_fields() {
        let text = r#"{"secret":"a","deviceName":"b","extra":1}"#;
        assert!(serde_json::from_str::<PairRequest>(text).is_err());
    }
}
