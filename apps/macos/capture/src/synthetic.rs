//! A device that follows a script, for tests and the sample launch. Its frames go through the same
//! callback, ring and gate as those of a real device.

use std::f64::consts::TAU;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioTimeStamp, AudioTimeStampFlags};
use turnlilt_core::audio::{EndCause, InputAccess, InputProblem, audio_port};

use crate::callback::{Registration, io_proc};
use crate::clock;
use crate::input::{Opened, Work};

/// Like system audio, a check that takes longer than this asks for access.
const NEEDS_ACCESS: Duration = Duration::from_secs(2);

/// How a made-up device answers a request to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Opens,
    Refuses(InputProblem),
    /// Like a driver that hangs. The input then answers nothing at all, and keeps a thread.
    Never,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    pub check: Result<InputAccess, InputProblem>,
    /// Until the check answers, like a user who reads the system's question.
    pub check_delay: Duration,
    pub answer: Answer,
    pub open_delay: Duration,
    pub rate: u32,
    pub frames_per_callback: u32,
    /// In Hz. `None` delivers zeros, like a quiet room or an input that macOS silences.
    pub tone: Option<f64>,
    /// Whether it says so when it delivers only zeros, like system audio.
    pub reports_silence: bool,
    /// Frames until the device disappears, rounded up to whole callbacks.
    pub unplug_after: Option<u64>,
    /// The device goes on capturing until this has passed.
    pub close_delay: Duration,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            check: Ok(InputAccess::Works),
            check_delay: Duration::ZERO,
            answer: Answer::Opens,
            open_delay: Duration::ZERO,
            rate: 48_000,
            frames_per_callback: 512,
            tone: Some(440.0),
            reports_silence: false,
            unplug_after: None,
            close_delay: Duration::ZERO,
        }
    }
}

impl Script {
    /// The time of a frame after the first, in nanoseconds. Exact, so that it never drifts.
    fn time_of(&self, frame: u64) -> u64 {
        (u128::from(frame) * 1_000_000_000 / u128::from(self.rate)) as u64
    }

    fn sample(&self, frame: u64) -> f32 {
        self.tone.map_or(0.0, |tone| {
            // Below one turn, so that the tone stays exact in a long recording.
            let turns = (frame as f64 * tone / f64::from(self.rate)).fract();
            (0.25 * (turns * TAU).sin()) as f32
        })
    }
}

pub(crate) struct Synthetic {
    script: Script,
    checking_since: Option<Instant>,
    checked: bool,
    running: Option<Running>,
}

struct Running {
    registration: Arc<Registration>,
    stopping: Arc<AtomicBool>,
    unplugged: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Synthetic {
    pub(crate) fn new(script: Script) -> Self {
        Self {
            script,
            checking_since: None,
            checked: false,
            running: None,
        }
    }
}

impl Work for Synthetic {
    fn check(&mut self) -> Option<Result<InputAccess, InputProblem>> {
        let since = *self.checking_since.get_or_insert_with(Instant::now);
        if since.elapsed() < self.script.check_delay {
            return None;
        }
        self.checked = self.script.check.is_ok();
        Some(self.script.check)
    }

    fn look(&mut self) -> Result<InputAccess, InputProblem> {
        self.script.check
    }

    fn open(&mut self) -> Result<Opened, InputProblem> {
        if !self.checked {
            return Err(InputProblem::Failed);
        }
        thread::sleep(self.script.open_delay);
        match self.script.answer {
            Answer::Opens => {}
            Answer::Refuses(problem) => return Err(problem),
            Answer::Never => loop {
                thread::park();
            },
        }
        if self.script.frames_per_callback == 0 {
            return Err(InputProblem::Unsupported);
        }
        let rate = self.script.rate;
        let (producer, consumer, gate) = audio_port(rate).map_err(|_| InputProblem::Unsupported)?;
        let registration = Arc::new(Registration::new(producer, rate).ok_or(InputProblem::Failed)?);
        let stopping = Arc::new(AtomicBool::new(false));
        let unplugged = Arc::new(AtomicBool::new(false));
        let thread = thread::Builder::new()
            .name("turnlilt-synthetic".into())
            .spawn({
                let (script, registration) = (self.script.clone(), Arc::clone(&registration));
                let (stopping, unplugged) = (Arc::clone(&stopping), Arc::clone(&unplugged));
                move || call_back(&script, &registration, &stopping, &unplugged)
            })
            .map_err(|_| InputProblem::Failed)?;
        self.running = Some(Running {
            registration,
            stopping,
            unplugged,
            thread: Some(thread),
        });
        Ok(Opened {
            rate,
            consumer,
            gate,
        })
    }

    fn needs_access(&self) -> bool {
        self.checking_since
            .is_some_and(|since| since.elapsed() > NEEDS_ACCESS)
    }

    fn silent_since(&self) -> Option<u64> {
        let running = self.running.as_ref()?;
        self.script
            .reports_silence
            .then(|| running.registration.silent_since(clock::now()))
            .flatten()
    }

    fn ended(&mut self) -> Option<EndCause> {
        let running = self.running.as_ref()?;
        running
            .unplugged
            .load(Ordering::Acquire)
            .then_some(EndCause::DeviceGone)
    }

    fn close(&mut self) -> Option<u32> {
        if let Some(running) = &mut self.running {
            if let Some(thread) = running.thread.take() {
                thread::sleep(self.script.close_delay);
                running.stopping.store(true, Ordering::Relaxed);
                let _ = thread.join();
            }
            if !running.registration.release() {
                return None;
            }
            self.running = None;
        }
        Some(0)
    }
}

/// The device's own thread. Calls back once per buffer, when its last frame would be captured.
fn call_back(
    script: &Script,
    registration: &Registration,
    stopping: &AtomicBool,
    unplugged: &AtomicBool,
) {
    let frames = u64::from(script.frames_per_callback);
    // Without it the callbacks still come, only less punctually, and their times stay correct.
    clock::make_realtime(Duration::from_nanos(script.time_of(frames)));
    let mut samples = vec![0.0_f32; frames as usize];
    let start = clock::now();
    let mut offset = 0;
    while !stopping.load(Ordering::Relaxed) {
        if script.unplug_after.is_some_and(|end| offset >= end) {
            unplugged.store(true, Ordering::Release);
            return;
        }
        for (sample, frame) in samples.iter_mut().zip(offset..) {
            *sample = script.sample(frame);
        }
        clock::wait_until(clock::host_time_at(start + script.time_of(offset + frames)));
        let host_time = clock::host_time_at(start + script.time_of(offset));
        deliver(registration.client(), &mut samples, offset, host_time);
        offset += frames;
    }
}

/// Calls the capture callback as Core Audio would, with one mono buffer.
pub(crate) fn deliver(client: *mut c_void, samples: &mut [f32], offset: u64, host_time: u64) {
    let mut list = AudioBufferList {
        mNumberBuffers: 1,
        mBuffers: [AudioBuffer {
            mNumberChannels: 1,
            mDataByteSize: size_of_val(samples) as u32,
            mData: samples.as_mut_ptr().cast(),
        }],
    };
    // SAFETY: a time stamp is plain numbers, for which zero is a valid value.
    let mut time: AudioTimeStamp = unsafe { std::mem::zeroed() };
    time.mSampleTime = offset as f64;
    time.mHostTime = host_time;
    time.mFlags = AudioTimeStampFlags::SampleHostTimeValid;
    let (list, time) = (NonNull::from(&mut list), NonNull::from(&mut time));
    // SAFETY: both pointers and the samples outlive the call. Each input has one such thread.
    unsafe { io_proc(0, time, list, time, list, time, client) };
}

/// Calls the callback of the test signal once, like an output that has started.
#[cfg(test)]
pub(crate) fn play_once(client: *mut c_void) {
    let mut samples = [0.0_f32; 64];
    let mut list = AudioBufferList {
        mNumberBuffers: 1,
        mBuffers: [AudioBuffer {
            mNumberChannels: 1,
            mDataByteSize: size_of_val(&samples) as u32,
            mData: samples.as_mut_ptr().cast(),
        }],
    };
    // SAFETY: a time stamp is plain numbers.
    let mut time: AudioTimeStamp = unsafe { std::mem::zeroed() };
    let (list, time) = (NonNull::from(&mut list), NonNull::from(&mut time));
    // SAFETY: everything outlives the call.
    unsafe { crate::callback::play_signal(0, time, list, time, list, time, client) };
}

#[cfg(test)]
mod tests;
