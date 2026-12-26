//! Opens, watches and closes a Core Audio device. The order of the steps and what happens when one
//! fails are here. The calls themselves are in `system`.

use std::thread;
use std::time::Duration;

use objc2_core_audio::{AudioDeviceIOProcID, AudioObjectID};
use turnlilt_core::audio::{Consumer, EndCause, Gate, InputAccess, InputProblem, audio_port};

use crate::callback::{Registration, signal};
use crate::clock;
use crate::input::{Opened, Work};

/// A microphone that is silent still calls back. After this long without a usable batch, with a time
/// and data, it is lost.
const CALLBACK_LIMIT: Duration = Duration::from_secs(2);
/// Its first batch may take longer: a wireless one may start at once and deliver later.
const FIRST_LIMIT: Duration = Duration::from_secs(5);

/// Between attempts to release a device that did not open.
const RETRY: Duration = Duration::from_millis(100);

/// How long system audio may take to come back after its device failed. Then the input has ended.
const REBUILD_LIMIT: Duration = Duration::from_secs(3);
/// Whether a tap calls back while nothing plays is not known. So its missing callbacks count only
/// while another app plays: first none for `MISSING_AFTER`, then for the rest of `CALLBACK_LIMIT`.
const MISSING_AFTER: Duration = Duration::from_millis(500);

/// How often a recording asks whether the user still allows the microphone.
const ACCESS_INTERVAL: Duration = Duration::from_secs(1);

/// The test tap hears the signal at once if it may. After this long with only zeros, macOS is asking
/// the user or access is off.
const ZEROS_LIMIT: Duration = Duration::from_secs(2);
/// A test that hears nothing starts over, because a tap may be older than the permission.
const TEST_RESTART: Duration = Duration::from_secs(5);
/// How long the output and the test tap may take to call back. Then the test says nothing.
const START_LIMIT: Duration = Duration::from_secs(5);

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

/// Whose sound a tap hears.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tapped {
    /// Everything that the Mac plays, except this process. The user still hears it.
    Others,
    /// Only this process. Its sound does not reach the speakers.
    Own,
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

    fn default_output(&self) -> Option<AudioObjectID>;
    /// Whether another app has an output running that a tap of [`Tapped::Others`] would hear.
    fn others_play(&self) -> bool;
    fn set_rate(&self, device: AudioObjectID, rate: f64) -> Result<(), Refusal>;

    /// A private tap.
    fn create_tap(&self, tapped: Tapped) -> Result<Tap, Refusal>;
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
    /// A callback that plays a signal which nobody can hear.
    fn create_signal(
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
    registration: Option<Registration>,
    tap: Option<AudioObjectID>,
    aggregate: Option<AudioObjectID>,
    device: Option<AudioObjectID>,
    listening: bool,
    callback: Option<AudioDeviceIOProcID>,
}

impl Parts {
    /// Opens a device whose only input is a new tap.
    fn open_tap(&mut self, hal: &impl Hal, tapped: Tapped) -> Result<AudioObjectID, Refusal> {
        let tap = hal.create_tap(tapped)?;
        self.tap = Some(tap.id);
        let aggregate = hal.create_aggregate(&tap.uid)?;
        self.aggregate = Some(aggregate);
        self.device = Some(aggregate);
        Ok(aggregate)
    }

    fn start(&mut self, hal: &impl Hal, callback: AudioDeviceIOProcID) -> Result<(), Refusal> {
        self.callback = Some(callback);
        self.device
            .map_or(Err(Refusal::Gone), |device| hal.start(device, callback))
    }

    /// Releases everything except the registration. False while a callback may still run. Then
    /// call it again.
    fn disconnect(&mut self, hal: &impl Hal) -> bool {
        if let (Some(device), Some(callback)) = (self.device, self.callback) {
            // The callback ends with its ID, even if the stop failed.
            let _ = hal.stop(device, callback);
            if !released(hal.destroy_callback(device, callback)) {
                return false;
            }
            self.callback = None;
        }
        if let (Some(device), Some(input), true) = (self.device, &self.registration, self.listening)
        {
            hal.unlisten(device, input);
            self.listening = false;
        }
        // The device reads the tap, so it goes first.
        if let Some(aggregate) = self.aggregate {
            if !released(hal.destroy_aggregate(aggregate)) {
                return false;
            }
            self.aggregate = None;
        }
        if let Some(tap) = self.tap {
            if !released(hal.destroy_tap(tap)) {
                return false;
            }
            self.tap = None;
        }
        self.device = None;
        true
    }

    /// Releases everything. False while a callback may still run. Then call it again.
    fn close(&mut self, hal: &impl Hal) -> bool {
        let closed =
            self.disconnect(hal) && self.registration.as_ref().is_none_or(Registration::release);
        if closed {
            self.registration = None;
        }
        closed
    }
}

/// Finds out whether macOS lets this app hear what the Mac plays. No call says so, and a denied tap
/// gives zeros like a quiet Mac. So this plays a signal through the default output and taps only
/// this process. Whoever hears the signal has access. Zeros mean something only once both the output
/// and the tap call back: then macOS is asking the user, or access is off.
///
/// Only before a recording. During one it could wake or take over a wireless output, and it could be
/// wrong about a good recording.
///
/// Nobody hears the signal: the tap keeps it from the speakers, and it is 80 dB below full scale in
/// case that a denied tap does not.
#[derive(Default)]
struct AccessTest {
    signal: Parts,
    tap: Parts,
    /// When the first look after the start was, and the first one that found both running.
    begun: Option<u64>,
    running: Option<u64>,
    closing: bool,
}

impl AccessTest {
    fn open(&mut self, hal: &impl Hal) -> Result<(), Refusal> {
        let output = hal.default_output().ok_or(Refusal::Gone)?;
        self.signal.device = Some(output);
        let input = Registration::listener().ok_or(Refusal::Other)?;
        let input = self.signal.registration.insert(input);
        // First, because Core Audio may only know a process that uses it.
        let callback = hal.create_signal(output, input)?;
        self.signal.start(hal, callback)?;

        let device = self.tap.open_tap(hal, Tapped::Own)?;
        let input = Registration::listener().ok_or(Refusal::Other)?;
        let input = self.tap.registration.insert(input);
        let callback = hal.create_callback(device, input)?;
        self.tap.start(hal, callback)
    }

    fn hears(&self) -> bool {
        let tap = self.tap.registration.as_ref();
        tap.is_some_and(|input| input.last_sound() != 0)
    }

    fn both_run(&self) -> bool {
        let runs = |parts: &Parts| {
            let input = parts.registration.as_ref();
            input.is_some_and(Registration::delivers)
        };
        runs(&self.signal) && runs(&self.tap)
    }

    fn close(&mut self, hal: &impl Hal) -> bool {
        self.closing = true;
        // Both, so that one that hangs does not keep the other.
        let tap = self.tap.close(hal);
        self.signal.close(hal) && tap
    }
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
    /// Since when the device is gone, and why.
    rebuilding: Option<(u64, EndCause)>,
    /// Whether the device was rebuilt.
    rebuilt: bool,
    /// Since when another app plays and no callback comes.
    missing_since: Option<u64>,
    /// When the microphone was last allowed.
    allowed: u64,
    test: Option<AccessTest>,
    /// The answer of a test that is still closing.
    answer: Option<InputAccess>,
    /// Whether a test heard only zeros although it ran. A later test that cannot run says nothing
    /// against that.
    heard_zeros: bool,
}

enum Pinned {
    Microphone(String),
    SystemAudio,
}

/// Something that is gone needs no release.
const fn released(result: Result<(), Refusal>) -> bool {
    matches!(result, Ok(()) | Err(Refusal::Gone))
}

/// Whether more than `limit` passed between two moments of the shared clock.
fn passed(limit: Duration, since: u64, now: u64) -> bool {
    u128::from(now.saturating_sub(since)) > limit.as_nanos()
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
            rebuilding: None,
            rebuilt: false,
            missing_since: None,
            allowed: 0,
            test: None,
            answer: None,
            heard_zeros: false,
        }
    }

    /// Opens the tap without a check, to see what macOS delivers when access is off.
    #[cfg(any(test, feature = "device-session"))]
    pub(crate) fn unchecked(hal: H) -> Self {
        Self {
            pinned: Some(Pinned::SystemAudio),
            ..Self::new(hal, Kind::SystemAudio)
        }
    }

    fn check_microphone(&mut self) -> Result<InputAccess, InputProblem> {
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
        self.pinned = Some(Pinned::Microphone(uid));
        Ok(InputAccess::Works)
    }

    fn check_system_audio(&mut self, now: u64) -> Option<Result<InputAccess, InputProblem>> {
        if self.hal.version() < TAP_VERSION {
            return Some(Err(InputProblem::Unsupported));
        }
        if self.answer.is_none() {
            self.answer = self.test_access(now);
        }
        let answer = self.answer?;
        if !self.close_test() {
            return None;
        }
        self.answer = None;
        self.pinned = Some(Pinned::SystemAudio);
        Some(Ok(answer))
    }

    /// One step of a test. `None` while it goes on, also for as long as it hears only zeros.
    fn test_access(&mut self, now: u64) -> Option<InputAccess> {
        let Some(test) = &mut self.test else {
            let test = self.test.insert(AccessTest::default());
            let cannot_run = test.open(&self.hal).is_err();
            return (cannot_run && !self.heard_zeros).then_some(InputAccess::Unknown);
        };
        if !test.closing {
            if test.hears() {
                self.heard_zeros = false;
                return Some(InputAccess::Works);
            }
            let begun = *test.begun.get_or_insert(now);
            if test.running.is_none() && test.both_run() {
                test.running = Some(now);
            }
            if let Some(running) = test.running {
                self.heard_zeros |= passed(ZEROS_LIMIT, running, now);
                if !passed(TEST_RESTART, running, now) {
                    return None;
                }
            } else {
                if !passed(START_LIMIT, begun, now) {
                    return None;
                }
                if !self.heard_zeros {
                    return Some(InputAccess::Unknown);
                }
            }
        }
        self.close_test();
        None
    }

    fn close_test(&mut self) -> bool {
        let closed = self.test.as_mut().is_none_or(|test| test.close(&self.hal));
        if closed {
            self.test = None;
        }
        closed
    }

    /// Opens the device. The first time this also makes the ring. A rebuilt device goes on with it.
    fn connect(&mut self) -> Result<Option<(Consumer, Gate)>, InputProblem> {
        let failed = |_| InputProblem::Failed;
        let device = match self.pinned.as_ref().ok_or(InputProblem::Failed)? {
            Pinned::Microphone(uid) => {
                // A device gives silence and no error without permission, which can be withdrawn
                // after the check.
                if self.hal.microphone_access() != Access::Allowed {
                    return Err(InputProblem::Denied);
                }
                self.allowed = clock::now();
                let device = self.hal.device(uid).ok_or(InputProblem::NotConnected)?;
                self.parts.device = Some(device);
                device
            }
            Pinned::SystemAudio => {
                let tapped = Tapped::Others;
                self.parts.open_tap(&self.hal, tapped).map_err(failed)?
            }
        };

        let mut format = self.hal.format(device).map_err(failed)?;
        let ports = if self.parts.registration.is_some() {
            if format.rate != self.rate {
                // The new output may run at another rate. The aggregate can convert it.
                self.hal.set_rate(device, self.rate).map_err(failed)?;
                format = self.hal.format(device).map_err(failed)?;
            }
            if !format.is_float || format.rate != self.rate {
                return Err(InputProblem::Unsupported);
            }
            None
        } else {
            if !format.is_float || format.rate.fract() != 0.0 {
                return Err(InputProblem::Unsupported);
            }
            self.rate = format.rate;
            let rate = format.rate as u32;
            let (producer, consumer, gate) =
                audio_port(rate).map_err(|_| InputProblem::Unsupported)?;
            let input = Registration::new(producer, rate).ok_or(InputProblem::Failed)?;
            self.parts.registration = Some(input);
            Some((consumer, gate))
        };
        let input = self
            .parts
            .registration
            .as_ref()
            .ok_or(InputProblem::Failed)?;

        // Listens first, so that nothing between the start and the listener is missed.
        self.parts.listening = true;
        self.hal.listen(device, input).map_err(failed)?;
        let callback = self.hal.create_callback(device, input).map_err(failed)?;
        self.parts.start(&self.hal, callback).map_err(failed)?;
        if let Some(input) = &self.parts.registration {
            input.started();
        }
        Ok(ports)
    }

    /// Replaces a device that failed. The recording goes on with a gap.
    fn rebuild(&mut self) -> bool {
        self.parts.disconnect(&self.hal)
            && self
                .parts
                .registration
                .as_mut()
                .is_some_and(Registration::renew)
            && self.connect().is_ok()
    }

    fn ended_at(&mut self, now: u64) -> Option<EndCause> {
        if self.rebuilding.is_none() {
            let cause = self.lost(now)?;
            // A rebuilt device that never called back will not do so the next time.
            let input = self.parts.registration.as_ref();
            let is_useless = self.rebuilt
                && cause == EndCause::NoCallbacks
                && !input.is_some_and(Registration::delivers);
            if self.kind == Kind::Microphone || is_useless {
                return Some(cause);
            }
            self.rebuilding = Some((now, cause));
        }
        let (since, cause) = self.rebuilding?;
        if self.rebuild() {
            self.rebuilding = None;
            self.rebuilt = true;
            return None;
        }
        passed(REBUILD_LIMIT, since, now).then_some(cause)
    }

    /// Why the open device no longer delivers.
    fn lost(&mut self, now: u64) -> Option<EndCause> {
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
        let last = input.last_callback();
        if self.kind == Kind::Microphone {
            if passed(ACCESS_INTERVAL, self.allowed, now) {
                if self.hal.microphone_access() != Access::Allowed {
                    let since = self.allowed;
                    return Some(EndCause::AccessLost { since });
                }
                self.allowed = now;
            }
            let limit = if input.delivers() {
                CALLBACK_LIMIT
            } else {
                FIRST_LIMIT
            };
            return passed(limit, last, now).then_some(EndCause::NoCallbacks);
        }
        if !passed(MISSING_AFTER, last, now) || !self.hal.others_play() {
            self.missing_since = None;
            return None;
        }
        let since = *self.missing_since.get_or_insert(now);
        if !passed(CALLBACK_LIMIT - MISSING_AFTER, since, now) {
            return None;
        }
        self.missing_since = None;
        Some(EndCause::NoCallbacks)
    }

    fn silent_since_at(&self, now: u64) -> Option<u64> {
        let input = self.parts.registration.as_ref()?;
        (self.kind == Kind::SystemAudio)
            .then(|| input.silent_since(now))
            .flatten()
    }
}

impl<H: Hal> Work for Device<H> {
    fn check(&mut self) -> Option<Result<InputAccess, InputProblem>> {
        self.pinned = None;
        match self.kind {
            Kind::Microphone => Some(self.check_microphone()),
            Kind::SystemAudio => self.check_system_audio(clock::now()),
        }
    }

    fn look(&mut self) -> Result<InputAccess, InputProblem> {
        match self.kind {
            Kind::Microphone => {
                let answer = self.check_microphone();
                self.pinned = None;
                answer
            }
            Kind::SystemAudio if self.hal.version() < TAP_VERSION => Err(InputProblem::Unsupported),
            Kind::SystemAudio => Ok(InputAccess::Unknown),
        }
    }

    fn open(&mut self) -> Result<Opened, InputProblem> {
        let result = self.connect();
        // An answer means that nothing runs. Without one, the caller's deadline says that the input
        // may still be on.
        while result.is_err() && !self.parts.close(&self.hal) {
            thread::sleep(RETRY);
        }
        let (consumer, gate) = result?.ok_or(InputProblem::Failed)?;
        Ok(Opened {
            rate: self.rate as u32,
            consumer,
            gate,
        })
    }

    fn needs_access(&self) -> bool {
        self.heard_zeros
    }

    fn ended(&mut self) -> Option<EndCause> {
        self.ended_at(clock::now())
    }

    fn silent_since(&self) -> Option<u64> {
        self.silent_since_at(clock::now())
    }

    fn close(&mut self) -> Option<u32> {
        let input = self.parts.registration.as_ref();
        // Only once: after a release that has to wait, another input may use the slot.
        let overloads = *self
            .overloads
            .get_or_insert_with(|| input.map_or(0, Registration::overloads));
        // Both, so that a test that hangs does not keep the recording's device.
        let test = self.close_test();
        (self.parts.close(&self.hal) && test).then_some(overloads)
    }
}

#[cfg(test)]
mod tests;
