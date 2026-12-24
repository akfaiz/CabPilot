//! Developer tool: stands in for the plugin. Publishes a truck at 90 km/h, about
//! 60 frames per second, into the plugin's own mapping for the given seconds.
//!
//! ```text
//! cargo run -p telemetry-ipc --example publish -- 30
//! ```
//!
//! Built for Windows and run under Wine it checks the link to a Linux reader
//! (`packaging/linux/test-proton-link.sh`).

#[cfg(windows)]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use telemetry_ipc::frame::{game_kind, game_state, valid};
#[cfg(windows)]
use telemetry_ipc::mapping::NamedMapping;
#[cfg(windows)]
use telemetry_ipc::{DEFAULT_MAPPING_NAME, FrameWriter, TelemetryFrame};

#[cfg(not(windows))]
fn main() {
    eprintln!("this tool publishes as the plugin does, which is a Windows program");
}

#[cfg(windows)]
fn main() {
    let seconds = std::env::args()
        .nth(1)
        .and_then(|text| text.parse().ok())
        .unwrap_or(10);
    let mapping = NamedMapping::create(DEFAULT_MAPPING_NAME).expect("the mapping can be made");
    if let Some(error) = mapping.host_error() {
        eprintln!("not visible outside Wine: {error}");
    }
    let since_epoch = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
    };
    let generation = since_epoch().as_nanos() as u64;
    let mut writer = FrameWriter::initialize(mapping, generation, valid::SPEED);
    let frame = TelemetryFrame {
        valid: valid::SPEED,
        game_state: game_state::DRIVING,
        game_kind: game_kind::ETS2,
        speed_mps: 25.0,
        ..TelemetryFrame::default()
    };
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        writer.publish(&frame, since_epoch().as_millis() as u64);
        std::thread::sleep(Duration::from_millis(16));
    }
}
