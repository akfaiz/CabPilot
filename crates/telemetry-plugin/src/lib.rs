//! CabPilot telemetry plugin for Euro Truck Simulator 2 and American Truck
//! Simulator, built as `cabpilot_telemetry.dll`.
//!
//! The game loads the library from its `plugins` folder and calls the
//! `scs_telemetry_init` and `scs_telemetry_shutdown` exports. The plugin copies
//! the game's channels (all but physics and wheels), configurations and
//! gameplay events into the shared region defined by `telemetry-ipc` and does
//! nothing else inside the game process.

pub mod collector;
pub mod details;
#[cfg(windows)]
pub mod plugin;
pub mod tables;

#[cfg(windows)]
pub use plugin::{init_with_mapping, scs_telemetry_init, scs_telemetry_shutdown, shutdown};
