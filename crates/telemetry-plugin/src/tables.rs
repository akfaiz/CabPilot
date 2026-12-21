//! Which SDK channel fills which place in the frame, and the context value
//! each subscription carries through the SDK.

use std::ffi::CStr;

use scs_sdk_sys::{
    SCS_U32_NIL, SCS_VALUE_TYPE_BOOL, SCS_VALUE_TYPE_DPLACEMENT, SCS_VALUE_TYPE_FLOAT,
    SCS_VALUE_TYPE_S32, SCS_VALUE_TYPE_U32, scs_value_type_t,
};
use telemetry_ipc::channels::{Bool, Float, Int, TRAILERS};

use crate::collector::Channel;

/// A slot of the frame's [`Channels`](telemetry_ipc::channels::Channels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Float(Float),
    Int(Int),
    Bool(Bool),
}

#[derive(Debug)]
pub struct Extra {
    pub name: &'static CStr,
    pub index: u32,
    pub value_type: scs_value_type_t,
    pub slot: Slot,
}

const fn extra(name: &'static CStr, value_type: scs_value_type_t, slot: Slot) -> Extra {
    Extra {
        name,
        index: SCS_U32_NIL,
        value_type,
        slot,
    }
}

const fn float(name: &'static CStr, slot: Float) -> Extra {
    extra(name, SCS_VALUE_TYPE_FLOAT, Slot::Float(slot))
}

const fn s32(name: &'static CStr, slot: Int) -> Extra {
    extra(name, SCS_VALUE_TYPE_S32, Slot::Int(slot))
}

const fn u32_(name: &'static CStr, slot: Int) -> Extra {
    extra(name, SCS_VALUE_TYPE_U32, Slot::Int(slot))
}

const fn flag(name: &'static CStr, slot: Bool) -> Extra {
    extra(name, SCS_VALUE_TYPE_BOOL, Slot::Bool(slot))
}

const fn selector(index: u32, slot: Bool) -> Extra {
    Extra {
        name: c"truck.hshifter.select",
        index,
        value_type: SCS_VALUE_TYPE_BOOL,
        slot: Slot::Bool(slot),
    }
}

/// The channels kept in slots. Physics (velocities, accelerations, cabin and
/// head movement) and wheel channels are left out on purpose.
pub const EXTRA: &[Extra] = &[
    float(c"local.scale", Float::LocalScale),
    u32_(c"game.time", Int::GameTimeMinutes),
    s32(
        c"multiplayer.time.offset",
        Int::MultiplayerTimeOffsetMinutes,
    ),
    s32(c"mandatory.break", Int::MandatoryBreakMinutes),
    float(c"job.cargo.damage", Float::CargoDamage),
    float(c"bus_job.average_satisfaction", Float::BusSatisfaction),
    s32(c"truck.displayed.gear", Int::DisplayedGear),
    float(c"truck.input.steering", Float::InputSteering),
    float(c"truck.input.throttle", Float::InputThrottle),
    float(c"truck.input.brake", Float::InputBrake),
    float(c"truck.input.clutch", Float::InputClutch),
    u32_(c"truck.hshifter.slot", Int::ShifterSlot),
    selector(0, Bool::ShifterSelector0),
    selector(1, Bool::ShifterSelector1),
    selector(2, Bool::ShifterSelector2),
    selector(3, Bool::ShifterSelector3),
    flag(c"truck.brake.parking", Bool::ParkingBrake),
    flag(c"truck.brake.motor", Bool::EngineBrake),
    u32_(c"truck.brake.retarder", Int::RetarderLevel),
    float(c"truck.brake.air.pressure", Float::AirPressurePsi),
    flag(
        c"truck.brake.air.pressure.warning",
        Bool::AirPressureWarning,
    ),
    flag(
        c"truck.brake.air.pressure.emergency",
        Bool::AirPressureEmergency,
    ),
    float(c"truck.brake.temperature", Float::BrakeTemperatureC),
    float(
        c"truck.fuel.consumption.average",
        Float::FuelConsumptionLitersPerKm,
    ),
    float(c"truck.adblue", Float::AdblueLiters),
    flag(c"truck.adblue.warning", Bool::AdblueWarning),
    float(
        c"truck.adblue.consumption.average",
        Float::AdblueConsumptionLitersPerKm,
    ),
    float(c"truck.oil.pressure", Float::OilPressurePsi),
    flag(c"truck.oil.pressure.warning", Bool::OilPressureWarning),
    float(c"truck.oil.temperature", Float::OilTemperatureC),
    float(c"truck.water.temperature", Float::WaterTemperatureC),
    flag(
        c"truck.water.temperature.warning",
        Bool::WaterTemperatureWarning,
    ),
    float(c"truck.battery.voltage", Float::BatteryVolts),
    flag(
        c"truck.battery.voltage.warning",
        Bool::BatteryVoltageWarning,
    ),
    flag(c"truck.electric.enabled", Bool::ElectricOn),
    flag(c"truck.engine.enabled", Bool::EngineOn),
    flag(c"truck.lblinker", Bool::LeftBlinker),
    flag(c"truck.rblinker", Bool::RightBlinker),
    flag(c"truck.hazard.warning", Bool::Hazard),
    flag(c"truck.light.lblinker", Bool::LeftBlinkerLight),
    flag(c"truck.light.rblinker", Bool::RightBlinkerLight),
    flag(c"truck.light.parking", Bool::ParkingLights),
    flag(c"truck.light.beam.low", Bool::LowBeam),
    flag(c"truck.light.beam.high", Bool::HighBeam),
    u32_(c"truck.light.aux.front", Int::AuxFrontLights),
    u32_(c"truck.light.aux.roof", Int::AuxRoofLights),
    flag(c"truck.light.beacon", Bool::Beacon),
    flag(c"truck.light.brake", Bool::BrakeLight),
    flag(c"truck.light.reverse", Bool::ReverseLight),
    flag(c"truck.wipers", Bool::Wipers),
    float(c"truck.dashboard.backlight", Float::DashboardBacklight),
    flag(c"truck.differential_lock", Bool::DifferentialLock),
    flag(c"truck.lift_axle", Bool::LiftAxle),
    flag(c"truck.lift_axle.indicator", Bool::LiftAxleIndicator),
    flag(c"truck.trailer.lift_axle", Bool::TrailerLiftAxle),
    flag(
        c"truck.trailer.lift_axle.indicator",
        Bool::TrailerLiftAxleIndicator,
    ),
    float(c"truck.wear.engine", Float::WearEngine),
    float(c"truck.wear.transmission", Float::WearTransmission),
    float(c"truck.wear.cabin", Float::WearCabin),
    float(c"truck.wear.chassis", Float::WearChassis),
    float(c"truck.wear.wheels", Float::WearWheels),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrailerField {
    Connected,
    CargoDamage,
    Placement,
    WearBody,
    WearChassis,
    WearWheels,
}

#[derive(Debug)]
pub struct TrailerChannel {
    pub field: TrailerField,
    pub value_type: scs_value_type_t,
    /// The channel's name for each trailer.
    pub names: [&'static CStr; TRAILERS],
}

const fn name(with_nul: &'static str) -> &'static CStr {
    match CStr::from_bytes_with_nul(with_nul.as_bytes()) {
        Ok(name) => name,
        Err(_) => panic!("a channel name ends with its only NUL"),
    }
}

macro_rules! per_trailer {
    ($field:expr, $value_type:expr, $channel:literal) => {
        TrailerChannel {
            field: $field,
            value_type: $value_type,
            names: [
                name(concat!("trailer.0.", $channel, "\0")),
                name(concat!("trailer.1.", $channel, "\0")),
                name(concat!("trailer.2.", $channel, "\0")),
                name(concat!("trailer.3.", $channel, "\0")),
                name(concat!("trailer.4.", $channel, "\0")),
                name(concat!("trailer.5.", $channel, "\0")),
                name(concat!("trailer.6.", $channel, "\0")),
                name(concat!("trailer.7.", $channel, "\0")),
                name(concat!("trailer.8.", $channel, "\0")),
                name(concat!("trailer.9.", $channel, "\0")),
            ],
        }
    };
}

pub const TRAILER: &[TrailerChannel] = &[
    per_trailer!(TrailerField::Connected, SCS_VALUE_TYPE_BOOL, "connected"),
    per_trailer!(
        TrailerField::CargoDamage,
        SCS_VALUE_TYPE_FLOAT,
        "cargo.damage"
    ),
    per_trailer!(
        TrailerField::Placement,
        SCS_VALUE_TYPE_DPLACEMENT,
        "world.placement"
    ),
    per_trailer!(TrailerField::WearBody, SCS_VALUE_TYPE_FLOAT, "wear.body"),
    per_trailer!(
        TrailerField::WearChassis,
        SCS_VALUE_TYPE_FLOAT,
        "wear.chassis"
    ),
    per_trailer!(
        TrailerField::WearWheels,
        SCS_VALUE_TYPE_FLOAT,
        "wear.wheels"
    ),
];

const EXTRA_BASE: usize = 1000;
const TRAILER_BASE: usize = 2000;
/// Context values set aside per trailer.
const TRAILER_STEP: usize = 16;

/// What a channel callback is about. It travels as a number in the SDK's
/// context pointer, so the callback needs no name lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subscription {
    Channel(Channel),
    /// An entry of [`EXTRA`].
    Extra(usize),
    /// A trailer and an entry of [`TRAILER`].
    Trailer(usize, usize),
}

impl Subscription {
    pub fn context(self) -> usize {
        match self {
            Subscription::Channel(channel) => channel as usize,
            Subscription::Extra(at) => EXTRA_BASE + at,
            Subscription::Trailer(trailer, at) => TRAILER_BASE + trailer * TRAILER_STEP + at,
        }
    }

    pub fn from_context(value: usize) -> Option<Self> {
        if let Some(at) = value.checked_sub(TRAILER_BASE) {
            let (trailer, at) = (at / TRAILER_STEP, at % TRAILER_STEP);
            return (trailer < TRAILERS && at < TRAILER.len())
                .then_some(Subscription::Trailer(trailer, at));
        }
        if let Some(at) = value.checked_sub(EXTRA_BASE) {
            return (at < EXTRA.len()).then_some(Subscription::Extra(at));
        }
        Channel::from_context(value).map(Subscription::Channel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slot_has_exactly_one_channel() {
        let slots = Float::ALL
            .iter()
            .map(|&s| Slot::Float(s))
            .chain(Int::ALL.iter().map(|&s| Slot::Int(s)))
            .chain(Bool::ALL.iter().map(|&s| Slot::Bool(s)));
        let mut count = 0;
        for slot in slots {
            let found = EXTRA.iter().filter(|e| e.slot == slot).count();
            assert_eq!(found, 1, "{slot:?}");
            count += 1;
        }
        assert_eq!(count, EXTRA.len());
    }

    #[test]
    fn every_subscription_survives_the_context() {
        let all = Channel::ALL
            .into_iter()
            .map(Subscription::Channel)
            .chain((0..EXTRA.len()).map(Subscription::Extra))
            .chain((0..TRAILERS).flat_map(|trailer| {
                (0..TRAILER.len()).map(move |at| Subscription::Trailer(trailer, at))
            }));
        for subscription in all {
            assert_eq!(
                Subscription::from_context(subscription.context()),
                Some(subscription)
            );
        }
        for stray in [0, 999, EXTRA_BASE + EXTRA.len(), TRAILER_BASE + 15, 9999] {
            assert_eq!(Subscription::from_context(stray), None, "{stray}");
        }
    }
}
