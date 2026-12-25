//! CabPilot telemetry plugin for Euro Truck Simulator 2 and American Truck
//! Simulator, built as `cabpilot_telemetry.dll`.
//!
//! The game loads the library from its `plugins` folder and calls the
//! `scs_telemetry_init` and `scs_telemetry_shutdown` exports. The plugin copies
//! the game's channels (all but physics and wheels), configurations and
//! gameplay events into the shared region defined by `telemetry-ipc`.
//!
//! Through `scs_input_init` and `scs_input_shutdown` it also registers an input
//! device, and tells the game which of its buttons a companion holds down. It
//! does nothing else inside the game process.

pub mod collector;
pub mod details;
#[cfg(windows)]
pub mod input;
#[cfg(windows)]
pub mod plugin;
pub mod tables;

#[cfg(windows)]
pub use input::{init_input_with_mapping, scs_input_init, scs_input_shutdown, shutdown_input};
#[cfg(windows)]
pub use plugin::{init_with_mapping, scs_telemetry_init, scs_telemetry_shutdown, shutdown};
