//! Developer tool: attach read-only to the telemetry shared memory and print
//! what the plugin publishes, a few times per second.
//!
//! ```text
//! cargo run -p telemetry-ipc --example watch
//! ```
//!
//! Prints "waiting" until the game has loaded the plugin. Press Ctrl+C to stop.
#![cfg(windows)]

use std::time::{Duration, Instant};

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

fn main() {
    let mut reader: Option<FrameReader<NamedMapping>> = None;
    let (mut last_sequence, mut last_generation) = (0u64, 0u64);
    let mut last_change = Instant::now();
    let mut announced_waiting = false;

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
