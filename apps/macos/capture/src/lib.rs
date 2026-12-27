//! Capture on macOS: the default microphone, the system's audio and a made-up device for tests.
//!
//! Each function below returns an input that implements [`CaptureInput`]. An input has a worker
//! thread for calls that may block, and the device calls back on a real-time thread of its own.
//! The callback writes into the core's ring and does nothing else.
//!
//! `unsafe` is confined to three modules: `callback` for the pointers that Core Audio hands to a
//! callback, `system` for the calls into Core Audio and AVFoundation, and `clock` for Mach time. The
//! tool for a session with real devices adds one call in `session::live`, and the app has none of it.
#![cfg(target_os = "macos")]

#[cfg(test)]
mod acceptance;
mod callback;
mod carry;
mod clock;
mod device;
mod input;
#[cfg(any(test, feature = "device-session"))]
pub mod session;
mod synthetic;
mod system;

use turnlilt_core::audio::CaptureInput;

pub use clock::now;
pub use synthetic::{Answer, Script};
pub use turnlilt_core::audio::Report;

/// The default input device at the time of the check. It never follows a later change.
pub fn microphone(report: Report) -> Box<dyn CaptureInput> {
    let device = device::Device::new(system::System::default(), device::Kind::Microphone);
    Box::new(input::Input::start(device, report))
}

/// Everything the Mac plays, without Turnlilt itself. Needs macOS 14.2.
///
/// macOS does not tell whether the user allows this, and a denied tap delivers only zeros. So the
/// check plays a signal that nobody else can hear and passes once Turnlilt has heard it. If the
/// output does not play, the check passes without knowing. A recording never tests anything: it only
/// says how long the Mac has been silent.
pub fn system_audio(report: Report) -> Box<dyn CaptureInput> {
    let device = device::Device::new(system::System::default(), device::Kind::SystemAudio);
    Box::new(input::Input::start(device, report))
}

/// A device that follows a script. Its frames take the same path as those of a real one.
pub fn synthetic(script: Script, report: Report) -> Box<dyn CaptureInput> {
    Box::new(input::Input::start(
        synthetic::Synthetic::new(script),
        report,
    ))
}
