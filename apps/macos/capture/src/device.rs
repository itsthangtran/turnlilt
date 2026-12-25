//! Opens, watches and closes a Core Audio device. The order of the steps and what happens when one
//! fails are here. The calls themselves are in `system`.

use std::thread;
use std::time::Duration;

use objc2_core_audio::{AudioDeviceIOProcID, AudioObjectID};
use turnlilt_core::audio::{EndCause, InputProblem, audio_port};

use crate::callback::{Registration, signal};
use crate::clock;
use crate::input::{Opened, Work};

/// A microphone that is silent still calls back. After this long without a usable batch, with a time
/// and data, it is lost.
const CALLBACK_LIMIT: Duration = Duration::from_secs(2);

/// Between attempts to release a device that did not open.
const RETRY: Duration = Duration::from_millis(100);

/// Process taps are new in this version. Older systems open the app but cannot record.
const TAP_VERSION: (isize, isize) = (14, 2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Microphone,
    SystemAudio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Allowed,
    Denied,
    NotAsked,
}

/// An error from Core Audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The object does not exist any more.
    Gone,
    Other,
}

/// How a device delivers its first input stream.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Format {
    pub(crate) rate: f64,
    pub(crate) is_float: bool,
}

pub(crate) struct Tap {
    pub(crate) id: AudioObjectID,
    pub(crate) uid: String,
}

/// The parts of macOS that capture needs. Tests replace it, so that they open no device.
pub(crate) trait Hal: Send + 'static {
    fn version(&self) -> (isize, isize);
    fn microphone_access(&self) -> Access;
    /// Shows the system's prompt and waits for the answer.
    fn ask_for_microphone(&self) -> bool;

    fn default_input(&self) -> Option<String>;
    fn device(&self, uid: &str) -> Option<AudioObjectID>;
    fn is_alive(&self, device: AudioObjectID) -> bool;
    fn format(&self, device: AudioObjectID) -> Result<Format, Refusal>;

    /// A private, unmuted tap of everything except this process.
    fn create_tap(&self) -> Result<Tap, Refusal>;
    fn destroy_tap(&self, tap: AudioObjectID) -> Result<(), Refusal>;
    /// A private device whose only input is the tap.
    fn create_aggregate(&self, tap_uid: &str) -> Result<AudioObjectID, Refusal>;
    fn destroy_aggregate(&self, device: AudioObjectID) -> Result<(), Refusal>;

    fn listen(&self, device: AudioObjectID, input: &Registration) -> Result<(), Refusal>;
    fn unlisten(&self, device: AudioObjectID, input: &Registration);
    fn create_callback(
        &self,
        device: AudioObjectID,
        input: &Registration,
    ) -> Result<AudioDeviceIOProcID, Refusal>;
    fn start(&self, device: AudioObjectID, callback: AudioDeviceIOProcID) -> Result<(), Refusal>;
    fn stop(&self, device: AudioObjectID, callback: AudioDeviceIOProcID) -> Result<(), Refusal>;
    fn destroy_callback(
        &self,
        device: AudioObjectID,
        callback: AudioDeviceIOProcID,
    ) -> Result<(), Refusal>;
}

/// What was opened so far, in this order. Closing goes backwards and forgets each part once it is
/// gone, so it can be repeated after a failure.
#[derive(Default)]
struct Parts {
    tap: Option<AudioObjectID>,
    aggregate: Option<AudioObjectID>,
    device: Option<AudioObjectID>,
    registration: Option<Registration>,
    listening: bool,
    callback: Option<AudioDeviceIOProcID>,
}

pub(crate) struct Device<H> {
    hal: H,
    kind: Kind,
    /// Set by a check that passed. The microphone to open, by its lasting ID.
    pinned: Option<Pinned>,
    parts: Parts,
    rate: f64,
    /// The overloads of the recording, once it is closing.
    overloads: Option<u32>,
}

enum Pinned {
    Microphone(String),
    SystemAudio,
}

/// Something that is gone needs no release.
const fn released(result: Result<(), Refusal>) -> bool {
    matches!(result, Ok(()) | Err(Refusal::Gone))
}

impl<H: Hal> Device<H> {
    pub(crate) fn new(hal: H, kind: Kind) -> Self {
        Self {
            hal,
            kind,
            pinned: None,
            parts: Parts::default(),
            rate: 0.0,
            overloads: None,
        }
    }

    fn open_parts(&mut self) -> Result<Opened, InputProblem> {
        let failed = |_| InputProblem::Failed;
        let device = match self.pinned.as_ref().ok_or(InputProblem::Failed)? {
            Pinned::Microphone(uid) => {
                // A device gives silence and no error without permission, which can be withdrawn
                // after the check.
                if self.hal.microphone_access() != Access::Allowed {
                    return Err(InputProblem::Denied);
                }
                self.hal.device(uid).ok_or(InputProblem::NotConnected)?
            }
            Pinned::SystemAudio => {
                let tap = self.hal.create_tap().map_err(failed)?;
                self.parts.tap = Some(tap.id);
                let aggregate = self.hal.create_aggregate(&tap.uid).map_err(failed)?;
                self.parts.aggregate = Some(aggregate);
                aggregate
            }
        };
        self.parts.device = Some(device);

        let format = self.hal.format(device).map_err(failed)?;
        if !format.is_float || format.rate.fract() != 0.0 {
            return Err(InputProblem::Unsupported);
        }
        self.rate = format.rate;
        let rate = format.rate as u32;
        let (producer, consumer, gate) = audio_port(rate).map_err(|_| InputProblem::Unsupported)?;
        let input = Registration::new(producer).ok_or(InputProblem::Failed)?;
        let input = self.parts.registration.insert(input);

        // Listens first, so that nothing between the start and the listener is missed.
        self.parts.listening = true;
        self.hal.listen(device, input).map_err(failed)?;
        let callback = self.hal.create_callback(device, input).map_err(failed)?;
        self.parts.callback = Some(callback);
        self.hal.start(device, callback).map_err(failed)?;
        input.started();
        Ok(Opened {
            rate,
            consumer,
            gate,
        })
    }

    /// Releases every part. False while a callback may still run. Then call it again.
    fn close_parts(&mut self) -> bool {
        if let (Some(device), Some(callback)) = (self.parts.device, self.parts.callback) {
            // The callback ends with its ID, even if the stop failed.
            let _ = self.hal.stop(device, callback);
            if !released(self.hal.destroy_callback(device, callback)) {
                return false;
            }
            self.parts.callback = None;
        }
        if let (Some(device), Some(input)) = (self.parts.device, &self.parts.registration) {
            if self.parts.listening {
                self.hal.unlisten(device, input);
                self.parts.listening = false;
            }
            if !input.release() {
                return false;
            }
        }
        // The device reads the tap, so it goes first.
        if let Some(aggregate) = self.parts.aggregate {
            if !released(self.hal.destroy_aggregate(aggregate)) {
                return false;
            }
            self.parts.aggregate = None;
        }
        if let Some(tap) = self.parts.tap {
            if !released(self.hal.destroy_tap(tap)) {
                return false;
            }
            self.parts.tap = None;
        }
        self.parts = Parts::default();
        true
    }

    fn ended_at(&self, now: u64) -> Option<EndCause> {
        let device = self.parts.device?;
        let input = self.parts.registration.as_ref()?;
        let signals = input.take_signals();
        if signals & signal::SERVICE_RESTARTED != 0 {
            return Some(EndCause::ServiceRestarted);
        }
        if signals & signal::ALIVE_CHANGED != 0 && !self.hal.is_alive(device) {
            return Some(EndCause::DeviceGone);
        }
        if signals & signal::STOPPED != 0 {
            return Some(EndCause::Stopped);
        }
        if signals & signal::RATE_CHANGED != 0
            && self.hal.format(device).map(|format| format.rate) != Ok(self.rate)
        {
            return Some(EndCause::RateChanged);
        }
        if signals & signal::FRAMES_RESTARTED != 0 {
            return Some(EndCause::FramesRestarted);
        }
        // Whether a tap calls back while nothing plays is not known yet.
        let quiet = now.saturating_sub(input.last_callback());
        (self.kind == Kind::Microphone && u128::from(quiet) > CALLBACK_LIMIT.as_nanos())
            .then_some(EndCause::NoCallbacks)
    }
}

impl<H: Hal> Work for Device<H> {
    fn check(&mut self) -> Result<(), InputProblem> {
        self.pinned = None;
        self.pinned = Some(match self.kind {
            Kind::Microphone => {
                // Asking about a microphone that is not there would only confuse.
                let uid = self.hal.default_input().ok_or(InputProblem::NotConnected)?;
                let allowed = match self.hal.microphone_access() {
                    Access::Allowed => true,
                    Access::Denied => false,
                    Access::NotAsked => self.hal.ask_for_microphone(),
                };
                if !allowed {
                    return Err(InputProblem::Denied);
                }
                Pinned::Microphone(uid)
            }
            Kind::SystemAudio => {
                if self.hal.version() < TAP_VERSION {
                    return Err(InputProblem::Unsupported);
                }
                Pinned::SystemAudio
            }
        });
        Ok(())
    }

    fn open(&mut self) -> Result<Opened, InputProblem> {
        let result = self.open_parts();
        // An answer means that nothing runs. Without one, the caller's deadline says that the input
        // may still be on.
        while result.is_err() && !self.close_parts() {
            thread::sleep(RETRY);
        }
        result
    }

    fn ended(&mut self) -> Option<EndCause> {
        self.ended_at(clock::now())
    }

    fn close(&mut self) -> Option<u32> {
        let input = self.parts.registration.as_ref();
        // Only once: after a release that has to wait, another input may use the slot.
        let overloads = *self
            .overloads
            .get_or_insert_with(|| input.map_or(0, Registration::overloads));
        self.close_parts().then_some(overloads)
    }
}

#[cfg(test)]
mod tests;
