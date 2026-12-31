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

const INPUTS_PER_MEETING: usize = 2;
const MEETINGS_OPEN_OR_STILL_CLOSING: usize = if cfg!(test) { 64 } else { 8 };
const SLOTS: usize = INPUTS_PER_MEETING * MEETINGS_OPEN_OR_STILL_CLOSING;

const ENTRY_AND_RELEASE_SEE_EACH_OTHER: Ordering = Ordering::SeqCst;
const NO_TOKEN: u64 = 0;
pub(crate) const NEVER: u64 = 0;

struct Slot {
    token: AtomicU64,
    calls_inside: AtomicU32,
    recording: UnsafeCell<Option<Recording>>,
    last_callback: AtomicU64,
    next_frame: AtomicU64,
    batches_behind: AtomicU32,
    delivers: AtomicBool,
    last_sound: AtomicU64,
    signals: AtomicU32,
    overloads: AtomicU32,
}

/// SAFETY: `recording` is reached only by the one callback thread of an input while `token` names
/// it, or under `TABLE` once `token` is `NO_TOKEN` and nothing is inside. The rest is atomic.
unsafe impl Sync for Slot {}

impl Slot {
    fn follow(&self, frames: u64, offset: u64) {
        self.last_callback.store(clock::now(), Ordering::Relaxed);
        self.delivers.store(true, Ordering::Relaxed);
        if offset >= self.next_frame.load(Ordering::Relaxed) {
            self.next_frame
                .store(offset.saturating_add(frames), Ordering::Relaxed);
            self.batches_behind.store(0, Ordering::Relaxed);
        } else if self.batches_behind.fetch_add(1, Ordering::Relaxed) > 0 {
            self.signals
                .fetch_or(signal::FRAMES_RESTARTED, Ordering::Relaxed);
        }
    }

    fn expect_a_new_device(&self) {
        const ANY_FRAME: u64 = 0;
        self.next_frame.store(ANY_FRAME, Ordering::Relaxed);
        self.delivers.store(false, Ordering::Relaxed);
        self.signals.store(0, Ordering::Relaxed);
    }
}

static INPUTS: [Slot; SLOTS] = [const {
    Slot {
        token: AtomicU64::new(NO_TOKEN),
        calls_inside: AtomicU32::new(0),
        recording: UnsafeCell::new(None),
        last_callback: AtomicU64::new(0),
        next_frame: AtomicU64::new(0),
        batches_behind: AtomicU32::new(0),
        delivers: AtomicBool::new(false),
        last_sound: AtomicU64::new(0),
        signals: AtomicU32::new(0),
        overloads: AtomicU32::new(0),
    }
}; SLOTS];

#[derive(Clone, Copy)]
pub(crate) struct RecordedEnd {
    pub(crate) next_frame: u64,
    pub(crate) due: u64,
}

struct Recording {
    producer: Producer,
    rate: u32,
    frame_shift: i64,
    end: Option<RecordedEnd>,
    awaits_rebuilt_device: bool,
}

impl Recording {
    fn offset(&mut self, frame: i64, frames: u64, host_time: u64) -> Option<u64> {
        let rate = u128::from(self.rate);
        if std::mem::take(&mut self.awaits_rebuilt_device)
            && let Some(end) = self.end
        {
            let missing = u128::from(host_time.saturating_sub(end.due)) * rate / 1_000_000_000;
            let next = u128::from(end.next_frame) + missing;
            self.frame_shift = i64::try_from(next).ok()?.checked_sub(frame)?;
        }
        let offset = u64::try_from(frame.checked_add(self.frame_shift)?).ok()?;
        let length = u128::from(frames) * 1_000_000_000 / rate;
        let next_frame = offset.checked_add(frames)?;
        if self.end.is_none_or(|last| next_frame > last.next_frame) {
            self.end = Some(RecordedEnd {
                next_frame,
                due: host_time.saturating_add(length as u64),
            });
        }
        Some(offset)
    }
}

struct Table {
    tokens_issued: u64,
}

static TABLE: Mutex<Table> = Mutex::new(Table { tokens_issued: 0 });

fn table() -> MutexGuard<'static, Table> {
    TABLE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn slot(token: u64) -> &'static Slot {
    &INPUTS[token as usize % SLOTS]
}

fn enter(token: u64, work: impl FnOnce(&Slot)) {
    struct Inside(&'static Slot);
    impl Drop for Inside {
        fn drop(&mut self) {
            self.0
                .calls_inside
                .fetch_sub(1, ENTRY_AND_RELEASE_SEE_EACH_OTHER);
        }
    }
    let slot = slot(token);
    slot.calls_inside
        .fetch_add(1, ENTRY_AND_RELEASE_SEE_EACH_OTHER);
    let _inside = Inside(slot);
    if token != NO_TOKEN && slot.token.load(ENTRY_AND_RELEASE_SEE_EACH_OTHER) == token {
        work(slot);
    }
}

fn try_free(slot: &Slot, _table: &MutexGuard<'_, Table>) -> bool {
    if slot.token.load(ENTRY_AND_RELEASE_SEE_EACH_OTHER) != NO_TOKEN
        || slot.calls_inside.load(ENTRY_AND_RELEASE_SEE_EACH_OTHER) != 0
    {
        return false;
    }
    // SAFETY: nothing is inside, and whatever enters now finds `NO_TOKEN` and leaves. That needs
    // the shared order here and in `enter`, which counts itself before it reads the token: either
    // this sees the entry, or the entry sees that the token is gone. `_table` proves that no other
    // thread registers or frees.
    drop(unsafe { (*slot.recording.get()).take() });
    true
}

pub(crate) mod signal {
    pub(crate) const ALIVE_CHANGED: u32 = 1;
    pub(crate) const STOPPED: u32 = 2;
    pub(crate) const SERVICE_RESTARTED: u32 = 4;
    pub(crate) const RATE_CHANGED: u32 = 8;
    pub(crate) const FRAMES_RESTARTED: u32 = 16;
}

fn next_token(table: &mut Table, index: usize) -> u64 {
    table.tokens_issued += 1;
    table.tokens_issued * SLOTS as u64 + index as u64
}

pub(crate) struct Registration {
    token: u64,
}

impl Registration {
    pub(crate) fn new(producer: Producer, ring_rate: u32) -> Option<Self> {
        Self::register(Some(Recording {
            producer,
            rate: ring_rate,
            frame_shift: 0,
            end: None,
            awaits_rebuilt_device: false,
        }))
    }

    pub(crate) fn listener() -> Option<Self> {
        Self::register(None)
    }

    fn register(recording: Option<Recording>) -> Option<Self> {
        let mut table = table();
        let index = INPUTS.iter().position(|slot| try_free(slot, &table))?;
        let slot = &INPUTS[index];
        let now = clock::now_with_time_base_ready_for_callbacks();
        slot.last_callback.store(now, Ordering::Relaxed);
        let sound = if recording.is_some() { now } else { NEVER };
        slot.last_sound.store(sound, Ordering::Relaxed);
        slot.expect_a_new_device();
        slot.overloads.store(0, Ordering::Relaxed);
        let token = next_token(&mut table, index);
        // SAFETY: the slot is free, so nothing uses the recording before the token is stored.
        unsafe { *slot.recording.get() = recording };
        slot.token.store(token, ENTRY_AND_RELEASE_SEE_EACH_OTHER);
        Some(Self { token })
    }

    pub(crate) fn try_renew(&mut self) -> bool {
        let mut table = table();
        let slot = slot(self.token);
        self.token = next_token(&mut table, self.token as usize % SLOTS);
        slot.token
            .store(self.token, ENTRY_AND_RELEASE_SEE_EACH_OTHER);
        if slot.calls_inside.load(ENTRY_AND_RELEASE_SEE_EACH_OTHER) != 0 {
            return false;
        }
        // SAFETY: nothing is inside, and no callback has the new token yet. Because it is not
        // `NO_TOKEN`, no other input takes the slot.
        if let Some(recording) = unsafe { &mut *slot.recording.get() } {
            recording.awaits_rebuilt_device = true;
        }
        slot.expect_a_new_device();
        slot.last_callback.store(clock::now(), Ordering::Relaxed);
        true
    }

    pub(crate) fn try_into_ring(mut self) -> Result<(Producer, Option<RecordedEnd>), Self> {
        if !self.try_renew() {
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

    pub(crate) fn note(&self, signal: u32) {
        slot(self.token).signals.fetch_or(signal, Ordering::Relaxed);
    }

    // Forced by Core Audio: a callback may still run after `AudioDeviceStop` has returned. So its
    // client data is a token that can be out of date, and not a pointer.
    pub(crate) fn client(&self) -> *mut c_void {
        self.token as usize as *mut c_void
    }

    pub(crate) fn expect_batches_from_now(&self) {
        slot(self.token)
            .last_callback
            .fetch_max(clock::now(), Ordering::Relaxed);
    }

    pub(crate) fn last_callback(&self) -> u64 {
        slot(self.token).last_callback.load(Ordering::Relaxed)
    }

    pub(crate) fn last_sound(&self) -> u64 {
        slot(self.token).last_sound.load(Ordering::Relaxed)
    }

    pub(crate) fn delivers(&self) -> bool {
        slot(self.token).delivers.load(Ordering::Relaxed)
    }

    pub(crate) fn silent_since(&self, now: u64) -> Option<u64> {
        let sound = self.last_sound();
        (now.saturating_sub(sound) > SHORTEST_SILENCE.as_nanos() as u64).then_some(sound)
    }

    pub(crate) fn take_signals(&self) -> u32 {
        slot(self.token).signals.swap(0, Ordering::Relaxed)
    }

    pub(crate) fn overloads(&self) -> u32 {
        slot(self.token).overloads.load(Ordering::Relaxed)
    }

    pub(crate) fn try_release(&self) -> bool {
        let table = table();
        let slot = slot(self.token);
        let _ = slot.token.compare_exchange(
            self.token,
            NO_TOKEN,
            ENTRY_AND_RELEASE_SEE_EACH_OTHER,
            ENTRY_AND_RELEASE_SEE_EACH_OTHER,
        );
        let belongs_to_a_later_input =
            slot.token.load(ENTRY_AND_RELEASE_SEE_EACH_OTHER) != NO_TOKEN;
        belongs_to_a_later_input || try_free(slot, &table)
    }
}

#[cfg(test)]
impl Registration {
    pub(crate) fn heard_at(&self, now: u64) {
        slot(self.token).last_callback.store(now, Ordering::Relaxed);
    }

    pub(crate) fn release_fully(&self) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !self.try_release() {
            assert!(std::time::Instant::now() < end, "a callback never left");
            std::thread::yield_now();
        }
    }
}

#[cfg(test)]
pub(crate) fn during_callback(client: usize, work: impl FnOnce()) {
    enter(client as u64, |_| work());
}

#[cfg(test)]
pub(crate) fn clear_counts_like_the_next_input(client: usize) {
    let _table = table();
    let slot = slot(client as u64);
    let is_released = slot.token.load(ENTRY_AND_RELEASE_SEE_EACH_OTHER) == NO_TOKEN;
    if is_released {
        slot.overloads.store(0, Ordering::Relaxed);
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.try_release();
    }
}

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
            unsafe { push_mono(slot, recording, buffers, time) };
        } else {
            slot.delivers.store(true, Ordering::Relaxed);
        }
    });
    0
}

/// # Safety
///
/// See `push_mono`.
unsafe fn has_sound(buffers: &[AudioBuffer]) -> bool {
    buffers.iter().any(|buffer| {
        // SAFETY: passed on from the caller.
        let samples = unsafe { samples(buffer) }.unwrap_or_default();
        samples.iter().any(|sample| *sample != 0.0)
    })
}

/// # Safety
///
/// Each buffer with data holds `mDataByteSize` readable bytes.
unsafe fn push_mono(
    slot: &Slot,
    recording: &mut Recording,
    buffers: &[AudioBuffer],
    time: &AudioTimeStamp,
) -> Push {
    let known = AudioTimeStampFlags::SampleHostTimeValid;
    let Some(first) = buffers.first() else {
        return Push::Refused;
    };
    // Forced by Core Audio: a stream is one buffer, in which its channels alternate.
    let stride = first.mNumberChannels as usize;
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
    let whole_frames = left.chunks_exact(stride);
    match buffers {
        [_] if stride == 2 => {
            let mean = whole_frames.map(|frame| frame.iter().sum::<f32>() * 0.5);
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
            let first = whole_frames.map(|frame| frame.first().copied().unwrap_or_default());
            producer.push(first, offset, host_time)
        }
    }
}

/// # Safety
///
/// See `push_mono`.
unsafe fn samples(buffer: &AudioBuffer) -> Option<&[f32]> {
    let data = buffer.mData.cast::<f32>().cast_const();
    let usable = !data.is_null() && data.is_aligned();
    // SAFETY: the caller promises the length, and every bit pattern is an `f32`.
    usable.then(|| unsafe {
        slice::from_raw_parts(data, buffer.mDataByteSize as usize / size_of::<f32>())
    })
}

const SHORTEST_SILENCE: Duration = Duration::from_secs(5);

const INAUDIBLE: f32 = 1e-4;
pub(crate) static SIGNAL_LEVEL_BITS: AtomicU32 = AtomicU32::new(INAUDIBLE.to_bits());
const SIGNAL_HALF_PERIOD: usize = 48_000 / 1_000 / 2;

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
    let level = f32::from_bits(SIGNAL_LEVEL_BITS.load(Ordering::Relaxed));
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
            let is_high = ((first + frame) / SIGNAL_HALF_PERIOD).is_multiple_of(2);
            samples.fill(if is_high { level } else { -level });
        }
    }
    enter(client as usize as u64, |slot| {
        slot.delivers.store(true, Ordering::Relaxed);
    });
    0
}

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
