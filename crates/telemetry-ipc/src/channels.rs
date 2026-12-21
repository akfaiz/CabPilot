//! The channels of a [`TelemetryFrame`](crate::TelemetryFrame) that have no
//! field of their own: they are kept in slots by kind, each with a bit that
//! says whether the game provides it. Units are the SDK's.
//!
//! New slots go at the end of their list, so a slot never changes its meaning.

macro_rules! slots {
    ($(#[$meta:meta])* $name:ident: $($variant:ident),+ $(,)?) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),+ }

        impl $name {
            pub const ALL: &[$name] = &[$($name::$variant),+];
        }
    };
}
pub(crate) use slots;

slots!(
    Float:
    LocalScale,
    InputSteering,
    InputThrottle,
    InputBrake,
    InputClutch,
    AirPressurePsi,
    BrakeTemperatureC,
    FuelConsumptionLitersPerKm,
    AdblueLiters,
    AdblueConsumptionLitersPerKm,
    OilPressurePsi,
    OilTemperatureC,
    WaterTemperatureC,
    BatteryVolts,
    DashboardBacklight,
    WearEngine,
    WearTransmission,
    WearCabin,
    WearChassis,
    WearWheels,
    CargoDamage,
    BusSatisfaction,
);

slots!(
    /// Whole numbers. Signed ones are read with [`Channels::signed`].
    Int:
    GameTimeMinutes,
    MultiplayerTimeOffsetMinutes,
    MandatoryBreakMinutes,
    DisplayedGear,
    ShifterSlot,
    RetarderLevel,
    AuxFrontLights,
    AuxRoofLights,
);

slots!(
    Bool:
    ShifterSelector0,
    ShifterSelector1,
    ShifterSelector2,
    ShifterSelector3,
    ParkingBrake,
    EngineBrake,
    AirPressureWarning,
    AirPressureEmergency,
    AdblueWarning,
    OilPressureWarning,
    WaterTemperatureWarning,
    BatteryVoltageWarning,
    ElectricOn,
    EngineOn,
    LeftBlinker,
    RightBlinker,
    Hazard,
    LeftBlinkerLight,
    RightBlinkerLight,
    ParkingLights,
    LowBeam,
    HighBeam,
    Beacon,
    BrakeLight,
    ReverseLight,
    Wipers,
    DifferentialLock,
    LiftAxle,
    LiftAxleIndicator,
    TrailerLiftAxle,
    TrailerLiftAxleIndicator,
);

const FLOAT_SLOTS: usize = 32;
const INT_SLOTS: usize = 16;

const _: () = assert!(Float::ALL.len() <= FLOAT_SLOTS);
const _: () = assert!(Int::ALL.len() <= INT_SLOTS);
const _: () = assert!(Bool::ALL.len() <= 64);

/// The slotted channels. A slot whose bit is clear is absent, not zero.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Channels {
    floats_present: u64,
    ints_present: u64,
    bools_present: u64,
    bools: u64,
    floats: [f32; FLOAT_SLOTS],
    ints: [u32; INT_SLOTS],
}

fn put(mask: &mut u64, at: usize, on: bool) {
    if on {
        *mask |= 1 << at;
    } else {
        *mask &= !(1 << at);
    }
}

fn is_set(mask: u64, at: usize) -> bool {
    mask & (1 << at) != 0
}

impl Channels {
    /// A value that is not finite is absent.
    pub fn set_float(&mut self, slot: Float, value: Option<f32>) {
        let value = value.filter(|value| value.is_finite());
        put(&mut self.floats_present, slot as usize, value.is_some());
        self.floats[slot as usize] = value.unwrap_or(0.0);
    }

    pub fn float(&self, slot: Float) -> Option<f32> {
        is_set(self.floats_present, slot as usize).then(|| self.floats[slot as usize])
    }

    pub fn set_int(&mut self, slot: Int, value: Option<u32>) {
        put(&mut self.ints_present, slot as usize, value.is_some());
        self.ints[slot as usize] = value.unwrap_or(0);
    }

    pub fn int(&self, slot: Int) -> Option<u32> {
        is_set(self.ints_present, slot as usize).then(|| self.ints[slot as usize])
    }

    /// An `s32` channel's value.
    pub fn signed(&self, slot: Int) -> Option<i32> {
        self.int(slot).map(u32::cast_signed)
    }

    pub fn set_bool(&mut self, slot: Bool, value: Option<bool>) {
        put(&mut self.bools_present, slot as usize, value.is_some());
        put(&mut self.bools, slot as usize, value == Some(true));
    }

    pub fn bool(&self, slot: Bool) -> Option<bool> {
        is_set(self.bools_present, slot as usize).then(|| is_set(self.bools, slot as usize))
    }
}

/// Most trailers the SDK reports (`SCS_TELEMETRY_trailers_count`).
pub const TRAILERS: usize = 10;

/// Bits of [`Trailer::present`].
pub mod trailer {
    pub const CONNECTED: u32 = 1 << 0;
    pub const CARGO_DAMAGE: u32 = 1 << 1;
    pub const WEAR_BODY: u32 = 1 << 2;
    pub const WEAR_CHASSIS: u32 = 1 << 3;
    pub const WEAR_WHEELS: u32 = 1 << 4;
    /// Position and orientation.
    pub const POSE: u32 = 1 << 5;
}

/// The live state of one trailer; the first is the one behind the truck.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trailer {
    pub position_x: f64,
    pub position_y: f64,
    pub position_z: f64,
    /// Which of the values below the game provides. See [`trailer`].
    pub present: u32,
    pub connected: u32,
    pub cargo_damage: f32,
    pub wear_body: f32,
    pub wear_chassis: f32,
    pub wear_wheels: f32,
    pub heading_turns: f32,
    pub pitch_turns: f32,
    pub roll_turns: f32,
    /// Keeps the struct free of padding; zero.
    pub reserved: u32,
}

const _: () = assert!(size_of::<Channels>() == 4 * 8 + FLOAT_SLOTS * 4 + INT_SLOTS * 4);
const _: () = assert!(size_of::<Trailer>() == 3 * 8 + 10 * 4);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_is_absent_until_set_and_again_when_unset() {
        let mut channels = Channels::default();
        assert_eq!(channels.float(Float::OilPressurePsi), None);
        channels.set_float(Float::OilPressurePsi, Some(0.0));
        channels.set_int(Int::MandatoryBreakMinutes, Some((-5_i32).cast_unsigned()));
        channels.set_bool(Bool::ParkingBrake, Some(false));
        assert_eq!(channels.float(Float::OilPressurePsi), Some(0.0));
        assert_eq!(channels.signed(Int::MandatoryBreakMinutes), Some(-5));
        assert_eq!(channels.bool(Bool::ParkingBrake), Some(false));
        assert_eq!(channels.bool(Bool::EngineBrake), None);
        channels.set_float(Float::OilPressurePsi, Some(f32::NAN));
        channels.set_bool(Bool::ParkingBrake, None);
        assert_eq!(channels.float(Float::OilPressurePsi), None);
        assert_eq!(channels.bool(Bool::ParkingBrake), None);
    }
}
