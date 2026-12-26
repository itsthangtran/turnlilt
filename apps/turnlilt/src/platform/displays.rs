//! Describes the connected displays for the core. Uses public CoreGraphics and AppKit calls and
//! no camera.
#![allow(unsafe_code)] // CoreGraphics functions, declared below from Apple's headers

use std::ptr;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::NSScreen;
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};
use turnlilt_core::{Display, Rect};

type DisplayId = u32;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetOnlineDisplayList(max: u32, displays: *mut DisplayId, count: *mut u32) -> i32;
    safe fn CGDisplayMirrorsDisplay(display: DisplayId) -> DisplayId;
    safe fn CGDisplayBounds(display: DisplayId) -> NSRect;
    safe fn CGDisplayIsBuiltin(display: DisplayId) -> u32;
    safe fn CGDisplayVendorNumber(display: DisplayId) -> u32;
    safe fn CGDisplayModelNumber(display: DisplayId) -> u32;
    safe fn CGDisplaySerialNumber(display: DisplayId) -> u32;
}

#[link(name = "ColorSync", kind = "framework")]
unsafe extern "C" {
    safe fn CGDisplayCreateUUIDFromDisplayID(display: DisplayId) -> *mut AnyObject;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFUUIDCreateString(allocator: *const AnyObject, uuid: *mut AnyObject) -> *mut NSString;
    fn CFRelease(object: *mut AnyObject);
}

pub fn current(main: MainThreadMarker) -> Vec<Display> {
    let mut count = 0;
    // SAFETY: without an array it only counts.
    unsafe { CGGetOnlineDisplayList(0, ptr::null_mut(), &mut count) };
    let mut ids = vec![0; count as usize];
    // SAFETY: the array has room for `count` displays.
    unsafe { CGGetOnlineDisplayList(count, ids.as_mut_ptr(), &mut count) };
    ids.truncate(count as usize);
    let screens: Vec<(DisplayId, Retained<NSScreen>)> = NSScreen::screens(main)
        .iter()
        .filter_map(|screen| id_of(&screen).map(|id| (id, screen)))
        .collect();
    let top = top(main);
    let current = NSScreen::mainScreen(main).and_then(|screen| id_of(&screen));
    ids.iter()
        .map(|&id| {
            let source = CGDisplayMirrorsDisplay(id);
            let screen = screens.iter().find(|(screen, _)| *screen == id);
            Display {
                id: stable_id(id),
                // A mirrored display has no screen of its own.
                visible: screen.map_or_else(
                    || {
                        let bounds = CGDisplayBounds(id);
                        Rect {
                            x: bounds.origin.x,
                            y: bounds.origin.y,
                            width: bounds.size.width,
                            height: bounds.size.height,
                        }
                    },
                    |(_, screen)| flip(screen.visibleFrame(), top),
                ),
                mirrors: ids
                    .iter()
                    .position(|&other| source != 0 && other == source)
                    .and_then(|index| index.try_into().ok()),
                // The camera of a Mac with a built-in display sits in that display. An external
                // camera cannot be matched to a display without opening it.
                has_camera: CGDisplayIsBuiltin(id) != 0,
                is_current: Some(id) == current,
            }
        })
        .collect()
}

fn id_of(screen: &NSScreen) -> Option<DisplayId> {
    let number = screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))?;
    // SAFETY: AppKit documents this entry as a number that holds the display's ID.
    Some(unsafe { msg_send![&*number, unsignedIntValue] })
}

/// Stays the same when the display is connected again.
fn stable_id(id: DisplayId) -> String {
    let uuid = CGDisplayCreateUUIDFromDisplayID(id);
    if uuid.is_null() {
        return format!(
            "{}-{}-{}",
            CGDisplayVendorNumber(id),
            CGDisplayModelNumber(id),
            CGDisplaySerialNumber(id)
        );
    }
    // SAFETY: both Create functions return an object that this function owns. A CFString is an
    // NSString.
    unsafe {
        let text = Retained::from_raw(CFUUIDCreateString(ptr::null(), uuid));
        CFRelease(uuid);
        text.map(|text| text.to_string()).unwrap_or_default()
    }
}

/// The top of the first screen, in AppKit's coordinates.
pub fn top(main: MainThreadMarker) -> f64 {
    let frame = NSScreen::screens(main)
        .firstObject()
        .map(|screen| screen.frame());
    frame.map_or(0.0, |frame| frame.origin.y + frame.size.height)
}

/// AppKit's origin is the bottom left of the first screen. The core's is its top left.
pub fn flip(frame: NSRect, top: f64) -> Rect {
    Rect {
        x: frame.origin.x,
        y: top - frame.origin.y - frame.size.height,
        width: frame.size.width,
        height: frame.size.height,
    }
}

pub fn unflip(rect: Rect, top: f64) -> NSRect {
    NSRect::new(
        NSPoint::new(rect.x, top - rect.y - rect.height),
        NSSize::new(rect.width, rect.height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_survives_the_way_to_appkit_and_back() {
        // A display above the first one has negative heights in the core.
        let rect = Rect {
            x: 100.0,
            y: -300.0,
            width: 440.0,
            height: 215.0,
        };
        let frame = unflip(rect, 900.0);
        assert_eq!(frame.origin.y, 985.0);
        assert_eq!(flip(frame, 900.0), rect);
    }
}
