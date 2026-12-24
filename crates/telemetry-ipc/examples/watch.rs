//! Developer tool: attach read-only to the telemetry shared memory and print
//! what the plugin publishes, a few times per second.
//!
//! ```text
//! cargo run -p telemetry-ipc --example watch
//! ```
//!
//! Prints "waiting" until the game has loaded the plugin. Press Ctrl+C to stop.
//! Every few seconds it also prints a `scale:` line with the figures whose units
//! differ (game time and distance against real ones), to compare with what the
//! game's own dashboard and route advisor show at that moment.
#![cfg(any(windows, target_os = "linux"))]

use std::time::{Duration, Instant};

use telemetry_ipc::channels::{Bool, Float, Int};
use telemetry_ipc::details::{
    EventKind, JobKind, JobNumber, JobRecord, JobText, StageNumber, StageText, TelemetryDetails,
    TruckText,
};
use telemetry_ipc::frame::{game_kind, game_state, valid};
use telemetry_ipc::mapping::NamedMapping;
use telemetry_ipc::{DEFAULT_MAPPING_NAME, FrameReader, TelemetryFrame};

fn describe(frame: &TelemetryFrame) -> String {
    let game = match frame.game_kind {
        game_kind::ETS2 => "ETS2",
        game_kind::ATS => "ATS",
        _ => "unknown game",
    };
    let state = match frame.game_state {
        game_state::DRIVING => "driving",
        game_state::PAUSED => "paused",
        _ => "state unknown",
    };
    let number = |bit: u64, text: String| {
        if frame.has(bit) {
            text
        } else {
            "n/a".to_owned()
        }
    };
    format!(
        "{game} {state} | speed {} km/h | rpm {} | gear {} | pos x {} z {} | heading {} turns",
        number(valid::SPEED, format!("{:.1}", frame.speed_mps * 3.6)),
        number(valid::ENGINE_RPM, format!("{:.0}", frame.engine_rpm)),
        number(valid::ENGINE_GEAR, frame.engine_gear.to_string()),
        number(valid::POSE, format!("{:.1}", frame.position_x)),
        number(valid::POSE, format!("{:.1}", frame.position_z)),
        number(valid::POSE, format!("{:.3}", frame.heading_turns)),
    )
}

/// Every slotted channel the game provides, and the trailers that are there.
fn slotted(frame: &TelemetryFrame) -> String {
    let channels = &frame.channels;
    let floats = Float::ALL
        .iter()
        .filter_map(|&slot| channels.float(slot).map(|v| format!("{slot:?}={v:.2}")));
    let ints = Int::ALL
        .iter()
        .filter_map(|&slot| channels.signed(slot).map(|v| format!("{slot:?}={v}")));
    let bools = Bool::ALL
        .iter()
        .filter(|&&slot| channels.bool(slot) == Some(true))
        .map(|slot| format!("{slot:?}"));
    let trailers = frame.trailers.iter().filter(|t| t.connected != 0).count();
    let mut words: Vec<String> = floats.chain(ints).chain(bools).collect();
    words.push(format!("trailers={trailers}"));
    words.join(" ")
}

fn scale_line(frame: &TelemetryFrame, job: &JobRecord) -> String {
    let text = |value: Option<f64>| value.map_or_else(|| "n/a".to_owned(), |v| format!("{v:.0}"));
    let valid_number = |bit: u64, value: f32| frame.has(bit).then_some(f64::from(value));
    let now = frame.channels.int(Int::GameTimeMinutes).map(f64::from);
    let due = job.number(JobNumber::DeliveryTimeMinutes as usize);
    let left = due.zip(now).map(|(due, now)| due - now);
    format!(
        "scale: local.scale={} game.time={} delivery.time={} (left {} min) | planned {} km | \
         fuel range {} km | rest in {} min | game GPS {} m, {} s",
        frame
            .channels
            .float(Float::LocalScale)
            .map_or_else(|| "n/a".to_owned(), |v| format!("{v:.2}")),
        text(now),
        text(due),
        text(left),
        text(job.number(JobNumber::PlannedDistanceKm as usize)),
        text(valid_number(valid::FUEL_RANGE, frame.fuel_range_km)),
        text(
            frame
                .has(valid::REST_STOP)
                .then_some(f64::from(frame.rest_stop_minutes))
        ),
        text(valid_number(valid::NAV_DISTANCE, frame.nav_distance_m)),
        text(valid_number(valid::NAV_TIME, frame.nav_time_s)),
    )
}

/// The car delivery job, if there is one.
fn car_line(details: &TelemetryDetails) -> Option<String> {
    let job = &details.jobs[JobKind::Car as usize];
    let texts = JobText::ALL
        .iter()
        .filter_map(|&t| job.text(t as usize).map(|v| format!("{t:?}={v}")));
    let numbers = JobNumber::ALL
        .iter()
        .filter_map(|&n| job.number(n as usize).map(|v| format!("{n:?}={v}")));
    let words: Vec<_> = texts.chain(numbers).collect();
    (!words.is_empty()).then(|| format!("car job: {}", words.join(" ")))
}

/// The coach job, a line for it and one for each of its stages.
fn bus_lines(details: &TelemetryDetails) -> Vec<String> {
    let job = &details.jobs[JobKind::Bus as usize];
    let numbers: Vec<_> = JobNumber::ALL
        .iter()
        .filter_map(|&n| job.number(n as usize).map(|v| format!("{n:?}={v}")))
        .collect();
    if numbers.is_empty() {
        return Vec::new();
    }
    let market = job.text(JobText::Market as usize);
    let mut lines = vec![format!("coach job: {market:?} {}", numbers.join(" "))];
    for (i, stage) in details.stages.iter().enumerate() {
        let texts = StageText::ALL
            .iter()
            .filter_map(|&t| stage.text(t as usize).map(|v| format!("{t:?}={v}")));
        let numbers = StageNumber::ALL
            .iter()
            .filter_map(|&n| stage.number(n as usize).map(|v| format!("{n:?}={v}")));
        let words: Vec<_> = texts.chain(numbers).collect();
        if !words.is_empty() {
            lines.push(format!("  stage {i}: {}", words.join(" ")));
        }
    }
    lines
}

fn main() {
    let mut reader: Option<FrameReader<NamedMapping>> = None;
    let (mut last_sequence, mut last_generation) = (0u64, 0u64);
    let mut last_change = Instant::now();
    let mut announced_waiting = false;
    let mut last_details = 0u64;
    let mut job = JobRecord::default();
    let mut printed = 0u32;

    loop {
        if reader.is_none() {
            match NamedMapping::open_read_only(DEFAULT_MAPPING_NAME)
                .map_err(|error| error.to_string())
                .and_then(|mapping| {
                    FrameReader::open(mapping).map_err(|error| format!("{error:?}"))
                }) {
                Ok(opened) => {
                    println!("attached to the plugin's shared memory");
                    reader = Some(opened);
                }
                Err(_) if !announced_waiting => {
                    println!("waiting for the game to load the CabPilot plugin...");
                    announced_waiting = true;
                }
                Err(_) => {}
            }
        }

        if let Some(active) = &reader {
            match active.read() {
                Some(snapshot) => {
                    if snapshot.generation != last_generation {
                        println!("publisher (re)started: generation {}", snapshot.generation);
                        last_generation = snapshot.generation;
                    }
                    if snapshot.sequence != last_sequence {
                        last_sequence = snapshot.sequence;
                        last_change = Instant::now();
                    }
                    let revision = active.details_revision();
                    if revision != last_details
                        && let Some((revision, details)) = active.details()
                    {
                        last_details = revision;
                        job = details.jobs[JobKind::Cargo as usize];
                        let events: Vec<_> = EventKind::ALL
                            .iter()
                            .filter(|&&kind| details.events[kind as usize].number(0).is_some())
                            .collect();
                        println!(
                            "details: truck {:?} ({:?}), cargo {:?}, events {events:?}",
                            details.truck.text(TruckText::Name as usize),
                            details.truck.text(TruckText::Id as usize),
                            job.text(JobText::Cargo as usize),
                        );
                        for line in car_line(&details).into_iter().chain(bus_lines(&details)) {
                            println!("{line}");
                        }
                        println!("channels: {}", slotted(&snapshot.frame));
                    }
                    // Every tenth line, about five seconds.
                    if printed.is_multiple_of(10) {
                        println!("{}", scale_line(&snapshot.frame, &job));
                    }
                    printed = printed.wrapping_add(1);
                    let stale = last_change.elapsed() > Duration::from_secs(1);
                    println!(
                        "#{:<7} {}{}",
                        snapshot.sequence,
                        describe(&snapshot.frame),
                        if stale {
                            "  [STALE: no new frames for over 1 s]"
                        } else {
                            ""
                        }
                    );
                }
                None => println!("(no frame yet)"),
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
