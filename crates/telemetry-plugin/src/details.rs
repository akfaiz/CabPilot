//! Turning the game's configurations and gameplay events into
//! [`TelemetryDetails`]. Plain values in, no FFI.

use std::ffi::CStr;

use telemetry_ipc::TelemetryDetails;
use telemetry_ipc::channels::TRAILERS;
use telemetry_ipc::details::{
    EventKind, EventNumber, EventText, JobKind, JobNumber, JobText, Record, STAGES, StageNumber,
    StageText, TrailerText, TruckNumber, TruckText,
};

/// An attribute's value, whatever number type the game used.
#[derive(Clone, Debug, PartialEq)]
pub enum Attr {
    Number(f64),
    Text(String),
}

#[derive(Clone, Debug)]
pub struct Attribute<'a> {
    pub name: &'a CStr,
    /// The position within an indexed attribute.
    pub index: u32,
    pub value: Attr,
}

#[derive(Clone, Copy)]
enum Field {
    Text(usize),
    Number(usize),
}

macro_rules! text {
    ($name:literal, $slot:expr) => {
        ($name, Field::Text($slot as usize))
    };
}

macro_rules! number {
    ($name:literal, $slot:expr) => {
        ($name, Field::Number($slot as usize))
    };
}

type Table = &'static [(&'static CStr, Field)];

const TRUCK: Table = &[
    text!(c"brand_id", TruckText::BrandId),
    text!(c"brand", TruckText::Brand),
    text!(c"id", TruckText::Id),
    text!(c"name", TruckText::Name),
    text!(c"license.plate", TruckText::LicensePlate),
    text!(c"license.plate.country.id", TruckText::PlateCountryId),
    text!(c"license.plate.country", TruckText::PlateCountry),
    number!(c"fuel.warning.factor", TruckNumber::FuelWarningFactor),
    number!(c"adblue.capacity", TruckNumber::AdblueCapacityLiters),
    number!(c"adblue.warning.factor", TruckNumber::AdblueWarningFactor),
    number!(
        c"brake.air.pressure.warning",
        TruckNumber::AirPressureWarningPsi
    ),
    number!(
        c"brake.air.pressure.emergency",
        TruckNumber::AirPressureEmergencyPsi
    ),
    number!(c"oil.pressure.warning", TruckNumber::OilPressureWarningPsi),
    number!(
        c"water.temperature.warning",
        TruckNumber::WaterTemperatureWarningC
    ),
    number!(
        c"battery.voltage.warning",
        TruckNumber::BatteryVoltageWarning
    ),
    number!(c"rpm.limit", TruckNumber::RpmLimit),
    number!(c"differential.ratio", TruckNumber::DifferentialRatio),
    number!(c"gears.forward", TruckNumber::ForwardGears),
    number!(c"gears.reverse", TruckNumber::ReverseGears),
    number!(c"retarder.steps", TruckNumber::RetarderSteps),
];

const TRAILER: Table = &[
    text!(c"id", TrailerText::Id),
    text!(c"cargo.accessory.id", TrailerText::CargoAccessoryId),
    text!(c"brand_id", TrailerText::BrandId),
    text!(c"brand", TrailerText::Brand),
    text!(c"name", TrailerText::Name),
    text!(c"chain.type", TrailerText::ChainType),
    text!(c"body.type", TrailerText::BodyType),
    text!(c"license.plate", TrailerText::LicensePlate),
    text!(c"license.plate.country.id", TrailerText::PlateCountryId),
    text!(c"license.plate.country", TrailerText::PlateCountry),
];

const JOB: Table = &[
    text!(c"cargo.id", JobText::CargoId),
    text!(c"cargo", JobText::Cargo),
    text!(c"destination.city.id", JobText::DestinationCityId),
    text!(c"destination.city", JobText::DestinationCity),
    text!(c"destination.company.id", JobText::DestinationCompanyId),
    text!(c"destination.company", JobText::DestinationCompany),
    text!(c"source.city.id", JobText::SourceCityId),
    text!(c"source.city", JobText::SourceCity),
    text!(c"source.company.id", JobText::SourceCompanyId),
    text!(c"source.company", JobText::SourceCompany),
    text!(c"job.market", JobText::Market),
    text!(c"car_job.market", JobText::Market),
    text!(c"bus_job.market", JobText::Market),
    number!(c"income", JobNumber::Income),
    number!(c"cargo.mass", JobNumber::CargoMassKg),
    number!(c"cargo.unit.mass", JobNumber::CargoUnitMassKg),
    number!(c"cargo.unit.count", JobNumber::CargoUnitCount),
    number!(c"delivery.time", JobNumber::DeliveryTimeMinutes),
    number!(c"planned_distance.km", JobNumber::PlannedDistanceKm),
    number!(c"cargo.loaded", JobNumber::CargoLoaded),
    number!(c"is.special.job", JobNumber::SpecialJob),
    number!(c"customer.prio.cargo", JobNumber::CustomerPrioCargo),
    number!(c"customer.prio.time", JobNumber::CustomerPrioTime),
    number!(c"customer.prio.vehicle", JobNumber::CustomerPrioVehicle),
    number!(c"bus.stages.count", JobNumber::BusStages),
    number!(c"bus.stages.current", JobNumber::BusStage),
];

/// The bus job's attributes that are indexed by stage.
const STAGE: Table = &[
    text!(c"source_stop.type", StageText::SourceType),
    text!(c"source_stop.id", StageText::SourceId),
    text!(c"source_stop.name", StageText::SourceName),
    text!(c"destination_stop.type", StageText::DestinationType),
    text!(c"destination_stop.id", StageText::DestinationId),
    text!(c"destination_stop.name", StageText::DestinationName),
    number!(
        c"source_stop.departure_time.planned",
        StageNumber::DeparturePlannedMinutes
    ),
    number!(
        c"source_stop.departure_time.actual",
        StageNumber::DepartureActualMinutes
    ),
    number!(
        c"destination_stop.arrival_time.planned",
        StageNumber::ArrivalPlannedMinutes
    ),
    number!(
        c"destination_stop.arrival_time.actual",
        StageNumber::ArrivalActualMinutes
    ),
    number!(
        c"source_stop.entering_passengers.planned",
        StageNumber::EnteringPassengers
    ),
    number!(
        c"destination_stop.leaving_passengers.planned",
        StageNumber::LeavingPassengers
    ),
];

const EVENT: Table = &[
    number!(c"cancel.penalty", EventNumber::CancelPenalty),
    number!(c"revenue", EventNumber::Revenue),
    number!(c"earned.xp", EventNumber::EarnedXp),
    number!(c"cargo.damage", EventNumber::CargoDamage),
    number!(c"vehicle.damage", EventNumber::VehicleDamage),
    number!(c"distance.km", EventNumber::DistanceKm),
    number!(c"delivery.time", EventNumber::DeliveryTimeMinutes),
    number!(c"auto.park.used", EventNumber::AutoParkUsed),
    number!(c"auto.load.used", EventNumber::AutoLoadUsed),
    number!(
        c"passenger.satisfaction",
        EventNumber::PassengerSatisfaction
    ),
    number!(c"fine.amount", EventNumber::FineAmount),
    number!(c"pay.amount", EventNumber::PayAmount),
    text!(c"fine.offence", EventText::FineOffence),
    text!(c"source.name", EventText::SourceName),
    text!(c"target.name", EventText::TargetName),
    text!(c"source.id", EventText::SourceId),
    text!(c"target.id", EventText::TargetId),
];

/// Put `attribute` where `table` says, if it says anything about it and the
/// value has the right shape.
fn fill<const T: usize, const N: usize>(
    record: &mut Record<T, N>,
    table: Table,
    attribute: &Attribute<'_>,
) {
    let Some((_, field)) = table.iter().find(|(name, _)| *name == attribute.name) else {
        return;
    };
    match (field, &attribute.value) {
        (Field::Text(at), Attr::Text(text)) => record.set_text(*at, text),
        (Field::Number(at), Attr::Number(number)) => record.set_number(*at, *number),
        _ => {}
    }
}

/// Keep an indexed number at its index.
fn at_index<const N: usize>(record: &mut Record<0, N>, attribute: &Attribute<'_>) {
    if let Attr::Number(number) = attribute.value {
        record.set_number(attribute.index as usize, number);
    }
}

/// The trailer a configuration id is about. `trailer` alone is the older name
/// of the first one.
fn trailer_of(id: &[u8]) -> Option<usize> {
    match id.strip_prefix(b"trailer")? {
        [] => Some(0),
        [b'.', digit @ b'0'..=b'9'] => Some(usize::from(digit - b'0')),
        _ => None,
    }
    .filter(|trailer| *trailer < TRAILERS)
}

/// Replace what `details` knows about the configuration `id`. The game sends a
/// configuration whole, so what it no longer names is gone; an empty one means
/// there is no such thing. False for a configuration that is not kept.
pub fn configuration(details: &mut TelemetryDetails, id: &[u8], sent: &[Attribute<'_>]) -> bool {
    match id {
        b"truck" => {
            details.truck = Default::default();
            details.forward_ratios = Default::default();
            details.reverse_ratios = Default::default();
            for attribute in sent {
                match attribute.name.to_bytes() {
                    b"forward.ratio" => at_index(&mut details.forward_ratios, attribute),
                    b"reverse.ratio" => at_index(&mut details.reverse_ratios, attribute),
                    _ => fill(&mut details.truck, TRUCK, attribute),
                }
            }
        }
        b"job" | b"car_job" | b"bus_job" => {
            let kind = match id {
                b"job" => JobKind::Cargo,
                b"car_job" => JobKind::Car,
                _ => JobKind::Bus,
            };
            let job = &mut details.jobs[kind as usize];
            *job = Default::default();
            for attribute in sent {
                fill(job, JOB, attribute);
            }
            if kind == JobKind::Bus {
                details.stages = [Default::default(); STAGES];
                for attribute in sent {
                    if let Some(stage) = details.stages.get_mut(attribute.index as usize) {
                        fill(stage, STAGE, attribute);
                    }
                }
            }
        }
        b"controls" => {
            details.controls = Default::default();
            for attribute in sent {
                fill(
                    &mut details.controls,
                    &[text!(c"shifter.type", 0)],
                    attribute,
                );
            }
        }
        b"hshifter" => {
            details.shifter = Default::default();
            details.slot_gear = Default::default();
            details.slot_handle = Default::default();
            details.slot_selectors = Default::default();
            for attribute in sent {
                match attribute.name.to_bytes() {
                    b"slot.gear" => at_index(&mut details.slot_gear, attribute),
                    b"slot.handle.position" => at_index(&mut details.slot_handle, attribute),
                    b"slot.selectors" => at_index(&mut details.slot_selectors, attribute),
                    _ => fill(
                        &mut details.shifter,
                        &[number!(c"selector.count", 0)],
                        attribute,
                    ),
                }
            }
        }
        _ => {
            let Some(trailer) = trailer_of(id) else {
                return false;
            };
            let record = &mut details.trailers[trailer];
            *record = Default::default();
            for attribute in sent {
                fill(record, TRAILER, attribute);
            }
        }
    }
    true
}

/// Keep a gameplay event as the last of its kind, numbered `sequence`. False
/// for an event that is not kept.
pub fn gameplay(
    details: &mut TelemetryDetails,
    id: &[u8],
    sent: &[Attribute<'_>],
    sequence: u64,
) -> bool {
    let kind = match id {
        b"job.cancelled" => EventKind::JobCancelled,
        b"car_job.cancelled" => EventKind::CarJobCancelled,
        b"bus_job.cancelled" => EventKind::BusJobCancelled,
        b"job.delivered" => EventKind::JobDelivered,
        b"car_job.delivered" => EventKind::CarJobDelivered,
        b"bus_job.completed" => EventKind::BusJobCompleted,
        b"player.fined" => EventKind::Fined,
        b"player.tollgate.paid" => EventKind::TollgatePaid,
        b"player.use.ferry" => EventKind::Ferry,
        b"player.use.train" => EventKind::Train,
        _ => return false,
    };
    let record = &mut details.events[kind as usize];
    *record = Default::default();
    record.set_number(EventNumber::Sequence as usize, sequence as f64);
    for attribute in sent {
        fill(record, EVENT, attribute);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text<'a>(name: &'a CStr, value: &str) -> Attribute<'a> {
        Attribute {
            name,
            index: u32::MAX,
            value: Attr::Text(value.to_owned()),
        }
    }

    fn number(name: &CStr, index: u32, value: f64) -> Attribute<'_> {
        Attribute {
            name,
            index,
            value: Attr::Number(value),
        }
    }

    #[test]
    fn a_configuration_replaces_the_one_before() {
        let mut details = TelemetryDetails::default();
        assert!(configuration(
            &mut details,
            b"truck",
            &[
                text(c"name", "R"),
                number(c"rpm.limit", u32::MAX, 2500.0),
                number(c"forward.ratio", 2, 6.5),
            ],
        ));
        assert_eq!(details.truck.text(TruckText::Name as usize), Some("R"));
        assert_eq!(
            details.truck.number(TruckNumber::RpmLimit as usize),
            Some(2500.0)
        );
        assert_eq!(details.forward_ratios.number(2), Some(6.5));

        assert!(configuration(&mut details, b"truck", &[]));
        assert_eq!(details.truck, Default::default());
        assert_eq!(details.forward_ratios, Default::default());
    }

    #[test]
    fn trailers_and_jobs_go_to_their_own_places() {
        let mut details = TelemetryDetails::default();
        configuration(&mut details, b"trailer.1", &[text(c"name", "second")]);
        configuration(&mut details, b"trailer", &[text(c"name", "first")]);
        let name = TrailerText::Name as usize;
        assert_eq!(details.trailers[0].text(name), Some("first"));
        assert_eq!(details.trailers[1].text(name), Some("second"));
        assert!(!configuration(&mut details, b"trailer.x", &[]));
        assert!(!configuration(&mut details, b"substances", &[]));

        configuration(
            &mut details,
            b"bus_job",
            &[
                number(c"bus.stages.current", u32::MAX, 1.0),
                Attribute {
                    index: 1,
                    ..text(c"destination_stop.name", "Depot")
                },
            ],
        );
        let bus = &details.jobs[JobKind::Bus as usize];
        assert_eq!(bus.number(JobNumber::BusStage as usize), Some(1.0));
        assert_eq!(
            details.stages[1].text(StageText::DestinationName as usize),
            Some("Depot")
        );
        assert_eq!(details.jobs[JobKind::Cargo as usize], Default::default());
    }

    #[test]
    fn the_last_event_of_a_kind_is_kept_with_its_number() {
        let mut details = TelemetryDetails::default();
        assert!(gameplay(
            &mut details,
            b"player.fined",
            &[
                text(c"fine.offence", "speeding"),
                number(c"fine.amount", u32::MAX, 550.0)
            ],
            7,
        ));
        let fine = &details.events[EventKind::Fined as usize];
        assert_eq!(fine.number(EventNumber::Sequence as usize), Some(7.0));
        assert_eq!(fine.number(EventNumber::FineAmount as usize), Some(550.0));
        assert_eq!(fine.text(EventText::FineOffence as usize), Some("speeding"));
        assert!(!gameplay(&mut details, b"player.sneezed", &[], 8));
    }
}
