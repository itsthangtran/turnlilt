//! Capture on macOS: the default microphone, the system's audio and a made-up device for tests.
//!
//! Each function below returns an input that implements [`CaptureInput`]. An input has a worker
//! thread for calls that may block, and the device calls back on a real-time thread of its own.
//! The callback writes into the core's ring and does nothing else.
//!
//! `unsafe` is confined to three modules: `callback` for the pointers that Core Audio hands to a
//! callback, `system` for the calls into Core Audio and AVFoundation, and `clock` for Mach time.
#![cfg(target_os = "macos")]

#[cfg(test)]
mod acceptance;
mod callback;
mod clock;
mod device;
mod input;
mod synthetic;
mod system;

use turnlilt_core::audio::CaptureInput;

pub use clock::now;
pub use synthetic::{Answer, Script};
pub use turnlilt_core::audio::Report;

/// The default input device at the time of the check. It never follows a later change.
pub fn microphone(report: Report) -> Box<dyn CaptureInput> {
    let device = device::Device::new(system::System, device::Kind::Microphone);
    Box::new(input::Input::start(device, report))
}

/// Everything the Mac plays, without Turnlilt itself. Needs macOS 14.2.
///
/// macOS does not tell whether the user allows this. A check passes without knowing, and a denied
/// input delivers only zeros.
pub fn system_audio(report: Report) -> Box<dyn CaptureInput> {
    let device = device::Device::new(system::System, device::Kind::SystemAudio);
    Box::new(input::Input::start(device, report))
}

/// A device that follows a script. Its frames take the same path as those of a real one.
pub fn synthetic(script: Script, report: Report) -> Box<dyn CaptureInput> {
    Box::new(input::Input::start(
        synthetic::Synthetic::new(script),
        report,
    ))
}
