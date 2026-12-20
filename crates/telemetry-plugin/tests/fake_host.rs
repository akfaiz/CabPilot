//! Drives the plugin through its real SDK entry points with a fake game host.
//!
//! The host provides the registration functions the SDK passes to
//! `scs_telemetry_init`, records the callbacks the plugin registers, then plays
//! the game's part: sends events and channel values. A companion-side reader
//! observes the shared memory exactly as the desktop app would.
#![cfg(windows)]

use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;

use cabpilot_telemetry::{init_with_mapping, scs_telemetry_init, shutdown};
use scs_sdk_sys::*;
use telemetry_ipc::frame::{game_kind, game_state, valid};
use telemetry_ipc::mapping::NamedMapping;
use telemetry_ipc::{FrameReader, Snapshot};

struct Registered<F> {
    key: String,
    callback: F,
    context: usize,
}

#[derive(Default)]
struct Host {
    channels: Vec<Registered<scs_telemetry_channel_callback_t>>,
    channel_flags: Vec<u32>,
    events: Vec<Registered<scs_telemetry_event_callback_t>>,
    logs: Vec<String>,
    refuse_channel: Option<&'static str>,
}

static HOST: Mutex<Host> = Mutex::new(Host {
    channels: Vec::new(),
    channel_flags: Vec::new(),
    events: Vec::new(),
    logs: Vec::new(),
    refuse_channel: None,
});

/// Serializes the tests: the plugin keeps one global instance, like the game.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

unsafe extern "system" fn host_register_channel(
    name: *const c_char,
    _index: u32,
    value_type: scs_value_type_t,
    flags: u32,
    callback: scs_telemetry_channel_callback_t,
    context: scs_context_t,
) -> scs_result_t {
    // SAFETY: the plugin passes a valid C string.
    let name = unsafe { CStr::from_ptr(name) }.to_str().unwrap().to_owned();
    let mut host = HOST.lock().unwrap();
    if host.refuse_channel == Some(name.as_str()) {
        return SCS_RESULT_NOT_FOUND;
    }
    // The plugin must request exactly the type the SDK documents.
    let expected = match name.as_str() {
        "truck.world.placement" => SCS_VALUE_TYPE_DPLACEMENT,
        "truck.engine.gear" => SCS_VALUE_TYPE_S32,
        _ => SCS_VALUE_TYPE_FLOAT,
    };
    assert_eq!(
        value_type, expected,
        "wrong value type requested for {name}"
    );
    host.channel_flags.push(flags);
    host.channels.push(Registered {
        key: name,
        callback,
        context: context as usize,
    });
    SCS_RESULT_OK
}

unsafe extern "system" fn host_unregister_channel(
    _: *const c_char,
    _: u32,
    _: u32,
) -> scs_result_t {
    SCS_RESULT_OK
}

unsafe extern "system" fn host_register_event(
    event: scs_event_t,
    callback: scs_telemetry_event_callback_t,
    context: scs_context_t,
) -> scs_result_t {
    HOST.lock().unwrap().events.push(Registered {
        key: event.to_string(),
        callback,
        context: context as usize,
    });
    SCS_RESULT_OK
}

unsafe extern "system" fn host_unregister_event(_: scs_event_t) -> scs_result_t {
    SCS_RESULT_OK
}

unsafe extern "system" fn host_log(_kind: scs_log_type_t, message: *const c_char) {
    // SAFETY: the plugin passes a valid C string.
    let text = unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned();
    HOST.lock().unwrap().logs.push(text);
}

fn init_params(game_id: &'static CStr) -> scs_telemetry_init_params_v100_t {
    scs_telemetry_init_params_v100_t {
        common: scs_sdk_init_params_v100_t {
            game_name: c"Euro Truck Simulator 2".as_ptr(),
            game_id: game_id.as_ptr(),
            game_version: scs_make_version(1, 22),
            #[cfg(target_pointer_width = "64")]
            _padding: 0,
            log: Some(host_log),
        },
        register_for_event: Some(host_register_event),
        unregister_from_event: Some(host_unregister_event),
        register_for_channel: Some(host_register_channel),
        unregister_from_channel: Some(host_unregister_channel),
    }
}

fn reset_host() {
    *HOST.lock().unwrap() = Host::default();
}

fn mapping_name(tag: &str) -> String {
    format!(
        "Local\\akfaiz.CabPilot.Test.plugin.{tag}.{}",
        std::process::id()
    )
}

fn channel_names() -> Vec<String> {
    HOST.lock()
        .unwrap()
        .channels
        .iter()
        .map(|c| c.key.clone())
        .collect()
}

/// Deliver a value to the channel the plugin registered under `name`.
fn send_channel(name: &str, value: Option<scs_value_t>) {
    let (callback, context) = {
        let host = HOST.lock().unwrap();
        let entry = host
            .channels
            .iter()
            .find(|c| c.key == name)
            .expect("channel registered");
        (entry.callback, entry.context)
    };
    let pointer = value
        .as_ref()
        .map_or(std::ptr::null(), |value| value as *const _);
    let c_name = std::ffi::CString::new(name).unwrap();
    // SAFETY: the callback is the plugin's; the pointers are valid for the call.
    unsafe {
        callback(
            c_name.as_ptr(),
            SCS_U32_NIL,
            pointer,
            context as scs_context_t,
        )
    };
}

fn send_event(event: scs_event_t, info: *const c_void) {
    let (callback, context) = {
        let host = HOST.lock().unwrap();
        let entry = host
            .events
            .iter()
            .find(|e| e.key == event.to_string())
            .expect("event registered");
        (entry.callback, entry.context)
    };
    // SAFETY: the callback is the plugin's; `info` is valid for this event.
    unsafe { callback(event, info, context as scs_context_t) };
}

fn float(value: f32) -> scs_value_t {
    scs_value_t {
        r#type: SCS_VALUE_TYPE_FLOAT,
        _padding: 0,
        value: scs_value_union_t {
            value_float: scs_value_float_t { value },
        },
    }
}

fn gear(value: i32) -> scs_value_t {
    scs_value_t {
        r#type: SCS_VALUE_TYPE_S32,
        _padding: 0,
        value: scs_value_union_t {
            value_s32: scs_value_s32_t { value },
        },
    }
}

fn placement(x: f64, y: f64, z: f64, heading: f32) -> scs_value_t {
    scs_value_t {
        r#type: SCS_VALUE_TYPE_DPLACEMENT,
        _padding: 0,
        value: scs_value_union_t {
            value_dplacement: scs_value_dplacement_t {
                position: scs_value_dvector_t { x, y, z },
                orientation: scs_value_euler_t {
                    heading,
                    pitch: 0.0,
                    roll: 0.0,
                },
                _padding: 0,
            },
        },
    }
}

fn frame_start(render: u64, simulation: u64, paused: u64) {
    let start = scs_telemetry_frame_start_t {
        flags: 0,
        _padding: 0,
        render_time: render,
        simulation_time: simulation,
        paused_simulation_time: paused,
    };
    send_event(
        SCS_TELEMETRY_EVENT_FRAME_START,
        (&start as *const scs_telemetry_frame_start_t).cast(),
    );
}

fn frame_end() {
    send_event(SCS_TELEMETRY_EVENT_FRAME_END, std::ptr::null());
}

fn open_reader(name: &str) -> FrameReader<NamedMapping> {
    FrameReader::open(NamedMapping::open_read_only(name).expect("mapping exists"))
        .expect("valid header")
}

fn read(reader: &FrameReader<NamedMapping>) -> Snapshot {
    reader.read().expect("a frame was published")
}

#[test]
fn full_session_through_the_sdk_entry_points() {
    let _serial = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    reset_host();
    let name = mapping_name("session");
    let params = init_params(c"eut2");

    // SAFETY: `params` is a valid init structure for API 1.01.
    let result = unsafe { init_with_mapping(&name, SCS_TELEMETRY_VERSION_1_01, &params) };
    assert_eq!(result, SCS_RESULT_OK);

    // Every documented channel is requested, with `no_value` so unavailability is reported.
    let names = channel_names();
    assert_eq!(names.len(), 14);
    for expected in [
        "truck.speed",
        "truck.world.placement",
        "truck.engine.gear",
        "truck.navigation.speed.limit",
    ] {
        assert!(
            names.iter().any(|n| n == expected),
            "{expected} not registered"
        );
    }
    assert!(
        HOST.lock()
            .unwrap()
            .channel_flags
            .iter()
            .all(|f| f & SCS_TELEMETRY_CHANNEL_FLAG_NO_VALUE != 0)
    );
    assert!(
        HOST.lock()
            .unwrap()
            .logs
            .iter()
            .any(|l| l.contains("ready (14 of 14"))
    );

    let reader = open_reader(&name);
    assert_eq!(
        reader.read(),
        None,
        "nothing is published before the first frame ends"
    );

    // A normal driving frame.
    send_event(SCS_TELEMETRY_EVENT_STARTED, std::ptr::null());
    frame_start(1_000, 2_000, 3_000);
    send_channel("truck.speed", Some(float(22.5)));
    send_channel("truck.engine.rpm", Some(float(1450.0)));
    send_channel("truck.engine.gear", Some(gear(-2)));
    send_channel(
        "truck.world.placement",
        Some(placement(12480.5, 32.0, -8210.25, 0.75)),
    );
    frame_end();

    let snapshot = read(&reader);
    let frame = snapshot.frame;
    assert_eq!(snapshot.sequence, 1);
    assert_eq!(frame.game_kind, game_kind::ETS2);
    assert_eq!(frame.game_version, scs_make_version(1, 22));
    assert_eq!(frame.telemetry_version, SCS_TELEMETRY_VERSION_1_01);
    assert_eq!(frame.game_state, game_state::DRIVING);
    assert_eq!(
        (
            frame.render_time_us,
            frame.simulation_time_us,
            frame.paused_simulation_time_us
        ),
        (1_000, 2_000, 3_000)
    );
    assert!(frame.has(valid::SPEED | valid::ENGINE_RPM | valid::ENGINE_GEAR | valid::POSE));
    assert_eq!(frame.speed_mps, 22.5);
    assert_eq!(frame.engine_rpm, 1450.0);
    assert_eq!(frame.engine_gear, -2);
    assert_eq!(
        (frame.position_x, frame.position_y, frame.position_z),
        (12480.5, 32.0, -8210.25)
    );
    assert_eq!(frame.heading_turns, 0.75);
    assert!(
        !frame.has(valid::FUEL),
        "a channel never reported must stay absent, not zero"
    );

    // The game reports a value as unavailable: it must become absent.
    frame_start(1_100, 2_100, 3_100);
    send_channel("truck.speed", None);
    frame_end();
    let frame = read(&reader).frame;
    assert!(!frame.has(valid::SPEED));
    assert!(
        frame.has(valid::ENGINE_RPM),
        "other channels are unaffected"
    );

    // Garbage from the game is dropped instead of published.
    send_channel("truck.engine.rpm", Some(float(f32::NAN)));
    send_channel("truck.fuel.amount", Some(gear(7)));
    frame_end();
    let frame = read(&reader).frame;
    assert!(!frame.has(valid::ENGINE_RPM));
    assert!(!frame.has(valid::FUEL));

    // Pause: frames keep flowing, state says paused.
    send_event(SCS_TELEMETRY_EVENT_PAUSED, std::ptr::null());
    frame_end();
    let snapshot = read(&reader);
    assert_eq!(snapshot.frame.game_state, game_state::PAUSED);
    assert_eq!(snapshot.sequence, 4, "a paused game still publishes frames");

    // Shutdown leaves a cleared frame behind for a still-connected companion.
    shutdown();
    let cleared = read(&reader).frame;
    assert_eq!(cleared.valid, 0);
    assert_eq!(cleared.game_state, game_state::UNKNOWN);
    // Callbacks arriving after shutdown must be harmless.
    send_channel("truck.speed", Some(float(99.0)));
    frame_end();
}

#[test]
fn a_refused_channel_is_logged_and_left_out_of_capabilities() {
    let _serial = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    reset_host();
    HOST.lock().unwrap().refuse_channel = Some("truck.navigation.time");
    let name = mapping_name("refused");
    let params = init_params(c"ats");

    // SAFETY: `params` is a valid init structure for API 1.00.
    let result = unsafe { init_with_mapping(&name, SCS_TELEMETRY_VERSION_1_00, &params) };
    assert_eq!(
        result, SCS_RESULT_OK,
        "one missing channel must not stop the plugin"
    );
    assert!(
        HOST.lock()
            .unwrap()
            .logs
            .iter()
            .any(|l| l.contains("truck.navigation.time"))
    );
    assert!(
        HOST.lock()
            .unwrap()
            .logs
            .iter()
            .any(|l| l.contains("13 of 14"))
    );

    let reader = open_reader(&name);
    let capabilities = reader.info().unwrap().capabilities;
    assert_eq!(capabilities & valid::NAV_TIME, 0);
    assert_ne!(capabilities & valid::SPEED, 0);

    send_event(SCS_TELEMETRY_EVENT_STARTED, std::ptr::null());
    frame_end();
    assert_eq!(read(&reader).frame.game_kind, game_kind::ATS);
    shutdown();
}

#[test]
fn unsupported_versions_and_bad_parameters_are_refused() {
    let _serial = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    reset_host();
    let name = mapping_name("refuse");
    let params = init_params(c"eut2");

    // SAFETY: valid structure; only the version is wrong.
    let result = unsafe { init_with_mapping(&name, scs_make_version(2, 0), &params) };
    assert_eq!(
        result, SCS_RESULT_UNSUPPORTED,
        "the game then tries the next lower version"
    );

    // SAFETY: a null pointer is explicitly handled.
    let result = unsafe { init_with_mapping(&name, SCS_TELEMETRY_VERSION_1_01, std::ptr::null()) };
    assert_eq!(result, SCS_RESULT_INVALID_PARAMETER);

    let mut missing = init_params(c"eut2");
    missing.register_for_channel = None;
    // SAFETY: valid structure with one function pointer removed.
    let result = unsafe { init_with_mapping(&name, SCS_TELEMETRY_VERSION_1_01, &missing) };
    assert_eq!(result, SCS_RESULT_INVALID_PARAMETER);

    assert!(
        NamedMapping::open_read_only(&name).is_err(),
        "failed init must not leave a mapping behind"
    );
}

#[test]
fn repeated_init_and_shutdown_cycles_work() {
    let _serial = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // The game may run several init/shutdown cycles per load.
    for cycle in 0..3 {
        reset_host();
        let name = mapping_name(&format!("cycle{cycle}"));
        let params = init_params(c"eut2");
        // SAFETY: valid structure.
        let result = unsafe { init_with_mapping(&name, SCS_TELEMETRY_VERSION_1_01, &params) };
        assert_eq!(result, SCS_RESULT_OK);
        send_channel("truck.speed", Some(float(cycle as f32)));
        frame_end();
        assert_eq!(read(&open_reader(&name)).frame.speed_mps, cycle as f32);
        shutdown();
    }
}

#[test]
fn the_real_exported_init_symbol_uses_the_default_mapping() {
    let _serial = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // Skip when a real game is publishing; this test must not disturb it.
    if NamedMapping::open_read_only(telemetry_ipc::DEFAULT_MAPPING_NAME).is_ok() {
        eprintln!("default mapping already exists; skipping");
        return;
    }
    reset_host();
    let params = init_params(c"eut2");
    // SAFETY: the exported entry point, called as the game would.
    let result = unsafe {
        scs_telemetry_init(
            SCS_TELEMETRY_VERSION_1_01,
            (&params as *const scs_telemetry_init_params_v100_t).cast(),
        )
    };
    assert_eq!(result, SCS_RESULT_OK);
    assert!(NamedMapping::open_read_only(telemetry_ipc::DEFAULT_MAPPING_NAME).is_ok());
    shutdown();
}

fn string_value(text: &'static CStr) -> scs_value_t {
    scs_value_t {
        r#type: SCS_VALUE_TYPE_STRING,
        _padding: 0,
        value: scs_value_union_t {
            value_string: scs_value_string_t {
                value: text.as_ptr(),
            },
        },
    }
}

fn attribute(name: &'static CStr, value: scs_value_t) -> scs_named_value_t {
    scs_named_value_t {
        name: name.as_ptr(),
        index: SCS_U32_NIL,
        value,
    }
}

/// The attribute list ends with an entry that has no name.
fn list_end() -> scs_named_value_t {
    scs_named_value_t {
        name: std::ptr::null(),
        index: SCS_U32_NIL,
        value: float(0.0),
    }
}

fn send_configuration(id: &'static CStr, attributes: &[scs_named_value_t]) {
    let configuration = scs_telemetry_configuration_t {
        id: id.as_ptr(),
        attributes: attributes.as_ptr(),
    };
    send_event(
        SCS_TELEMETRY_EVENT_CONFIGURATION,
        (&configuration as *const scs_telemetry_configuration_t).cast(),
    );
}

#[test]
fn the_jobs_places_reach_the_frame_and_go_when_the_job_does() {
    use telemetry_ipc::frame::job;
    let _serial = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    reset_host();
    let name = mapping_name("job");
    let params = init_params(c"eut2");
    // SAFETY: valid parameters for the whole call.
    let result = unsafe { init_with_mapping(&name, SCS_TELEMETRY_VERSION_1_01, &params) };
    assert_eq!(result, SCS_RESULT_OK);
    let reader = open_reader(&name);
    assert_ne!(
        reader.info().unwrap().capabilities & valid::JOB,
        0,
        "the plugin says it reports jobs"
    );

    // Before the game says anything the places are not known, which is not "no job".
    send_event(SCS_TELEMETRY_EVENT_STARTED, std::ptr::null());
    frame_start(1, 1, 1);
    frame_end();
    assert!(!read(&reader).frame.has(valid::JOB));

    // A job: other attributes are ignored, the ids are kept as tokens.
    send_configuration(
        c"job",
        &[
            attribute(c"cargo.id", string_value(c"cheese")),
            attribute(c"destination.city.id", string_value(c"lyon")),
            attribute(c"destination.company.id", string_value(c"tradeaux")),
            attribute(c"source.city.id", string_value(c"paris")),
            attribute(
                c"source.company.id",
                string_value(c"a_name_longer_than_twelve"),
            ),
            attribute(c"income", float(1200.0)),
            list_end(),
        ],
    );
    // Another configuration must not disturb it.
    send_configuration(
        c"truck",
        &[attribute(c"brand.id", string_value(c"scania")), list_end()],
    );
    frame_start(2, 2, 2);
    frame_end();
    let frame = read(&reader).frame;
    assert!(frame.has(valid::JOB));
    assert_eq!(frame.job[job::DESTINATION_CITY], job::token("lyon"));
    assert_eq!(frame.job[job::DESTINATION_COMPANY], job::token("tradeaux"));
    assert_eq!(frame.job[job::SOURCE_CITY], job::token("paris"));
    assert_eq!(
        frame.job[job::SOURCE_COMPANY],
        0,
        "a name too long for a token is no place"
    );

    // The job is delivered: the game sends the configuration with no attributes.
    send_configuration(c"job", &[list_end()]);
    frame_start(3, 3, 3);
    frame_end();
    let frame = read(&reader).frame;
    assert!(frame.has(valid::JOB), "known: there is no job");
    assert_eq!(frame.job, [0; 4]);

    // A null attribute list is survived too.
    let configuration = scs_telemetry_configuration_t {
        id: c"job".as_ptr(),
        attributes: std::ptr::null(),
    };
    send_event(
        SCS_TELEMETRY_EVENT_CONFIGURATION,
        (&configuration as *const scs_telemetry_configuration_t).cast(),
    );
    send_event(SCS_TELEMETRY_EVENT_CONFIGURATION, std::ptr::null());
    shutdown();
}
