//! The global Hide shortcut, registered with Carbon hot keys, which need no permission.
#![allow(unsafe_code)] // Carbon functions, declared below from Apple's headers

use std::ffi::{c_ulong, c_void};
use std::ptr;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSNumber, NSString, ns_string};
use turnlilt_core::Shortcut;

const NO_ERROR: i32 = 0;
const KEYBOARD_CLASS: u32 = u32::from_be_bytes(*b"keyb");
const HOT_KEY_PRESSED: u32 = 5;
const HOT_KEY_EXCLUSIVE: u32 = 1;
const KEY_DOWN: u16 = 0;
const NO_DEAD_KEYS: u32 = 1;
const COMMAND: u32 = 1 << 8;
const SHIFT: u32 = 1 << 9;
const OPTION: u32 = 1 << 11;
const CONTROL: u32 = 1 << 12;

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

type Handler = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const NSString;
    safe fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: c_ulong,
        types: *const EventType,
        context: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RemoveEventHandler(handler: *mut c_void) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: HotKeyId,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(key: *mut c_void) -> i32;
    fn CopySymbolicHotKeys(out: *mut *mut NSArray<NSDictionary<NSString, NSNumber>>) -> i32;
    safe fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut c_void;
    fn TISGetInputSourceProperty(source: *mut c_void, key: *const NSString) -> *mut NSData;
    safe fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const c_void,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead: *mut u32,
        max: c_ulong,
        length: *mut c_ulong,
        typed: *mut u16,
    ) -> i32;
    fn CFRelease(object: *mut AnyObject);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Off,
    Active,
    /// macOS uses it, another app holds it exclusively, or this keyboard has no such key.
    Unavailable,
}

pub struct HideShortcut {
    pub status: Status,
    pub shortcut: Option<Shortcut>,
    hot_key: *mut c_void,
    handler: *mut c_void,
    /// Boxed twice, so that Carbon holds a thin pointer. Freed after the handler is removed.
    pressed: *mut Box<dyn Fn()>,
}

impl HideShortcut {
    /// `pressed` is called on the main thread.
    pub fn new(_: MainThreadMarker, pressed: impl Fn() + 'static) -> Self {
        let mut this = Self {
            status: Status::Off,
            shortcut: None,
            hot_key: ptr::null_mut(),
            handler: ptr::null_mut(),
            pressed: Box::into_raw(Box::new(Box::new(pressed))),
        };
        let kind = EventType {
            class: KEYBOARD_CLASS,
            kind: HOT_KEY_PRESSED,
        };
        // SAFETY: the context outlives the handler, which `drop` removes first.
        unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                handle,
                1,
                &kind,
                this.pressed.cast(),
                &mut this.handler,
            );
        }
        this
    }

    /// Registers this shortcut in place of the last one. Call it again to retry after a conflict.
    pub fn register(&mut self, new: Option<Shortcut>) {
        if new == self.shortcut && self.status != Status::Unavailable {
            return;
        }
        self.release();
        self.shortcut = new;
        self.status = match new {
            None => Status::Off,
            Some(new) if self.hold(new) => Status::Active,
            Some(_) => Status::Unavailable,
        };
    }

    /// Forgets the registration, because the same letter can be on another key now.
    pub fn keyboard_changed(&mut self) {
        let shortcut = self.shortcut;
        self.register(None);
        self.register(shortcut);
    }

    fn hold(&mut self, new: Shortcut) -> bool {
        let modifiers = modifiers(new);
        let Some(code) = key_code(new.key).filter(|&code| !is_used_by_macos(code, modifiers))
        else {
            return false;
        };
        let id = HotKeyId {
            signature: u32::from_be_bytes(*b"Tllt"),
            id: 1,
        };
        // Exclusive, because macOS reports a conflict only between exclusive shortcuts, and
        // because Hide must not also trigger something in another app.
        // SAFETY: plain values and a place for the result.
        unsafe {
            RegisterEventHotKey(
                code.into(),
                modifiers,
                id,
                GetApplicationEventTarget(),
                HOT_KEY_EXCLUSIVE,
                &mut self.hot_key,
            ) == NO_ERROR
        }
    }

    fn release(&mut self) {
        let hot_key = std::mem::replace(&mut self.hot_key, ptr::null_mut());
        if !hot_key.is_null() {
            // SAFETY: registered by `hold` and released once.
            unsafe { UnregisterEventHotKey(hot_key) };
        }
    }
}

impl Drop for HideShortcut {
    fn drop(&mut self) {
        self.release();
        // SAFETY: the handler goes first, so nothing uses the closure when it is freed.
        unsafe {
            if !self.handler.is_null() {
                RemoveEventHandler(self.handler);
            }
            drop(Box::from_raw(self.pressed));
        }
    }
}

unsafe extern "C" fn handle(_: *mut c_void, _: *mut c_void, context: *mut c_void) -> i32 {
    // SAFETY: the context of `new`. Carbon calls on the main thread, where it is also freed.
    let pressed = unsafe { &*context.cast::<Box<dyn Fn()>>() };
    pressed();
    NO_ERROR
}

fn modifiers(shortcut: Shortcut) -> u32 {
    [
        (shortcut.control, CONTROL),
        (shortcut.alt, OPTION),
        (shortcut.shift, SHIFT),
        (shortcut.command, COMMAND),
    ]
    .iter()
    .filter(|(held, _)| *held)
    .map(|(_, mask)| mask)
    .sum()
}

fn is_used_by_macos(code: u16, modifiers: u32) -> bool {
    let mut list = ptr::null_mut();
    // SAFETY: a Copy function. The caller owns the list. A CFArray is an NSArray.
    let list = unsafe {
        if CopySymbolicHotKeys(&mut list) != NO_ERROR {
            return false;
        }
        Retained::from_raw(list)
    };
    list.is_some_and(|list| {
        list.iter().any(|key| {
            let enabled = key.objectForKey(ns_string!("kHISymbolicHotKeyEnabled"));
            let used = key.objectForKey(ns_string!("kHISymbolicHotKeyCode"));
            let held = key.objectForKey(ns_string!("kHISymbolicHotKeyModifiers"));
            enabled.is_some_and(|value| value.as_bool())
                && used.is_some_and(|value| value.as_i64() == i64::from(code))
                && held.is_some_and(|value| value.as_i64() == i64::from(modifiers))
        })
    })
}

/// The key that types this character on the current keyboard layout.
fn key_code(character: char) -> Option<u16> {
    let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource();
    if source.is_null() {
        return None;
    }
    // SAFETY: the layout belongs to the source, which is released after its last use. A CFData is
    // an NSData.
    unsafe {
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData).as_ref();
        // Codes from 50 on are not in the main block of letters and digits.
        let code = data.and_then(|data| {
            let layout = data.as_bytes_unchecked().as_ptr().cast();
            (0..50).find(|&code| typed(layout, code) == Some(character))
        });
        CFRelease(source.cast());
        code
    }
}

/// # Safety
/// `layout` is a keyboard layout that lives through the call.
unsafe fn typed(layout: *const c_void, code: u16) -> Option<char> {
    let (mut dead, mut length, mut typed) = (0, 0, [0; 4]);
    // SAFETY: the buffer has the length that is passed.
    let result = unsafe {
        UCKeyTranslate(
            layout,
            code,
            KEY_DOWN,
            0,
            LMGetKbdType().into(),
            NO_DEAD_KEYS,
            &mut dead,
            typed.len() as c_ulong,
            &mut length,
            typed.as_mut_ptr(),
        )
    };
    if result != NO_ERROR || length != 1 {
        return None;
    }
    char::from_u32(typed[0].into()).map(|typed| typed.to_ascii_uppercase())
}
