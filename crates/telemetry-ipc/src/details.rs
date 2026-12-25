//! What the game tells once in a while rather than every frame: what the truck
//! and the jobs are (its configurations) and what has happened (its
//! gameplay events). It has a block of its own in the shared region, written
//! only when it changes, so the per-frame copy and recordings stay small.
//!
//! Everything is a [`Record`]: numbers and texts in slots named by the enums
//! here. A number is stored as `f64`, which holds every SDK number used here
//! exactly (flags are 0 or 1). New slots go at the end of their list.

use crate::channels::slots;

/// Longest text kept, in bytes. Longer ones are cut at a character.
pub const TEXT_BYTES: usize = 64;

/// A UTF-8 text of fixed size, ended by a zero byte when shorter than it.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Text([u8; TEXT_BYTES]);

impl Default for Text {
    fn default() -> Self {
        Self([0; TEXT_BYTES])
    }
}

impl Text {
    pub fn new(text: &str) -> Self {
        let mut end = text.len().min(TEXT_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let mut bytes = [0; TEXT_BYTES];
        bytes[..end].copy_from_slice(&text.as_bytes()[..end]);
        Self(bytes)
    }

    /// The text; empty for none, and for bytes that are not UTF-8.
    pub fn as_str(&self) -> &str {
        let end = self.0.iter().position(|b| *b == 0).unwrap_or(TEXT_BYTES);
        core::str::from_utf8(&self.0[..end]).unwrap_or("")
    }
}

impl core::fmt::Debug for Text {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.as_str().fmt(f)
    }
}

/// `N` numbers and `T` texts. A number is absent while its bit is clear; a text
/// is absent while empty.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record<const T: usize, const N: usize> {
    present: u64,
    numbers: [f64; N],
    texts: [Text; T],
}

impl<const T: usize, const N: usize> Default for Record<T, N> {
    fn default() -> Self {
        Self {
            present: 0,
            numbers: [0.0; N],
            texts: [Text::default(); T],
        }
    }
}

impl<const T: usize, const N: usize> Record<T, N> {
    /// A number beyond the record, or one that is not finite, is dropped.
    pub fn set_number(&mut self, at: usize, value: f64) {
        if at < N && at < 64 && value.is_finite() {
            self.numbers[at] = value;
            self.present |= 1 << at;
        }
    }

    pub fn number(&self, at: usize) -> Option<f64> {
        (at < N && at < 64 && self.present & (1 << at) != 0).then(|| self.numbers[at])
    }

    pub fn set_text(&mut self, at: usize, text: &str) {
        if let Some(slot) = self.texts.get_mut(at) {
            *slot = Text::new(text);
        }
    }

    pub fn text(&self, at: usize) -> Option<&str> {
        self.texts
            .get(at)
            .map(Text::as_str)
            .filter(|text| !text.is_empty())
    }
}

slots!(TruckText: Id, Name);
slots!(
    /// The tank size is in the frame, not here.
    TruckNumber:
    FuelWarningFactor,
    AdblueCapacityLiters,
    AirPressureWarningPsi,
    OilPressureWarningPsi,
    WaterTemperatureWarningC,
    BatteryVoltageWarning,
);
slots!(
    JobText:
    Cargo,
    DestinationCityId,
    DestinationCity,
    DestinationCompanyId,
    DestinationCompany,
    SourceCityId,
    SourceCity,
    SourceCompanyId,
    SourceCompany,
    Market,
);
slots!(
    JobNumber:
    Income,
    CargoMassKg,
    DeliveryTimeMinutes,
    PlannedDistanceKm,
    CargoLoaded,
    BusStages,
    BusStage,
);
slots!(StageText: SourceType, SourceId, SourceName, DestinationType, DestinationId, DestinationName);
slots!(
    StageNumber:
    DeparturePlannedMinutes,
    DepartureActualMinutes,
    ArrivalPlannedMinutes,
    ArrivalActualMinutes,
    EnteringPassengers,
    LeavingPassengers,
);
slots!(
    /// The names are the places a ferry or train line joins, in the game's language.
    EventText: FineOffence, SourceName, TargetName,
);
slots!(
    /// [`EventNumber::Sequence`] counts all events since the plugin started, so
    /// a reader can tell a new one from one it has seen.
    EventNumber:
    Sequence,
    Revenue,
    EarnedXp,
    FineAmount,
    PayAmount,
);
slots!(
    /// The gameplay events; the last of each kind is kept.
    EventKind:
    JobDelivered,
    CarJobDelivered,
    BusJobCompleted,
    Fined,
    TollgatePaid,
    Ferry,
    Train,
);
slots!(
    /// Which of [`TelemetryDetails::jobs`].
    JobKind: Cargo, Car, Bus,
);

/// Bus stops of a job that are kept.
pub const STAGES: usize = 16;

pub type TruckRecord = Record<{ TruckText::ALL.len() }, { TruckNumber::ALL.len() }>;
pub type JobRecord = Record<{ JobText::ALL.len() }, { JobNumber::ALL.len() }>;
pub type StageRecord = Record<{ StageText::ALL.len() }, { StageNumber::ALL.len() }>;
pub type EventRecord = Record<{ EventText::ALL.len() }, { EventNumber::ALL.len() }>;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TelemetryDetails {
    pub truck: TruckRecord,
    /// Indexed by [`JobKind`]. An empty one is no job.
    pub jobs: [JobRecord; JobKind::ALL.len()],
    /// The bus job's stops, by stage.
    pub stages: [StageRecord; STAGES],
    /// Indexed by [`EventKind`].
    pub events: [EventRecord; EventKind::ALL.len()],
}

pub const DETAILS_WORDS: usize = size_of::<TelemetryDetails>() / 8;

// Every member is a whole number of words, so there is no padding between them.
const _: () = assert!(size_of::<TelemetryDetails>() == DETAILS_WORDS * 8);
const _: () = assert!(
    size_of::<TelemetryDetails>()
        == size_of::<TruckRecord>()
            + size_of::<[JobRecord; JobKind::ALL.len()]>()
            + size_of::<[StageRecord; STAGES]>()
            + size_of::<[EventRecord; EventKind::ALL.len()]>()
);

impl TelemetryDetails {
    /// The bytes as they cross the shared region.
    pub(crate) fn as_bytes(&self) -> &[u8] {
        // SAFETY: `repr(C)` made only of `u64`, `f64` and byte arrays, with no
        // padding (asserted above), so every byte is initialized.
        unsafe {
            core::slice::from_raw_parts((self as *const Self).cast::<u8>(), size_of::<Self>())
        }
    }

    pub(crate) fn from_words(words: &[u64]) -> Box<Self> {
        let mut details = Box::<Self>::default();
        let bytes = size_of::<Self>().min(words.len() * 8);
        // SAFETY: the destination is a valid `TelemetryDetails`, and every bit
        // pattern of its integers, floats and bytes is a valid value.
        unsafe {
            core::ptr::copy_nonoverlapping(
                words.as_ptr().cast::<u8>(),
                (&raw mut *details).cast::<u8>(),
                bytes,
            );
        }
        details
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_cut_at_a_character_and_empty_is_absent() {
        let long = "é".repeat(40);
        assert_eq!(Text::new(&long).as_str(), "é".repeat(32));
        let mut record = TruckRecord::default();
        assert_eq!(record.text(TruckText::Name as usize), None);
        record.set_text(TruckText::Name as usize, "Scania R");
        assert_eq!(record.text(TruckText::Name as usize), Some("Scania R"));
    }

    #[test]
    fn a_number_is_absent_until_set_and_zero_is_a_value() {
        let mut record = JobRecord::default();
        assert_eq!(record.number(JobNumber::Income as usize), None);
        record.set_number(JobNumber::Income as usize, 0.0);
        record.set_number(JobNumber::CargoMassKg as usize, f64::NAN);
        record.set_number(999, 1.0);
        assert_eq!(record.number(JobNumber::Income as usize), Some(0.0));
        assert_eq!(record.number(JobNumber::CargoMassKg as usize), None);
        assert_eq!(record.number(999), None);
    }
}
