//! The Input API half: a device whose inputs are the buttons a companion presses.
//!
//! The game asks for events each frame on its main thread, and the answer comes
//! from the lock-free region of `telemetry-ipc`. The device is *semantical*:
//! each input works the game's mix of the same name, so the player binds
//! nothing. It stands apart from the telemetry: neither needs the other to start.

use std::ffi::{CString, c_void};
use std::sync::{Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use scs_sdk_sys::{
    SCS_INPUT_DEVICE_TYPE_SEMANTICAL, SCS_INPUT_EVENT_CALLBACK_FLAG_FIRST_AFTER_ACTIVATION,
    SCS_INPUT_EVENT_CALLBACK_FLAG_FIRST_IN_FRAME, SCS_INPUT_VERSION_1_00, SCS_RESULT_GENERIC_ERROR,
    SCS_RESULT_INVALID_PARAMETER, SCS_RESULT_NOT_FOUND, SCS_RESULT_OK, SCS_RESULT_UNSUPPORTED,
    SCS_VALUE_TYPE_BOOL, scs_context_t, scs_input_device_input_t, scs_input_device_t,
    scs_input_event_t, scs_input_event_value_t, scs_input_init_params_v100_t, scs_result_t,
    scs_value_bool_t,
};
use telemetry_ipc::DEFAULT_INPUT_MAPPING_NAME;
use telemetry_ipc::input::{Button, InputMapping, InputReceiver};

use crate::plugin::{guarded, log};

static RECEIVER: Mutex<Option<InputReceiver<InputMapping>>> = Mutex::new(None);

fn put(receiver: Option<InputReceiver<InputMapping>>) {
    *RECEIVER.lock().unwrap_or_else(PoisonError::into_inner) = receiver;
}

fn with_receiver<T>(body: impl FnOnce(&mut InputReceiver<InputMapping>) -> T) -> Option<T> {
    let mut guard = RECEIVER.lock().unwrap_or_else(PoisonError::into_inner);
    guard.as_mut().map(body)
}

unsafe extern "system" fn on_active(active: u8, _context: scs_context_t) {
    guarded((), || {
        with_receiver(|receiver| receiver.set_active(active != 0));
    });
}

/// Any result but OK and NOT_FOUND would disconnect the device for the whole
/// session, so whatever goes wrong here is "nothing more to tell".
unsafe extern "system" fn on_input(
    event: *mut scs_input_event_t,
    flags: u32,
    _context: scs_context_t,
) -> scs_result_t {
    guarded(SCS_RESULT_NOT_FOUND, || {
        let now = Instant::now();
        let change = with_receiver(|receiver| {
            if flags & SCS_INPUT_EVENT_CALLBACK_FLAG_FIRST_IN_FRAME != 0 {
                let resumes = flags & SCS_INPUT_EVENT_CALLBACK_FLAG_FIRST_AFTER_ACTIVATION != 0;
                receiver.begin_frame(resumes, now);
            }
            receiver.next_event(now)
        });
        let Some((input_index, down)) = change.flatten() else {
            return SCS_RESULT_NOT_FOUND;
        };
        if event.is_null() {
            return SCS_RESULT_NOT_FOUND;
        }
        let told = scs_input_event_t {
            input_index,
            value: scs_input_event_value_t {
                value_bool: scs_value_bool_t {
                    value: u8::from(down),
                },
            },
        };
        // SAFETY: not null, and the game passes a structure to fill in.
        unsafe { event.write(told) };
        SCS_RESULT_OK
    })
}

/// Register the device, taking presses from the mapping called `mapping_name`.
///
/// This is `scs_input_init` with the mapping name as a parameter so tests can
/// use a private mapping instead of the real one.
///
/// # Safety
///
/// `params` must be null or point to a valid init-parameters structure whose
/// function pointers stay valid for the call.
pub unsafe fn init_input_with_mapping(
    mapping_name: &str,
    version: u32,
    params: *const scs_input_init_params_v100_t,
) -> scs_result_t {
    if version != SCS_INPUT_VERSION_1_00 {
        return SCS_RESULT_UNSUPPORTED;
    }
    // SAFETY: guaranteed by the caller.
    let Some(params) = (unsafe { params.as_ref() }) else {
        return SCS_RESULT_INVALID_PARAMETER;
    };
    let Some(register_device) = params.register_device else {
        return SCS_RESULT_INVALID_PARAMETER;
    };
    let sink = params.common.log;

    // The game may initialize again without unloading the plugin.
    shutdown_input();

    let mapping = match InputMapping::create(mapping_name) {
        Ok(mapping) => mapping,
        Err(error) => {
            let message = format!("[CabPilot] cannot create shared memory for buttons: {error}");
            log(sink, 2, &message);
            return SCS_RESULT_GENERIC_ERROR;
        }
    };
    if let Some(error) = mapping.host_error() {
        let message = format!("[CabPilot] buttons are not reachable outside Wine: {error}");
        log(sink, 1, &message);
    }

    let names: Vec<(CString, CString)> = Button::ALL
        .iter()
        .filter_map(|button| {
            let name = CString::new(button.mix()).ok()?;
            Some((name, CString::new(button.display_name()).ok()?))
        })
        .collect();
    let inputs: Vec<scs_input_device_input_t> = names
        .iter()
        .map(|(name, display_name)| scs_input_device_input_t {
            name: name.as_ptr(),
            display_name: display_name.as_ptr(),
            value_type: SCS_VALUE_TYPE_BOOL,
            #[cfg(target_pointer_width = "64")]
            _padding: 0,
        })
        .collect();
    let device = scs_input_device_t {
        name: c"cabpilot".as_ptr(),
        display_name: c"CabPilot".as_ptr(),
        r#type: SCS_INPUT_DEVICE_TYPE_SEMANTICAL,
        input_count: inputs.len() as u32,
        inputs: inputs.as_ptr(),
        callback_context: std::ptr::null_mut(),
        input_active_callback: Some(on_active),
        input_event_callback: Some(on_input),
    };

    let generation = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |elapsed| elapsed.as_nanos() as u64);
    // Before the device: the game may call back while it registers.
    put(Some(InputReceiver::initialize(
        mapping,
        generation,
        Instant::now(),
    )));
    // SAFETY: `register_device` is the SDK function; the device, its inputs and
    // their names outlive the call, which is when the game reads them.
    let result = unsafe { register_device(&device) };
    if result != SCS_RESULT_OK {
        put(None);
        let message = format!("[CabPilot] cannot register the button box (code {result})");
        log(sink, 2, &message);
        return SCS_RESULT_GENERIC_ERROR;
    }
    let message = format!("[CabPilot] button box ready ({} buttons)", inputs.len());
    log(sink, 0, &message);
    SCS_RESULT_OK
}

/// Stop taking presses. The game forgets the device's inputs by itself.
pub fn shutdown_input() {
    put(None);
}

/// SDK entry point: called by the game with the newest API version it supports.
///
/// # Safety
///
/// Called by the game with a valid parameters structure for `version`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn scs_input_init(version: u32, params: *const c_void) -> scs_result_t {
    guarded(SCS_RESULT_GENERIC_ERROR, || {
        // SAFETY: forwarded from the game's contract for this entry point.
        unsafe { init_input_with_mapping(DEFAULT_INPUT_MAPPING_NAME, version, params.cast()) }
    })
}

/// SDK entry point: called by the game when input is shut down.
#[unsafe(no_mangle)]
pub extern "system" fn scs_input_shutdown() {
    guarded((), shutdown_input);
}
