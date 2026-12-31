use std::thread;
use std::time::Duration;

use objc2_core_audio::{AudioDeviceIOProcID, AudioObjectID};
use turnlilt_core::audio::{Consumer, EndCause, Gate, InputAccess, InputProblem, audio_port};

use crate::callback::{NEVER, Registration, signal};
use crate::carry::Carrier;
use crate::clock;
use crate::input::{Opened, TICK, Work};

const NEXT_BATCH_LIMIT: Duration = Duration::from_secs(2);
const FIRST_BATCH_LIMIT: Duration = Duration::from_secs(5);

const RELEASE_RETRY: Duration = Duration::from_millis(100);

const REBUILD_LIMIT: Duration = Duration::from_secs(3);

const AWAY_LIMIT: Duration = Duration::from_secs(10 * 60);
const ABSENT_DEVICE_LOOK_INTERVAL: Duration = Duration::from_millis(500);
const REOPEN_ATTEMPTS: u32 = 12;
const STEADY_AFTER_REOPEN: Duration = Duration::from_secs(60);
const FIRST_REOPEN_PAUSE: Duration = Duration::from_millis(250);
const LONGEST_REOPEN_PAUSE: Duration = Duration::from_secs(8);
const CONVERSION_TICK: Duration = Duration::from_millis(20);

const TAP_MISSING_AFTER: Duration = Duration::from_millis(500);

const ACCESS_CHECK_INTERVAL: Duration = Duration::from_secs(1);

pub(crate) const ZEROS_MEAN_NO_ACCESS_AFTER: Duration = Duration::from_secs(2);
const TEST_RESTART_AFTER: Duration = Duration::from_secs(5);
pub(crate) const TEST_START_LIMIT: Duration = Duration::from_secs(5);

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    Gone,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Format {
    pub(crate) rate: f64,
    pub(crate) is_float: bool,
}

pub(crate) struct Tap {
    pub(crate) id: AudioObjectID,
    pub(crate) uid: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tapped {
    OthersUnmuted,
    OwnMuted,
}

pub(crate) trait Hal: Send + 'static {
    fn microphone_access(&self) -> Access;
    fn ask_for_microphone_and_wait(&self) -> bool;

    fn default_input(&self) -> Option<String>;
    fn device(&self, uid: &str) -> Option<AudioObjectID>;
    fn is_alive(&self, device: AudioObjectID) -> bool;
    fn format(&self, device: AudioObjectID) -> Result<Format, Refusal>;

    fn default_output(&self) -> Option<AudioObjectID>;
    fn others_play(&self) -> bool;
    fn set_rate(&self, device: AudioObjectID, rate: f64) -> Result<(), Refusal>;

    fn create_private_tap(&self, tapped: Tapped) -> Result<Tap, Refusal>;
    fn destroy_tap(&self, tap: AudioObjectID) -> Result<(), Refusal>;
    fn create_private_aggregate(&self, tap_uid: &str) -> Result<AudioObjectID, Refusal>;
    fn destroy_aggregate(&self, device: AudioObjectID) -> Result<(), Refusal>;

    fn listen(&self, device: AudioObjectID, input: &Registration) -> Result<(), Refusal>;
    fn unlisten(&self, device: AudioObjectID, input: &Registration);
    fn create_callback(
        &self,
        device: AudioObjectID,
        input: &Registration,
    ) -> Result<AudioDeviceIOProcID, Refusal>;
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
    fn open_tap(&mut self, hal: &impl Hal, tapped: Tapped) -> Result<AudioObjectID, Refusal> {
        let tap = hal.create_private_tap(tapped)?;
        self.tap = Some(tap.id);
        let aggregate = hal.create_private_aggregate(&tap.uid)?;
        self.aggregate = Some(aggregate);
        self.device = Some(aggregate);
        Ok(aggregate)
    }

    fn start(&mut self, hal: &impl Hal, callback: AudioDeviceIOProcID) -> Result<(), Refusal> {
        self.callback = Some(callback);
        self.device
            .map_or(Err(Refusal::Gone), |device| hal.start(device, callback))
    }

    fn try_disconnect(&mut self, hal: &impl Hal) -> bool {
        if let (Some(device), Some(callback)) = (self.device, self.callback) {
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

    fn close(&mut self, hal: &impl Hal) -> bool {
        let closed = self.try_disconnect(hal)
            && self
                .registration
                .as_ref()
                .is_none_or(Registration::try_release);
        if closed {
            self.registration = None;
        }
        closed
    }
}

#[derive(Default)]
struct AccessTest {
    signal: Parts,
    tap: Parts,
    first_look: Option<u64>,
    both_running_since: Option<u64>,
    closing: bool,
}

impl AccessTest {
    fn open(&mut self, hal: &impl Hal) -> Result<(), Refusal> {
        let output = hal.default_output().ok_or(Refusal::Gone)?;
        self.signal.device = Some(output);
        let input = Registration::listener().ok_or(Refusal::Other)?;
        let input = self.signal.registration.insert(input);
        // Forced by Core Audio: it may know a process only once that process uses audio, and the tap
        // needs to name this one.
        let callback = hal.create_signal(output, input)?;
        self.signal.start(hal, callback)?;

        let device = self.tap.open_tap(hal, Tapped::OwnMuted)?;
        let input = Registration::listener().ok_or(Refusal::Other)?;
        let input = self.tap.registration.insert(input);
        let callback = hal.create_callback(device, input)?;
        self.tap.start(hal, callback)
    }

    fn hears(&self) -> bool {
        let tap = self.tap.registration.as_ref();
        tap.is_some_and(|input| input.last_sound() != NEVER)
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
        let tap = self.tap.close(hal);
        self.signal.close(hal) && tap
    }
}

struct LostMicrophone {
    cause: EndCause,
    last_batch: u64,
    next_attempt: u64,
    is_open: bool,
}

pub(crate) struct Device<H> {
    hal: H,
    kind: Kind,
    pinned: Option<Pinned>,
    parts: Parts,
    rate: f64,
    carrier: Option<Carrier>,
    returning: Option<LostMicrophone>,
    attempts_since_steady: u32,
    works_since: u64,
    overloads_of_replaced_inputs: u32,
    overloads_at_first_close: Option<u32>,
    rebuilding: Option<(u64, EndCause)>,
    was_rebuilt: bool,
    callbacks_missing_since: Option<u64>,
    last_allowed: u64,
    test: Option<AccessTest>,
    answer_of_closing_test: Option<InputAccess>,
    a_test_heard_zeros: bool,
}

enum Pinned {
    Microphone(String),
    SystemAudio,
}

const fn released(result: Result<(), Refusal>) -> bool {
    matches!(result, Ok(()) | Err(Refusal::Gone))
}

fn passed(limit: Duration, since: u64, now: u64) -> bool {
    u128::from(now.saturating_sub(since)) > limit.as_nanos()
}

fn reopen_pause(attempts_since_steady: u32) -> u64 {
    let doubled = |last: u32| FIRST_REOPEN_PAUSE.saturating_mul(1 << last.min(8));
    let pause = attempts_since_steady
        .checked_sub(1)
        .map_or(Duration::ZERO, doubled);
    pause.min(LONGEST_REOPEN_PAUSE).as_nanos() as u64
}

impl<H: Hal> Device<H> {
    pub(crate) fn new(hal: H, kind: Kind) -> Self {
        Self {
            hal,
            kind,
            pinned: None,
            parts: Parts::default(),
            rate: 0.0,
            carrier: None,
            returning: None,
            attempts_since_steady: 0,
            works_since: 0,
            overloads_of_replaced_inputs: 0,
            overloads_at_first_close: None,
            rebuilding: None,
            was_rebuilt: false,
            callbacks_missing_since: None,
            last_allowed: 0,
            test: None,
            answer_of_closing_test: None,
            a_test_heard_zeros: false,
        }
    }

    #[cfg(any(test, feature = "device-session"))]
    pub(crate) fn unchecked(hal: H) -> Self {
        Self {
            pinned: Some(Pinned::SystemAudio),
            ..Self::new(hal, Kind::SystemAudio)
        }
    }

    fn check_microphone(&mut self) -> Result<InputAccess, InputProblem> {
        let uid = self.hal.default_input().ok_or(InputProblem::NotConnected)?;
        let allowed = match self.hal.microphone_access() {
            Access::Allowed => true,
            Access::Denied => false,
            Access::NotAsked => self.hal.ask_for_microphone_and_wait(),
        };
        if !allowed {
            return Err(InputProblem::Denied);
        }
        self.pinned = Some(Pinned::Microphone(uid));
        Ok(InputAccess::Works)
    }

    fn check_system_audio(&mut self, now: u64) -> Option<Result<InputAccess, InputProblem>> {
        if self.answer_of_closing_test.is_none() {
            self.answer_of_closing_test = self.test_access(now);
        }
        let answer = self.answer_of_closing_test?;
        if !self.close_test() {
            return None;
        }
        self.answer_of_closing_test = None;
        self.pinned = Some(Pinned::SystemAudio);
        Some(Ok(answer))
    }

    fn test_access(&mut self, now: u64) -> Option<InputAccess> {
        let Some(test) = &mut self.test else {
            let test = self.test.insert(AccessTest::default());
            let cannot_run = test.open(&self.hal).is_err();
            return (cannot_run && !self.a_test_heard_zeros).then_some(InputAccess::Unknown);
        };
        if !test.closing {
            if test.hears() {
                self.a_test_heard_zeros = false;
                return Some(InputAccess::Works);
            }
            let begun = *test.first_look.get_or_insert(now);
            if test.both_running_since.is_none() && test.both_run() {
                test.both_running_since = Some(now);
            }
            if let Some(running) = test.both_running_since {
                self.a_test_heard_zeros |= passed(ZEROS_MEAN_NO_ACCESS_AFTER, running, now);
                if !passed(TEST_RESTART_AFTER, running, now) {
                    return None;
                }
            } else {
                if !passed(TEST_START_LIMIT, begun, now) {
                    return None;
                }
                if !self.a_test_heard_zeros {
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

    fn connect(&mut self) -> Result<Option<(Consumer, Gate)>, InputProblem> {
        let failed = |_| InputProblem::Failed;
        let device = match self.pinned.as_ref().ok_or(InputProblem::Failed)? {
            Pinned::Microphone(uid) => {
                // Forced by macOS: without permission a microphone gives silence and no error.
                if self.hal.microphone_access() != Access::Allowed {
                    return Err(InputProblem::Denied);
                }
                self.last_allowed = clock::now();
                let device = self.hal.device(uid).ok_or(InputProblem::NotConnected)?;
                self.parts.device = Some(device);
                device
            }
            Pinned::SystemAudio => {
                let tapped = Tapped::OthersUnmuted;
                self.parts.open_tap(&self.hal, tapped).map_err(failed)?
            }
        };

        let mut format = self.hal.format(device).map_err(failed)?;
        let is_new = self.parts.registration.is_none();
        let ports = if is_new || self.kind == Kind::Microphone {
            if !format.is_float || format.rate.fract() != 0.0 {
                return Err(InputProblem::Unsupported);
            }
            if is_new || format.rate != self.rate {
                self.new_ring(format.rate)?
            } else {
                None
            }
        } else {
            if format.rate != self.rate {
                self.hal.set_rate(device, self.rate).map_err(failed)?;
                format = self.hal.format(device).map_err(failed)?;
            }
            if !format.is_float || format.rate != self.rate {
                return Err(InputProblem::Unsupported);
            }
            None
        };
        let input = self
            .parts
            .registration
            .as_ref()
            .ok_or(InputProblem::Failed)?;

        self.parts.listening = true;
        self.hal.listen(device, input).map_err(failed)?;
        input.note(signal::RATE_CHANGED);
        let callback = self.hal.create_callback(device, input).map_err(failed)?;
        self.parts.start(&self.hal, callback).map_err(failed)?;
        if let Some(input) = &self.parts.registration {
            input.expect_batches_from_now();
        }
        Ok(ports)
    }

    fn new_ring(&mut self, rate: f64) -> Result<Option<(Consumer, Gate)>, InputProblem> {
        let (device_rate, recording_rate) = (rate as u32, self.rate as u32);
        let (producer, consumer, gate) =
            audio_port(device_rate).map_err(|_| InputProblem::Unsupported)?;
        let input = Registration::new(producer, device_rate).ok_or(InputProblem::Failed)?;
        let ports = if let Some(old) = self.parts.registration.take() {
            let overloads = old.overloads();
            if let Some(carrier) = &mut self.carrier {
                carrier.switch_to(consumer, device_rate);
            } else {
                match old.try_into_ring() {
                    Ok(ring) => {
                        let carrier = Carrier::new(ring, recording_rate, consumer, device_rate);
                        self.carrier = Some(carrier);
                    }
                    Err(old) => {
                        self.parts.registration = Some(old);
                        return Err(InputProblem::Failed);
                    }
                }
            }
            self.overloads_of_replaced_inputs =
                self.overloads_of_replaced_inputs.saturating_add(overloads);
            gate.open();
            None
        } else {
            Some((consumer, gate))
        };
        self.parts.registration = Some(input);
        self.rate = rate;
        Ok(ports)
    }

    fn rebuild(&mut self) -> bool {
        self.parts.try_disconnect(&self.hal)
            && self
                .parts
                .registration
                .as_mut()
                .is_some_and(Registration::try_renew)
            && self.connect().is_ok()
    }

    fn ended_at(&mut self, now: u64) -> Option<EndCause> {
        match self.kind {
            Kind::Microphone => self.microphone_ended(now),
            Kind::SystemAudio => self.system_audio_ended(now),
        }
    }

    fn microphone_ended(&mut self, now: u64) -> Option<EndCause> {
        if let Some(carrier) = &mut self.carrier {
            carrier.carry();
        }
        let input = self.parts.registration.as_ref();
        let last = input.map_or(now, Registration::last_callback);
        if self.returning.as_ref().is_none_or(|lost| lost.is_open) {
            if self.returning.is_some() && input.is_some_and(Registration::delivers) {
                self.returning = None;
                self.works_since = now;
                return None;
            }
            let Some(cause) = self.lost(now) else {
                if self.returning.is_none() && passed(STEADY_AFTER_REOPEN, self.works_since, now) {
                    self.attempts_since_steady = 0;
                }
                return None;
            };
            if matches!(cause, EndCause::AccessLost { .. }) {
                return Some(cause);
            }
            let before = self.returning.take();
            let (cause, last_batch) =
                before.map_or((cause, last), |lost| (lost.cause, lost.last_batch));
            self.returning = Some(LostMicrophone {
                cause,
                last_batch,
                next_attempt: now.saturating_add(reopen_pause(self.attempts_since_steady)),
                is_open: false,
            });
            return None;
        }

        let lost = self.returning.as_mut()?;
        if passed(AWAY_LIMIT, lost.last_batch, now) || self.attempts_since_steady >= REOPEN_ATTEMPTS
        {
            return Some(lost.cause);
        }
        if !self.parts.try_disconnect(&self.hal) || now < lost.next_attempt {
            return None;
        }
        if self.hal.microphone_access() != Access::Allowed {
            let since = self.last_allowed;
            return Some(EndCause::AccessLost { since });
        }
        self.last_allowed = now;
        let Some(Pinned::Microphone(uid)) = &self.pinned else {
            return Some(lost.cause);
        };
        if self.hal.device(uid).is_none() {
            lost.cause = EndCause::DeviceGone;
            lost.next_attempt = now.saturating_add(ABSENT_DEVICE_LOOK_INTERVAL.as_nanos() as u64);
            return None;
        }
        let input = self.parts.registration.as_mut();
        if !input.is_some_and(Registration::try_renew) {
            lost.next_attempt = now.saturating_add(RELEASE_RETRY.as_nanos() as u64);
            return None;
        }
        self.attempts_since_steady += 1;
        lost.next_attempt = now.saturating_add(reopen_pause(self.attempts_since_steady));
        let is_open = self.connect().is_ok();
        if let Some(lost) = &mut self.returning {
            lost.is_open = is_open;
        }
        None
    }

    fn system_audio_ended(&mut self, now: u64) -> Option<EndCause> {
        if self.rebuilding.is_none() {
            let cause = self.lost(now)?;
            let input = self.parts.registration.as_ref();
            let is_useless = self.was_rebuilt
                && cause == EndCause::NoCallbacks
                && !input.is_some_and(Registration::delivers);
            if is_useless {
                return Some(cause);
            }
            self.rebuilding = Some((now, cause));
        }
        let (since, cause) = self.rebuilding?;
        if self.rebuild() {
            self.rebuilding = None;
            self.was_rebuilt = true;
            return None;
        }
        passed(REBUILD_LIMIT, since, now).then_some(cause)
    }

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
            if passed(ACCESS_CHECK_INTERVAL, self.last_allowed, now) {
                if self.hal.microphone_access() != Access::Allowed {
                    let since = self.last_allowed;
                    return Some(EndCause::AccessLost { since });
                }
                self.last_allowed = now;
            }
            let limit = if input.delivers() {
                NEXT_BATCH_LIMIT
            } else {
                FIRST_BATCH_LIMIT
            };
            return passed(limit, last, now).then_some(EndCause::NoCallbacks);
        }
        if !passed(TAP_MISSING_AFTER, last, now) || !self.hal.others_play() {
            self.callbacks_missing_since = None;
            return None;
        }
        let since = *self.callbacks_missing_since.get_or_insert(now);
        if !passed(NEXT_BATCH_LIMIT - TAP_MISSING_AFTER, since, now) {
            return None;
        }
        self.callbacks_missing_since = None;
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
            Kind::SystemAudio => Ok(InputAccess::Unknown),
        }
    }

    fn open(&mut self) -> Result<Opened, InputProblem> {
        let result = self.connect();
        while result.is_err() && !self.parts.close(&self.hal) {
            thread::sleep(RELEASE_RETRY);
        }
        let (consumer, gate) = result?.ok_or(InputProblem::Failed)?;
        Ok(Opened {
            rate: self.rate as u32,
            consumer,
            gate,
        })
    }

    fn probably_waits_for_the_user(&self) -> bool {
        self.a_test_heard_zeros
    }

    fn ended(&mut self) -> Option<EndCause> {
        self.ended_at(clock::now())
    }

    fn away(&self) -> Option<EndCause> {
        self.returning.as_ref().map(|lost| lost.cause)
    }

    fn tick(&self) -> Duration {
        if self.carrier.is_some() {
            CONVERSION_TICK
        } else {
            TICK
        }
    }

    fn silent_since(&self) -> Option<u64> {
        self.silent_since_at(clock::now())
    }

    fn close(&mut self) -> Option<u32> {
        let input = self.parts.registration.as_ref();
        let overloads = *self.overloads_at_first_close.get_or_insert_with(|| {
            let last = input.map_or(0, Registration::overloads);
            self.overloads_of_replaced_inputs.saturating_add(last)
        });
        let test = self.close_test();
        (self.parts.close(&self.hal) && test).then_some(overloads)
    }
}

#[cfg(test)]
mod tests;
