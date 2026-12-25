//! Drives the button box through the SDK's input entry points with a fake game host.
#![cfg(windows)]

use std::ffi::{CStr, c_char, c_void};
use std::sync::Mutex;

use cabpilot_telemetry::{init_input_with_mapping, scs_input_init, shutdown_input};
use scs_sdk_sys::*;
use telemetry_ipc::input::{Button, InputMapping, InputSender};

struct Device {
    inputs: Vec<String>,
    on_active: scs_input_active_callback_t,
    on_event: scs_input_event_callback_t,
}

static DEVICE: Mutex<Option<Device>> = Mutex::new(None);
static LOGS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Serializes the tests: the plugin keeps one global device, like the game.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

unsafe fn text(value: *const c_char) -> String {
    // SAFETY: the plugin passes valid C strings.
    unsafe { CStr::from_ptr(value) }
        .to_str()
        .unwrap()
        .to_owned()
}

unsafe extern "system" fn host_register(device: *const scs_input_device_t) -> scs_result_t {
    // SAFETY: the plugin passes a valid device with `input_count` inputs.
    let (device, inputs) = unsafe {
        let device = &*device;
        let count = device.input_count as usize;
        (device, std::slice::from_raw_parts(device.inputs, count))
    };
    assert_eq!(device.r#type, SCS_INPUT_DEVICE_TYPE_SEMANTICAL);
    assert!(inputs.len() <= SCS_INPUT_MAX_INPUT_COUNT);
    assert!(inputs.iter().all(|i| i.value_type == SCS_VALUE_TYPE_BOOL));
    *DEVICE.lock().unwrap() = Some(Device {
        // SAFETY: as above.
        inputs: inputs.iter().map(|i| unsafe { text(i.name) }).collect(),
        on_active: device.input_active_callback.unwrap(),
        on_event: device.input_event_callback.unwrap(),
    });
    SCS_RESULT_OK
}

unsafe extern "system" fn host_refuse(_: *const scs_input_device_t) -> scs_result_t {
    SCS_RESULT_INVALID_PARAMETER
}

unsafe extern "system" fn host_log(_kind: scs_log_type_t, message: *const c_char) {
    // SAFETY: the plugin passes a valid C string.
    LOGS.lock().unwrap().push(unsafe { text(message) });
}

fn params(register: Option<scs_input_register_device_t>) -> scs_input_init_params_v100_t {
    scs_input_init_params_v100_t {
        common: scs_sdk_init_params_v100_t {
            game_name: c"Euro Truck Simulator 2".as_ptr(),
            game_id: c"eut2".as_ptr(),
            game_version: scs_make_version(1, 22),
            #[cfg(target_pointer_width = "64")]
            _padding: 0,
            log: Some(host_log),
        },
        register_device: register,
    }
}

fn mapping_name(tag: &str) -> String {
    format!("Local\\CabPilot.Test.buttons.{tag}.{}", std::process::id())
}

fn set_active(active: bool) {
    let callback = DEVICE.lock().unwrap().as_ref().unwrap().on_active;
    // SAFETY: the callback is the plugin's.
    unsafe { callback(u8::from(active), std::ptr::null_mut()) };
}

/// Ask for the events of one frame the way the game does.
fn frame(activated: bool) -> Vec<(String, bool)> {
    let callback = DEVICE.lock().unwrap().as_ref().unwrap().on_event;
    let mut flags = SCS_INPUT_EVENT_CALLBACK_FLAG_FIRST_IN_FRAME;
    if activated {
        flags |= SCS_INPUT_EVENT_CALLBACK_FLAG_FIRST_AFTER_ACTIVATION;
    }
    let mut told = Vec::new();
    loop {
        let mut event = scs_input_event_t {
            input_index: u32::MAX,
            value: scs_input_event_value_t {
                _sizing_for_future_extensions: [0.0; 6],
            },
        };
        // SAFETY: the callback is the plugin's and `event` is valid for the call.
        let result = unsafe { callback(&mut event, flags, std::ptr::null_mut()) };
        if result != SCS_RESULT_OK {
            assert_eq!(result, SCS_RESULT_NOT_FOUND, "would disconnect the device");
            return told;
        }
        let name =
            DEVICE.lock().unwrap().as_ref().unwrap().inputs[event.input_index as usize].clone();
        // SAFETY: every input is a bool.
        told.push((name, unsafe { event.value.value_bool }.value != 0));
        flags = 0;
    }
}

#[test]
fn presses_reach_the_game_as_events_of_the_mix() {
    let _serial = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let name = mapping_name("session");
    let init = params(Some(host_register));
    // SAFETY: `init` is a valid structure for API 1.00.
    let result = unsafe { init_input_with_mapping(&name, SCS_INPUT_VERSION_1_00, &init) };
    assert_eq!(result, SCS_RESULT_OK);
    let ready = format!("button box ready ({} buttons)", Button::ALL.len());
    assert!(LOGS.lock().unwrap().iter().any(|l| l.contains(&ready)));

    let sender = InputSender::open(InputMapping::open(&name).unwrap()).unwrap();
    assert!(!sender.is_active(), "until the game says so");
    set_active(true);
    assert!(sender.is_active());
    assert_eq!(frame(true), []);

    sender.set(Button::HighBeam, true);
    sender.set(Button::HighBeam, false);
    sender.set(Button::Horn, true);
    assert_eq!(
        frame(false),
        [("hblight".to_owned(), true), ("horn".to_owned(), true)]
    );
    assert_eq!(frame(false), [("hblight".to_owned(), false)]);

    // Pressed while the device is off: never played, and the horn is let go.
    set_active(false);
    sender.set(Button::Beacon, true);
    set_active(true);
    assert_eq!(frame(true), [("horn".to_owned(), false)]);
    assert_eq!(frame(false), []);

    shutdown_input();
    assert!(!sender.is_active());
    assert_eq!(frame(false), [], "a late call is harmless");
}

#[test]
fn a_refused_device_or_version_leaves_nothing_behind() {
    let _serial = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let name = mapping_name("refused");
    let init = |version, params: &scs_input_init_params_v100_t| {
        // SAFETY: `params` is a valid structure.
        unsafe { init_input_with_mapping(&name, version, params) }
    };
    let refused = params(Some(host_refuse));
    assert_eq!(
        init(SCS_INPUT_VERSION_1_00, &refused),
        SCS_RESULT_GENERIC_ERROR
    );
    assert!(InputMapping::open(&name).is_err());
    assert_eq!(
        init(scs_make_version(1, 1), &refused),
        SCS_RESULT_UNSUPPORTED
    );
    assert_eq!(
        init(SCS_INPUT_VERSION_1_00, &params(None)),
        SCS_RESULT_INVALID_PARAMETER
    );
    let nothing: *const c_void = std::ptr::null();
    // SAFETY: null is refused before anything is read.
    let result = unsafe { scs_input_init(SCS_INPUT_VERSION_1_00, nothing) };
    assert_eq!(result, SCS_RESULT_INVALID_PARAMETER);
}
