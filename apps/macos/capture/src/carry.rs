//! Goes on with a recording when its microphone comes back with another sample rate. The new device
//! gets a ring of its own, and this converts what comes out of it into the ring of the recording. So
//! the consumer, its gate and its count of frames stay as they were, and so does the callback.

use turnlilt_core::audio::{Consumer, Producer, Resampler};

const SECOND: u128 = 1_000_000_000;

pub(crate) struct Carrier {
    producer: Producer,
    /// The rate of the recording.
    to: u32,
    /// The first frame after the last batch, and when it was due.
    end: Option<(u64, u64)>,
    consumer: Consumer,
    /// The rate of the present device.
    from: u32,
    resampler: Resampler,
    /// Frames since the last gap, in and out.
    read: u64,
    written: u64,
    /// The recording's number for the next frame out.
    next: u64,
    /// The number of a frame in, counted like `read`, and its time.
    clock: (u64, u64),
    input: Vec<f32>,
    output: Vec<f32>,
}

impl Carrier {
    /// `end` belongs to the producer: the first frame after its last batch, and when it was due.
    pub(crate) fn new(
        (producer, end): (Producer, Option<(u64, u64)>),
        to: u32,
        consumer: Consumer,
        from: u32,
    ) -> Self {
        Self {
            producer,
            to,
            end,
            consumer,
            from,
            resampler: Resampler::new(from, to),
            read: 0,
            written: 0,
            next: 0,
            clock: (0, 0),
            input: Vec::new(),
            output: Vec::new(),
        }
    }

    /// Goes on with the ring of the next device, after what the last one left.
    pub(crate) fn follow(&mut self, consumer: Consumer, from: u32) {
        self.carry();
        self.finish();
        self.consumer = consumer;
        self.from = from;
        self.resampler = Resampler::new(from, self.to);
        self.read = 0;
    }

    /// Moves what has come since the last call.
    pub(crate) fn carry(&mut self) {
        while let Some(batch) = self.consumer.read(&mut self.input) {
            if self.read == 0 || batch.gap.is_some() {
                self.finish();
                self.begin(batch.host_time);
            }
            self.clock = (self.read, batch.host_time);
            self.read += self.input.len() as u64;
            self.output.clear();
            self.resampler.push(&self.input, &mut self.output);
            self.write();
        }
    }

    /// Begins again after a gap, whose length the clock tells.
    fn begin(&mut self, host_time: u64) {
        self.next = self.end.map_or(0, |(frame, due)| {
            let missing = u128::from(host_time.saturating_sub(due)) * u128::from(self.to) / SECOND;
            frame.saturating_add(u64::try_from(missing).unwrap_or(u64::MAX))
        });
        self.resampler.reset();
        self.read = 0;
        self.written = 0;
    }

    /// Writes what the filter still holds.
    fn finish(&mut self) {
        if self.read > 0 {
            self.output.clear();
            self.resampler.finish(&mut self.output);
            self.write();
        }
    }

    fn write(&mut self) {
        let frames = self.output.len() as u64;
        if frames == 0 {
            return;
        }
        // The filter runs a little behind, so the first frame out can be older than the last batch.
        let (read, host_time) = self.clock;
        let time = host_time
            .saturating_add(length(self.written, self.to))
            .saturating_sub(length(read, self.from));
        self.producer
            .push(self.output.iter().copied(), self.next, time);
        self.written += frames;
        self.next = self.next.saturating_add(frames);
        self.end = Some((self.next, time.saturating_add(length(frames, self.to))));
    }
}

/// The time that this many frames take, in nanoseconds.
fn length(frames: u64, rate: u32) -> u64 {
    u64::try_from(u128::from(frames) * SECOND / u128::from(rate)).unwrap_or(u64::MAX)
}
