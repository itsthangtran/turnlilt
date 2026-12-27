//! Carries samples from one capture callback to one reader without a lock, a wait or an allocation
//! on the callback's side, and freezes the last accepted frame when the recording stops.
//!
//! One word per input holds the gate and the number of accepted frames. A batch counts only if a
//! single compare-and-swap moves that number while the gate is open. Stop closes the gate with one
//! atomic operation, and the number it finds there is the cutoff, so a batch is wholly before it or
//! wholly after it.
//!
//! Batches that do not fit are dropped whole. The word also says which of two tail records is
//! current, so the cutoff includes exactly the drops that came before it.

#[cfg(all(test, loom))]
use loom::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
#[cfg(not(all(test, loom)))]
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::error::{CoreError, ErrorCode};

pub use input::{CaptureInput, EndCause, InputAccess, InputEvent, InputProblem, Report};
pub use resample::Resampler;

mod input;
#[cfg(all(test, loom))]
mod interleavings;
mod resample;
#[cfg(all(test, not(loom)))]
mod tests;

/// How much audio waits for a slow reader before new batches are dropped.
pub const RING_SECONDS: u32 = 10;

/// Devices outside this range are refused, which also bounds the memory of one port.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;

/// The ring keeps one record per batch. Batches smaller than this fill the records before the
/// samples, so they are dropped, and reported, somewhat before ten seconds.
const RECORD_FRAMES: usize = 64;

const OPEN: u64 = 1 << 63;
const CLOSED: u64 = 1 << 62;
/// Which tail record is current.
const TAIL: u64 = 1 << 61;
const ACCEPTED: u64 = TAIL - 1;

/// Allocates the ring for one input. The producer belongs to the capture callback and the consumer
/// to one reader. The gate starts closed for frames until [`Gate::open`].
pub fn audio_port(rate: u32) -> Result<(Producer, Consumer, Gate), CoreError> {
    if !RATES.contains(&rate) {
        return Err(CoreError::new(ErrorCode::RequestInvalid));
    }
    let frames = rate as usize * RING_SECONDS as usize;
    Ok(port(frames, frames / RECORD_FRAMES))
}

fn port(frames: usize, records: usize) -> (Producer, Consumer, Gate) {
    // Writing every element makes the memory resident before the callback first uses it. Not zeros:
    // an optimized build would ask for zeroed memory instead, whose pages the system supplies only
    // at their first use, which is in the callback. Nothing reads these values.
    let shared = Arc::new(Shared {
        word: AtomicU64::new(0),
        tails: [GapSlot::new(), GapSlot::new()],
        samples: (0..frames).map(|_| AtomicU32::new(u32::MAX)).collect(),
        records: (0..records).map(|_| Record::new()).collect(),
        read_frames: AtomicU64::new(0),
        read_records: AtomicU64::new(0),
    });
    let producer = Producer {
        shared: Arc::clone(&shared),
        records: 0,
        tail: None,
    };
    let consumer = Consumer {
        shared: Arc::clone(&shared),
        frames: 0,
        records: 0,
    };
    (producer, consumer, Gate(shared))
}

/// Missing frames of the source, from `start` up to but not including `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gap {
    pub start: u64,
    pub end: u64,
    /// Frames that the source delivered and Turnlilt dropped. The rest never arrived.
    pub dropped: u64,
}

/// What became of one batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    Accepted,
    /// It did not fit, or repeated frames that were already accepted. A gap reports it.
    Dropped,
    /// The gate was not open, or the batch was empty. It is not part of the recording.
    Refused,
}

/// One accepted batch, without its samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Batch {
    /// The source's own number for the first frame.
    pub offset: u64,
    /// When the first frame was captured, in nanoseconds on the clock that all inputs share.
    pub host_time: u64,
    /// What is missing directly before this batch.
    pub gap: Option<Gap>,
}

/// The end of one input's recording. Later calls and callbacks never change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cutoff {
    /// How many frames were accepted.
    pub accepted: u64,
    /// What was dropped after the last accepted frame and before the cutoff.
    pub tail: Option<Gap>,
}

struct Shared {
    word: AtomicU64,
    tails: [GapSlot; 2],
    /// The bits of `f32` samples. Atomics let both sides share them without `unsafe`.
    samples: Box<[AtomicU32]>,
    records: Box<[Record]>,
    read_frames: AtomicU64,
    read_records: AtomicU64,
}

impl Shared {
    fn cutoff(&self, word: u64) -> Cutoff {
        Cutoff {
            accepted: word & ACCEPTED,
            tail: self.tails[tail_index(word)].load(),
        }
    }
}

const fn tail_index(word: u64) -> usize {
    (word & TAIL != 0) as usize
}

/// A [`Gap`]. All zeros means none, because a real one is never empty.
struct GapSlot {
    start: AtomicU64,
    end: AtomicU64,
    dropped: AtomicU64,
}

impl GapSlot {
    fn new() -> Self {
        Self {
            start: AtomicU64::new(0),
            end: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
        }
    }

    fn store(&self, gap: Option<Gap>) {
        let gap = gap.unwrap_or(Gap {
            start: 0,
            end: 0,
            dropped: 0,
        });
        self.start.store(gap.start, Ordering::Relaxed);
        self.end.store(gap.end, Ordering::Relaxed);
        self.dropped.store(gap.dropped, Ordering::Relaxed);
    }

    fn load(&self) -> Option<Gap> {
        let gap = Gap {
            start: self.start.load(Ordering::Relaxed),
            end: self.end.load(Ordering::Relaxed),
            dropped: self.dropped.load(Ordering::Relaxed),
        };
        (gap.end > gap.start || gap.dropped > 0).then_some(gap)
    }
}

struct Record {
    offset: AtomicU64,
    host_time: AtomicU64,
    frames: AtomicU64,
    gap: GapSlot,
}

impl Record {
    fn new() -> Self {
        Self {
            offset: AtomicU64::new(u64::MAX),
            host_time: AtomicU64::new(u64::MAX),
            frames: AtomicU64::new(u64::MAX),
            gap: GapSlot::new(),
        }
    }
}

/// The capture callback's end. Every call returns after a bounded number of steps.
pub struct Producer {
    shared: Arc<Shared>,
    records: u64,
    /// What is missing since the last accepted frame. `None` before the first batch. With nothing
    /// missing it is empty and only marks where the next batch should start.
    tail: Option<Gap>,
}

impl Producer {
    /// Offers one batch. `offset` counts the source's frames and must rise. A jump is a gap.
    /// `host_time` is in nanoseconds on one clock that all inputs share. The samples come from an
    /// iterator, so that the callback can mix channels straight into the ring.
    pub fn push<I>(&mut self, samples: I, offset: u64, host_time: u64) -> Push
    where
        I: IntoIterator<Item = f32, IntoIter: ExactSizeIterator>,
    {
        let samples = samples.into_iter();
        let shared = &*self.shared;
        let word = shared.word.load(Ordering::Relaxed);
        let frames = samples.len() as u64;
        let Some((end, tail)) = self.admit(word, frames, offset) else {
            return Push::Refused;
        };
        let accepted = word & ACCEPTED;
        // Acquire, so that the reader has finished with the space before it is written again.
        let waiting = accepted - shared.read_frames.load(Ordering::Acquire);
        let records = self.records - shared.read_records.load(Ordering::Acquire);
        if offset < tail.start
            || frames > shared.samples.len() as u64 - waiting
            || records == shared.records.len() as u64
        {
            return self.drop_batch(frames, offset);
        }

        let at = (accepted % shared.samples.len() as u64) as usize;
        let slots = shared.samples[at..].iter().chain(&shared.samples[..at]);
        for (slot, sample) in slots.zip(samples) {
            slot.store(sample.to_bits(), Ordering::Relaxed);
        }
        let gap = (offset > tail.start || tail.dropped > 0).then_some(Gap {
            end: offset,
            ..tail
        });
        let record = &shared.records[(self.records % shared.records.len() as u64) as usize];
        record.offset.store(offset, Ordering::Relaxed);
        record.host_time.store(host_time, Ordering::Relaxed);
        record.frames.store(frames, Ordering::Relaxed);
        record.gap.store(gap);

        let mut next = word + frames;
        if tail.dropped > 0 {
            // The record above reports the drops now, so the tail is empty again.
            next ^= TAIL;
            shared.tails[tail_index(next)].store(None);
        }
        if !publish(shared, word, next) {
            return Push::Refused;
        }
        self.records += 1;
        self.tail = Some(Gap {
            start: end,
            end,
            dropped: 0,
        });
        Push::Accepted
    }

    /// Reports a batch that the source delivered and the caller could not pass on.
    pub fn drop_batch(&mut self, frames: u64, offset: u64) -> Push {
        let shared = &*self.shared;
        let word = shared.word.load(Ordering::Relaxed);
        let Some((end, tail)) = self.admit(word, frames, offset) else {
            return Push::Refused;
        };
        let tail = Gap {
            end: tail.end.max(end),
            dropped: tail.dropped + frames,
            ..tail
        };
        // Only the record that is not current changes, so a Stop at any moment reads a whole one.
        let next = word ^ TAIL;
        shared.tails[tail_index(next)].store(Some(tail));
        if !publish(shared, word, next) {
            return Push::Refused;
        }
        self.tail = Some(tail);
        Push::Dropped
    }

    /// The end of the batch and what was missing before it, or `None` when it cannot count.
    fn admit(&self, word: u64, frames: u64, offset: u64) -> Option<(u64, Gap)> {
        if word & (OPEN | CLOSED) != OPEN || frames == 0 {
            return None;
        }
        let first = Gap {
            start: offset,
            end: offset,
            dropped: 0,
        };
        Some((offset.checked_add(frames)?, self.tail.unwrap_or(first)))
    }
}

/// While the gate is open only the producer changes the word, so a failure means that it closed.
/// Release makes everything written before it visible to whoever reads the new word.
fn publish(shared: &Shared, word: u64, next: u64) -> bool {
    shared
        .word
        .compare_exchange(word, next, Ordering::Release, Ordering::Relaxed)
        .is_ok()
}

/// Decides which frames count. Usable from any thread.
#[derive(Clone)]
pub struct Gate(Arc<Shared>);

impl Gate {
    /// Starts accepting frames. Earlier frames are not kept. Does nothing after `close`.
    pub fn open(&self) {
        self.0.word.fetch_or(OPEN, Ordering::Relaxed);
    }

    /// Stops accepting frames and returns the cutoff. Never waits for the callback or the reader.
    pub fn close(&self) -> Cutoff {
        let word = self.0.word.fetch_or(CLOSED, Ordering::Acquire);
        self.0.cutoff(word)
    }
}

/// The reader's end.
pub struct Consumer {
    shared: Arc<Shared>,
    frames: u64,
    records: u64,
}

impl Consumer {
    /// Replaces the contents of `samples` with the oldest unread batch, or returns `None`.
    pub fn read(&mut self, samples: &mut Vec<f32>) -> Option<Batch> {
        let shared = &*self.shared;
        if self.frames == shared.word.load(Ordering::Acquire) & ACCEPTED {
            return None;
        }
        let record = &shared.records[(self.records % shared.records.len() as u64) as usize];
        let frames = record.frames.load(Ordering::Relaxed);
        let batch = Batch {
            offset: record.offset.load(Ordering::Relaxed),
            host_time: record.host_time.load(Ordering::Relaxed),
            gap: record.gap.load(),
        };
        let at = (self.frames % shared.samples.len() as u64) as usize;
        let slots = shared.samples[at..].iter().chain(&shared.samples[..at]);
        samples.clear();
        samples.extend(
            slots
                .take(frames as usize)
                .map(|slot| f32::from_bits(slot.load(Ordering::Relaxed))),
        );
        self.frames += frames;
        self.records += 1;
        // Release, so that the producer reuses the space only after the reads above.
        shared.read_frames.store(self.frames, Ordering::Release);
        shared.read_records.store(self.records, Ordering::Release);
        Some(batch)
    }

    /// The cutoff, once the gate has closed and every accepted frame was read.
    pub fn finished(&self) -> Option<Cutoff> {
        let word = self.shared.word.load(Ordering::Acquire);
        (word & CLOSED != 0 && word & ACCEPTED == self.frames).then(|| self.shared.cutoff(word))
    }
}
