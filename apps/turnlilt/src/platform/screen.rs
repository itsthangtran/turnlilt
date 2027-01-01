#![allow(unsafe_code)]

use std::ffi::{c_char, c_void};
use std::{mem, ptr};

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// Whether any process captures the screen now, for a share or a recording. `None` when this macOS
/// cannot say. A picture of the screen does not count, and what others share in a call neither.
// Forced by macOS: it has no public way to ask, and none to keep a window out of a capture:
// https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none
pub fn is_screen_captured() -> Option<bool> {
    let any_library = ptr::without_provenance_mut(-2_isize as usize);
    // SAFETY: the name ends with a zero. The symbol, if it is there, is a function of Core Graphics
    // that takes nothing and returns a C bool. It is read as a byte, so any value is valid.
    unsafe {
        let found = dlsym(any_library, c"CGSIsScreenWatcherPresent".as_ptr());
        if found.is_null() {
            return None;
        }
        let ask = mem::transmute::<*mut c_void, extern "C" fn() -> u8>(found);
        Some(ask() != 0)
    }
}
