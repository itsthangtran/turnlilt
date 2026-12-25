//! The code that Core Audio calls on its real-time threads. It must not allocate, lock or wait.
//!
//! Open inputs live in a fixed table that is never freed. Core Audio gets a token as client data and
//! not a pointer. Apple does not promise that callbacks have ended when `AudioDeviceStop` returns,
//! so one that runs late finds that its token is no longer current, and not freed memory.

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::slice;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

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
    producer: UnsafeCell<Option<Producer>>,
    /// When the last usable batch came. One that has no data or time does not count.
    last_callback: AtomicU64,
    /// The frame after the last batch, and how many batches in a row began before it.
    next_frame: AtomicU64,
    behind: AtomicU32,
    signals: AtomicU32,
    overloads: AtomicU32,
}

/// SAFETY: `producer` is reached only by the one callback thread of an input while `token` names
/// it, or under `TABLE` once `token` is 0 and nothing is inside. The rest is atomic.
unsafe impl Sync for Slot {}

impl Slot {
    /// Notes a usable batch. One that overlaps the last is dropped and shows as a gap. Two in a row
    /// that begin before its end mean that the device has started to count again.
    fn follow(&self, frames: u64, offset: u64) {
        self.last_callback.store(clock::now(), Ordering::Relaxed);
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
        producer: UnsafeCell::new(None),
        last_callback: AtomicU64::new(0),
        next_frame: AtomicU64::new(0),
        behind: AtomicU32::new(0),
        signals: AtomicU32::new(0),
        overloads: AtomicU32::new(0),
    }
}; SLOTS];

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
    drop(unsafe { (*slot.producer.get()).take() });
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

/// An input that callbacks can reach through its token.
pub(crate) struct Registration {
    token: u64,
}

impl Registration {
    /// `None` when too many inputs still wait for a last callback.
    pub(crate) fn new(producer: Producer) -> Option<Self> {
        let mut table = table();
        let index = INPUTS.iter().position(|slot| free(slot, &table))?;
        let slot = &INPUTS[index];
        // Fetches the time base now, so that the callback only reads it.
        slot.last_callback.store(clock::now(), Ordering::Relaxed);
        slot.next_frame.store(0, Ordering::Relaxed);
        slot.behind.store(0, Ordering::Relaxed);
        slot.signals.store(0, Ordering::Relaxed);
        slot.overloads.store(0, Ordering::Relaxed);
        *table += 1;
        let token = *table * SLOTS as u64 + index as u64;
        // SAFETY: the slot is free, so nothing uses the producer before the token is stored.
        unsafe { *slot.producer.get() = Some(producer) };
        slot.token.store(token, Ordering::SeqCst);
        Some(Self { token })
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
        // SAFETY: this is the only callback of a current token, so nothing else has the producer.
        let producer = unsafe { &mut *slot.producer.get() };
        if let Some(producer) = producer {
            // SAFETY: the caller promises that the buffers hold what they say.
            unsafe { push(slot, producer, buffers, time) };
        }
    });
    0
}

/// Pushes one mono batch: the mean of one or two channels, otherwise channel 0. A buffer that
/// cannot be read is reported as dropped, never as silence.
///
/// # Safety
///
/// Each buffer with data holds `mDataByteSize` readable bytes.
unsafe fn push(
    slot: &Slot,
    producer: &mut Producer,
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
    let offset = time.mSampleTime as u64;
    // SAFETY: passed on from the caller.
    let Some(left) = (unsafe { samples(first) }) else {
        return producer.drop_batch(frames as u64, offset);
    };
    if frames == 0 {
        return Push::Refused;
    }
    slot.follow(frames as u64, offset);
    let host_time = clock::nanoseconds(time.mHostTime);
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
