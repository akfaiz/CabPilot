//! Pure state machine that assembles one coherent frame from SDK callbacks.
//!
//! No FFI and no I/O here: the plugin shell feeds it plain values, which keeps
//! the interesting rules (absent vs zero, bad values, game state) unit-testable.

use telemetry_ipc::channels::{Channels, TRAILERS, Trailer, trailer};
use telemetry_ipc::details::{JobKind, JobText};
use telemetry_ipc::frame::{flag, game_kind, game_state, job, valid};
use telemetry_ipc::{TelemetryDetails, TelemetryFrame};

use crate::details::{self, Attr, Attribute};
use crate::tables::{Slot, TrailerField};

/// A channel the plugin subscribes to. The discriminant travels through the
/// SDK's context pointer, so the callback needs no name lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Channel {
    WorldPlacement = 1,
    Speed,
    EngineRpm,
    EngineGear,
    Steering,
    Throttle,
    Brake,
    Clutch,
    CruiseControl,
    Fuel,
    Odometer,
    NavDistance,
    NavTime,
    NavSpeedLimit,
    FuelWarning,
    FuelRange,
    RestStop,
}

impl Channel {
    pub const ALL: [Channel; 17] = [
        Channel::WorldPlacement,
        Channel::Speed,
        Channel::EngineRpm,
        Channel::EngineGear,
        Channel::Steering,
        Channel::Throttle,
        Channel::Brake,
        Channel::Clutch,
        Channel::CruiseControl,
        Channel::Fuel,
        Channel::Odometer,
        Channel::NavDistance,
        Channel::NavTime,
        Channel::NavSpeedLimit,
        Channel::FuelWarning,
        Channel::FuelRange,
        Channel::RestStop,
    ];

    pub fn from_context(value: usize) -> Option<Channel> {
        Channel::ALL
            .into_iter()
            .find(|channel| *channel as usize == value)
    }

    fn valid_bit(self) -> u64 {
        match self {
            Channel::WorldPlacement => valid::POSE,
            Channel::Speed => valid::SPEED,
            Channel::EngineRpm => valid::ENGINE_RPM,
            Channel::EngineGear => valid::ENGINE_GEAR,
            Channel::Steering => valid::STEERING,
            Channel::Throttle => valid::THROTTLE,
            Channel::Brake => valid::BRAKE,
            Channel::Clutch => valid::CLUTCH,
            Channel::CruiseControl => valid::CRUISE_CONTROL,
            Channel::Fuel => valid::FUEL,
            Channel::Odometer => valid::ODOMETER,
            Channel::NavDistance => valid::NAV_DISTANCE,
            Channel::NavTime => valid::NAV_TIME,
            Channel::NavSpeedLimit => valid::NAV_SPEED_LIMIT,
            Channel::FuelWarning => valid::FUEL_WARNING,
            Channel::FuelRange => valid::FUEL_RANGE,
            Channel::RestStop => valid::REST_STOP,
        }
    }
}

/// A decoded channel value. `None` passed to [`Collector::set_channel`] means
/// the game reported the value as unavailable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Float(f32),
    Int(i32),
    Uint(u32),
    Bool(bool),
    Placement {
        x: f64,
        y: f64,
        z: f64,
        heading: f32,
        pitch: f32,
        roll: f32,
    },
}

/// The ids the game's `job` configuration names, each absent when the game
/// leaves it out.
#[derive(Clone, Copy, Debug, Default)]
pub struct JobPlaces<'a> {
    pub destination_city: Option<&'a str>,
    pub destination_company: Option<&'a str>,
    pub source_city: Option<&'a str>,
    pub source_company: Option<&'a str>,
}

#[derive(Debug)]
pub struct Collector {
    frame: TelemetryFrame,
    details: Box<TelemetryDetails>,
    /// Gameplay events seen, which numbers them.
    events: u64,
}

impl Collector {
    pub fn new(game_id: &str, game_version: u32, telemetry_version: u32) -> Self {
        let frame = TelemetryFrame {
            game_kind: match game_id {
                "eut2" => game_kind::ETS2,
                "ats" => game_kind::ATS,
                _ => game_kind::UNKNOWN,
            },
            game_version,
            telemetry_version,
            game_state: game_state::UNKNOWN,
            ..TelemetryFrame::default()
        };
        Self {
            frame,
            details: Box::default(),
            events: 0,
        }
    }

    pub fn capabilities(registered: &[Channel]) -> u64 {
        registered
            .iter()
            .fold(0, |bits, channel| bits | channel.valid_bit())
    }

    pub fn on_frame_start(
        &mut self,
        render_us: u64,
        simulation_us: u64,
        paused_simulation_us: u64,
    ) {
        self.frame.render_time_us = render_us;
        self.frame.simulation_time_us = simulation_us;
        self.frame.paused_simulation_time_us = paused_simulation_us;
    }

    pub fn on_paused(&mut self) {
        self.frame.game_state = game_state::PAUSED;
    }

    pub fn on_started(&mut self) {
        self.frame.game_state = game_state::DRIVING;
    }

    /// Record the places of the current job, as the game names them. A name
    /// the game leaves out or that has no token (longer than 12 characters, or
    /// with a character a token cannot hold) is recorded as no place. Called
    /// with every name `None` when the player has no job.
    pub fn set_job(&mut self, places: JobPlaces<'_>) {
        let slots = &mut self.frame.job;
        slots[job::DESTINATION_CITY] = places.destination_city.map_or(0, job::token);
        slots[job::DESTINATION_COMPANY] = places.destination_company.map_or(0, job::token);
        slots[job::SOURCE_CITY] = places.source_city.map_or(0, job::token);
        slots[job::SOURCE_COMPANY] = places.source_company.map_or(0, job::token);
        self.frame.valid |= valid::JOB;
    }

    /// Record the size of the truck's tank, or that it is not known (no truck,
    /// or a value that cannot be a tank).
    pub fn set_fuel_capacity(&mut self, liters: Option<f32>) {
        match liters.filter(|liters| liters.is_finite() && *liters > 0.0) {
            Some(liters) => {
                self.frame.fuel_capacity_liters = liters;
                self.frame.valid |= valid::FUEL_CAPACITY;
            }
            None => self.frame.valid &= !valid::FUEL_CAPACITY,
        }
    }

    /// Record a channel value, or mark it absent. A value that is not finite
    /// or has the wrong shape for the channel also marks it absent, so it is
    /// never shown as a plausible zero.
    pub fn set_channel(&mut self, channel: Channel, value: Option<Value>) {
        let bit = channel.valid_bit();
        let accepted = value.is_some_and(|value| self.store(channel, value));
        if accepted {
            self.frame.valid |= bit;
        } else {
            self.frame.valid &= !bit;
        }
    }

    fn store(&mut self, channel: Channel, value: Value) -> bool {
        let frame = &mut self.frame;
        match (channel, value) {
            (
                Channel::WorldPlacement,
                Value::Placement {
                    x,
                    y,
                    z,
                    heading,
                    pitch,
                    roll,
                },
            ) => {
                if ![x, y, z].iter().all(|v| v.is_finite())
                    || ![heading, pitch, roll].iter().all(|v| v.is_finite())
                {
                    return false;
                }
                frame.position_x = x;
                frame.position_y = y;
                frame.position_z = z;
                frame.heading_turns = heading;
                frame.pitch_turns = pitch;
                frame.roll_turns = roll;
                true
            }
            (Channel::FuelWarning, Value::Bool(lit)) => {
                if lit {
                    frame.flags |= flag::FUEL_WARNING;
                } else {
                    frame.flags &= !flag::FUEL_WARNING;
                }
                true
            }
            (Channel::RestStop, Value::Int(minutes)) => {
                frame.rest_stop_minutes = minutes;
                true
            }
            (Channel::EngineGear, Value::Int(gear)) => {
                frame.engine_gear = gear;
                true
            }
            (channel, Value::Float(number)) if number.is_finite() => {
                let slot = match channel {
                    Channel::Speed => &mut frame.speed_mps,
                    Channel::EngineRpm => &mut frame.engine_rpm,
                    Channel::Steering => &mut frame.steering,
                    Channel::Throttle => &mut frame.throttle,
                    Channel::Brake => &mut frame.brake,
                    Channel::Clutch => &mut frame.clutch,
                    Channel::CruiseControl => &mut frame.cruise_control_mps,
                    Channel::Fuel => &mut frame.fuel_liters,
                    Channel::Odometer => &mut frame.odometer_km,
                    Channel::NavDistance => &mut frame.nav_distance_m,
                    Channel::NavTime => &mut frame.nav_time_s,
                    Channel::NavSpeedLimit => &mut frame.nav_speed_limit_mps,
                    Channel::FuelRange => &mut frame.fuel_range_km,
                    Channel::WorldPlacement
                    | Channel::EngineGear
                    | Channel::FuelWarning
                    | Channel::RestStop => {
                        return false;
                    }
                };
                *slot = number;
                true
            }
            _ => false,
        }
    }

    /// Record a slotted channel, or mark it absent.
    pub fn set_slot(&mut self, slot: Slot, value: Option<Value>) {
        let channels = &mut self.frame.channels;
        match slot {
            Slot::Float(slot) => channels.set_float(
                slot,
                match value {
                    Some(Value::Float(number)) => Some(number),
                    _ => None,
                },
            ),
            Slot::Int(slot) => channels.set_int(
                slot,
                match value {
                    Some(Value::Int(number)) => Some(number.cast_unsigned()),
                    Some(Value::Uint(number)) => Some(number),
                    _ => None,
                },
            ),
            Slot::Bool(slot) => channels.set_bool(
                slot,
                match value {
                    Some(Value::Bool(on)) => Some(on),
                    _ => None,
                },
            ),
        }
    }

    /// Record a value of trailer `index`, or mark it absent.
    pub fn set_trailer(&mut self, index: usize, field: TrailerField, value: Option<Value>) {
        let Some(state) = self.frame.trailers.get_mut(index) else {
            return;
        };
        let bit = match field {
            TrailerField::Connected => trailer::CONNECTED,
            TrailerField::CargoDamage => trailer::CARGO_DAMAGE,
            TrailerField::Placement => trailer::POSE,
            TrailerField::WearBody => trailer::WEAR_BODY,
            TrailerField::WearChassis => trailer::WEAR_CHASSIS,
            TrailerField::WearWheels => trailer::WEAR_WHEELS,
        };
        let accepted = value.is_some_and(|value| store_trailer(state, field, value));
        if accepted {
            state.present |= bit;
        } else {
            state.present &= !bit;
            if field == TrailerField::Connected {
                state.connected = 0;
            }
        }
    }

    /// Take a configuration the game sent. True when the details changed.
    pub fn configuration(&mut self, id: &[u8], sent: &[Attribute<'_>]) -> bool {
        if !details::configuration(&mut self.details, id, sent) {
            return false;
        }
        match id {
            b"truck" => {
                let capacity = sent
                    .iter()
                    .find(|attribute| attribute.name == c"fuel.capacity")
                    .and_then(|attribute| match attribute.value {
                        Attr::Number(liters) => Some(liters as f32),
                        Attr::Text(_) => None,
                    });
                self.set_fuel_capacity(capacity);
            }
            b"job" => {
                let record = self.details.jobs[JobKind::Cargo as usize];
                self.set_job(JobPlaces {
                    destination_city: record.text(JobText::DestinationCityId as usize),
                    destination_company: record.text(JobText::DestinationCompanyId as usize),
                    source_city: record.text(JobText::SourceCityId as usize),
                    source_company: record.text(JobText::SourceCompanyId as usize),
                });
            }
            _ => {}
        }
        true
    }

    /// Take a gameplay event. True when the details changed.
    pub fn gameplay(&mut self, id: &[u8], sent: &[Attribute<'_>]) -> bool {
        let kept = details::gameplay(&mut self.details, id, sent, self.events + 1);
        if kept {
            self.events += 1;
        }
        kept
    }

    pub fn details(&self) -> &TelemetryDetails {
        &self.details
    }

    /// The frame to publish at `frame_end`.
    pub fn frame(&self) -> &TelemetryFrame {
        &self.frame
    }

    /// A frame announcing that the publisher is going away: nothing is valid.
    pub fn cleared_frame(&self) -> TelemetryFrame {
        TelemetryFrame {
            valid: 0,
            game_state: game_state::UNKNOWN,
            channels: Channels::default(),
            trailers: [Trailer::default(); TRAILERS],
            ..self.frame
        }
    }
}

fn store_trailer(state: &mut Trailer, field: TrailerField, value: Value) -> bool {
    match (field, value) {
        (TrailerField::Connected, Value::Bool(on)) => {
            state.connected = u32::from(on);
            true
        }
        (
            TrailerField::Placement,
            Value::Placement {
                x,
                y,
                z,
                heading,
                pitch,
                roll,
            },
        ) => {
            if ![x, y, z].iter().all(|v| v.is_finite())
                || ![heading, pitch, roll].iter().all(|v| v.is_finite())
            {
                return false;
            }
            (state.position_x, state.position_y, state.position_z) = (x, y, z);
            (state.heading_turns, state.pitch_turns, state.roll_turns) = (heading, pitch, roll);
            true
        }
        (field, Value::Float(number)) if number.is_finite() => {
            let slot = match field {
                TrailerField::CargoDamage => &mut state.cargo_damage,
                TrailerField::WearBody => &mut state.wear_body,
                TrailerField::WearChassis => &mut state.wear_chassis,
                TrailerField::WearWheels => &mut state.wear_wheels,
                TrailerField::Connected | TrailerField::Placement => return false,
            };
            *slot = number;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collector() -> Collector {
        Collector::new("eut2", 22, 0x0001_0001)
    }

    #[test]
    fn identifies_the_game() {
        assert_eq!(collector().frame().game_kind, game_kind::ETS2);
        assert_eq!(
            Collector::new("ats", 8, 0x0001_0001).frame().game_kind,
            game_kind::ATS
        );
        assert_eq!(
            Collector::new("future_game", 1, 0).frame().game_kind,
            game_kind::UNKNOWN
        );
    }

    #[test]
    fn nothing_is_valid_until_a_channel_arrives() {
        assert_eq!(collector().frame().valid, 0);
    }

    #[test]
    fn a_float_channel_sets_value_and_valid_bit() {
        let mut collector = collector();
        collector.set_channel(Channel::Speed, Some(Value::Float(22.5)));
        assert_eq!(collector.frame().speed_mps, 22.5);
        assert!(collector.frame().has(valid::SPEED));
        assert!(!collector.frame().has(valid::ENGINE_RPM));
    }

    #[test]
    fn unavailable_value_clears_the_bit_instead_of_reporting_zero() {
        let mut collector = collector();
        collector.set_channel(Channel::Speed, Some(Value::Float(10.0)));
        collector.set_channel(Channel::Speed, None);
        assert!(!collector.frame().has(valid::SPEED));
    }

    #[test]
    fn non_finite_values_are_treated_as_absent() {
        let mut collector = collector();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            collector.set_channel(Channel::EngineRpm, Some(Value::Float(bad)));
            assert!(!collector.frame().has(valid::ENGINE_RPM), "{bad}");
        }
        collector.set_channel(
            Channel::WorldPlacement,
            Some(Value::Placement {
                x: f64::NAN,
                y: 0.0,
                z: 0.0,
                heading: 0.0,
                pitch: 0.0,
                roll: 0.0,
            }),
        );
        assert!(!collector.frame().has(valid::POSE));
    }

    #[test]
    fn wrong_value_shape_for_a_channel_is_rejected() {
        let mut collector = collector();
        collector.set_channel(Channel::EngineGear, Some(Value::Float(3.0)));
        assert!(!collector.frame().has(valid::ENGINE_GEAR));
        collector.set_channel(Channel::Speed, Some(Value::Int(3)));
        assert!(!collector.frame().has(valid::SPEED));
    }

    #[test]
    fn placement_fills_position_and_orientation() {
        let mut collector = collector();
        collector.set_channel(
            Channel::WorldPlacement,
            Some(Value::Placement {
                x: 12480.5,
                y: 32.0,
                z: -8210.2,
                heading: 0.75,
                pitch: -0.01,
                roll: 0.02,
            }),
        );
        let frame = collector.frame();
        assert!(frame.has(valid::POSE));
        assert_eq!(frame.position_x, 12480.5);
        assert_eq!(frame.position_z, -8210.2);
        assert_eq!(frame.heading_turns, 0.75);
    }

    #[test]
    fn negative_gear_and_speed_are_kept() {
        let mut collector = collector();
        collector.set_channel(Channel::EngineGear, Some(Value::Int(-1)));
        collector.set_channel(Channel::Speed, Some(Value::Float(-2.0)));
        assert_eq!(collector.frame().engine_gear, -1);
        assert_eq!(collector.frame().speed_mps, -2.0);
    }

    #[test]
    fn game_state_follows_events() {
        let mut collector = collector();
        assert_eq!(collector.frame().game_state, game_state::UNKNOWN);
        collector.on_started();
        assert_eq!(collector.frame().game_state, game_state::DRIVING);
        collector.on_paused();
        assert_eq!(collector.frame().game_state, game_state::PAUSED);
    }

    #[test]
    fn cleared_frame_has_nothing_valid() {
        let mut collector = collector();
        collector.set_channel(Channel::Speed, Some(Value::Float(10.0)));
        collector.on_started();
        let cleared = collector.cleared_frame();
        assert_eq!(cleared.valid, 0);
        assert_eq!(cleared.game_state, game_state::UNKNOWN);
        assert_eq!(cleared.game_kind, game_kind::ETS2);
    }

    #[test]
    fn a_job_is_kept_as_tokens_and_no_job_clears_them() {
        let mut collector = collector();
        assert!(!collector.frame().has(valid::JOB));
        collector.set_job(JobPlaces {
            destination_city: Some("lyon"),
            destination_company: Some("tradeaux"),
            source_city: Some("paris"),
            source_company: None,
        });
        let frame = collector.frame();
        assert!(frame.has(valid::JOB));
        assert_eq!(frame.job[job::DESTINATION_CITY], job::token("lyon"));
        assert_eq!(frame.job[job::DESTINATION_COMPANY], job::token("tradeaux"));
        assert_eq!(frame.job[job::SOURCE_CITY], job::token("paris"));
        assert_eq!(frame.job[job::SOURCE_COMPANY], 0);
        // The job is delivered or canceled: the game sends the configuration with nothing in it.
        collector.set_job(JobPlaces::default());
        assert!(collector.frame().has(valid::JOB), "known: there is no job");
        assert_eq!(collector.frame().job, [0; 4]);
    }

    #[test]
    fn the_fuel_warning_is_a_flag_that_counts_only_while_the_channel_reports() {
        let mut collector = collector();
        collector.set_channel(Channel::FuelWarning, Some(Value::Bool(true)));
        assert!(collector.frame().has(valid::FUEL_WARNING));
        assert_eq!(collector.frame().flags, flag::FUEL_WARNING);
        collector.set_channel(Channel::FuelWarning, Some(Value::Bool(false)));
        assert_eq!(collector.frame().flags, 0);
        collector.set_channel(Channel::FuelWarning, None);
        assert!(!collector.frame().has(valid::FUEL_WARNING));
    }

    #[test]
    fn the_time_to_the_next_rest_is_kept_as_the_game_gives_it() {
        let mut collector = collector();
        for minutes in [320, 0, -15] {
            collector.set_channel(Channel::RestStop, Some(Value::Int(minutes)));
            assert!(collector.frame().has(valid::REST_STOP));
            assert_eq!(collector.frame().rest_stop_minutes, minutes);
        }
        collector.set_channel(Channel::RestStop, None);
        assert!(!collector.frame().has(valid::REST_STOP));
    }

    #[test]
    fn a_tank_size_that_cannot_be_is_absent() {
        let mut collector = collector();
        collector.set_fuel_capacity(Some(600.0));
        assert!(collector.frame().has(valid::FUEL_CAPACITY));
        assert_eq!(collector.frame().fuel_capacity_liters, 600.0);
        for bad in [None, Some(0.0), Some(-1.0), Some(f32::NAN)] {
            collector.set_fuel_capacity(Some(600.0));
            collector.set_fuel_capacity(bad);
            assert!(!collector.frame().has(valid::FUEL_CAPACITY), "{bad:?}");
        }
    }

    #[test]
    fn slots_and_trailers_keep_only_values_of_their_shape() {
        use telemetry_ipc::channels::{Bool, Int};
        let mut collector = collector();
        collector.set_slot(Slot::Int(Int::MandatoryBreakMinutes), Some(Value::Int(-5)));
        collector.set_slot(Slot::Bool(Bool::ParkingBrake), Some(Value::Float(1.0)));
        collector.set_trailer(1, TrailerField::Connected, Some(Value::Bool(true)));
        collector.set_trailer(1, TrailerField::WearBody, Some(Value::Float(0.25)));
        collector.set_trailer(TRAILERS, TrailerField::Connected, Some(Value::Bool(true)));
        let frame = collector.frame();
        assert_eq!(frame.channels.signed(Int::MandatoryBreakMinutes), Some(-5));
        assert_eq!(frame.channels.bool(Bool::ParkingBrake), None);
        assert_eq!(frame.trailers[1].connected, 1);
        assert_eq!(frame.trailers[1].wear_body, 0.25);

        collector.set_trailer(1, TrailerField::Connected, None);
        assert_eq!(collector.frame().trailers[1].connected, 0);
        let cleared = collector.cleared_frame();
        assert_eq!(cleared.channels, Channels::default());
        assert_eq!(cleared.trailers[1], Trailer::default());
    }

    #[test]
    fn capabilities_combine_registered_channels() {
        let bits = Collector::capabilities(&[Channel::Speed, Channel::WorldPlacement]);
        assert_eq!(bits, valid::SPEED | valid::POSE);
    }

    #[test]
    fn context_round_trips_every_channel() {
        for channel in Channel::ALL {
            assert_eq!(Channel::from_context(channel as usize), Some(channel));
        }
        assert_eq!(Channel::from_context(0), None);
        assert_eq!(Channel::from_context(999), None);
    }
}
