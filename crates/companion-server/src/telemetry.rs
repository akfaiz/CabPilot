//! From shared-memory frames to wire snapshots.
//!
//! * [`snapshot_from_frame`] is the one normalizer: SDK units to the public
//!   contract, absent channels to `null`, negative zero to zero.
//! * [`TelemetryHub`] holds the latest snapshot for any number of readers. A
//!   slow reader sees the newest state, never a backlog.
//! * [`spawn_source`] polls the region at 20 Hz on its own thread, notices a
//!   restarted game (new generation) and a silent one (staleness is judged on
//!   this process's clock from the arrival of new sequence numbers, never from
//!   timestamps written by the game).

use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cabpilot_protocol::SCHEMA_VERSION;
use cabpilot_protocol::messages::{
    CoachJob, CoachStop, Damage, GameEvent, GameEventKind, GameKind, GameStatus, GameStatusReport,
    JobPlaces, Navigation, Position, TelemetrySnapshot, Vehicle,
};
use telemetry_ipc::channels::{Bool, Float, Int, trailer};
use telemetry_ipc::details::{
    EventKind, EventNumber, EventText, JobKind, JobNumber, JobRecord, JobText, STAGES, StageNumber,
    StageText, TelemetryDetails, TruckNumber, TruckText,
};
use telemetry_ipc::frame::{flag, game_kind, game_state, job, valid};
use telemetry_ipc::region::RegionBacking;
use telemetry_ipc::{FrameReader, TelemetryFrame};
use tokio::sync::watch;

use crate::util::now_ms;

/// Whether frames are still arriving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Fresh,
    Stale,
}

fn finite(value: f32) -> Option<f32> {
    // `-0.0` compares equal to `0.0`, so this turns negative zero into zero.
    value
        .is_finite()
        .then_some(if value == 0.0 { 0.0 } else { value })
}

fn channel(frame: &TelemetryFrame, bit: u64, value: f32) -> Option<f32> {
    if frame.has(bit) { finite(value) } else { None }
}

/// The wear of the truck's parts, the worst of the coupled trailers' and the load's damage.
fn damage(frame: &TelemetryFrame) -> Option<Damage> {
    let share = |value: f32| finite(value).map(|value| value.clamp(0.0, 1.0));
    let part = |slot: Float| frame.channels.float(slot).and_then(share);
    let trailer = frame
        .trailers
        .iter()
        .filter(|t| t.present & trailer::CONNECTED != 0 && t.connected != 0)
        .flat_map(|t| {
            [
                (trailer::WEAR_BODY, t.wear_body),
                (trailer::WEAR_CHASSIS, t.wear_chassis),
                (trailer::WEAR_WHEELS, t.wear_wheels),
            ]
            .into_iter()
            .filter(|(bit, _)| t.present & bit != 0)
            .filter_map(|(_, value)| share(value))
        })
        .reduce(f32::max);
    let damage = Damage {
        engine: part(Float::WearEngine),
        transmission: part(Float::WearTransmission),
        cabin: part(Float::WearCabin),
        chassis: part(Float::WearChassis),
        wheels: part(Float::WearWheels),
        trailer,
        cargo: part(Float::CargoDamage),
    };
    (damage != Damage::default()).then_some(damage)
}

/// Whether the truck pulls a trailer; `None` when the game says it of none.
fn trailer_connected(frame: &TelemetryFrame) -> Option<bool> {
    frame
        .trailers
        .iter()
        .filter(|t| t.present & trailer::CONNECTED != 0)
        .map(|t| t.connected != 0)
        .reduce(|one, other| one || other)
}

/// The SDK tells pressures in pounds per square inch.
fn kpa(psi: f32) -> f32 {
    psi * 6.894_757
}

/// Convert one frame. `sequence` is the publisher's frame counter.
pub fn snapshot_from_frame(
    frame: &TelemetryFrame,
    session_id: &str,
    sequence: u64,
    now_ms: u64,
    link: Link,
) -> TelemetrySnapshot {
    let game_status = match (link, frame.game_state) {
        (Link::Stale, _) => GameStatus::Stale,
        (Link::Fresh, game_state::DRIVING) => GameStatus::Driving,
        (Link::Fresh, game_state::PAUSED) => GameStatus::Paused,
        (Link::Fresh, _) => GameStatus::Unknown,
    };
    let game = match frame.game_kind {
        game_kind::ETS2 => GameKind::Ets2,
        game_kind::ATS => GameKind::Ats,
        _ => GameKind::Unknown,
    };

    let position = frame
        .has(valid::POSE)
        .then(|| {
            let (x, y, z) = (frame.position_x, frame.position_y, frame.position_z);
            let turns = f64::from(frame.heading_turns);
            (x.is_finite() && y.is_finite() && z.is_finite() && turns.is_finite()).then(|| {
                Position {
                    x,
                    y,
                    z,
                    // Turns counterclockwise from north to radians in [0, 2pi). Same convention, new unit.
                    heading_rad: (turns * TAU).rem_euclid(TAU),
                }
            })
        })
        .flatten();

    TelemetrySnapshot {
        schema_version: SCHEMA_VERSION,
        session_id: session_id.to_owned(),
        sequence,
        timestamp_ms: now_ms,
        game_status,
        game,
        source_map_id: None,
        profile: None,
        vehicle: Vehicle {
            // From the truck's configuration, as the tanks' terms below: the source adds it.
            electric: None,
            speed_mps: channel(frame, valid::SPEED, frame.speed_mps),
            engine_rpm: channel(frame, valid::ENGINE_RPM, frame.engine_rpm),
            gear: frame.has(valid::ENGINE_GEAR).then_some(frame.engine_gear),
            fuel_liters: channel(frame, valid::FUEL, frame.fuel_liters),
            fuel_capacity_liters: channel(frame, valid::FUEL_CAPACITY, frame.fuel_capacity_liters),
            fuel_range_km: channel(frame, valid::FUEL_RANGE, frame.fuel_range_km),
            fuel_warning: frame
                .has(valid::FUEL_WARNING)
                .then_some(frame.flags & flag::FUEL_WARNING != 0),
            fuel_consumption_liters_per_km: frame.channels.float(Float::FuelConsumptionLitersPerKm),
            // From the truck's configuration: the source adds it.
            fuel_warning_factor: None,
            adblue_liters: frame.channels.float(Float::AdblueLiters),
            adblue_capacity_liters: None,
            adblue_warning: frame.channels.bool(Bool::AdblueWarning),
            adblue_consumption_liters_per_km: frame
                .channels
                .float(Float::AdblueConsumptionLitersPerKm),
            parking_brake: frame.channels.bool(Bool::ParkingBrake),
            air_pressure_warning: frame.channels.bool(Bool::AirPressureWarning),
            air_pressure_emergency: frame.channels.bool(Bool::AirPressureEmergency),
            oil_pressure_warning: frame.channels.bool(Bool::OilPressureWarning),
            water_temperature_warning: frame.channels.bool(Bool::WaterTemperatureWarning),
            battery_voltage_warning: frame.channels.bool(Bool::BatteryVoltageWarning),
            water_temperature_c: frame.channels.float(Float::WaterTemperatureC),
            // The levels the game warns at are in the truck's configuration: the source adds them.
            water_temperature_warning_c: None,
            air_pressure_kpa: frame.channels.float(Float::AirPressurePsi).map(kpa),
            air_pressure_warning_kpa: None,
            oil_pressure_kpa: frame.channels.float(Float::OilPressurePsi).map(kpa),
            oil_pressure_warning_kpa: None,
            battery_volts: frame.channels.float(Float::BatteryVolts),
            battery_warning_volts: None,
            left_blinker: frame.channels.bool(Bool::LeftBlinker),
            right_blinker: frame.channels.bool(Bool::RightBlinker),
            hazard_lights: frame.channels.bool(Bool::Hazard),
            left_blinker_lit: frame.channels.bool(Bool::LeftBlinkerLight),
            right_blinker_lit: frame.channels.bool(Bool::RightBlinkerLight),
            high_beam: frame.channels.bool(Bool::HighBeam),
            parking_lights: frame.channels.bool(Bool::ParkingLights),
            low_beam: frame.channels.bool(Bool::LowBeam),
            beacon: frame.channels.bool(Bool::Beacon),
            differential_lock: frame.channels.bool(Bool::DifferentialLock),
            lift_axle_indicator: frame.channels.bool(Bool::LiftAxleIndicator),
            lift_axle: frame.channels.bool(Bool::LiftAxle),
            trailer_lift_axle: frame.channels.bool(Bool::TrailerLiftAxle),
            trailer_connected: trailer_connected(frame),
            engine_on: frame.channels.bool(Bool::EngineOn),
            wipers: frame.channels.bool(Bool::Wipers),
            engine_brake: frame.channels.bool(Bool::EngineBrake),
            retarder_level: frame.channels.int(Int::RetarderLevel),
            rest_stop_minutes: frame
                .has(valid::REST_STOP)
                .then_some(frame.rest_stop_minutes),
            mandatory_break_minutes: frame.channels.signed(Int::MandatoryBreakMinutes),
            odometer_km: channel(frame, valid::ODOMETER, frame.odometer_km),
            cruise_control_mps: channel(frame, valid::CRUISE_CONTROL, frame.cruise_control_mps),
        },
        position,
        navigation: Navigation {
            remaining_distance_m: channel(frame, valid::NAV_DISTANCE, frame.nav_distance_m),
            remaining_time_s: channel(frame, valid::NAV_TIME, frame.nav_time_s),
            speed_limit_mps: channel(frame, valid::NAV_SPEED_LIMIT, frame.nav_speed_limit_mps),
        },
        game_time_minutes: frame.channels.int(Int::GameTimeMinutes),
        job: frame.has(valid::JOB).then(|| JobPlaces {
            destination_city: job::text(frame.job[job::DESTINATION_CITY]),
            destination_company: job::text(frame.job[job::DESTINATION_COMPANY]),
            source_city: job::text(frame.job[job::SOURCE_CITY]),
            source_company: job::text(frame.job[job::SOURCE_COMPANY]),
            // The rest is not in the frame: the source adds it from the job's configuration.
            ..JobPlaces::default()
        }),
        passenger_satisfaction: frame
            .channels
            .float(Float::BusSatisfaction)
            .and_then(finite)
            .map(|share| share.clamp(0.0, 1.0)),
        route: None,
        guidance: None,
        trip_warnings: Vec::new(),
        damage: damage(frame),
        events: Vec::new(),
    }
}

/// The state before any frame, and after the game connection is lost.
pub fn disconnected_snapshot(now_ms: u64) -> TelemetrySnapshot {
    TelemetrySnapshot {
        schema_version: SCHEMA_VERSION,
        session_id: "none".to_owned(),
        sequence: 0,
        timestamp_ms: now_ms,
        game_status: GameStatus::Disconnected,
        game: GameKind::Unknown,
        source_map_id: None,
        profile: None,
        vehicle: Vehicle::default(),
        position: None,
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

pub fn status_report(snapshot: &TelemetrySnapshot) -> GameStatusReport {
    GameStatusReport {
        status: snapshot.game_status,
        game: snapshot.game,
        session_id: snapshot.session_id.clone(),
    }
}

/// What the game calls the places of the current cargo or car job, in its own
/// language, each beside the id it belongs to. A snapshot carries only ids, so a
/// name is used only for the id it came with: a late or old one labels nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JobNames {
    /// Of the destination and of the source.
    cities: [Option<(String, String)>; 2],
    companies: [Option<(String, String)>; 2],
}

impl JobNames {
    pub fn from_details(details: &TelemetryDetails) -> Self {
        let cargo = &details.jobs[JobKind::Cargo as usize];
        // The cargo job wins, as in the snapshot.
        let job = if places_of(cargo).has_destination() {
            cargo
        } else {
            &details.jobs[JobKind::Car as usize]
        };
        let pair = |id: JobText, name: JobText| {
            Some((
                job.text(id as usize)?.to_owned(),
                job.text(name as usize)?.to_owned(),
            ))
        };
        Self {
            cities: [
                pair(JobText::DestinationCityId, JobText::DestinationCity),
                pair(JobText::SourceCityId, JobText::SourceCity),
            ],
            companies: [
                pair(JobText::DestinationCompanyId, JobText::DestinationCompany),
                pair(JobText::SourceCompanyId, JobText::SourceCompany),
            ],
        }
    }

    pub fn city(&self, id: &str) -> Option<&str> {
        Self::named(&self.cities, id)
    }

    pub fn company(&self, id: &str) -> Option<&str> {
        Self::named(&self.companies, id)
    }

    fn named<'a>(pairs: &'a [Option<(String, String)>], id: &str) -> Option<&'a str> {
        pairs
            .iter()
            .flatten()
            .find(|(known, _)| known == id)
            .map(|(_, name)| name.as_str())
    }
}

/// The places a job's configuration names, by the game's ids.
fn places_of(job: &JobRecord) -> JobPlaces {
    let id = |slot: JobText| job.text(slot as usize).map(str::to_owned);
    JobPlaces {
        destination_city: id(JobText::DestinationCityId),
        destination_company: id(JobText::DestinationCompanyId),
        source_city: id(JobText::SourceCityId),
        source_company: id(JobText::SourceCompanyId),
        ..JobPlaces::default()
    }
}

/// The car delivery job as a snapshot carries it. `None` when there is none.
///
/// The frame names the places of a cargo job only, so these are all from the
/// configuration.
fn car_job(details: &TelemetryDetails) -> Option<JobPlaces> {
    let job = &details.jobs[JobKind::Car as usize];
    let mut places = places_of(job);
    if !places.has_destination() {
        return None;
    }
    if let Some(terms) = JobTerms::of(job) {
        terms.fill(&mut places);
    }
    Some(places)
}

/// What the game's job configuration says of the current job and the frame
/// does not, beside the id of the city it goes to: it is used only for that city.
#[derive(Clone, Debug, PartialEq, Eq)]
struct JobTerms {
    city: String,
    delivery_time_minutes: Option<u32>,
    cargo_loaded: Option<bool>,
    cargo: Option<String>,
    cargo_mass_kg: Option<u32>,
    income: Option<u64>,
    planned_distance_km: Option<u32>,
    destination_city_name: Option<String>,
    destination_company_name: Option<String>,
    source_city_name: Option<String>,
    source_company_name: Option<String>,
}

impl JobTerms {
    /// Of the cargo job, which is the one a frame names.
    fn from_details(details: &TelemetryDetails) -> Option<Self> {
        Self::of(&details.jobs[JobKind::Cargo as usize])
    }

    fn of(job: &JobRecord) -> Option<Self> {
        let text = |slot: JobText| job.text(slot as usize).map(str::to_owned);
        // 0 and below is how a figure the job does not have reads.
        let whole = |slot: JobNumber| {
            job.number(slot as usize)
                .filter(|value| (1.0..=f64::from(u32::MAX)).contains(value))
                .map(|value| value.round() as u32)
        };
        Some(Self {
            city: job.text(JobText::DestinationCityId as usize)?.to_owned(),
            // A job without a deadline reads 0, an external contract the largest number.
            delivery_time_minutes: whole(JobNumber::DeliveryTimeMinutes)
                .filter(|&minutes| minutes != u32::MAX),
            cargo_loaded: job
                .number(JobNumber::CargoLoaded as usize)
                .map(|loaded| loaded != 0.0),
            cargo: text(JobText::Cargo),
            cargo_mass_kg: whole(JobNumber::CargoMassKg),
            income: job
                .number(JobNumber::Income as usize)
                .filter(|value| *value >= 1.0)
                .map(|value| value as u64),
            planned_distance_km: whole(JobNumber::PlannedDistanceKm),
            destination_city_name: text(JobText::DestinationCity),
            destination_company_name: text(JobText::DestinationCompany),
            source_city_name: text(JobText::SourceCity),
            source_company_name: text(JobText::SourceCompany),
        })
    }

    fn add_to(&self, snapshot: &mut TelemetrySnapshot) {
        if let Some(job) = &mut snapshot.job
            && job.destination_city.as_deref() == Some(self.city.as_str())
        {
            self.fill(job);
        }
    }

    fn fill(&self, job: &mut JobPlaces) {
        job.delivery_time_minutes = self.delivery_time_minutes;
        job.cargo_loaded = self.cargo_loaded;
        job.cargo.clone_from(&self.cargo);
        job.cargo_mass_kg = self.cargo_mass_kg;
        job.income = self.income;
        job.planned_distance_km = self.planned_distance_km;
        job.destination_city_name
            .clone_from(&self.destination_city_name);
        job.destination_company_name
            .clone_from(&self.destination_company_name);
        job.source_city_name.clone_from(&self.source_city_name);
        job.source_company_name
            .clone_from(&self.source_company_name);
    }
}

/// Whether the trailer of the cargo job has been picked up. The game calls a company's
/// trailer loaded while it still stands in the source's yard, so until a trailer has been
/// coupled the job counts as not loaded. Once it has, leaving the trailer somewhere on the
/// way changes nothing.
#[derive(Default)]
struct Pickup {
    /// The places of the job whose trailer has been coupled.
    coupled: Option<[Option<String>; 4]>,
}

impl Pickup {
    fn add_to(&mut self, snapshot: &mut TelemetrySnapshot) {
        // A lost connection says nothing of the job.
        if snapshot.game_status == GameStatus::Disconnected {
            return;
        }
        let connected = snapshot.vehicle.trailer_connected;
        let Some(job) = snapshot.job.as_mut().filter(|job| job.has_destination()) else {
            self.coupled = None;
            return;
        };
        let places = [
            job.source_city.clone(),
            job.source_company.clone(),
            job.destination_city.clone(),
            job.destination_company.clone(),
        ];
        match connected {
            Some(true) => self.coupled = Some(places),
            Some(false) if self.coupled.as_ref() != Some(&places) => {
                job.cargo_loaded = Some(false);
            }
            _ => {}
        }
    }
}

/// The game's word for a coach stop that is a city's.
pub(crate) const CITY_STOP: &str = "city";

/// The coach job as a snapshot carries it: its stops, and in the fields of any
/// other job the stage being driven. `None` when there is none.
///
/// The game tells of a coach job by its stages, each from one stop to the next.
fn coach_job(details: &TelemetryDetails) -> Option<JobPlaces> {
    let job = &details.jobs[JobKind::Bus as usize];
    // 0 is how a figure there is none of reads.
    let whole = |value: Option<f64>| {
        value
            .filter(|value| (1.0..=f64::from(u32::MAX)).contains(value))
            .map(|value| value.round() as u32)
    };
    let count = whole(job.number(JobNumber::BusStages as usize))? as usize;
    // More than are kept is cut short.
    let stages = &details.stages[..count.min(STAGES)];
    let stage = job
        .number(JobNumber::BusStage as usize)
        .map_or(0, |stage| stage.max(0.0) as usize)
        .min(stages.len() - 1);

    let figure = |stage: usize, slot: StageNumber| whole(stages[stage].number(slot as usize));

    let mut stops = vec![CoachStop::default(); stages.len() + 1];
    for (i, record) in stages.iter().enumerate() {
        let text = |slot: StageText| record.text(slot as usize).map(str::to_owned);
        let number = |slot: StageNumber| figure(i, slot);
        if i == 0 {
            stops[0].kind = text(StageText::SourceType);
            stops[0].id = text(StageText::SourceId);
            stops[0].name = text(StageText::SourceName);
        }
        stops[i].departure_planned_minutes = number(StageNumber::DeparturePlannedMinutes);
        stops[i].boarding = number(StageNumber::EnteringPassengers);
        stops[i + 1] = CoachStop {
            kind: text(StageText::DestinationType),
            id: text(StageText::DestinationId),
            name: text(StageText::DestinationName),
            arrived_minutes: number(StageNumber::ArrivalActualMinutes),
            leaving: number(StageNumber::LeavingPassengers),
            ..CoachStop::default()
        };
    }
    // Only the first stop has to be driven to before a stage can begin: the coach
    // is at every other one already.
    let on_board = stage > 0 || figure(0, StageNumber::DepartureActualMinutes).is_some();
    let city = |stop: &CoachStop| {
        stop.id
            .clone()
            .filter(|_| stop.kind.as_deref() == Some(CITY_STOP))
    };
    let (from, to) = (&stops[stage], &stops[stage + 1]);
    Some(JobPlaces {
        source_city: city(from),
        source_city_name: from.name.clone(),
        destination_city: city(to),
        destination_city_name: to.name.clone(),
        delivery_time_minutes: figure(stage, StageNumber::ArrivalPlannedMinutes),
        cargo_loaded: Some(on_board),
        income: job
            .number(JobNumber::Income as usize)
            .filter(|value| *value >= 1.0)
            .map(|value| value as u64),
        planned_distance_km: whole(job.number(JobNumber::PlannedDistanceKm as usize)),
        coach: Some(CoachJob {
            next: if on_board { stage as u32 + 1 } else { 0 },
            stops,
        }),
        ..JobPlaces::default()
    })
}

/// The trucks of both games whose engine is electric (`type: electric` in its definition),
/// by the id the game gives a truck. The SDK does not say what a truck runs on, and
/// a truck of a mod is not known here.
const ELECTRIC_TRUCKS: [&str; 4] = [
    "vehicle.daf.xf_electric",
    "vehicle.renault.etech_t",
    "vehicle.scania.s_2024e",
    "vehicle.volvo.vnr_e",
];

/// The coaches and cars the player can drive, by id as above. The SDK gives the type of no vehicle.
/// ASSUMPTION: the ids are those of the definitions; none was seen in the running game.
const COACHES: [&str; 3] = [
    "vehicle.man.lions_24",
    "vehicle.scania.touring_23",
    "vehicle.volvo.9700_23",
];
const CARS: [&str; 8] = [
    "vehicle.dodge.challengr_23",
    "vehicle.dodge.charger_70",
    "vehicle.dodge.vipergts_02",
    "vehicle.ford.bronco_24",
    "vehicle.ford.f150_23",
    "vehicle.ford.mustang_67",
    "vehicle.ford.victoria_06",
    "vehicle.ram.1500_25",
];

/// What the player drives. One of a mod is known only by the job it is on, and is a truck without one that
/// tells otherwise.
pub fn vehicle_of(details: &TelemetryDetails) -> map_route::Vehicle {
    use map_route::Vehicle;

    let id = details.truck.text(TruckText::Id as usize);
    let cargo = places_of(&details.jobs[JobKind::Cargo as usize]).has_destination();
    if id.is_some_and(|id| COACHES.contains(&id)) {
        Vehicle::Coach
    } else if id.is_some_and(|id| CARS.contains(&id)) {
        Vehicle::Car
    } else if cargo {
        Vehicle::Truck
    } else if coach_job(details).is_some() {
        Vehicle::Coach
    } else if car_job(details).is_some() {
        Vehicle::Car
    } else {
        Vehicle::Truck
    }
}

/// What the truck's configuration says of its tanks and of when it warns, which no frame carries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TankTerms {
    electric: Option<bool>,
    fuel_warning_factor: Option<f32>,
    adblue_capacity_liters: Option<f32>,
    air_pressure_warning_kpa: Option<f32>,
    oil_pressure_warning_kpa: Option<f32>,
    water_temperature_warning_c: Option<f32>,
    battery_warning_volts: Option<f32>,
}

impl TankTerms {
    fn from_details(details: &TelemetryDetails) -> Self {
        let number = |slot: TruckNumber| {
            details
                .truck
                .number(slot as usize)
                .map(|value| value as f32)
                .filter(|value| value.is_finite() && *value > 0.0)
        };
        Self {
            electric: details
                .truck
                .text(TruckText::Id as usize)
                .map(|id| ELECTRIC_TRUCKS.contains(&id)),
            fuel_warning_factor: number(TruckNumber::FuelWarningFactor)
                .filter(|factor| *factor < 1.0),
            adblue_capacity_liters: number(TruckNumber::AdblueCapacityLiters),
            air_pressure_warning_kpa: number(TruckNumber::AirPressureWarningPsi).map(kpa),
            oil_pressure_warning_kpa: number(TruckNumber::OilPressureWarningPsi).map(kpa),
            water_temperature_warning_c: number(TruckNumber::WaterTemperatureWarningC),
            battery_warning_volts: number(TruckNumber::BatteryVoltageWarning),
        }
    }

    fn add_to(&self, snapshot: &mut TelemetrySnapshot) {
        // With no game there is no truck to say it of.
        if snapshot.game_status != GameStatus::Disconnected {
            let vehicle = &mut snapshot.vehicle;
            vehicle.electric = self.electric;
            vehicle.fuel_warning_factor = self.fuel_warning_factor;
            vehicle.adblue_capacity_liters = self.adblue_capacity_liters;
            vehicle.air_pressure_warning_kpa = self.air_pressure_warning_kpa;
            vehicle.oil_pressure_warning_kpa = self.oil_pressure_warning_kpa;
            vehicle.water_temperature_warning_c = self.water_temperature_warning_c;
            vehicle.battery_warning_volts = self.battery_warning_volts;
        }
    }
}

/// The last event of each kind a driver is told of, oldest first.
fn events_of(details: &TelemetryDetails) -> Vec<GameEvent> {
    use EventKind as Raw;
    let mut events: Vec<GameEvent> = [
        (Raw::Fined, GameEventKind::Fined, EventNumber::FineAmount),
        (
            Raw::TollgatePaid,
            GameEventKind::TollgatePaid,
            EventNumber::PayAmount,
        ),
        (Raw::Ferry, GameEventKind::Ferry, EventNumber::PayAmount),
        (Raw::Train, GameEventKind::Train, EventNumber::PayAmount),
        (
            Raw::JobDelivered,
            GameEventKind::JobDelivered,
            EventNumber::Revenue,
        ),
        (
            Raw::CarJobDelivered,
            GameEventKind::JobDelivered,
            EventNumber::Revenue,
        ),
        (
            Raw::BusJobCompleted,
            GameEventKind::JobDelivered,
            EventNumber::Revenue,
        ),
    ]
    .into_iter()
    .filter_map(|(raw, kind, amount)| {
        let record = &details.events[raw as usize];
        let number = |slot: EventNumber| record.number(slot as usize);
        let text = |slot: EventText| record.text(slot as usize).map(str::to_owned);
        Some(GameEvent {
            // A record without one is no event.
            sequence: number(EventNumber::Sequence)? as u64,
            kind,
            amount: number(amount).map(|amount| amount as i64),
            offence: text(EventText::FineOffence),
            from: text(EventText::SourceName),
            to: text(EventText::TargetName),
            earned_xp: number(EventNumber::EarnedXp)
                .filter(|xp| *xp >= 0.0)
                .map(|xp| xp as u32),
        })
    })
    .collect();
    events.sort_by_key(|event| event.sequence);
    events
}

/// Latest snapshot for every connected reader.
#[derive(Debug)]
pub struct TelemetryHub {
    sender: watch::Sender<Arc<TelemetrySnapshot>>,
}

impl TelemetryHub {
    pub fn new() -> Arc<Self> {
        let (sender, _) = watch::channel(Arc::new(disconnected_snapshot(now_ms())));
        Arc::new(Self { sender })
    }

    pub fn publish(&self, snapshot: TelemetrySnapshot) {
        self.sender.send_replace(Arc::new(snapshot));
    }

    pub fn current(&self) -> Arc<TelemetrySnapshot> {
        self.sender.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Arc<TelemetrySnapshot>> {
        self.sender.subscribe()
    }
}

/// Decides, poll by poll, what to publish. Kept free of threads and clocks so
/// it can be tested exactly.
#[derive(Debug)]
pub struct Tracker {
    stale_after: Duration,
    seen: Option<Seen>,
    link: Link,
    disconnected: bool,
}

#[derive(Debug)]
struct Seen {
    generation: u64,
    sequence: u64,
    arrived: Instant,
    frame: TelemetryFrame,
}

impl Tracker {
    pub fn new(stale_after: Duration) -> Self {
        Self {
            stale_after,
            seen: None,
            link: Link::Fresh,
            disconnected: true,
        }
    }

    fn session(generation: u64) -> String {
        format!("{generation:016x}")
    }

    /// One poll. `read` is the newest coherent frame if the region could be read.
    pub fn observe(
        &mut self,
        now: Instant,
        wall_ms: u64,
        read: Option<(u64, u64, TelemetryFrame)>,
    ) -> Option<TelemetrySnapshot> {
        if let Some((generation, sequence, frame)) = read {
            let new = self
                .seen
                .as_ref()
                .is_none_or(|seen| seen.generation != generation || seen.sequence != sequence);
            if new {
                self.seen = Some(Seen {
                    generation,
                    sequence,
                    arrived: now,
                    frame,
                });
                self.link = Link::Fresh;
                self.disconnected = false;
                return Some(snapshot_from_frame(
                    &frame,
                    &Self::session(generation),
                    sequence,
                    wall_ms,
                    Link::Fresh,
                ));
            }
        }
        let seen = self.seen.as_ref()?;
        if self.link == Link::Fresh && now.duration_since(seen.arrived) > self.stale_after {
            self.link = Link::Stale;
            return Some(snapshot_from_frame(
                &seen.frame,
                &Self::session(seen.generation),
                seen.sequence,
                wall_ms,
                Link::Stale,
            ));
        }
        None
    }

    /// Frames were seen and have stopped.
    fn is_stale(&self) -> bool {
        self.seen.is_some() && self.link == Link::Stale
    }

    /// The region could not be opened (no game has started the plugin yet, or it has exited).
    pub fn region_missing(&mut self, wall_ms: u64) -> Option<TelemetrySnapshot> {
        if self.disconnected {
            return None;
        }
        self.disconnected = true;
        self.seen = None;
        Some(disconnected_snapshot(wall_ms))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SourceConfig {
    pub poll: Duration,
    pub stale_after: Duration,
    /// How often to retry attaching while the game has not created the mapping.
    pub reopen_every: Duration,
}

impl Default for SourceConfig {
    fn default() -> Self {
        Self {
            poll: Duration::from_millis(50),
            stale_after: Duration::from_millis(cabpilot_protocol::STALE_AFTER_MS),
            reopen_every: Duration::from_secs(1),
        }
    }
}

/// Owns the polling thread; dropping it stops the thread.
#[derive(Debug)]
pub struct SourceHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for SourceHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Poll a region and publish into `hub` at `config.poll`. `open` attaches to
/// the shared memory and is retried until it succeeds.
pub fn spawn_source<B>(
    open: impl FnMut() -> Option<FrameReader<B>> + Send + 'static,
    hub: Arc<TelemetryHub>,
    config: SourceConfig,
) -> SourceHandle
where
    B: RegionBacking + Send + 'static,
{
    spawn_source_with_details(open, hub, config, |_| {})
}

/// As [`spawn_source`], also handing `on_details` the game's configurations and
/// events each time they change, before the frame read in the same poll.
pub fn spawn_source_with_details<B>(
    mut open: impl FnMut() -> Option<FrameReader<B>> + Send + 'static,
    hub: Arc<TelemetryHub>,
    config: SourceConfig,
    mut on_details: impl FnMut(&TelemetryDetails) + Send + 'static,
) -> SourceHandle
where
    B: RegionBacking + Send + 'static,
{
    let stop = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop);
    let thread = std::thread::Builder::new()
        .name("telemetry-source".into())
        .spawn(move || {
            let mut tracker = Tracker::new(config.stale_after);
            let mut reader: Option<FrameReader<B>> = None;
            let mut last_attempt: Option<Instant> = None;
            // The publisher and the revision the details were last read at: a
            // restarted game starts counting its revisions again.
            let mut details_seen: Option<(u64, u64)> = None;
            let mut terms: Option<JobTerms> = None;
            // The coach or car job, which no frame names.
            let mut other: Option<JobPlaces> = None;
            let mut tanks = TankTerms::default();
            let mut events = Vec::new();
            let mut pickup = Pickup::default();
            while !thread_stop.load(Ordering::Acquire) {
                let now = Instant::now();
                let due =
                    last_attempt.is_none_or(|at| now.duration_since(at) >= config.reopen_every);
                if due && (reader.is_none() || tracker.is_stale()) {
                    last_attempt = Some(now);
                    // Our handle alone keeps the mapping of an exited game alive, so a quiet
                    // one is let go before looking for it again.
                    drop(reader.take());
                    reader = open();
                }
                let update = match &reader {
                    Some(reader) => {
                        let read = reader.read().map(|snapshot| {
                            (snapshot.generation, snapshot.sequence, snapshot.frame)
                        });
                        if let Some((generation, ..)) = read {
                            // Another game says nothing of this one's job.
                            if details_seen.is_some_and(|(seen, _)| seen != generation) {
                                terms = None;
                                other = None;
                                tanks = TankTerms::default();
                                events = Vec::new();
                                pickup = Pickup::default();
                            }
                            let revision = reader.details_revision();
                            if revision != 0
                                && details_seen != Some((generation, revision))
                                && let Some((revision, details)) = reader.details()
                            {
                                details_seen = Some((generation, revision));
                                terms = JobTerms::from_details(&details);
                                other = coach_job(&details).or_else(|| car_job(&details));
                                tanks = TankTerms::from_details(&details);
                                events = events_of(&details);
                                on_details(&details);
                            }
                        }
                        tracker.observe(now, now_ms(), read)
                    }
                    None => tracker.region_missing(now_ms()),
                };
                if let Some(mut snapshot) = update {
                    if let Some(terms) = &terms {
                        terms.add_to(&mut snapshot);
                    }
                    // Before the other jobs, which have no trailer to pick up.
                    pickup.add_to(&mut snapshot);
                    if let Some(other) = &other
                        && snapshot.game_status != GameStatus::Disconnected
                        && !(snapshot.job.as_ref()).is_some_and(JobPlaces::has_destination)
                    {
                        snapshot.job = Some(other.clone());
                    }
                    tanks.add_to(&mut snapshot);
                    if snapshot.game_status != GameStatus::Disconnected {
                        snapshot.events.clone_from(&events);
                    }
                    hub.publish(snapshot);
                }
                std::thread::sleep(config.poll);
            }
        })
        .expect("failed to start the telemetry source thread");
    SourceHandle {
        stop,
        thread: Some(thread),
    }
}

/// Attach read-only to the plugin's shared memory.
#[cfg(any(windows, target_os = "linux"))]
pub fn open_game_mapping() -> Option<FrameReader<telemetry_ipc::mapping::NamedMapping>> {
    let mapping =
        telemetry_ipc::mapping::NamedMapping::open_read_only(telemetry_ipc::DEFAULT_MAPPING_NAME)
            .ok()?;
    FrameReader::open(mapping).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn driving_frame() -> TelemetryFrame {
        TelemetryFrame {
            valid: valid::POSE | valid::SPEED | valid::ENGINE_GEAR | valid::NAV_DISTANCE,
            game_state: game_state::DRIVING,
            game_kind: game_kind::ETS2,
            position_x: -58_000.0,
            position_y: 32.0,
            position_z: -105_000.0,
            heading_turns: 0.75,
            speed_mps: 18.5,
            engine_gear: -1,
            nav_distance_m: 0.0,
            ..TelemetryFrame::default()
        }
    }

    #[test]
    fn units_and_conventions_follow_the_contract() {
        let snapshot = snapshot_from_frame(&driving_frame(), "s", 7, 1000, Link::Fresh);
        assert_eq!(snapshot.game_status, GameStatus::Driving);
        assert_eq!(snapshot.game, GameKind::Ets2);
        let position = snapshot.position.unwrap();
        // 0.75 turns counterclockwise from north is east.
        assert!((position.heading_rad - 3.0 * core::f64::consts::FRAC_PI_2).abs() < 1e-6);
        assert_eq!(snapshot.vehicle.speed_mps, Some(18.5));
        assert_eq!(snapshot.vehicle.gear, Some(-1));
        assert_eq!(snapshot.sequence, 7);
    }

    #[test]
    fn absent_is_none_but_a_real_zero_is_kept() {
        let snapshot = snapshot_from_frame(&driving_frame(), "s", 1, 0, Link::Fresh);
        assert_eq!(
            snapshot.vehicle.engine_rpm, None,
            "no RPM channel in this frame"
        );
        assert_eq!(snapshot.vehicle.fuel_liters, None);
        assert_eq!(
            snapshot.navigation.remaining_distance_m,
            Some(0.0),
            "valid zero is a measurement"
        );
        assert_eq!(snapshot.navigation.remaining_time_s, None);
    }

    #[test]
    fn negative_zero_and_non_finite_values_are_cleaned() {
        let mut frame = driving_frame();
        frame.speed_mps = -0.0;
        frame.valid |= valid::ENGINE_RPM;
        frame.engine_rpm = f32::NAN;
        let snapshot = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh);
        assert_eq!(
            snapshot.vehicle.speed_mps.map(f32::to_bits),
            Some(0.0f32.to_bits()),
            "must be +0.0"
        );
        assert_eq!(snapshot.vehicle.engine_rpm, None);
        let text = serde_json::to_string(&snapshot).unwrap();
        assert!(text.contains("\"speedMps\":0.0,"), "{text}");
        assert!(text.contains("\"engineRpm\":null"), "{text}");
    }

    #[test]
    fn heading_is_normalized_into_a_single_turn() {
        for (turns, expected) in [
            (0.0f32, 0.0f64),
            (0.25, TAU / 4.0),
            (0.999, 0.999 * TAU),
            (1.25, TAU / 4.0),
            (-0.25, 0.75 * TAU),
        ] {
            let mut frame = driving_frame();
            frame.heading_turns = turns;
            let heading = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh)
                .position
                .unwrap()
                .heading_rad;
            assert!((0.0..TAU).contains(&heading), "{turns} -> {heading}");
            assert!(
                (heading - expected).abs() < 1e-5,
                "{turns} -> {heading}, expected {expected}"
            );
        }
    }

    #[test]
    fn job_terms_are_given_only_to_the_job_they_came_with() {
        let mut details = TelemetryDetails::default();
        assert_eq!(JobTerms::from_details(&details), None, "no job");

        let cargo = &mut details.jobs[JobKind::Cargo as usize];
        cargo.set_text(JobText::DestinationCityId as usize, "lyon");
        cargo.set_number(JobNumber::DeliveryTimeMinutes as usize, 0.0);
        let terms = JobTerms::from_details(&details).unwrap();
        assert_eq!(terms.delivery_time_minutes, None, "no deadline");
        assert_eq!(terms.cargo_loaded, None, "not said");

        let cargo = &mut details.jobs[JobKind::Cargo as usize];
        cargo.set_number(JobNumber::DeliveryTimeMinutes as usize, f64::from(u32::MAX));
        let terms = JobTerms::from_details(&details).unwrap();
        assert_eq!(terms.delivery_time_minutes, None, "external contract");

        let cargo = &mut details.jobs[JobKind::Cargo as usize];
        cargo.set_number(JobNumber::DeliveryTimeMinutes as usize, 322_575.0);
        cargo.set_number(JobNumber::CargoLoaded as usize, 0.0);
        let terms = JobTerms::from_details(&details).unwrap();
        let to = |city: &str| {
            let mut snapshot = disconnected_snapshot(0);
            snapshot.job = Some(JobPlaces {
                destination_city: Some(city.into()),
                ..JobPlaces::default()
            });
            terms.add_to(&mut snapshot);
            snapshot.job.unwrap()
        };
        assert_eq!(to("lyon").delivery_time_minutes, Some(322_575));
        assert_eq!(to("lyon").cargo_loaded, Some(false));
        assert_eq!(to("paris").delivery_time_minutes, None);
        assert_eq!(to("paris").cargo_loaded, None);
    }

    #[test]
    fn a_job_is_not_loaded_until_its_trailer_has_been_coupled() {
        let mut pickup = Pickup::default();
        let mut loaded = |city: Option<&str>, connected| {
            let mut snapshot = disconnected_snapshot(0);
            snapshot.game_status = GameStatus::Driving;
            snapshot.vehicle.trailer_connected = connected;
            snapshot.job = Some(JobPlaces {
                destination_city: city.map(str::to_owned),
                cargo_loaded: Some(true),
                ..JobPlaces::default()
            });
            pickup.add_to(&mut snapshot);
            snapshot.job.unwrap().cargo_loaded
        };
        assert_eq!(loaded(Some("lyon"), None), Some(true), "not said");
        assert_eq!(loaded(Some("lyon"), Some(false)), Some(false));
        assert_eq!(loaded(Some("lyon"), Some(true)), Some(true));
        assert_eq!(loaded(Some("lyon"), Some(false)), Some(true), "left");
        assert_eq!(loaded(Some("paris"), Some(false)), Some(false), "next");
        loaded(Some("lyon"), Some(true));
        loaded(None, Some(false));
        assert_eq!(loaded(Some("lyon"), Some(false)), Some(false), "again");
    }

    #[test]
    fn consumption_and_adblue_come_from_the_slotted_channels() {
        let mut frame = driving_frame();
        let vehicle =
            |frame: &TelemetryFrame| snapshot_from_frame(frame, "s", 1, 0, Link::Fresh).vehicle;
        assert_eq!(vehicle(&frame).fuel_consumption_liters_per_km, None);
        assert_eq!(vehicle(&frame).adblue_liters, None);
        assert_eq!(vehicle(&frame).adblue_warning, None);

        frame
            .channels
            .set_float(Float::FuelConsumptionLitersPerKm, Some(0.375));
        frame.channels.set_float(Float::AdblueLiters, Some(0.0));
        frame
            .channels
            .set_float(Float::AdblueConsumptionLitersPerKm, Some(0.03125));
        frame.channels.set_bool(Bool::AdblueWarning, Some(true));
        let seen = vehicle(&frame);
        assert_eq!(seen.fuel_consumption_liters_per_km, Some(0.375));
        assert_eq!(seen.adblue_liters, Some(0.0), "an empty tank is not absent");
        assert_eq!(seen.adblue_consumption_liters_per_km, Some(0.03125));
        assert_eq!(seen.adblue_warning, Some(true));
    }

    #[test]
    fn tank_terms_are_the_trucks_and_only_while_there_is_a_game() {
        let mut details = TelemetryDetails::default();
        assert_eq!(TankTerms::from_details(&details), TankTerms::default());

        let truck = &mut details.truck;
        truck.set_number(TruckNumber::FuelWarningFactor as usize, 0.15625);
        truck.set_number(TruckNumber::AdblueCapacityLiters as usize, 80.0);
        let tanks = TankTerms::from_details(&details);
        let mut snapshot = snapshot_from_frame(&driving_frame(), "s", 1, 0, Link::Fresh);
        tanks.add_to(&mut snapshot);
        assert_eq!(snapshot.vehicle.fuel_warning_factor, Some(0.15625));
        assert_eq!(snapshot.vehicle.adblue_capacity_liters, Some(80.0));
        let mut gone = disconnected_snapshot(0);
        tanks.add_to(&mut gone);
        assert_eq!(gone.vehicle, Vehicle::default());

        // A share of the tank cannot be the whole of it, and no tank holds nothing.
        let truck = &mut details.truck;
        truck.set_number(TruckNumber::FuelWarningFactor as usize, 1.0);
        truck.set_number(TruckNumber::AdblueCapacityLiters as usize, 0.0);
        assert_eq!(TankTerms::from_details(&details), TankTerms::default());
    }

    #[test]
    fn pressures_are_told_in_kilopascals_with_the_levels_the_truck_warns_at() {
        let mut frame = driving_frame();
        let bare = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh).vehicle;
        assert_eq!(bare.air_pressure_kpa, None);
        assert_eq!(bare.oil_pressure_kpa, None);
        assert_eq!(bare.battery_volts, None);

        frame.channels.set_float(Float::AirPressurePsi, Some(100.0));
        frame.channels.set_float(Float::OilPressurePsi, Some(0.0));
        frame.channels.set_float(Float::BatteryVolts, Some(27.5));
        let mut details = TelemetryDetails::default();
        let truck = &mut details.truck;
        truck.set_number(TruckNumber::AirPressureWarningPsi as usize, 65.0);
        truck.set_number(TruckNumber::OilPressureWarningPsi as usize, 10.0);
        truck.set_number(TruckNumber::WaterTemperatureWarningC as usize, 105.0);
        truck.set_number(TruckNumber::BatteryVoltageWarning as usize, 22.0);
        let mut snapshot = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh);
        TankTerms::from_details(&details).add_to(&mut snapshot);

        let seen = snapshot.vehicle;
        let near = |value: Option<f32>, expected: f32| (value.unwrap() - expected).abs() < 0.01;
        assert!(near(seen.air_pressure_kpa, 689.476));
        assert!(near(seen.air_pressure_warning_kpa, 448.159));
        assert!(near(seen.oil_pressure_warning_kpa, 68.948));
        assert_eq!(
            seen.oil_pressure_kpa,
            Some(0.0),
            "no pressure is not absent"
        );
        assert_eq!(seen.water_temperature_warning_c, Some(105.0));
        assert_eq!(seen.battery_volts, Some(27.5));
        assert_eq!(seen.battery_warning_volts, Some(22.0));
    }

    #[test]
    fn an_electric_truck_is_known_by_its_id() {
        let electric = |id: Option<&str>| {
            let mut details = TelemetryDetails::default();
            if let Some(id) = id {
                details.truck.set_text(TruckText::Id as usize, id);
            }
            let mut snapshot = snapshot_from_frame(&driving_frame(), "s", 1, 0, Link::Fresh);
            TankTerms::from_details(&details).add_to(&mut snapshot);
            snapshot.vehicle.electric
        };
        assert_eq!(electric(Some("vehicle.scania.s_2024e")), Some(true));
        assert_eq!(electric(Some("vehicle.volvo.vnr_e")), Some(true));
        assert_eq!(electric(Some("vehicle.scania.s_2016")), Some(false));
        assert_eq!(electric(Some("vehicle.volvo.vnr")), Some(false));
        assert_eq!(electric(None), None, "the game does not name the truck");
    }

    #[test]
    fn a_coach_and_a_car_are_known_by_their_id_and_one_of_a_mod_by_its_job() {
        use map_route::Vehicle;
        let driven = |id: &str, job: Option<JobKind>| {
            // A line has stages only when it is a coach's.
            let mut details = match job {
                Some(JobKind::Bus) => coach_line(0.0),
                _ => TelemetryDetails::default(),
            };
            details.truck.set_text(TruckText::Id as usize, id);
            if let Some(kind @ (JobKind::Cargo | JobKind::Car)) = job {
                details.jobs[kind as usize].set_text(JobText::DestinationCityId as usize, "lyon");
            }
            vehicle_of(&details)
        };
        assert_eq!(driven("vehicle.man.lions_24", None), Vehicle::Coach);
        assert_eq!(driven("vehicle.ford.mustang_67", None), Vehicle::Car);
        assert_eq!(driven("vehicle.man.tgx", None), Vehicle::Truck);
        assert_eq!(vehicle_of(&TelemetryDetails::default()), Vehicle::Truck);
        for (job, vehicle) in [
            (JobKind::Bus, Vehicle::Coach),
            (JobKind::Car, Vehicle::Car),
            (JobKind::Cargo, Vehicle::Truck),
        ] {
            assert_eq!(driven("vehicle.mod.own", Some(job)), vehicle);
        }
    }

    #[test]
    fn warnings_and_damage_are_the_trucks_the_coupled_trailers_and_the_loads() {
        let mut frame = driving_frame();
        let bare = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh);
        assert_eq!(bare.damage, None);
        assert_eq!(bare.vehicle.parking_brake, None);

        frame.channels.set_bool(Bool::ParkingBrake, Some(true));
        frame
            .channels
            .set_bool(Bool::OilPressureWarning, Some(false));
        frame.channels.set_float(Float::WearEngine, Some(0.25));
        frame.channels.set_float(Float::CargoDamage, Some(0.0));
        let coupled = &mut frame.trailers[0];
        coupled.present = trailer::CONNECTED | trailer::WEAR_BODY | trailer::WEAR_WHEELS;
        coupled.connected = 1;
        coupled.wear_body = 0.125;
        coupled.wear_wheels = 0.5;
        // Not given by the game, so not read.
        coupled.wear_chassis = 0.9;
        let parked = &mut frame.trailers[1];
        parked.present = trailer::CONNECTED | trailer::WEAR_BODY;
        parked.wear_body = 1.0;

        let seen = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh);
        assert_eq!(seen.vehicle.parking_brake, Some(true));
        assert_eq!(seen.vehicle.oil_pressure_warning, Some(false));
        assert_eq!(
            seen.damage,
            Some(Damage {
                engine: Some(0.25),
                trailer: Some(0.5),
                cargo: Some(0.0),
                ..Damage::default()
            })
        );
    }

    #[test]
    fn lights_brakes_and_coolant_are_told_each_from_its_own_channel() {
        let mut frame = driving_frame();
        let bare = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh).vehicle;
        assert_eq!(bare.left_blinker, None);
        assert_eq!(bare.retarder_level, None, "absent is not off");
        assert_eq!(bare.water_temperature_c, None);
        assert_eq!(bare.low_beam, None);

        // The left blinker between two flashes, and everything else its opposite.
        frame.channels.set_bool(Bool::LeftBlinker, Some(true));
        frame.channels.set_bool(Bool::LeftBlinkerLight, Some(false));
        frame.channels.set_bool(Bool::RightBlinker, Some(false));
        frame.channels.set_bool(Bool::RightBlinkerLight, Some(true));
        frame.channels.set_bool(Bool::Hazard, Some(false));
        frame.channels.set_bool(Bool::HighBeam, Some(true));
        frame.channels.set_bool(Bool::ParkingLights, Some(true));
        frame.channels.set_bool(Bool::LowBeam, Some(false));
        frame.channels.set_bool(Bool::Beacon, Some(true));
        frame.channels.set_bool(Bool::DifferentialLock, Some(false));
        frame.channels.set_bool(Bool::LiftAxle, Some(false));
        frame.channels.set_bool(Bool::LiftAxleIndicator, Some(true));
        frame.channels.set_bool(Bool::EngineBrake, Some(false));
        frame.channels.set_int(Int::RetarderLevel, Some(2));
        frame
            .channels
            .set_float(Float::WaterTemperatureC, Some(87.5));

        let seen = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh).vehicle;
        assert_eq!(seen.left_blinker, Some(true));
        assert_eq!(seen.left_blinker_lit, Some(false));
        assert_eq!(seen.right_blinker, Some(false));
        assert_eq!(seen.right_blinker_lit, Some(true));
        assert_eq!(seen.hazard_lights, Some(false));
        assert_eq!(seen.high_beam, Some(true));
        assert_eq!(seen.parking_lights, Some(true));
        assert_eq!(seen.low_beam, Some(false));
        assert_eq!(seen.beacon, Some(true));
        assert_eq!(seen.differential_lock, Some(false));
        assert_eq!(seen.lift_axle_indicator, Some(true));
        assert_eq!(seen.engine_brake, Some(false));
        assert_eq!(seen.retarder_level, Some(2));
        assert_eq!(seen.water_temperature_c, Some(87.5));
    }

    #[test]
    fn the_last_event_of_each_kind_is_told_oldest_first() {
        let mut details = TelemetryDetails::default();
        assert!(events_of(&details).is_empty());

        let fined = &mut details.events[EventKind::Fined as usize];
        fined.set_number(EventNumber::Sequence as usize, 3.0);
        fined.set_number(EventNumber::FineAmount as usize, 550.0);
        fined.set_text(EventText::FineOffence as usize, "speeding_camera");
        let delivered = &mut details.events[EventKind::JobDelivered as usize];
        delivered.set_number(EventNumber::Sequence as usize, 2.0);
        delivered.set_number(EventNumber::Revenue as usize, 12_400.0);
        delivered.set_number(EventNumber::EarnedXp as usize, 310.0);
        let ferry = &mut details.events[EventKind::Ferry as usize];
        ferry.set_number(EventNumber::Sequence as usize, 4.0);
        ferry.set_number(EventNumber::PayAmount as usize, 160.0);
        ferry.set_text(EventText::SourceName as usize, "Calais");
        ferry.set_text(EventText::TargetName as usize, "Dover");

        assert_eq!(
            events_of(&details),
            [
                GameEvent {
                    sequence: 2,
                    kind: GameEventKind::JobDelivered,
                    amount: Some(12_400),
                    offence: None,
                    from: None,
                    to: None,
                    earned_xp: Some(310),
                },
                GameEvent {
                    sequence: 3,
                    kind: GameEventKind::Fined,
                    amount: Some(550),
                    offence: Some("speeding_camera".into()),
                    from: None,
                    to: None,
                    earned_xp: None,
                },
                GameEvent {
                    sequence: 4,
                    kind: GameEventKind::Ferry,
                    amount: Some(160),
                    offence: None,
                    from: Some("Calais".into()),
                    to: Some("Dover".into()),
                    earned_xp: None,
                },
            ]
        );
    }

    #[test]
    fn a_jobs_particulars_come_with_it() {
        let mut details = TelemetryDetails::default();
        let cargo = &mut details.jobs[JobKind::Cargo as usize];
        cargo.set_text(JobText::DestinationCityId as usize, "lyon");
        cargo.set_text(JobText::DestinationCity as usize, "Lyon");
        cargo.set_text(JobText::Cargo as usize, "Yoghurt");
        cargo.set_number(JobNumber::CargoMassKg as usize, 18_000.0);
        cargo.set_number(JobNumber::Income as usize, 24_500.0);
        cargo.set_number(JobNumber::PlannedDistanceKm as usize, 0.0);
        let mut snapshot = disconnected_snapshot(0);
        snapshot.job = Some(JobPlaces {
            destination_city: Some("lyon".into()),
            ..JobPlaces::default()
        });
        JobTerms::from_details(&details)
            .unwrap()
            .add_to(&mut snapshot);
        let job = snapshot.job.unwrap();
        assert_eq!(job.cargo.as_deref(), Some("Yoghurt"));
        assert_eq!(job.destination_city_name.as_deref(), Some("Lyon"));
        assert_eq!(job.cargo_mass_kg, Some(18_000));
        assert_eq!(job.income, Some(24_500));
        assert_eq!(job.planned_distance_km, None, "none is not zero");
    }

    /// As ATS sends it: no load state and no mass.
    fn car_delivery() -> TelemetryDetails {
        let mut details = TelemetryDetails::default();
        let job = &mut details.jobs[JobKind::Car as usize];
        for (slot, text) in [
            (JobText::DestinationCityId, "lyon"),
            (JobText::DestinationCity, "Lyon"),
            (JobText::DestinationCompanyId, "tradeaux"),
            (JobText::DestinationCompany, "Tradeaux"),
            (JobText::SourceCityId, "lyon"),
            (JobText::SourceCompanyId, "source_co"),
            (JobText::Cargo, "Documents"),
        ] {
            job.set_text(slot as usize, text);
        }
        job.set_number(JobNumber::DeliveryTimeMinutes as usize, 197_419.0);
        job.set_number(JobNumber::Income as usize, 220.0);
        job.set_number(JobNumber::PlannedDistanceKm as usize, 40.0);
        details
    }

    #[test]
    fn a_car_job_is_told_as_a_cargo_job_is() {
        assert_eq!(car_job(&TelemetryDetails::default()), None);
        let mut details = car_delivery();
        let job = car_job(&details).unwrap();
        assert_eq!(job.destination_city.as_deref(), Some("lyon"));
        assert_eq!(job.destination_company.as_deref(), Some("tradeaux"));
        assert_eq!(job.source_company.as_deref(), Some("source_co"));
        assert_eq!(job.destination_company_name.as_deref(), Some("Tradeaux"));
        assert_eq!(job.cargo.as_deref(), Some("Documents"));
        assert_eq!(job.delivery_time_minutes, Some(197_419));
        assert_eq!((job.income, job.planned_distance_km), (Some(220), Some(40)));
        assert_eq!((job.cargo_loaded, job.cargo_mass_kg), (None, None));
        assert_eq!(job.coach, None);
        let names = JobNames::from_details(&details);
        assert_eq!(names.company("tradeaux"), Some("Tradeaux"));

        // A cargo job's names win, as its places do.
        let cargo = &mut details.jobs[JobKind::Cargo as usize];
        cargo.set_text(JobText::DestinationCityId as usize, "paris");
        cargo.set_text(JobText::DestinationCity as usize, "Paris");
        let names = JobNames::from_details(&details);
        assert_eq!(names.city("paris"), Some("Paris"));
        assert_eq!(names.company("tradeaux"), None);
    }

    #[test]
    fn the_source_tells_of_a_car_job_until_it_ends_or_there_is_a_cargo_job() {
        use telemetry_ipc::region::{FrameWriter, HeapRegion};

        let hub = TelemetryHub::new();
        let mut updates = hub.subscribe();
        let backing = Arc::new(HeapRegion::new());
        let mut writer =
            FrameWriter::initialize(Arc::clone(&backing), 11, valid::SPEED | valid::JOB);
        let opener_backing = Arc::clone(&backing);
        let _source = spawn_source(
            move || FrameReader::open(Arc::clone(&opener_backing)).ok(),
            Arc::clone(&hub),
            SourceConfig {
                poll: Duration::from_millis(5),
                ..SourceConfig::default()
            },
        );
        let city = |s: &TelemetrySnapshot| s.job.as_ref().and_then(|j| j.destination_city.clone());

        // The frame knows of no job: that is of cargo jobs only.
        let mut frame = driving_frame();
        frame.valid |= valid::JOB;
        writer.publish_details(&car_delivery());
        writer.publish(&frame, 1);
        wait_for(&mut updates, |s| city(s).as_deref() == Some("lyon"));

        frame.job[job::DESTINATION_CITY] = job::token("paris");
        writer.publish(&frame, 2);
        wait_for(&mut updates, |s| city(s).as_deref() == Some("paris"));

        frame.job = Default::default();
        writer.publish_details(&TelemetryDetails::default());
        writer.publish(&frame, 3);
        wait_for(&mut updates, |s| city(s).is_none());
    }

    /// A line of three stops, `stage` of it being driven.
    fn coach_line(stage: f64) -> TelemetryDetails {
        let mut details = TelemetryDetails::default();
        let job = &mut details.jobs[JobKind::Bus as usize];
        job.set_number(JobNumber::BusStages as usize, 2.0);
        job.set_number(JobNumber::BusStage as usize, stage);
        job.set_number(JobNumber::Income as usize, 610.0);
        job.set_number(JobNumber::PlannedDistanceKm as usize, 28.0);
        let stops = [
            ("city", "malmo", "Malmö"),
            ("city", "trelleborg", "Trelleborg"),
            ("tourist", "viewpoints.scmabodalen", "Måbødalen"),
        ];
        for (i, record) in details.stages.iter_mut().take(2).enumerate() {
            let (from, to) = (stops[i], stops[i + 1]);
            record.set_text(StageText::SourceType as usize, from.0);
            record.set_text(StageText::SourceId as usize, from.1);
            record.set_text(StageText::SourceName as usize, from.2);
            record.set_text(StageText::DestinationType as usize, to.0);
            record.set_text(StageText::DestinationId as usize, to.1);
            record.set_text(StageText::DestinationName as usize, to.2);
            let at = 330_555.0 + 100.0 * i as f64;
            record.set_number(StageNumber::DeparturePlannedMinutes as usize, at);
            record.set_number(StageNumber::ArrivalPlannedMinutes as usize, at + 45.0);
            record.set_number(StageNumber::EnteringPassengers as usize, 23.0);
            record.set_number(StageNumber::LeavingPassengers as usize, 4.0);
        }
        details
    }

    #[test]
    fn a_coach_job_is_told_by_its_stops_and_the_stage_being_driven() {
        let mut details = coach_line(0.0);
        let waiting = coach_job(&details).unwrap();
        assert_eq!(waiting.cargo_loaded, Some(false));
        assert_eq!(waiting.coach.unwrap().next, 0, "first to where it begins");

        details.stages[0].set_number(StageNumber::DepartureActualMinutes as usize, 330_556.0);
        let job = coach_job(&details).unwrap();
        assert_eq!(job.source_city.as_deref(), Some("malmo"));
        assert_eq!(job.destination_city.as_deref(), Some("trelleborg"));
        assert_eq!(job.destination_city_name.as_deref(), Some("Trelleborg"));
        assert_eq!(job.delivery_time_minutes, Some(330_600));
        assert_eq!((job.income, job.planned_distance_km), (Some(610), Some(28)));
        assert_eq!(job.cargo_loaded, Some(true));
        let coach = job.coach.unwrap();
        assert_eq!((coach.stops.len(), coach.next), (3, 1));
        let middle = &coach.stops[1];
        assert_eq!((middle.leaving, middle.boarding), (Some(4), Some(23)));
        assert_eq!(middle.departure_planned_minutes, Some(330_655));
        assert_eq!(middle.arrived_minutes, None);

        // A tourist stop is in no city; its name is still told.
        let last = coach_job(&coach_line(1.0)).unwrap();
        assert_eq!(last.destination_city, None);
        assert_eq!(last.destination_city_name.as_deref(), Some("Måbødalen"));
        assert_eq!(last.coach.unwrap().next, 2);
    }

    #[test]
    fn a_coach_job_with_impossible_stages_is_cut_to_what_is_there() {
        assert_eq!(coach_job(&TelemetryDetails::default()), None);
        let mut details = coach_line(7.0);
        assert_eq!(coach_job(&details).unwrap().coach.unwrap().next, 2);
        let job = &mut details.jobs[JobKind::Bus as usize];
        job.set_number(JobNumber::BusStages as usize, 1e9);
        let coach = coach_job(&details).unwrap().coach.unwrap();
        assert_eq!(coach.stops.len(), STAGES + 1);
        assert_eq!(coach.next, 8);
    }

    #[test]
    fn the_passengers_satisfaction_is_a_share_and_absent_without_them() {
        let mut frame = driving_frame();
        let told = |frame: &TelemetryFrame| {
            snapshot_from_frame(frame, "s", 1, 0, Link::Fresh).passenger_satisfaction
        };
        assert_eq!(told(&frame), None);
        frame.channels.set_float(Float::BusSatisfaction, Some(0.55));
        assert_eq!(told(&frame), Some(0.55));
        frame.channels.set_float(Float::BusSatisfaction, Some(1.5));
        assert_eq!(told(&frame), Some(1.0));
    }

    #[test]
    fn menus_have_no_position() {
        let frame = TelemetryFrame {
            game_state: game_state::PAUSED,
            game_kind: game_kind::ETS2,
            ..TelemetryFrame::default()
        };
        let snapshot = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh);
        assert_eq!(snapshot.game_status, GameStatus::Paused);
        assert_eq!(snapshot.position, None);
        assert_eq!(snapshot.vehicle, Vehicle::default());
    }

    #[test]
    fn a_non_finite_pose_is_dropped_whole() {
        let mut frame = driving_frame();
        frame.position_x = f64::INFINITY;
        assert_eq!(
            snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh).position,
            None
        );
    }

    #[test]
    fn real_drive_heading_fixture_agrees_with_the_wire_heading() {
        // The same rows the telemetry-replay test uses: travel direction must
        // agree with (-sin(h), -cos(h)) where h is the wire `headingRad`.
        let fixture = include_str!("../../../docs/protocol/fixtures/heading-convention.csv");
        let mut rows = 0;
        for line in fixture
            .lines()
            .filter(|l| !l.starts_with('#') && !l.starts_with("heading_turns") && !l.is_empty())
        {
            let v: Vec<f64> = line.split(',').map(|n| n.parse().unwrap()).collect();
            let mut frame = driving_frame();
            frame.heading_turns = v[0] as f32;
            let h = snapshot_from_frame(&frame, "s", 1, 0, Link::Fresh)
                .position
                .unwrap()
                .heading_rad;
            let (dx, dz) = (v[3] - v[1], v[4] - v[2]);
            let length = dx.hypot(dz);
            let cosine = (dx * -h.sin() + dz * -h.cos()) / length;
            assert!(cosine > 0.99, "row {line}: cos {cosine}");
            rows += 1;
        }
        assert!(rows >= 4);
    }

    const STALE: Duration = Duration::from_secs(1);

    #[test]
    fn tracker_publishes_new_frames_and_ignores_repeats() {
        let mut tracker = Tracker::new(STALE);
        let start = Instant::now();
        let frame = driving_frame();
        let first = tracker.observe(start, 1, Some((9, 1, frame))).unwrap();
        assert_eq!(first.session_id, "0000000000000009");
        assert!(
            tracker
                .observe(start + Duration::from_millis(50), 2, Some((9, 1, frame)))
                .is_none()
        );
        assert_eq!(
            tracker
                .observe(start + Duration::from_millis(100), 3, Some((9, 2, frame)))
                .unwrap()
                .sequence,
            2
        );
    }

    #[test]
    fn tracker_goes_stale_once_then_recovers() {
        let mut tracker = Tracker::new(STALE);
        let start = Instant::now();
        let frame = driving_frame();
        tracker.observe(start, 1, Some((9, 5, frame))).unwrap();
        assert!(
            tracker
                .observe(start + Duration::from_millis(900), 2, Some((9, 5, frame)))
                .is_none()
        );
        let stale = tracker
            .observe(start + Duration::from_millis(1100), 3, Some((9, 5, frame)))
            .unwrap();
        assert_eq!(stale.game_status, GameStatus::Stale);
        assert_eq!(stale.sequence, 5, "stale keeps the last state and sequence");
        assert!(stale.position.is_some());
        assert!(
            tracker
                .observe(start + Duration::from_millis(1200), 4, Some((9, 5, frame)))
                .is_none(),
            "only once"
        );
        let back = tracker
            .observe(start + Duration::from_millis(1300), 5, Some((9, 6, frame)))
            .unwrap();
        assert_eq!(back.game_status, GameStatus::Driving);
    }

    #[test]
    fn a_restarted_game_is_a_new_session_even_if_the_sequence_repeats() {
        let mut tracker = Tracker::new(STALE);
        let start = Instant::now();
        let frame = driving_frame();
        let old = tracker.observe(start, 1, Some((1, 1, frame))).unwrap();
        let new = tracker
            .observe(start + Duration::from_millis(50), 2, Some((2, 1, frame)))
            .unwrap();
        assert_ne!(old.session_id, new.session_id);
    }

    #[test]
    fn losing_the_region_publishes_disconnected_once() {
        let mut tracker = Tracker::new(STALE);
        assert!(
            tracker.region_missing(1).is_none(),
            "nothing to report before any frame"
        );
        tracker
            .observe(Instant::now(), 2, Some((1, 1, driving_frame())))
            .unwrap();
        let gone = tracker.region_missing(3).unwrap();
        assert_eq!(gone.game_status, GameStatus::Disconnected);
        assert_eq!(gone.session_id, "none");
        assert!(tracker.region_missing(4).is_none());
    }

    #[test]
    fn hub_always_holds_a_snapshot_and_readers_see_only_the_latest() {
        let hub = TelemetryHub::new();
        assert_eq!(hub.current().game_status, GameStatus::Disconnected);
        let mut receiver = hub.subscribe();
        for sequence in 1..=100 {
            hub.publish(snapshot_from_frame(
                &driving_frame(),
                "s",
                sequence,
                0,
                Link::Fresh,
            ));
        }
        assert!(receiver.has_changed().unwrap());
        assert_eq!(receiver.borrow_and_update().sequence, 100);
        assert!(
            !receiver.has_changed().unwrap(),
            "no backlog of the 99 earlier ones"
        );
    }

    #[test]
    fn the_source_thread_follows_a_publisher_through_restart_and_silence() {
        use telemetry_ipc::region::{FrameWriter, HeapRegion};

        let backing = Arc::new(HeapRegion::new());
        let hub = TelemetryHub::new();
        let mut updates = hub.subscribe();
        let opener_backing = Arc::clone(&backing);
        let _source = spawn_source(
            move || FrameReader::open(Arc::clone(&opener_backing)).ok(),
            Arc::clone(&hub),
            SourceConfig {
                poll: Duration::from_millis(5),
                stale_after: Duration::from_millis(120),
                reopen_every: Duration::from_millis(10),
            },
        );

        std::thread::sleep(Duration::from_millis(40));
        assert_eq!(
            hub.current().game_status,
            GameStatus::Disconnected,
            "no publisher yet"
        );

        let mut writer = FrameWriter::initialize(Arc::clone(&backing), 11, valid::SPEED);
        writer.publish(&driving_frame(), 1);
        wait_for(&mut updates, |s| {
            s.game_status == GameStatus::Driving && s.session_id == "000000000000000b"
        });
        // The game goes quiet.
        wait_for(&mut updates, |s| s.game_status == GameStatus::Stale);
        // The game restarts: same mapping, new generation.
        let mut writer = FrameWriter::initialize(Arc::clone(&backing), 12, valid::SPEED);
        writer.publish(&driving_frame(), 2);
        wait_for(&mut updates, |s| {
            s.game_status == GameStatus::Driving && s.session_id == "000000000000000c"
        });
    }

    #[test]
    fn details_are_handed_over_when_they_change() {
        use std::sync::mpsc;
        use telemetry_ipc::region::{FrameWriter, HeapRegion};

        let named = |city: &str| {
            let mut details = TelemetryDetails::default();
            let job = &mut details.jobs[JobKind::Cargo as usize];
            job.set_text(JobText::DestinationCityId as usize, "munchen");
            job.set_text(JobText::DestinationCity as usize, city);
            details
        };
        let backing = Arc::new(HeapRegion::new());
        let mut writer = FrameWriter::initialize(Arc::clone(&backing), 11, valid::SPEED);
        writer.publish(&driving_frame(), 1);
        writer.publish_details(&named("M\u{fc}nchen"));

        let (sent, received) = mpsc::channel();
        let opener_backing = Arc::clone(&backing);
        let _source = spawn_source_with_details(
            move || FrameReader::open(Arc::clone(&opener_backing)).ok(),
            TelemetryHub::new(),
            SourceConfig {
                poll: Duration::from_millis(5),
                ..SourceConfig::default()
            },
            move |details| {
                let _ = sent.send(JobNames::from_details(details));
            },
        );
        let wait = Duration::from_secs(5);
        let first = received.recv_timeout(wait).unwrap();
        assert_eq!(first.city("munchen"), Some("M\u{fc}nchen"));
        assert_eq!(first.city("lyon"), None, "a name belongs to its id");
        assert_eq!(first.company("munchen"), None);
        assert!(
            received.recv_timeout(Duration::from_millis(60)).is_err(),
            "unchanged details are not read again"
        );
        writer.publish_details(&named("Munich"));
        assert_eq!(
            received.recv_timeout(wait).unwrap().city("munchen"),
            Some("Munich")
        );
    }

    fn wait_for(
        updates: &mut watch::Receiver<Arc<TelemetrySnapshot>>,
        done: impl Fn(&TelemetrySnapshot) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if done(&updates.borrow_and_update()) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out; last state {:?}",
                updates.borrow().game_status
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_publisher_that_is_gone_is_disconnected_once_its_reader_is_let_go() {
        use std::sync::atomic::AtomicBool;
        use telemetry_ipc::region::{FrameWriter, HeapRegion};

        let region = Arc::new(HeapRegion::new());
        let mut writer = FrameWriter::initialize(Arc::clone(&region), 1, 0);
        writer.publish(&driving_frame(), 0);
        let running = Arc::new(AtomicBool::new(true));
        let still = Arc::clone(&running);
        let hub = TelemetryHub::new();
        let _source = spawn_source(
            move || {
                still
                    .load(Ordering::Acquire)
                    .then(|| FrameReader::open(Arc::clone(&region)).ok())
                    .flatten()
            },
            Arc::clone(&hub),
            SourceConfig {
                poll: Duration::from_millis(2),
                stale_after: Duration::from_millis(20),
                reopen_every: Duration::from_millis(20),
            },
        );
        let wait_for = |status: GameStatus| {
            let until = Instant::now() + Duration::from_secs(5);
            while hub.current().game_status != status {
                assert!(Instant::now() < until, "never {status:?}");
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        // Quiet but still there: stale, and it stays stale across reopens.
        wait_for(GameStatus::Stale);
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(hub.current().game_status, GameStatus::Stale);

        running.store(false, Ordering::Release);
        wait_for(GameStatus::Disconnected);
    }
}
