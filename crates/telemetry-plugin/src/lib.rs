//! CabPilot telemetry plugin for Euro Truck Simulator 2 and American Truck
//! Simulator, built as `cabpilot_telemetry.dll`.
//!
//! The game loads the library from its `plugins` folder and calls the
//! `scs_telemetry_init` and `scs_telemetry_shutdown` exports. The plugin copies
//! a fixed set of channels into the shared region defined by `telemetry-ipc`
//! and does nothing else inside the game process.

pub mod collector;
#[cfg(windows)]
pub mod plugin;

#[cfg(windows)]
pub use plugin::{init_with_mapping, scs_telemetry_init, scs_telemetry_shutdown, shutdown};
