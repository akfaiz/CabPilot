//! The FFI shell: SDK entry points, callback registration and publishing.
//!
//! Runs inside the game process on the game's main thread, so everything here
//! is short, allocation-light and never blocks: no I/O, no network, no waiting
//! on the companion. The only shared state is the lock-free region from
//! `telemetry-ipc`. No Rust panic may cross the FFI boundary: every exported
//! function and callback runs inside [`guarded`].

use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use scs_sdk_sys::{
    SCS_RESULT_GENERIC_ERROR, SCS_RESULT_INVALID_PARAMETER, SCS_RESULT_OK, SCS_RESULT_UNSUPPORTED,
    SCS_TELEMETRY_CHANNEL_FLAG_NO_VALUE, SCS_TELEMETRY_EVENT_CONFIGURATION,
    SCS_TELEMETRY_EVENT_FRAME_END, SCS_TELEMETRY_EVENT_FRAME_START, SCS_TELEMETRY_EVENT_PAUSED,
    SCS_TELEMETRY_EVENT_STARTED, SCS_U32_NIL, SCS_VALUE_TYPE_DPLACEMENT, SCS_VALUE_TYPE_FLOAT,
    SCS_VALUE_TYPE_S32, SCS_VALUE_TYPE_STRING, channels, configs, scs_context_t, scs_log_t,
    scs_major_version, scs_named_value_t, scs_result_t, scs_telemetry_configuration_t,
    scs_telemetry_frame_start_t, scs_telemetry_init_params_v100_t, scs_value_t, scs_value_type_t,
};
use telemetry_ipc::frame::valid;
use telemetry_ipc::mapping::NamedMapping;
use telemetry_ipc::{DEFAULT_MAPPING_NAME, FrameWriter};

use crate::collector::{Channel, Collector, JobPlaces, Value};

struct Plugin {
    writer: FrameWriter<NamedMapping>,
    collector: Collector,
}

static PLUGIN: Mutex<Option<Plugin>> = Mutex::new(None);

/// Run `body`, converting a panic into `fallback` instead of unwinding into
/// the game.
fn guarded<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or(fallback)
}

fn with_plugin(body: impl FnOnce(&mut Plugin)) {
    let mut guard = PLUGIN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(plugin) = guard.as_mut() {
        body(plugin);
    }
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// Channels and the SDK value type each is requested as.
const CHANNEL_TABLE: [(Channel, &CStr, scs_value_type_t); 14] = [
    (
        Channel::WorldPlacement,
        channels::TRUCK_WORLD_PLACEMENT,
        SCS_VALUE_TYPE_DPLACEMENT,
    ),
    (Channel::Speed, channels::TRUCK_SPEED, SCS_VALUE_TYPE_FLOAT),
    (
        Channel::EngineRpm,
        channels::TRUCK_ENGINE_RPM,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::EngineGear,
        channels::TRUCK_ENGINE_GEAR,
        SCS_VALUE_TYPE_S32,
    ),
    (
        Channel::Steering,
        channels::TRUCK_EFFECTIVE_STEERING,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::Throttle,
        channels::TRUCK_EFFECTIVE_THROTTLE,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::Brake,
        channels::TRUCK_EFFECTIVE_BRAKE,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::Clutch,
        channels::TRUCK_EFFECTIVE_CLUTCH,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::CruiseControl,
        channels::TRUCK_CRUISE_CONTROL,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::Fuel,
        channels::TRUCK_FUEL_AMOUNT,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::Odometer,
        channels::TRUCK_ODOMETER,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::NavDistance,
        channels::TRUCK_NAVIGATION_DISTANCE,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::NavTime,
        channels::TRUCK_NAVIGATION_TIME,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (
        Channel::NavSpeedLimit,
        channels::TRUCK_NAVIGATION_SPEED_LIMIT,
        SCS_VALUE_TYPE_FLOAT,
    ),
];

/// Write one line to the game's log. Only used during init and shutdown.
fn log(sink: Option<scs_log_t>, kind: i32, message: &str) {
    let (Some(sink), Ok(text)) = (sink, CString::new(message)) else {
        return;
    };
    // SAFETY: `sink` is the SDK's logging function and `text` is a valid
    // NUL-terminated string that outlives the call.
    unsafe { sink(kind, text.as_ptr()) };
}

/// Decode a channel callback value into the collector's plain representation.
///
/// # Safety
///
/// `value` must be null or point to a valid `scs_value_t` for this call.
unsafe fn decode(channel: Channel, value: *const scs_value_t) -> Option<Value> {
    // SAFETY: guaranteed by the caller.
    let value = unsafe { value.as_ref() }?;
    // SAFETY: each union field is read only after `type` says it is the active one.
    unsafe {
        match (channel, value.r#type) {
            (Channel::WorldPlacement, SCS_VALUE_TYPE_DPLACEMENT) => {
                let placement = value.value.value_dplacement;
                Some(Value::Placement {
                    x: placement.position.x,
                    y: placement.position.y,
                    z: placement.position.z,
                    heading: placement.orientation.heading,
                    pitch: placement.orientation.pitch,
                    roll: placement.orientation.roll,
                })
            }
            (Channel::EngineGear, SCS_VALUE_TYPE_S32) => {
                Some(Value::Int(value.value.value_s32.value))
            }
            (Channel::WorldPlacement | Channel::EngineGear, _) => None,
            (_, SCS_VALUE_TYPE_FLOAT) => Some(Value::Float(value.value.value_float.value)),
            _ => None,
        }
    }
}

unsafe extern "system" fn on_channel(
    _name: *const c_char,
    _index: u32,
    value: *const scs_value_t,
    context: scs_context_t,
) {
    guarded((), || {
        let Some(channel) = Channel::from_context(context as usize) else {
            return;
        };
        // SAFETY: the game passes null or a valid value for the callback's duration.
        let decoded = unsafe { decode(channel, value) };
        with_plugin(|plugin| plugin.collector.set_channel(channel, decoded));
    });
}

/// Most attributes read from one configuration. The job has about a dozen.
const MAX_ATTRIBUTES: usize = 64;
/// Longest id read: a token holds twelve characters, so a longer id has none.
const MAX_ID_BYTES: usize = 64;

/// The string value of a configuration attribute, if it is one and is short.
///
/// # Safety
///
/// `attribute` must be a valid entry of the game's attribute list.
unsafe fn attribute_text(attribute: &scs_named_value_t) -> Option<String> {
    if attribute.value.r#type != SCS_VALUE_TYPE_STRING {
        return None;
    }
    // SAFETY: the type says the string member is the active one.
    let text = unsafe { attribute.value.value.value_string.value };
    if text.is_null() {
        return None;
    }
    // SAFETY: the SDK promises a NUL-terminated string for a string value.
    let bytes = unsafe { CStr::from_ptr(text) }.to_bytes();
    (bytes.len() <= MAX_ID_BYTES).then(|| String::from_utf8_lossy(bytes).into_owned())
}

/// Read the places out of the game's `job` configuration.
///
/// # Safety
///
/// `info` must be null or point to a valid `scs_telemetry_configuration_t`
/// whose attribute list ends with an entry that has no name.
unsafe fn on_configuration(info: *const c_void) {
    // SAFETY: guaranteed by the caller.
    let Some(configuration) = (unsafe { info.cast::<scs_telemetry_configuration_t>().as_ref() })
    else {
        return;
    };
    if configuration.id.is_null()
        // SAFETY: the SDK passes a NUL-terminated id.
        || unsafe { CStr::from_ptr(configuration.id) } != configs::JOB
    {
        return;
    }
    let (mut destination_city, mut destination_company) = (None, None);
    let (mut source_city, mut source_company) = (None, None);
    let mut at = configuration.attributes;
    for _ in 0..MAX_ATTRIBUTES {
        // SAFETY: the list is valid up to its terminating entry, and we stop there.
        let Some(attribute) = (unsafe { at.as_ref() }) else {
            break;
        };
        if attribute.name.is_null() {
            break;
        }
        // SAFETY: a non-null name is a NUL-terminated string.
        let name = unsafe { CStr::from_ptr(attribute.name) };
        let slot = if name == configs::JOB_DESTINATION_CITY_ID {
            Some(&mut destination_city)
        } else if name == configs::JOB_DESTINATION_COMPANY_ID {
            Some(&mut destination_company)
        } else if name == configs::JOB_SOURCE_CITY_ID {
            Some(&mut source_city)
        } else if name == configs::JOB_SOURCE_COMPANY_ID {
            Some(&mut source_company)
        } else {
            None
        };
        if let Some(slot) = slot {
            // SAFETY: `attribute` is a valid entry.
            *slot = unsafe { attribute_text(attribute) };
        }
        // SAFETY: the entry after a named one exists (the list ends with an unnamed one).
        at = unsafe { at.add(1) };
    }
    with_plugin(|plugin| {
        plugin.collector.set_job(JobPlaces {
            destination_city: destination_city.as_deref(),
            destination_company: destination_company.as_deref(),
            source_city: source_city.as_deref(),
            source_company: source_company.as_deref(),
        });
    });
}

unsafe extern "system" fn on_event(event: u32, info: *const c_void, _context: scs_context_t) {
    guarded((), || match event {
        // SAFETY: for this event the game passes a `scs_telemetry_configuration_t`.
        SCS_TELEMETRY_EVENT_CONFIGURATION => unsafe { on_configuration(info) },
        SCS_TELEMETRY_EVENT_FRAME_START => {
            // SAFETY: for this event the game passes a `scs_telemetry_frame_start_t`.
            let Some(start) = (unsafe { info.cast::<scs_telemetry_frame_start_t>().as_ref() })
            else {
                return;
            };
            let (render, simulation, paused) = (
                start.render_time,
                start.simulation_time,
                start.paused_simulation_time,
            );
            with_plugin(|plugin| plugin.collector.on_frame_start(render, simulation, paused));
        }
        SCS_TELEMETRY_EVENT_FRAME_END => with_plugin(|plugin| {
            plugin
                .writer
                .publish(plugin.collector.frame(), unix_millis());
        }),
        SCS_TELEMETRY_EVENT_PAUSED => with_plugin(|plugin| plugin.collector.on_paused()),
        SCS_TELEMETRY_EVENT_STARTED => with_plugin(|plugin| plugin.collector.on_started()),
        _ => {}
    });
}

/// Initialize telemetry, publishing into the mapping called `mapping_name`.
///
/// This is `scs_telemetry_init` with the mapping name as a parameter so tests
/// can use a private mapping instead of the real one.
///
/// # Safety
///
/// `params` must be null or point to a valid init-parameters structure whose
/// function pointers and strings stay valid for the call.
pub unsafe fn init_with_mapping(
    mapping_name: &str,
    version: u32,
    params: *const scs_telemetry_init_params_v100_t,
) -> scs_result_t {
    // SAFETY: guaranteed by the caller.
    let Some(params) = (unsafe { params.as_ref() }) else {
        return SCS_RESULT_INVALID_PARAMETER;
    };
    if scs_major_version(version) != 1 {
        return SCS_RESULT_UNSUPPORTED;
    }
    let (Some(register_event), Some(register_channel)) =
        (params.register_for_event, params.register_for_channel)
    else {
        return SCS_RESULT_INVALID_PARAMETER;
    };
    let sink = params.common.log;
    let game_id = if params.common.game_id.is_null() {
        String::new()
    } else {
        // SAFETY: the SDK promises a NUL-terminated string that is never null.
        unsafe { CStr::from_ptr(params.common.game_id) }
            .to_string_lossy()
            .into_owned()
    };

    // The game may initialize again without unloading the plugin.
    shutdown();

    let mapping = match NamedMapping::create(mapping_name) {
        Ok(mapping) => mapping,
        Err(error) => {
            log(
                sink,
                2,
                &format!("[CabPilot] cannot create shared memory: {error}"),
            );
            return SCS_RESULT_GENERIC_ERROR;
        }
    };

    let mut registered = Vec::with_capacity(CHANNEL_TABLE.len());
    for (channel, name, value_type) in CHANNEL_TABLE {
        // SAFETY: `register_channel` is the SDK function; `name` is a static
        // C string; the context carries only the channel id, never a pointer.
        let result = unsafe {
            register_channel(
                name.as_ptr(),
                SCS_U32_NIL,
                value_type,
                SCS_TELEMETRY_CHANNEL_FLAG_NO_VALUE,
                on_channel,
                channel as usize as scs_context_t,
            )
        };
        if result == SCS_RESULT_OK {
            registered.push(channel);
        } else {
            log(
                sink,
                1,
                &format!("[CabPilot] channel {name:?} unavailable (code {result})"),
            );
        }
    }

    let generation = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |elapsed| elapsed.as_nanos() as u64);
    let capabilities = Collector::capabilities(&registered) | valid::JOB;
    let writer = FrameWriter::initialize(mapping, generation, capabilities);
    *PLUGIN.lock().unwrap_or_else(PoisonError::into_inner) = Some(Plugin {
        writer,
        collector: Collector::new(&game_id, params.common.game_version, version),
    });

    for event in [
        SCS_TELEMETRY_EVENT_FRAME_START,
        SCS_TELEMETRY_EVENT_FRAME_END,
        SCS_TELEMETRY_EVENT_PAUSED,
        SCS_TELEMETRY_EVENT_STARTED,
    ] {
        // SAFETY: `register_event` is the SDK function and `on_event` matches
        // the callback type.
        let result = unsafe { register_event(event, on_event, std::ptr::null_mut()) };
        if result != SCS_RESULT_OK {
            log(
                sink,
                2,
                &format!("[CabPilot] cannot register event {event} (code {result})"),
            );
            *PLUGIN.lock().unwrap_or_else(PoisonError::into_inner) = None;
            return SCS_RESULT_GENERIC_ERROR;
        }
    }

    // The job's places are a bonus: without them the dashboard still works.
    // SAFETY: `register_event` is the SDK function and `on_event` matches the callback type.
    let job = unsafe {
        register_event(
            SCS_TELEMETRY_EVENT_CONFIGURATION,
            on_event,
            std::ptr::null_mut(),
        )
    };
    if job != SCS_RESULT_OK {
        log(
            sink,
            1,
            &format!("[CabPilot] job configuration unavailable (code {job})"),
        );
    }

    // Bind the plain-text game log to this IPC publisher, not to a previous
    // game run or a different installation. This is an opaque session id.
    log(sink, 0, &format!("[CabPilot] session {generation:016x}"));
    log(
        sink,
        0,
        &format!(
            "[CabPilot] telemetry plugin ready ({} of {} channels)",
            registered.len(),
            CHANNEL_TABLE.len()
        ),
    );
    SCS_RESULT_OK
}

/// Stop publishing. Leaves a final frame with nothing valid so a connected
/// companion shows "no data" immediately instead of waiting for a timeout.
pub fn shutdown() {
    let mut guard = PLUGIN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(mut plugin) = guard.take() {
        let cleared = plugin.collector.cleared_frame();
        plugin.writer.publish(&cleared, unix_millis());
    }
}

/// SDK entry point: called by the game with the newest API version it supports.
///
/// # Safety
///
/// Called by the game with a valid parameters structure for `version`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn scs_telemetry_init(
    version: u32,
    params: *const c_void,
) -> scs_result_t {
    guarded(SCS_RESULT_GENERIC_ERROR, || {
        // SAFETY: forwarded from the game's contract for this entry point.
        unsafe { init_with_mapping(DEFAULT_MAPPING_NAME, version, params.cast()) }
    })
}

/// SDK entry point: called by the game when telemetry is shut down.
#[unsafe(no_mangle)]
pub extern "system" fn scs_telemetry_shutdown() {
    guarded((), shutdown);
}
