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
    SCS_TELEMETRY_EVENT_FRAME_END, SCS_TELEMETRY_EVENT_FRAME_START, SCS_TELEMETRY_EVENT_GAMEPLAY,
    SCS_TELEMETRY_EVENT_PAUSED, SCS_TELEMETRY_EVENT_STARTED, SCS_U32_NIL, SCS_VALUE_TYPE_BOOL,
    SCS_VALUE_TYPE_DPLACEMENT, SCS_VALUE_TYPE_FLOAT, SCS_VALUE_TYPE_S32, SCS_VALUE_TYPE_S64,
    SCS_VALUE_TYPE_STRING, SCS_VALUE_TYPE_U32, SCS_VALUE_TYPE_U64, channels, scs_context_t,
    scs_log_t, scs_major_version, scs_named_value_t, scs_result_t, scs_telemetry_configuration_t,
    scs_telemetry_frame_start_t, scs_telemetry_gameplay_event_t, scs_telemetry_init_params_v100_t,
    scs_value_t, scs_value_type_t,
};
use telemetry_ipc::frame::valid;
use telemetry_ipc::mapping::NamedMapping;
use telemetry_ipc::{DEFAULT_MAPPING_NAME, FrameWriter, TelemetryDetails};

use crate::collector::{Channel, Collector, Value};
use crate::details::{Attr, Attribute};
use crate::tables::{EXTRA, Subscription, TRAILER};

struct Plugin {
    writer: FrameWriter<NamedMapping>,
    collector: Collector,
}

static PLUGIN: Mutex<Option<Plugin>> = Mutex::new(None);

/// Run `body`, converting a panic into `fallback` instead of unwinding into
/// the game.
pub(crate) fn guarded<T>(fallback: T, body: impl FnOnce() -> T) -> T {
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
const CHANNEL_TABLE: [(Channel, &CStr, scs_value_type_t); 17] = [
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
    (
        Channel::FuelWarning,
        channels::TRUCK_FUEL_WARNING,
        SCS_VALUE_TYPE_BOOL,
    ),
    (
        Channel::FuelRange,
        channels::TRUCK_FUEL_RANGE,
        SCS_VALUE_TYPE_FLOAT,
    ),
    (Channel::RestStop, channels::REST_STOP, SCS_VALUE_TYPE_S32),
];

/// Write one line to the game's log. Only used during init and shutdown.
pub(crate) fn log(sink: Option<scs_log_t>, kind: i32, message: &str) {
    let (Some(sink), Ok(text)) = (sink, CString::new(message)) else {
        return;
    };
    // SAFETY: `sink` is the SDK's logging function and `text` is a valid
    // NUL-terminated string that outlives the call.
    unsafe { sink(kind, text.as_ptr()) };
}

/// Decode a channel callback value into the collector's plain representation.
/// Whether it suits the channel is the collector's call.
///
/// # Safety
///
/// `value` must be null or point to a valid `scs_value_t` for this call.
unsafe fn decode(value: *const scs_value_t) -> Option<Value> {
    // SAFETY: guaranteed by the caller.
    let value = unsafe { value.as_ref() }?;
    // SAFETY: each union field is read only after `type` says it is the active one.
    unsafe {
        match value.r#type {
            SCS_VALUE_TYPE_DPLACEMENT => {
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
            SCS_VALUE_TYPE_BOOL => Some(Value::Bool(value.value.value_bool.value != 0)),
            SCS_VALUE_TYPE_S32 => Some(Value::Int(value.value.value_s32.value)),
            SCS_VALUE_TYPE_U32 => Some(Value::Uint(value.value.value_u32.value)),
            SCS_VALUE_TYPE_FLOAT => Some(Value::Float(value.value.value_float.value)),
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
        let Some(subscription) = Subscription::from_context(context as usize) else {
            return;
        };
        // SAFETY: the game passes null or a valid value for the callback's duration.
        let decoded = unsafe { decode(value) };
        with_plugin(|plugin| match subscription {
            Subscription::Channel(channel) => plugin.collector.set_channel(channel, decoded),
            Subscription::Extra(at) => plugin.collector.set_slot(EXTRA[at].slot, decoded),
            Subscription::Trailer(trailer, at) => {
                plugin
                    .collector
                    .set_trailer(trailer, TRAILER[at].field, decoded);
            }
        });
    });
}

/// Most attributes read from one configuration or event. A truck has a few
/// hundred, several of them per wheel.
const MAX_ATTRIBUTES: usize = 4096;
/// Longest text read from the game. Far more than is kept.
const MAX_TEXT_BYTES: usize = 1024;

/// An attribute's value as a number or a text; `None` for the other shapes.
///
/// # Safety
///
/// `value` must be a value of the game's attribute list.
unsafe fn attribute_value(value: &scs_value_t) -> Option<Attr> {
    // SAFETY: each union field is read only after `type` says it is the active one.
    unsafe {
        let number = match value.r#type {
            SCS_VALUE_TYPE_BOOL => f64::from(value.value.value_bool.value != 0),
            SCS_VALUE_TYPE_S32 => f64::from(value.value.value_s32.value),
            SCS_VALUE_TYPE_U32 => f64::from(value.value.value_u32.value),
            SCS_VALUE_TYPE_U64 => value.value.value_u64.value as f64,
            SCS_VALUE_TYPE_S64 => value.value.value_s64.value as f64,
            SCS_VALUE_TYPE_FLOAT => f64::from(value.value.value_float.value),
            SCS_VALUE_TYPE_STRING => {
                let text = value.value.value_string.value;
                if text.is_null() {
                    return None;
                }
                // The SDK promises a NUL-terminated string for a string value.
                let bytes = CStr::from_ptr(text).to_bytes();
                return (bytes.len() <= MAX_TEXT_BYTES)
                    .then(|| Attr::Text(String::from_utf8_lossy(bytes).into_owned()));
            }
            _ => return None,
        };
        number.is_finite().then_some(Attr::Number(number))
    }
}

/// The id and attributes of a configuration or gameplay event.
///
/// # Safety
///
/// `info` must be null or point to a valid `scs_telemetry_configuration_t`
/// whose attribute list, unless null, ends with an entry that has no name; all
/// of it stays valid for `'a`.
unsafe fn attributes<'a>(info: *const c_void) -> Option<(&'a CStr, Vec<Attribute<'a>>)> {
    // SAFETY: guaranteed by the caller.
    let message = unsafe { info.cast::<scs_telemetry_configuration_t>().as_ref() }?;
    if message.id.is_null() {
        return None;
    }
    // SAFETY: the SDK passes a NUL-terminated id.
    let id = unsafe { CStr::from_ptr(message.id) };
    let mut sent = Vec::new();
    let mut at: *const scs_named_value_t = message.attributes;
    for _ in 0..MAX_ATTRIBUTES {
        // SAFETY: the list is valid up to its terminating entry, and we stop there.
        let Some(attribute) = (unsafe { at.as_ref() }) else {
            break;
        };
        if attribute.name.is_null() {
            break;
        }
        // SAFETY: `attribute` is a valid entry.
        if let Some(value) = unsafe { attribute_value(&attribute.value) } {
            sent.push(Attribute {
                // SAFETY: a non-null name is a NUL-terminated string.
                name: unsafe { CStr::from_ptr(attribute.name) },
                index: attribute.index,
                value,
            });
        }
        // SAFETY: the entry after a named one exists (the list ends with an unnamed one).
        at = unsafe { at.add(1) };
    }
    Some((id, sent))
}

/// Take a configuration or a gameplay event, and publish the details when it
/// changed them.
///
/// # Safety
///
/// As for [`attributes`]; a gameplay event's information is laid out like a
/// configuration's.
unsafe fn on_details(info: *const c_void, gameplay: bool) {
    // SAFETY: guaranteed by the caller.
    let Some((id, sent)) = (unsafe { attributes(info) }) else {
        return;
    };
    with_plugin(|plugin| {
        let changed = if gameplay {
            plugin.collector.gameplay(id.to_bytes(), &sent)
        } else {
            plugin.collector.configuration(id.to_bytes(), &sent)
        };
        if changed {
            plugin.writer.publish_details(plugin.collector.details());
        }
    });
}

const _: () = assert!(
    size_of::<scs_telemetry_gameplay_event_t>() == size_of::<scs_telemetry_configuration_t>()
);

unsafe extern "system" fn on_event(event: u32, info: *const c_void, _context: scs_context_t) {
    guarded((), || match event {
        // SAFETY: for this event the game passes a `scs_telemetry_configuration_t`.
        SCS_TELEMETRY_EVENT_CONFIGURATION => unsafe { on_details(info, false) },
        // SAFETY: for this event the game passes a `scs_telemetry_gameplay_event_t`.
        SCS_TELEMETRY_EVENT_GAMEPLAY => unsafe { on_details(info, true) },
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
    if let Some(error) = mapping.host_error() {
        log(
            sink,
            1,
            &format!("[CabPilot] shared memory is not visible outside Wine: {error}"),
        );
    }

    let mut registered = Vec::with_capacity(CHANNEL_TABLE.len());
    let (mut taken, mut asked) = (0_usize, 0_usize);
    let mut register = |name: &CStr, index: u32, value_type: scs_value_type_t, to: Subscription| {
        asked += 1;
        // SAFETY: `register_channel` is the SDK function; `name` is a static
        // C string; the context carries only a number, never a pointer.
        let result = unsafe {
            register_channel(
                name.as_ptr(),
                index,
                value_type,
                SCS_TELEMETRY_CHANNEL_FLAG_NO_VALUE,
                on_channel,
                to.context() as scs_context_t,
            )
        };
        if result == SCS_RESULT_OK {
            taken += 1;
        } else {
            log(
                sink,
                1,
                &format!("[CabPilot] channel {name:?} unavailable (code {result})"),
            );
        }
        result == SCS_RESULT_OK
    };
    for (channel, name, value_type) in CHANNEL_TABLE {
        let subscription = Subscription::Channel(channel);
        if register(name, SCS_U32_NIL, value_type, subscription) {
            registered.push(channel);
        }
    }
    for (at, extra) in EXTRA.iter().enumerate() {
        let subscription = Subscription::Extra(at);
        register(extra.name, extra.index, extra.value_type, subscription);
    }
    for (at, channel) in TRAILER.iter().enumerate() {
        for (trailer, name) in channel.names.iter().enumerate() {
            let subscription = Subscription::Trailer(trailer, at);
            register(name, SCS_U32_NIL, channel.value_type, subscription);
        }
    }

    let generation = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |elapsed| elapsed.as_nanos() as u64);
    let capabilities = Collector::capabilities(&registered) | valid::JOB | valid::FUEL_CAPACITY;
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

    // Configurations and gameplay events are a bonus: without them the
    // channels still work.
    for (event, what) in [
        (SCS_TELEMETRY_EVENT_CONFIGURATION, "configuration"),
        (SCS_TELEMETRY_EVENT_GAMEPLAY, "gameplay events"),
    ] {
        // SAFETY: `register_event` is the SDK function and `on_event` matches the callback type.
        let result = unsafe { register_event(event, on_event, std::ptr::null_mut()) };
        if result != SCS_RESULT_OK {
            log(
                sink,
                1,
                &format!("[CabPilot] {what} unavailable (code {result})"),
            );
        }
    }

    // Bind the plain-text game log to this IPC publisher, not to a previous
    // game run or a different installation. This is an opaque session id.
    log(sink, 0, &format!("[CabPilot] session {generation:016x}"));
    log(
        sink,
        0,
        &format!("[CabPilot] telemetry plugin ready ({taken} of {asked} channels)"),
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
        plugin.writer.publish_details(&TelemetryDetails::default());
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
