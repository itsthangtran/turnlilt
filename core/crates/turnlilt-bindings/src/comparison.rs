//! Opt-in thin C ABI over the same core calls as the UniFFI surface, for the S00 binding
//! comparison only (`--features comparison`, see apps/macos/Comparison). Never shipped.
//! Mirrors `TurnliltCore` in lib.rs call for call so both boundaries run identical core work.
//! Declared for Swift in apps/macos/Comparison/turnlilt_comparison.h; keep the two in step.

use std::ffi::{CStr, CString, c_char};
use std::path::Path;
use std::ptr;

use turnlilt_core::{Core, ErrorCode, Preferences};
use uniffi::{Lift, Lower, RustBuffer};

use crate::{PreferencesState, UniFfiTag};

const OK: i32 = 0;
const FAILED: i32 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TurnliltCmpState {
    pub keep_suggestions_floating: bool,
    pub revision: u64,
}

impl From<Preferences> for TurnliltCmpState {
    fn from(preferences: Preferences) -> Self {
        Self {
            keep_suggestions_floating: preferences.keep_suggestions_floating,
            revision: preferences.revision,
        }
    }
}

/// Rust-owned strings, null when absent. Release with [`turnlilt_cmp_error_free`].
#[repr(C)]
pub struct TurnliltCmpError {
    pub code: *mut c_char,
    pub request_id: *mut c_char,
}

fn owned(text: &str) -> *mut c_char {
    CString::new(text).map_or(ptr::null_mut(), CString::into_raw)
}

/// Writes the stable code and request identity; the caller frees them.
///
/// # Safety
/// `out` is null or valid for writes.
unsafe fn fail(out: *mut TurnliltCmpError, code: &str, request_id: Option<&str>) -> i32 {
    if !out.is_null() {
        let error = TurnliltCmpError {
            code: owned(code),
            request_id: request_id.map_or(ptr::null_mut(), owned),
        };
        unsafe { out.write(error) };
    }
    FAILED
}

unsafe fn invalid(out: *mut TurnliltCmpError) -> i32 {
    unsafe { fail(out, ErrorCode::RequestInvalid.as_str(), None) }
}

/// # Safety
/// `raw` is null or a NUL-terminated string valid for the returned lifetime.
unsafe fn text<'a>(raw: *const c_char) -> Option<&'a str> {
    if raw.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(raw) }.to_str().ok()
}

/// Opens the profile's core. On success `*out_core` owns it until [`turnlilt_cmp_close`].
///
/// # Safety
/// `profile_dir` is null or NUL-terminated; `out_core` and `out_error` are null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn turnlilt_cmp_open(
    profile_dir: *const c_char,
    out_core: *mut *mut Core,
    out_error: *mut TurnliltCmpError,
) -> i32 {
    let Some(path) = (unsafe { text(profile_dir) }).map(Path::new) else {
        return unsafe { invalid(out_error) };
    };
    if out_core.is_null() || !path.is_absolute() {
        return unsafe { invalid(out_error) };
    }
    match Core::open(path) {
        Ok(core) => {
            unsafe { out_core.write(Box::into_raw(Box::new(core))) };
            OK
        }
        Err(error) => unsafe { fail(out_error, error.code().as_str(), error.request_id()) },
    }
}

/// # Safety
/// `core` is null or from [`turnlilt_cmp_open`] and not closed; out pointers are null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn turnlilt_cmp_preferences(
    core: *const Core,
    out_state: *mut TurnliltCmpState,
    out_error: *mut TurnliltCmpError,
) -> i32 {
    let Some(core) = (unsafe { core.as_ref() }) else {
        return unsafe { invalid(out_error) };
    };
    if out_state.is_null() {
        return unsafe { invalid(out_error) };
    }
    match core.preferences() {
        Ok(preferences) => {
            unsafe { out_state.write(preferences.into()) };
            OK
        }
        Err(error) => unsafe { fail(out_error, error.code().as_str(), error.request_id()) },
    }
}

/// # Safety
/// As [`turnlilt_cmp_preferences`]; `request_id` is null or NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn turnlilt_cmp_set_keep_suggestions_floating(
    core: *const Core,
    request_id: *const c_char,
    value: bool,
    out_state: *mut TurnliltCmpState,
    out_error: *mut TurnliltCmpError,
) -> i32 {
    let (Some(core), Some(request_id)) = (unsafe { core.as_ref() }, unsafe { text(request_id) })
    else {
        return unsafe { invalid(out_error) };
    };
    if out_state.is_null() {
        return unsafe { invalid(out_error) };
    }
    match core.set_keep_suggestions_floating(request_id, value) {
        Ok(preferences) => {
            unsafe { out_state.write(preferences.into()) };
            OK
        }
        Err(error) => unsafe { fail(out_error, error.code().as_str(), error.request_id()) },
    }
}

/// Drops the core, which drains queued events and releases the profile. Null is a no-op.
///
/// # Safety
/// `core` is null or from [`turnlilt_cmp_open`] and not yet closed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn turnlilt_cmp_close(core: *mut Core) {
    if !core.is_null() {
        drop(unsafe { Box::from_raw(core) });
    }
}

/// Frees both strings and nulls them, so a second call is harmless.
///
/// # Safety
/// `error` is null or holds strings written by this module.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn turnlilt_cmp_error_free(error: *mut TurnliltCmpError) {
    let Some(error) = (unsafe { error.as_mut() }) else {
        return;
    };
    for field in [&mut error.code, &mut error.request_id] {
        if !field.is_null() {
            drop(unsafe { CString::from_raw(*field) });
            *field = ptr::null_mut();
        }
    }
}

/// No-op crossing with the C conversion only, to time it apart from persistence.
#[unsafe(no_mangle)]
pub extern "C" fn turnlilt_cmp_echo(state: TurnliltCmpState) -> TurnliltCmpState {
    Preferences {
        keep_suggestions_floating: state.keep_suggestions_floating,
        revision: state.revision,
    }
    .into()
}

/// No-op crossing with UniFFI's record conversion only: lifts the Swift-lowered buffer (freeing
/// it) and lowers a new one for Swift to lift and free, as an exported record call would.
///
/// # Safety
/// `buffer` came from the UniFFI Swift lowering; `out` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn turnlilt_cmp_uniffi_echo(buffer: RustBuffer, out: *mut RustBuffer) -> i32 {
    let Ok(state) = <PreferencesState as Lift<UniFfiTag>>::try_lift(buffer) else {
        return FAILED;
    };
    if out.is_null() {
        return FAILED;
    }
    unsafe { out.write(<PreferencesState as Lower<UniFfiTag>>::lower(state)) };
    OK
}
