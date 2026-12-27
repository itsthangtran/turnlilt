//! The code that Core Audio calls on its real-time threads. It must not allocate, lock or wait.
//!
//! Open inputs live in a fixed table that is never freed. Core Audio gets a token as client data and
//! not a pointer. Apple does not promise that callbacks have ended when `AudioDeviceStop` returns,
//! so one that runs late finds that its token is no longer current, and not freed memory.

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::slice;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use objc2_core_audio::{
    AudioObjectID, AudioObjectPropertyAddress, kAudioDeviceProcessorOverload,
    kAudioDevicePropertyDeviceIsAlive, kAudioDevicePropertyIOStoppedAbnormally,
    kAudioDevicePropertyNominalSampleRate, kAudioHardwarePropertyServiceRestarted,
};
use objc2_core_audio_types::{AudioBuffer, AudioBufferList, AudioTimeStamp, AudioTimeStampFlags};
use turnlilt_core::audio::{Producer, Push};

use crate::clock;

/// Two inputs per meeting, with room for those that wait for a last callback.
/// Tests run side by side and need more.
const SLOTS: usize = if cfg!(test) { 128 } else { 16 };

struct Slot {
    /// Names the registered input, or 0. Tokens never repeat.
    token: AtomicU64,
    /// Callbacks and listeners inside this slot.
    inside: AtomicU32,
    /// `None` for an input that only listens for sound.
    recording: UnsafeCell<Option<Recording>>,
    /// When the last usable batch came. One that has no data or time does not count.
    last_callback: AtomicU64,
    /// The frame after the last batch, and how many batches in a row began before it.
    next_frame: AtomicU64,
    behind: AtomicU32,
    /// Whether a usable batch has come from the present device. For an input that records nothing,
    /// any callback counts.
    delivers: AtomicBool,
    last_sound: AtomicU64,
    signals: AtomicU32,
    overloads: AtomicU32,
}

/// SAFETY: `recording` is reached only by the one callback thread of an input while `token` names
/// it, or under `TABLE` once `token` is 0 and nothing is inside. The rest is atomic.
unsafe impl Sync for Slot {}

impl Slot {
    /// Notes a usable batch. One that overlaps the last is dropped and shows as a gap. Two in a row
    /// that begin before its end mean that the device has started to count again.
    fn follow(&self, frames: u64, offset: u64) {
        self.last_callback.store(clock::now(), Ordering::Relaxed);
        self.delivers.store(true, Ordering::Relaxed);
        if offset >= self.next_frame.load(Ordering::Relaxed) {
            self.next_frame
                .store(offset.saturating_add(frames), Ordering::Relaxed);
            self.behind.store(0, Ordering::Relaxed);
        } else if self.behind.fetch_add(1, Ordering::Relaxed) > 0 {
            self.signals
                .fetch_or(signal::FRAMES_RESTARTED, Ordering::Relaxed);
        }
    }
}

static INPUTS: [Slot; SLOTS] = [const {
    Slot {
        token: AtomicU64::new(0),
        inside: AtomicU32::new(0),
        recording: UnsafeCell::new(None),
        last_callback: AtomicU64::new(0),
        next_frame: AtomicU64::new(0),
        behind: AtomicU32::new(0),
        delivers: AtomicBool::new(false),
        last_sound: AtomicU64::new(0),
        signals: AtomicU32::new(0),
        overloads: AtomicU32::new(0),
    }
}; SLOTS];

/// Writes one input into its ring, also across a rebuilt device, whose frame numbers start anew.
struct Recording {
    producer: Producer,
    rate: u32,
    /// What turns the device's frame number into the recording's.
    shift: i64,
    /// The first frame after the last batch, and when it was due.
    end: Option<(u64, u64)>,
    /// The next batch is the first of a rebuilt device.
    rebuilt: bool,
}

impl Recording {
    /// The recording's number for the first frame of a batch, or `None` if it would be negative.
    fn offset(&mut self, frame: i64, frames: u64, host_time: u64) -> Option<u64> {
        let rate = u128::from(self.rate);
        if std::mem::take(&mut self.rebuilt)
            && let Some((end, due)) = self.end
        {
            let missing = u128::from(host_time.saturating_sub(due)) * rate / 1_000_000_000;
            let next = u128::from(end) + missing;
            self.shift = i64::try_from(next).ok()?.checked_sub(frame)?;
        }
        let offset = u64::try_from(frame.checked_add(self.shift)?).ok()?;
        let length = u128::from(frames) * 1_000_000_000 / rate;
        let end = offset.checked_add(frames)?;
        // Numbers that restarted do not move the end back. A rebuilt device goes on after it.
        if self.end.is_none_or(|(last, _)| end > last) {
            self.end = Some((end, host_time.saturating_add(length as u64)));
        }
        Some(offset)
    }
}

/// Held to register and release, never by a callback. Counts the registrations.
static TABLE: Mutex<u64> = Mutex::new(0);

fn table() -> MutexGuard<'static, u64> {
    TABLE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn slot(token: u64) -> &'static Slot {
    &INPUTS[token as usize % SLOTS]
}

/// Runs `work` while the slot of a current token is protected from release.
fn enter(token: u64, work: impl FnOnce(&Slot)) {
    /// Leaves the slot, also when `work` panics. Otherwise the slot could never be freed.
    struct Inside(&'static Slot);
    impl Drop for Inside {
        fn drop(&mut self) {
            self.0.inside.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let slot = slot(token);
    // SeqCst pairs with `free`: either it sees this entry, or this sees that the token is gone.
    slot.inside.fetch_add(1, Ordering::SeqCst);
    let _inside = Inside(slot);
    if token != 0 && slot.token.load(Ordering::SeqCst) == token {
        work(slot);
    }
}

/// Frees the producer of a released slot unless something is still inside. True when it is free.
fn free(slot: &Slot, _table: &MutexGuard<'_, u64>) -> bool {
    if slot.token.load(Ordering::SeqCst) != 0 || slot.inside.load(Ordering::SeqCst) != 0 {
        return false;
    }
    // SAFETY: nothing is inside, and whatever enters now finds token 0 and leaves. `_table` proves
    // that no other thread registers or frees.
    drop(unsafe { (*slot.recording.get()).take() });
    true
}

/// What a listener has reported. The worker looks at it and confirms.
pub(crate) mod signal {
    pub(crate) const ALIVE_CHANGED: u32 = 1;
    pub(crate) const STOPPED: u32 = 2;
    pub(crate) const SERVICE_RESTARTED: u32 = 4;
    pub(crate) const RATE_CHANGED: u32 = 8;
    pub(crate) const FRAMES_RESTARTED: u32 = 16;
}

fn next_token(table: &mut MutexGuard<'_, u64>, index: usize) -> u64 {
    **table += 1;
    **table * SLOTS as u64 + index as u64
}

/// An input that callbacks can reach through its token.
pub(crate) struct Registration {
    token: u64,
}

impl Registration {
    /// `None` when too many inputs still wait for a last callback. `rate` is that of the ring.
    pub(crate) fn new(producer: Producer, rate: u32) -> Option<Self> {
        Self::register(Some(Recording {
            producer,
            rate,
            shift: 0,
            end: None,
            rebuilt: false,
        }))
    }

    /// An input that records nothing and only notices sound.
    pub(crate) fn listener() -> Option<Self> {
        Self::register(None)
    }

    fn register(recording: Option<Recording>) -> Option<Self> {
        let mut table = table();
        let index = INPUTS.iter().position(|slot| free(slot, &table))?;
        let slot = &INPUTS[index];
        // Fetches the time base now, so that the callback only reads it.
        let now = clock::now();
        slot.last_callback.store(now, Ordering::Relaxed);
        // An input that records nothing only asks whether it has heard anything at all.
        let sound = if recording.is_some() { now } else { 0 };
        slot.last_sound.store(sound, Ordering::Relaxed);
        // Any first batch then fits, which also clears `behind`.
        slot.next_frame.store(0, Ordering::Relaxed);
        slot.delivers.store(false, Ordering::Relaxed);
        slot.signals.store(0, Ordering::Relaxed);
        slot.overloads.store(0, Ordering::Relaxed);
        let token = next_token(&mut table, index);
        // SAFETY: the slot is free, so nothing uses the recording before the token is stored.
        unsafe { *slot.recording.get() = recording };
        slot.token.store(token, Ordering::SeqCst);
        Some(Self { token })
    }

    /// Goes on with the same ring under a new token, for a rebuilt device. False while a callback
    /// of the old one is still inside. Then call it again.
    pub(crate) fn renew(&mut self) -> bool {
        let mut table = table();
        let slot = slot(self.token);
        // Nobody else knows the new token yet. It also keeps other inputs from taking the slot.
        self.token = next_token(&mut table, self.token as usize % SLOTS);
        slot.token.store(self.token, Ordering::SeqCst);
        if slot.inside.load(Ordering::SeqCst) != 0 {
            return false;
        }
        // SAFETY: nothing is inside, and no callback has the new token yet.
        if let Some(recording) = unsafe { &mut *slot.recording.get() } {
            recording.rebuilt = true;
        }
        // Any first batch then fits, which also clears `behind`.
        slot.next_frame.store(0, Ordering::Relaxed);
        slot.delivers.store(false, Ordering::Relaxed);
        slot.signals.store(0, Ordering::Relaxed);
        slot.last_callback.store(clock::now(), Ordering::Relaxed);
        true
    }

    /// Ends the input and gives back its ring, with the first frame after the last batch and when it
    /// was due. The input itself while a callback is still inside. Then call it again.
    pub(crate) fn into_ring(mut self) -> Result<(Producer, Option<(u64, u64)>), Self> {
        if !self.renew() {
            return Err(self);
        }
        let _table = table();
        // SAFETY: nothing was inside when the token changed, and nobody has the new one. Whatever
        // enters with an old token leaves at once. `_table` keeps other registrations out.
        let recording = unsafe { (*slot(self.token).recording.get()).take() };
        drop(_table);
        match recording {
            Some(Recording { producer, end, .. }) => Ok((producer, end)),
            None => Err(self),
        }
    }

    /// Notes a signal, as a listener would.
    pub(crate) fn note(&self, signal: u32) {
        slot(self.token).signals.fetch_or(signal, Ordering::Relaxed);
    }

    /// The client data for Core Audio.
    pub(crate) fn client(&self) -> *mut c_void {
        self.token as usize as *mut c_void
    }

    /// Starts to wait for callbacks, once the device has started. That alone can take seconds.
    pub(crate) fn started(&self) {
        // A batch may have come already.
        slot(self.token)
            .last_callback
            .fetch_max(clock::now(), Ordering::Relaxed);
    }

    /// When the last usable batch came, or when the device started.
    pub(crate) fn last_callback(&self) -> u64 {
        slot(self.token).last_callback.load(Ordering::Relaxed)
    }

    /// When the last buffer with anything but zeros came, or when the input was registered.
    pub(crate) fn last_sound(&self) -> u64 {
        slot(self.token).last_sound.load(Ordering::Relaxed)
    }

    /// Whether a usable batch has come since the device was registered or rebuilt.
    pub(crate) fn delivers(&self) -> bool {
        slot(self.token).delivers.load(Ordering::Relaxed)
    }

    /// Since when the input has heard only zeros, once that is longer than a pause between sounds.
    pub(crate) fn silent_since(&self, now: u64) -> Option<u64> {
        let sound = self.last_sound();
        (now.saturating_sub(sound) > SILENT_AFTER.as_nanos() as u64).then_some(sound)
    }

    /// Returns the signals since the last call.
    pub(crate) fn take_signals(&self) -> u32 {
        slot(self.token).signals.swap(0, Ordering::Relaxed)
    }

    pub(crate) fn overloads(&self) -> u32 {
        slot(self.token).overloads.load(Ordering::Relaxed)
    }

    /// Turns later callbacks away. False while one is still inside. Then call it again.
    pub(crate) fn release(&self) -> bool {
        let table = table();
        let slot = slot(self.token);
        let _ = slot
            .token
            .compare_exchange(self.token, 0, Ordering::SeqCst, Ordering::SeqCst);
        // Another token means that the slot was freed and used again.
        slot.token.load(Ordering::SeqCst) != 0 || free(slot, &table)
    }
}

#[cfg(test)]
impl Registration {
    /// As if a batch had come at this time.
    pub(crate) fn heard_at(&self, now: u64) {
        slot(self.token).last_callback.store(now, Ordering::Relaxed);
    }

    /// Releases the input. A late callback of an earlier input in the same slot can delay this.
    pub(crate) fn release_fully(&self) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !self.release() {
            assert!(std::time::Instant::now() < end, "a callback never left");
            std::thread::yield_now();
        }
    }
}

/// Runs `work` as if a callback with this client data had not returned yet.
#[cfg(test)]
pub(crate) fn during_callback(client: usize, work: impl FnOnce()) {
    enter(client as u64, |_| work());
}

/// Clears the counts of a released slot, like the next input in it. Taking the slot for real would
/// depend on the other tests.
#[cfg(test)]
pub(crate) fn reuse_slot(client: usize) {
    let _table = table();
    let slot = slot(client as u64);
    // Otherwise another input has it already and has cleared them.
    if slot.token.load(Ordering::SeqCst) == 0 {
        slot.overloads.store(0, Ordering::Relaxed);
    }
}

impl Drop for Registration {
    /// If a callback is inside, the next registration frees the producer.
    fn drop(&mut self) {
        self.release();
    }
}

/// An `AudioDeviceIOProc`. Its client data is [`Registration::client`].
///
/// # Safety
///
/// `input` and `input_time` are valid for the call, and each buffer holds as many bytes as it says.
/// Only one thread at a time calls this for a token.
pub(crate) unsafe extern "C-unwind" fn io_proc(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    input_time: NonNull<AudioTimeStamp>,
    _output: NonNull<AudioBufferList>,
    _output_time: NonNull<AudioTimeStamp>,
    client: *mut c_void,
) -> i32 {
    enter(client as usize as u64, |slot| {
        // SAFETY: valid for the call. The list ends with as many buffers as its count says.
        let (time, buffers) = unsafe {
            let first = &raw const (*input.as_ptr()).mBuffers;
            let count = (*input.as_ptr()).mNumberBuffers as usize;
            (
                input_time.as_ref(),
                slice::from_raw_parts(first.cast::<AudioBuffer>(), count),
            )
        };
        // SAFETY: this is the only callback of a current token, so nothing else has the recording.
        let recording = unsafe { &mut *slot.recording.get() };
        // SAFETY: the caller promises that the buffers hold what they say.
        if unsafe { has_sound(buffers) } {
            slot.last_sound.store(clock::now(), Ordering::Relaxed);
        }
        if let Some(recording) = recording {
            // SAFETY: as above.
            unsafe { push(slot, recording, buffers, time) };
        } else {
            slot.delivers.store(true, Ordering::Relaxed);
        }
    });
    0
}

/// Whether any sample is not zero. Stops at the first one, so sound costs less than silence.
///
/// # Safety
///
/// See `push`.
unsafe fn has_sound(buffers: &[AudioBuffer]) -> bool {
    buffers.iter().any(|buffer| {
        // SAFETY: passed on from the caller.
        let samples = unsafe { samples(buffer) }.unwrap_or_default();
        samples.iter().any(|sample| *sample != 0.0)
    })
}

/// Pushes one mono batch: the mean of one or two channels, otherwise channel 0. A buffer that
/// cannot be read is reported as dropped, never as silence.
///
/// # Safety
///
/// Each buffer with data holds `mDataByteSize` readable bytes.
unsafe fn push(
    slot: &Slot,
    recording: &mut Recording,
    buffers: &[AudioBuffer],
    time: &AudioTimeStamp,
) -> Push {
    let known = AudioTimeStampFlags::SampleHostTimeValid;
    let Some(first) = buffers.first() else {
        return Push::Refused;
    };
    // Core Audio keeps the channels of a stream together, with one buffer per stream.
    let stride = first.mNumberChannels as usize;
    // Not-a-number fails this comparison too.
    let has_offset = time.mSampleTime >= 0.0;
    if !time.mFlags.contains(known) || !has_offset || stride == 0 {
        return Push::Refused;
    }
    let frames = first.mDataByteSize as usize / (stride * size_of::<f32>());
    let host_time = clock::nanoseconds(time.mHostTime);
    let Some(offset) = recording.offset(time.mSampleTime as i64, frames as u64, host_time) else {
        return Push::Refused;
    };
    let producer = &mut recording.producer;
    // SAFETY: passed on from the caller.
    let Some(left) = (unsafe { samples(first) }) else {
        return producer.drop_batch(frames as u64, offset);
    };
    if frames == 0 {
        return Push::Refused;
    }
    slot.follow(frames as u64, offset);
    // By whole frames and without an index, because a panic here would end the app.
    let whole = left.chunks_exact(stride);
    match buffers {
        [_] if stride == 2 => {
            let mean = whole.map(|frame| frame.iter().sum::<f32>() * 0.5);
            producer.push(mean, offset, host_time)
        }
        [_, second] if stride == 1 && second.mNumberChannels == 1 => {
            // SAFETY: passed on from the caller.
            match unsafe { samples(second) } {
                Some(right) if right.len() == left.len() => {
                    let mean = left
                        .iter()
                        .zip(right)
                        .map(|(left, right)| (left + right) * 0.5);
                    producer.push(mean, offset, host_time)
                }
                _ => producer.push(left.iter().copied(), offset, host_time),
            }
        }
        _ => {
            let first = whole.map(|frame| frame.first().copied().unwrap_or_default());
            producer.push(first, offset, host_time)
        }
    }
}

/// The samples of a buffer, or `None` when it has no data or is not aligned for `f32`.
///
/// # Safety
///
/// See `push`.
unsafe fn samples(buffer: &AudioBuffer) -> Option<&[f32]> {
    let data = buffer.mData.cast::<f32>().cast_const();
    let usable = !data.is_null() && data.is_aligned();
    // SAFETY: the caller promises the length, and every bit pattern is an `f32`.
    usable.then(|| unsafe {
        slice::from_raw_parts(data, buffer.mDataByteSize as usize / size_of::<f32>())
    })
}

/// Zeros for a shorter time are not worth an event.
const SILENT_AFTER: Duration = Duration::from_secs(5);

/// How loud the signal of [`play_signal`] is, as the bits of an `f32`. Far below what anyone can hear.
pub(crate) static SIGNAL_LEVEL: AtomicU32 = AtomicU32::new(1e-4_f32.to_bits());

/// An `AudioDeviceIOProc` that plays a square wave, about 1 kHz at 48 kHz. It needs no state, because
/// the device's frame number says where in the wave it is. Its client data is the
/// [`Registration::client`] that learns of the callback.
///
/// # Safety
///
/// `output` and `output_time` are valid for the call, and each buffer with data has room for as many
/// bytes of `f32` samples as it says.
pub(crate) unsafe extern "C-unwind" fn play_signal(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    _input: NonNull<AudioBufferList>,
    _input_time: NonNull<AudioTimeStamp>,
    output: NonNull<AudioBufferList>,
    output_time: NonNull<AudioTimeStamp>,
    client: *mut c_void,
) -> i32 {
    // SAFETY: valid for the call. The list ends with as many buffers as its count says.
    let (first, buffers) = unsafe {
        let buffers = &raw mut (*output.as_ptr()).mBuffers;
        let count = (*output.as_ptr()).mNumberBuffers as usize;
        (
            output_time.as_ref().mSampleTime.max(0.0) as usize,
            slice::from_raw_parts_mut(buffers.cast::<AudioBuffer>(), count),
        )
    };
    let level = f32::from_bits(SIGNAL_LEVEL.load(Ordering::Relaxed));
    for buffer in buffers {
        let data = buffer.mData.cast::<f32>();
        if data.is_null() || !data.is_aligned() {
            continue;
        }
        let length = buffer.mDataByteSize as usize / size_of::<f32>();
        // SAFETY: the caller promises the room.
        let samples = unsafe { slice::from_raw_parts_mut(data, length) };
        let channels = (buffer.mNumberChannels as usize).max(1);
        for (frame, samples) in samples.chunks_mut(channels).enumerate() {
            let is_high = (first + frame) / 24 % 2 == 0;
            samples.fill(if is_high { level } else { -level });
        }
    }
    enter(client as usize as u64, |slot| {
        slot.delivers.store(true, Ordering::Relaxed);
    });
    0
}

/// An `AudioObjectPropertyListenerProc`. Core Audio may call it on a device's real-time thread, so
/// it only leaves a mark for the worker.
///
/// # Safety
///
/// `addresses` points to `count` addresses.
pub(crate) unsafe extern "C-unwind" fn property_changed(
    _object: AudioObjectID,
    count: u32,
    addresses: NonNull<AudioObjectPropertyAddress>,
    client: *mut c_void,
) -> i32 {
    enter(client as usize as u64, |slot| {
        // SAFETY: the caller promises this many addresses.
        let addresses = unsafe { slice::from_raw_parts(addresses.as_ptr(), count as usize) };
        for address in addresses {
            #[expect(non_upper_case_globals, reason = "Apple's names")]
            let signal = match address.mSelector {
                kAudioDevicePropertyDeviceIsAlive => signal::ALIVE_CHANGED,
                kAudioDevicePropertyIOStoppedAbnormally => signal::STOPPED,
                kAudioHardwarePropertyServiceRestarted => signal::SERVICE_RESTARTED,
                kAudioDevicePropertyNominalSampleRate => signal::RATE_CHANGED,
                kAudioDeviceProcessorOverload => {
                    slot.overloads.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                _ => continue,
            };
            slot.signals.fetch_or(signal, Ordering::Relaxed);
        }
    });
    0
}

#[cfg(test)]
pub(crate) mod heap;
#[cfg(test)]
mod tests;
