//! Raw FFI definitions for the SCS SDK: the Telemetry API and the Input API.
//!
//! Transcribed by hand from the official SDK 1.17 headers (`scssdk.h`,
//! `scssdk_value.h`, `scssdk_telemetry*.h`, `scssdk_input*.h`,
//! `common/*_channels.h`). The SDK is
//! Copyright (C) 2016 SCS Software under the MIT license; see
//! `SDK_LICENSE.txt` in this crate. Only the subset CabPilot uses is defined.
//!
//! Layout is checked by tests against the sizes the headers assert with
//! `scs_check_size` (64-bit column). On Windows x86 the calling convention is
//! `__stdcall`, which is Rust's `"system"` ABI; on x64 it is the one C ABI.

// Raw FFI types hold pointers, unions and function pointers that have no useful
// `Debug`; the safe layers above format what they need.
#![allow(non_camel_case_types, missing_debug_implementations)]

use core::ffi::{CStr, c_char, c_void};

// ---- scssdk.h ---------------------------------------------------------------

pub type scs_result_t = i32;
pub const SCS_RESULT_OK: scs_result_t = 0;
pub const SCS_RESULT_UNSUPPORTED: scs_result_t = -1;
pub const SCS_RESULT_INVALID_PARAMETER: scs_result_t = -2;
pub const SCS_RESULT_ALREADY_REGISTERED: scs_result_t = -3;
pub const SCS_RESULT_NOT_FOUND: scs_result_t = -4;
pub const SCS_RESULT_UNSUPPORTED_TYPE: scs_result_t = -5;
pub const SCS_RESULT_NOT_NOW: scs_result_t = -6;
pub const SCS_RESULT_GENERIC_ERROR: scs_result_t = -7;

pub type scs_log_type_t = i32;
pub const SCS_LOG_TYPE_MESSAGE: scs_log_type_t = 0;
pub const SCS_LOG_TYPE_WARNING: scs_log_type_t = 1;
pub const SCS_LOG_TYPE_ERROR: scs_log_type_t = 2;

/// `SCS_U32_NIL`: index value for channels that are not array-like.
pub const SCS_U32_NIL: u32 = u32::MAX;

/// Opaque context pointer passed back to callbacks.
pub type scs_context_t = *mut c_void;

/// Microseconds.
pub type scs_timestamp_t = u64;

pub const fn scs_make_version(major: u32, minor: u32) -> u32 {
    (major << 16) | minor
}

pub const fn scs_major_version(version: u32) -> u32 {
    (version >> 16) & 0xffff
}

pub const fn scs_minor_version(version: u32) -> u32 {
    version & 0xffff
}

pub type scs_log_t = unsafe extern "system" fn(scs_log_type_t, *const c_char);

/// `scs_sdk_init_params_v100_t`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_sdk_init_params_v100_t {
    pub game_name: *const c_char,
    pub game_id: *const c_char,
    pub game_version: u32,
    #[cfg(target_pointer_width = "64")]
    pub _padding: u32,
    pub log: Option<scs_log_t>,
}

// ---- scssdk_value.h ---------------------------------------------------------

pub type scs_value_type_t = u32;
pub const SCS_VALUE_TYPE_INVALID: scs_value_type_t = 0;
pub const SCS_VALUE_TYPE_BOOL: scs_value_type_t = 1;
pub const SCS_VALUE_TYPE_S32: scs_value_type_t = 2;
pub const SCS_VALUE_TYPE_U32: scs_value_type_t = 3;
pub const SCS_VALUE_TYPE_U64: scs_value_type_t = 4;
pub const SCS_VALUE_TYPE_FLOAT: scs_value_type_t = 5;
pub const SCS_VALUE_TYPE_DOUBLE: scs_value_type_t = 6;
pub const SCS_VALUE_TYPE_FVECTOR: scs_value_type_t = 7;
pub const SCS_VALUE_TYPE_DVECTOR: scs_value_type_t = 8;
pub const SCS_VALUE_TYPE_EULER: scs_value_type_t = 9;
pub const SCS_VALUE_TYPE_FPLACEMENT: scs_value_type_t = 10;
pub const SCS_VALUE_TYPE_DPLACEMENT: scs_value_type_t = 11;
pub const SCS_VALUE_TYPE_STRING: scs_value_type_t = 12;
pub const SCS_VALUE_TYPE_S64: scs_value_type_t = 13;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_bool_t {
    pub value: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_s32_t {
    pub value: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_u32_t {
    pub value: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_u64_t {
    pub value: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_s64_t {
    pub value: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_float_t {
    pub value: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_double_t {
    pub value: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_value_string_t {
    pub value: *const c_char,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_fvector_t {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_dvector_t {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// Heading is a 0..1 turn measured counterclockwise from north (0.25 is
/// west); pitch is -0.25..0.25 and roll -0.5..0.5, both in turns.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_euler_t {
    pub heading: f32,
    pub pitch: f32,
    pub roll: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_fplacement_t {
    pub position: scs_value_fvector_t,
    pub orientation: scs_value_euler_t,
}

/// World space: X east, Y up, Z south.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_value_dplacement_t {
    pub position: scs_value_dvector_t,
    pub orientation: scs_value_euler_t,
    pub _padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union scs_value_union_t {
    pub value_bool: scs_value_bool_t,
    pub value_s32: scs_value_s32_t,
    pub value_u32: scs_value_u32_t,
    pub value_u64: scs_value_u64_t,
    pub value_s64: scs_value_s64_t,
    pub value_float: scs_value_float_t,
    pub value_double: scs_value_double_t,
    pub value_fvector: scs_value_fvector_t,
    pub value_dvector: scs_value_dvector_t,
    pub value_euler: scs_value_euler_t,
    pub value_fplacement: scs_value_fplacement_t,
    pub value_dplacement: scs_value_dplacement_t,
    pub value_string: scs_value_string_t,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_value_t {
    pub r#type: scs_value_type_t,
    pub _padding: u32,
    pub value: scs_value_union_t,
}

// ---- scssdk_telemetry_event.h -----------------------------------------------

pub type scs_event_t = u32;
pub const SCS_TELEMETRY_EVENT_INVALID: scs_event_t = 0;
pub const SCS_TELEMETRY_EVENT_FRAME_START: scs_event_t = 1;
pub const SCS_TELEMETRY_EVENT_FRAME_END: scs_event_t = 2;
pub const SCS_TELEMETRY_EVENT_PAUSED: scs_event_t = 3;
pub const SCS_TELEMETRY_EVENT_STARTED: scs_event_t = 4;
pub const SCS_TELEMETRY_EVENT_CONFIGURATION: scs_event_t = 5;
pub const SCS_TELEMETRY_EVENT_GAMEPLAY: scs_event_t = 6;

pub const SCS_TELEMETRY_FRAME_START_FLAG_TIMER_RESTART: u32 = 0x0000_0001;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct scs_telemetry_frame_start_t {
    pub flags: u32,
    pub _padding: u32,
    pub render_time: scs_timestamp_t,
    pub simulation_time: scs_timestamp_t,
    pub paused_simulation_time: scs_timestamp_t,
}

/// `scs_named_value_t`: an attribute of a configuration, by name.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_named_value_t {
    /// Null in the entry that ends the attribute list.
    pub name: *const c_char,
    pub index: u32,
    pub value: scs_value_t,
}

/// `scs_telemetry_configuration_t`: the information of `SCS_TELEMETRY_EVENT_CONFIGURATION`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_telemetry_configuration_t {
    pub id: *const c_char,
    /// Entries up to one whose `name` is null.
    pub attributes: *const scs_named_value_t,
}

/// `scs_telemetry_gameplay_event_t`, the information of
/// `SCS_TELEMETRY_EVENT_GAMEPLAY`: laid out like a configuration.
pub type scs_telemetry_gameplay_event_t = scs_telemetry_configuration_t;

/// The configurations read by the plugin (`scssdk_telemetry_common_configs.h`).
pub mod configs {
    use super::CStr;

    pub const JOB: &CStr = c"job";
    /// string, id of the destination city (`lyon`); empty or absent without a job
    pub const JOB_DESTINATION_CITY_ID: &CStr = c"destination.city.id";
    /// string, id of the destination company (`tradeaux`)
    pub const JOB_DESTINATION_COMPANY_ID: &CStr = c"destination.company.id";
    /// string, id of the source city
    pub const JOB_SOURCE_CITY_ID: &CStr = c"source.city.id";
    /// string, id of the source company
    pub const JOB_SOURCE_COMPANY_ID: &CStr = c"source.company.id";

    /// The configuration that describes the player's truck.
    pub const TRUCK: &CStr = c"truck";
    /// float, liters the tank holds
    pub const TRUCK_FUEL_CAPACITY: &CStr = c"fuel.capacity";
}

pub type scs_telemetry_event_callback_t =
    unsafe extern "system" fn(scs_event_t, *const c_void, scs_context_t);

pub type scs_telemetry_register_for_event_t = unsafe extern "system" fn(
    scs_event_t,
    scs_telemetry_event_callback_t,
    scs_context_t,
) -> scs_result_t;

pub type scs_telemetry_unregister_from_event_t =
    unsafe extern "system" fn(scs_event_t) -> scs_result_t;

// ---- scssdk_telemetry_channel.h ---------------------------------------------

pub const SCS_TELEMETRY_CHANNEL_FLAG_NONE: u32 = 0x0000_0000;
pub const SCS_TELEMETRY_CHANNEL_FLAG_EACH_FRAME: u32 = 0x0000_0001;
pub const SCS_TELEMETRY_CHANNEL_FLAG_NO_VALUE: u32 = 0x0000_0002;

/// `value` is null if and only if `NO_VALUE` was requested and the value is
/// currently unavailable.
pub type scs_telemetry_channel_callback_t =
    unsafe extern "system" fn(*const c_char, u32, *const scs_value_t, scs_context_t);

pub type scs_telemetry_register_for_channel_t = unsafe extern "system" fn(
    *const c_char,
    u32,
    scs_value_type_t,
    u32,
    scs_telemetry_channel_callback_t,
    scs_context_t,
) -> scs_result_t;

pub type scs_telemetry_unregister_from_channel_t =
    unsafe extern "system" fn(*const c_char, u32, scs_value_type_t) -> scs_result_t;

// ---- scssdk_telemetry.h -----------------------------------------------------

pub const SCS_TELEMETRY_VERSION_1_00: u32 = scs_make_version(1, 0);
pub const SCS_TELEMETRY_VERSION_1_01: u32 = scs_make_version(1, 1);

/// `scs_telemetry_init_params_v100_t`; the 1.01 structure is identical.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_telemetry_init_params_v100_t {
    pub common: scs_sdk_init_params_v100_t,
    pub register_for_event: Option<scs_telemetry_register_for_event_t>,
    pub unregister_from_event: Option<scs_telemetry_unregister_from_event_t>,
    pub register_for_channel: Option<scs_telemetry_register_for_channel_t>,
    pub unregister_from_channel: Option<scs_telemetry_unregister_from_channel_t>,
}

// ---- scssdk_input_event.h ---------------------------------------------------

/// The value of an event, of the type its input was registered with.
#[repr(C)]
#[derive(Clone, Copy)]
pub union scs_input_event_value_t {
    pub value_bool: scs_value_bool_t,
    pub value_float: scs_value_float_t,
    pub _sizing_for_future_extensions: [f32; 6],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_input_event_t {
    /// Zero-based index in the device's inputs.
    pub input_index: u32,
    pub value: scs_input_event_value_t,
}

pub const SCS_INPUT_EVENT_CALLBACK_FLAG_FIRST_IN_FRAME: u32 = 0x0000_0001;
/// Comes with `FIRST_IN_FRAME`.
pub const SCS_INPUT_EVENT_CALLBACK_FLAG_FIRST_AFTER_ACTIVATION: u32 = 0x0000_0002;

/// Called on the main thread in each frame while the device is active, until
/// it returns `SCS_RESULT_NOT_FOUND`. Any result but that and `SCS_RESULT_OK`
/// disconnects the device.
pub type scs_input_event_callback_t =
    unsafe extern "system" fn(*mut scs_input_event_t, u32, scs_context_t) -> scs_result_t;

// ---- scssdk_input_device.h --------------------------------------------------

pub type scs_input_device_type_t = u32;
/// Bound by the player in the game's options.
pub const SCS_INPUT_DEVICE_TYPE_GENERIC: scs_input_device_type_t = 1;
/// Its inputs work the game's mixes of the same name, with nothing to bind.
pub const SCS_INPUT_DEVICE_TYPE_SEMANTICAL: scs_input_device_type_t = 2;

pub const SCS_INPUT_MAX_INPUT_COUNT: usize = 400;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_input_device_input_t {
    /// Lower-case English letters, digits and underscores.
    pub name: *const c_char,
    /// English letters, digits, underscores, spaces and dots.
    pub display_name: *const c_char,
    /// `SCS_VALUE_TYPE_BOOL` or `SCS_VALUE_TYPE_FLOAT`.
    pub value_type: scs_value_type_t,
    #[cfg(target_pointer_width = "64")]
    pub _padding: u32,
}

pub type scs_input_active_callback_t = unsafe extern "system" fn(u8, scs_context_t);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_input_device_t {
    /// Unique among all input plugins.
    pub name: *const c_char,
    pub display_name: *const c_char,
    pub r#type: scs_input_device_type_t,
    pub input_count: u32,
    pub inputs: *const scs_input_device_input_t,
    pub callback_context: scs_context_t,
    pub input_active_callback: Option<scs_input_active_callback_t>,
    pub input_event_callback: Option<scs_input_event_callback_t>,
}

/// Only to be called from `scs_input_init`. The structure is read during the call.
pub type scs_input_register_device_t =
    unsafe extern "system" fn(*const scs_input_device_t) -> scs_result_t;

// ---- scssdk_input.h ---------------------------------------------------------

pub const SCS_INPUT_VERSION_1_00: u32 = scs_make_version(1, 0);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct scs_input_init_params_v100_t {
    pub common: scs_sdk_init_params_v100_t,
    pub register_device: Option<scs_input_register_device_t>,
}

// ---- Channel names (common/scssdk_telemetry_*_channels.h) --------------------

/// Types noted are the types the headers document for each channel.
pub mod channels {
    use super::CStr;

    /// dplacement
    pub const TRUCK_WORLD_PLACEMENT: &CStr = c"truck.world.placement";
    /// float, m/s, negative when reversing
    pub const TRUCK_SPEED: &CStr = c"truck.speed";
    /// float
    pub const TRUCK_ENGINE_RPM: &CStr = c"truck.engine.rpm";
    /// s32, >0 forward, 0 neutral, <0 reverse
    pub const TRUCK_ENGINE_GEAR: &CStr = c"truck.engine.gear";
    /// float, 0..1
    pub const TRUCK_EFFECTIVE_STEERING: &CStr = c"truck.effective.steering";
    /// float, 0..1
    pub const TRUCK_EFFECTIVE_THROTTLE: &CStr = c"truck.effective.throttle";
    /// float, 0..1
    pub const TRUCK_EFFECTIVE_BRAKE: &CStr = c"truck.effective.brake";
    /// float, 0..1
    pub const TRUCK_EFFECTIVE_CLUTCH: &CStr = c"truck.effective.clutch";
    /// float, m/s, 0 when off
    pub const TRUCK_CRUISE_CONTROL: &CStr = c"truck.cruise_control";
    /// float, liters
    pub const TRUCK_FUEL_AMOUNT: &CStr = c"truck.fuel.amount";
    /// bool, the low fuel warning is lit
    pub const TRUCK_FUEL_WARNING: &CStr = c"truck.fuel.warning";
    /// float, km the fuel in the tank is estimated to last
    pub const TRUCK_FUEL_RANGE: &CStr = c"truck.fuel.range";
    /// s32, in-game minutes until the driver has to rest
    pub const REST_STOP: &CStr = c"rest.stop";
    /// float, km
    pub const TRUCK_ODOMETER: &CStr = c"truck.odometer";
    /// float, meters
    pub const TRUCK_NAVIGATION_DISTANCE: &CStr = c"truck.navigation.distance";
    /// float, seconds
    pub const TRUCK_NAVIGATION_TIME: &CStr = c"truck.navigation.time";
    /// float, m/s
    pub const TRUCK_NAVIGATION_SPEED_LIMIT: &CStr = c"truck.navigation.speed.limit";
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{align_of, offset_of, size_of};

    // Expected sizes are the 64-bit column of the headers' `scs_check_size`.

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn value_layouts_match_the_headers() {
        assert_eq!(size_of::<scs_value_s32_t>(), 4);
        assert_eq!(size_of::<scs_value_u32_t>(), 4);
        assert_eq!(size_of::<scs_value_u64_t>(), 8);
        assert_eq!(size_of::<scs_value_s64_t>(), 8);
        assert_eq!(size_of::<scs_value_float_t>(), 4);
        assert_eq!(size_of::<scs_value_double_t>(), 8);
        assert_eq!(size_of::<scs_value_fvector_t>(), 12);
        assert_eq!(size_of::<scs_value_dvector_t>(), 24);
        assert_eq!(size_of::<scs_value_fplacement_t>(), 24);
        assert_eq!(size_of::<scs_value_dplacement_t>(), 40);
        assert_eq!(size_of::<scs_value_string_t>(), 8);
        assert_eq!(size_of::<scs_value_t>(), 48);
        assert_eq!(align_of::<scs_value_t>(), 8);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn value_offsets_match_the_headers() {
        assert_eq!(offset_of!(scs_value_t, r#type), 0);
        assert_eq!(offset_of!(scs_value_t, value), 8);
        assert_eq!(offset_of!(scs_value_dplacement_t, orientation), 24);
        assert_eq!(offset_of!(scs_value_dplacement_t, _padding), 36);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn init_params_layout_matches_the_headers() {
        assert_eq!(size_of::<scs_sdk_init_params_v100_t>(), 32);
        assert_eq!(offset_of!(scs_sdk_init_params_v100_t, game_version), 16);
        assert_eq!(offset_of!(scs_sdk_init_params_v100_t, log), 24);
        assert_eq!(size_of::<scs_telemetry_init_params_v100_t>(), 64);
        assert_eq!(
            offset_of!(scs_telemetry_init_params_v100_t, register_for_event),
            32
        );
        assert_eq!(
            offset_of!(scs_telemetry_init_params_v100_t, register_for_channel),
            48
        );
    }

    #[test]
    fn frame_start_layout_matches_the_headers() {
        assert_eq!(size_of::<scs_named_value_t>(), 64);
        assert_eq!(offset_of!(scs_named_value_t, value), 16);
        assert_eq!(size_of::<scs_telemetry_configuration_t>(), 16);
        assert_eq!(size_of::<scs_telemetry_frame_start_t>(), 32);
        assert_eq!(offset_of!(scs_telemetry_frame_start_t, render_time), 8);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn input_layouts_match_the_headers() {
        assert_eq!(size_of::<scs_input_event_t>(), 28);
        assert_eq!(offset_of!(scs_input_event_t, value), 4);
        assert_eq!(size_of::<scs_input_device_input_t>(), 24);
        assert_eq!(size_of::<scs_input_device_t>(), 56);
        assert_eq!(offset_of!(scs_input_device_t, inputs), 24);
        assert_eq!(offset_of!(scs_input_device_t, input_event_callback), 48);
        assert_eq!(size_of::<scs_input_init_params_v100_t>(), 40);
        assert_eq!(
            offset_of!(scs_input_init_params_v100_t, register_device),
            32
        );
    }

    #[test]
    fn option_function_pointers_use_the_null_niche() {
        assert_eq!(
            size_of::<Option<scs_telemetry_register_for_event_t>>(),
            size_of::<usize>()
        );
    }

    #[test]
    fn versions_compose_like_the_macro() {
        assert_eq!(SCS_TELEMETRY_VERSION_1_01, 0x0001_0001);
        assert_eq!(scs_major_version(SCS_TELEMETRY_VERSION_1_01), 1);
        assert_eq!(scs_minor_version(SCS_TELEMETRY_VERSION_1_01), 1);
    }

    #[test]
    fn channel_names_are_the_documented_strings() {
        assert_eq!(channels::TRUCK_SPEED.to_bytes(), b"truck.speed");
        assert_eq!(
            channels::TRUCK_WORLD_PLACEMENT.to_bytes(),
            b"truck.world.placement"
        );
    }
}
