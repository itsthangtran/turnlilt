use turnlilt_core::audio::{Consumer, Producer, Resampler};

use crate::callback::RecordedEnd;

const SECOND: u128 = 1_000_000_000;

pub(crate) struct Carrier {
    producer: Producer,
    recording_rate: u32,
    end: Option<RecordedEnd>,
    consumer: Consumer,
    device_rate: u32,
    resampler: Resampler,
    frames_in_since_gap: u64,
    frames_out_since_gap: u64,
    next_frame_out: u64,
    last_batch_in: BatchStart,
    input: Vec<f32>,
    output: Vec<f32>,
}

#[derive(Clone, Copy, Default)]
struct BatchStart {
    frames_since_gap: u64,
    host_time: u64,
}

impl Carrier {
    pub(crate) fn new(
        (producer, end): (Producer, Option<RecordedEnd>),
        recording_rate: u32,
        consumer: Consumer,
        device_rate: u32,
    ) -> Self {
        Self {
            producer,
            recording_rate,
            end,
            consumer,
            device_rate,
            resampler: Resampler::new(device_rate, recording_rate),
            frames_in_since_gap: 0,
            frames_out_since_gap: 0,
            next_frame_out: 0,
            last_batch_in: BatchStart::default(),
            input: Vec::new(),
            output: Vec::new(),
        }
    }

    pub(crate) fn switch_to(&mut self, consumer: Consumer, device_rate: u32) {
        self.carry();
        self.flush_filter();
        self.consumer = consumer;
        self.device_rate = device_rate;
        self.resampler = Resampler::new(device_rate, self.recording_rate);
        self.frames_in_since_gap = 0;
    }

    pub(crate) fn carry(&mut self) {
        while let Some(batch) = self.consumer.read(&mut self.input) {
            if self.frames_in_since_gap == 0 || batch.gap.is_some() {
                self.flush_filter();
                self.begin_after_gap(batch.host_time);
            }
            self.last_batch_in = BatchStart {
                frames_since_gap: self.frames_in_since_gap,
                host_time: batch.host_time,
            };
            self.frames_in_since_gap += self.input.len() as u64;
            self.output.clear();
            self.resampler.push(&self.input, &mut self.output);
            self.write();
        }
    }

    fn begin_after_gap(&mut self, host_time: u64) {
        self.next_frame_out = self.end.map_or(0, |end| {
            let missing = u128::from(host_time.saturating_sub(end.due))
                * u128::from(self.recording_rate)
                / SECOND;
            end.next_frame
                .saturating_add(u64::try_from(missing).unwrap_or(u64::MAX))
        });
        self.resampler.reset();
        self.frames_in_since_gap = 0;
        self.frames_out_since_gap = 0;
    }

    fn flush_filter(&mut self) {
        if self.frames_in_since_gap > 0 {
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
        let batch = self.last_batch_in;
        let time = batch
            .host_time
            .saturating_add(nanoseconds_of(
                self.frames_out_since_gap,
                self.recording_rate,
            ))
            .saturating_sub(nanoseconds_of(batch.frames_since_gap, self.device_rate));
        self.producer
            .push(self.output.iter().copied(), self.next_frame_out, time);
        self.frames_out_since_gap += frames;
        self.next_frame_out = self.next_frame_out.saturating_add(frames);
        self.end = Some(RecordedEnd {
            next_frame: self.next_frame_out,
            due: time.saturating_add(nanoseconds_of(frames, self.recording_rate)),
        });
    }
}

fn nanoseconds_of(frames: u64, rate: u32) -> u64 {
    u64::try_from(u128::from(frames) * SECOND / u128::from(rate)).unwrap_or(u64::MAX)
}
